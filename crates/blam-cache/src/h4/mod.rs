//! Native Halo 4 (MCC) and Halo 2: Anniversary multiplayer (`groundhog`) reader.
//!
//! Covers the shared Gen 4 cache container (`0x1E000` header, `sgat` tag index,
//! `0x180000000 - tag_section_size` pointer compression), 3-tier DEFLATE resource
//! streaming (`play`/`zone` across `primary`, `secondary`, and `tertiary` pages),
//! DXGI bitmap decoding, unified `mat `/`mats`/`rmla` material inspection, Wwise
//! `sbnk` soundbank & split `hsdt`/`hscn` script inventories, and `scnr`/`sbsp`
//! scenario inspection.

pub mod atmosphere;
pub mod bitmap;
pub mod cache;
pub mod cinematic;
pub mod collision;
pub mod decorator;
pub mod device;
pub mod effect;
pub mod geometry;
pub mod material;
pub mod model;
pub mod phantom;
pub mod props;
pub mod scenario;
pub mod scenario_ai;
pub mod script;
pub mod sound;
pub mod stage;

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use flate2::read::DeflateDecoder;

use crate::Error;

pub use crate::h2::Group;
pub use cache::{CacheFile, Page, Resource, Segment, TagEntry, HEADER_SIZE};

/// Maximum decompressed or compressed byte size allowed for a single Gen 4 page.
/// Sized at 384 MiB to accommodate large shared-map `page[0]` blobs while
/// protecting against crafted OOM headers.
const MAX_PAGE_BYTES: usize = 384 * 1024 * 1024;

/// Maximum decompressed pages retained simultaneously in the bounded LRU cache.
const PAGE_CACHE_SLOTS: usize = 4;

/// Which of a Gen 4 resource's four memory spaces a fixup addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// Inline control struct inside `zone + 0x154` (`0x2000_0000` tier `1`).
    Control,
    /// Primary resource page (`segment.pages[0]`, `0x4000_0000` tier `2`).
    Primary,
    /// Tertiary high-res streaming page (`segment.pages[2]`, `0x6000_0000` tier `3`).
    Tertiary,
    /// Secondary mid-res streaming page (`segment.pages[1]`, `0x8000_0000` tier `4`).
    Secondary,
}

/// Decoded Gen 4 resource fixup address `(area, offset)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub area: Area,
    pub offset: usize,
}

impl Location {
    pub fn decode(word: u32) -> Option<Self> {
        let area = match word >> 29 {
            1 => Area::Control,
            2 => Area::Primary,
            3 => Area::Tertiary,
            4 => Area::Secondary,
            _ => return None,
        };
        Some(Self {
            area,
            offset: (word & 0x1FFF_FFFF) as usize,
        })
    }
}

/// Resolved control metadata for one Gen 4 `zone` resource.
///
/// Streaming page tiers (`Primary`, `Secondary`, `Tertiary`) are inflated lazily
/// on demand through [`Cache::read_resource_data`] so reading a top-mip bitmap in
/// `Tertiary` does not inflate an unrelated `Primary` shared-map megablock.
pub struct ResourceMeta<'a> {
    pub index: usize,
    pub resource: &'a Resource,
    pub control: &'a [u8],
    fixups: HashMap<usize, Location>,
}

impl<'a> ResourceMeta<'a> {
    /// Root control struct offset, if the resource's root points into `Control`.
    pub fn root_offset(&self) -> Option<usize> {
        let loc = Location::decode(self.resource.root)?;
        (loc.area == Area::Control).then_some(loc.offset)
    }

    /// Resolve the fixup recorded at control byte offset `at`.
    pub fn fixup_at(&self, at: usize) -> Option<Location> {
        self.fixups.get(&at).copied()
    }

    /// Read a `u16` from `control` at `off`.
    pub fn u16(&self, off: usize) -> Option<u16> {
        cache::u16_at(self.control, off)
    }

    /// Read a `u32` from `control` at `off`.
    pub fn u32(&self, off: usize) -> Option<u32> {
        cache::u32_at(self.control, off)
    }

    /// Read a `tag_data` reference `(size, location)` at `off` inside `control`
    /// (`size: u32 @ +0x00`, fixup pointer `@ +0x0C`).
    pub fn data_ref(&self, off: usize) -> Option<(usize, Location)> {
        let size = self.u32(off)? as usize;
        if size == 0 {
            return None;
        }
        let loc = self.fixup_at(off.checked_add(0x0C)?)?;
        Some((size, loc))
    }
}

/// Open Gen 4 MCC cache paired with lazy sibling shared-map handles and a
/// bounded LRU cache of decompressed resource pages.
pub struct Cache {
    pub map: CacheFile,
    resources_dir: PathBuf,
    shared: HashMap<usize, (File, u32)>,
    pages: HashMap<usize, Vec<u8>>,
    page_order: VecDeque<usize>,
}

impl Cache {
    pub fn open(map_path: &Path, resources_dir: Option<&Path>) -> Result<Self, Error> {
        let map = CacheFile::open(map_path)?;
        let dir = resources_dir
            .map(Path::to_path_buf)
            .or_else(|| map_path.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(Self::from_cache_file(map, dir))
    }

    pub fn from_cache_file(map: CacheFile, resources_dir: PathBuf) -> Self {
        Self {
            map,
            resources_dir,
            shared: HashMap::new(),
            pages: HashMap::new(),
            page_order: VecDeque::new(),
        }
    }

    /// Inspect a `zone` resource's control metadata without decompressing any pages.
    pub fn resource_meta(&self, index: usize) -> Result<ResourceMeta<'_>, Error> {
        let resource = self
            .map
            .resources
            .get(index)
            .ok_or_else(|| Error::Format(format!("Gen 4 resource index {index} out of range")))?;
        let control = self.map.resource_control(index).unwrap_or(&[]);
        let mut fixups = HashMap::with_capacity(resource.fixups.len());
        for &(offset, address) in &resource.fixups {
            if let Some(loc) = Location::decode(address) {
                fixups.insert(offset as usize, loc);
            }
        }
        Ok(ResourceMeta {
            index,
            resource,
            control,
            fixups,
        })
    }

    /// Read `size` bytes at `loc` inside resource `index`, inflating only the
    /// specific streaming tier page (`Primary`, `Secondary`, or `Tertiary`) if needed.
    pub fn read_location(
        &mut self,
        index: usize,
        loc: Location,
        size: usize,
    ) -> Result<Vec<u8>, Error> {
        if size == 0 {
            return Ok(Vec::new());
        }
        let segment_idx = self
            .map
            .resources
            .get(index)
            .ok_or_else(|| Error::Format(format!("Gen 4 resource index {index} out of range")))?
            .segment;
        match loc.area {
            Area::Control => {
                let control = self.map.resource_control(index).unwrap_or(&[]);
                let end = loc
                    .offset
                    .checked_add(size)
                    .ok_or_else(|| Error::Format("Gen 4 control slice overflow".into()))?;
                let bytes = control
                    .get(loc.offset..end)
                    .ok_or_else(|| Error::Format("Gen 4 control data slice out of range".into()))?;
                Ok(bytes.to_vec())
            }
            Area::Primary | Area::Secondary | Area::Tertiary => {
                let seg_idx = segment_idx.ok_or_else(|| {
                    Error::Format(format!("Gen 4 resource {index} has no play segment"))
                })?;
                let seg = *self
                    .map
                    .segments
                    .get(seg_idx)
                    .ok_or_else(|| Error::Format(format!("Gen 4 segment {seg_idx} out of range")))?;
                let tier = match loc.area {
                    Area::Primary => 0,
                    Area::Secondary => 1,
                    Area::Tertiary => 2,
                    Area::Control => unreachable!(),
                };
                let page_idx = seg.pages[tier].ok_or_else(|| {
                    Error::Format(format!(
                        "Gen 4 segment {seg_idx} missing page for {:?} tier",
                        loc.area
                    ))
                })?;
                let base_off = seg.offsets[tier];
                if base_off == u32::MAX {
                    return Err(Error::Format(format!(
                        "Gen 4 segment {seg_idx} has sentinel offset for {:?} tier",
                        loc.area
                    )));
                }
                let start = (base_off as usize)
                    .checked_add(loc.offset)
                    .ok_or_else(|| Error::Format("Gen 4 resource offset overflow".into()))?;
                let end = start
                    .checked_add(size)
                    .ok_or_else(|| Error::Format("Gen 4 resource end overflow".into()))?;
                let page = self.decompress_page(page_idx)?;
                let slice = page.get(start..end).ok_or_else(|| {
                    Error::Format(format!(
                        "Gen 4 resource {index} {:?} slice {start}..{end} exceeds page {page_idx} ({} bytes)",
                        loc.area,
                        page.len()
                    ))
                })?;
                Ok(slice.to_vec())
            }
        }
    }

    /// Read a `tag_data` blob referenced at `control_off` inside resource `index`,
    /// inflating ONLY the specific tier page (`Primary`, `Secondary`, or `Tertiary`)
    /// referenced by its fixup.
    pub fn read_resource_data(
        &mut self,
        index: usize,
        control_off: usize,
    ) -> Result<Option<Vec<u8>>, Error> {
        let (size, loc) = {
            let meta = self.resource_meta(index)?;
            let Some((size, loc)) = meta.data_ref(control_off) else {
                return Ok(None);
            };
            (size, loc)
        };
        self.read_location(index, loc, size).map(Some)
    }

    fn decompress_page(&mut self, index: usize) -> Result<&[u8], Error> {
        if self.pages.contains_key(&index) {
            if let Some(pos) = self.page_order.iter().position(|&k| k == index) {
                self.page_order.remove(pos);
            }
            self.page_order.push_back(index);
            return Ok(self.pages.get(&index).unwrap().as_slice());
        }
        let page = *self
            .map
            .pages
            .get(index)
            .ok_or_else(|| Error::Format(format!("Gen 4 page {index} out of range")))?;
        let comp_sz = page.compressed_size as usize;
        let expected = page.uncompressed_size as usize;
        if comp_sz > MAX_PAGE_BYTES || expected > MAX_PAGE_BYTES {
            return Err(Error::Format(format!(
                "Gen 4 page {index} size out of bounds (compressed={comp_sz}, uncompressed={expected})"
            )));
        }

        let raw: Vec<u8> = if let Some(sf_idx) = page.shared_file {
            let (f, res_base) = self.open_shared(sf_idx)?;
            let start = u64::from(res_base)
                .checked_add(u64::from(page.offset))
                .ok_or_else(|| Error::Format(format!("Gen 4 page {index} offset overflow")))?;
            let end = start
                .checked_add(comp_sz as u64)
                .ok_or_else(|| Error::Format(format!("Gen 4 page {index} end overflow")))?;
            let file_len = f
                .metadata()
                .map_err(|e| Error::Format(format!("shared map metadata for page {index}: {e}")))?
                .len();
            if end > file_len {
                return Err(Error::Format(format!(
                    "Gen 4 page {index} extends past shared map EOF ({end} > {file_len})"
                )));
            }
            let mut buf = vec![0u8; comp_sz];
            f.seek(SeekFrom::Start(start))
                .map_err(|e| Error::Format(format!("seeking shared page {index}: {e}")))?;
            f.read_exact(&mut buf)
                .map_err(|e| Error::Format(format!("reading shared page {index}: {e}")))?;
            buf
        } else {
            let start = (self.map.resource_section as usize)
                .checked_add(page.offset as usize)
                .ok_or_else(|| Error::Format(format!("Gen 4 embedded page {index} overflow")))?;
            let end = start
                .checked_add(comp_sz)
                .ok_or_else(|| Error::Format(format!("Gen 4 embedded page {index} overflow")))?;
            self.map
                .data
                .get(start..end)
                .ok_or_else(|| {
                    Error::Format(format!("Gen 4 embedded page {index} runs past EOF"))
                })?
                .to_vec()
        };

        let out = if comp_sz == expected {
            raw
        } else {
            let mut dec = DeflateDecoder::new(raw.as_slice()).take((expected as u64).saturating_add(1));
            let init_cap = expected
                .min(raw.len().saturating_mul(8))
                .min(16 * 1024 * 1024);
            let mut buf = Vec::with_capacity(init_cap);
            dec.read_to_end(&mut buf)
                .map_err(|e| Error::Format(format!("Gen 4 page {index} deflate failed: {e}")))?;
            if buf.len() != expected {
                return Err(Error::Format(format!(
                    "Gen 4 page {index} deflated to {} bytes, expected {expected}",
                    buf.len()
                )));
            }
            buf
        };

        while self.pages.len() >= PAGE_CACHE_SLOTS {
            if let Some(evict) = self.page_order.pop_front() {
                self.pages.remove(&evict);
            } else {
                break;
            }
        }
        self.pages.insert(index, out);
        self.page_order.push_back(index);
        Ok(self.pages.get(&index).unwrap().as_slice())
    }

    fn open_shared(&mut self, index: usize) -> Result<(&mut File, u32), Error> {
        if !self.shared.contains_key(&index) {
            let raw_name = self
                .map
                .shared_files
                .get(index)
                .ok_or_else(|| Error::Format(format!("Gen 4 shared file index {index} out of range")))?;
            let basename = validate_shared_basename(raw_name)?;
            let path = self.resources_dir.join(basename);
            let mut file = File::open(&path).map_err(|e| Error::Io(path.clone(), e))?;
            let mut head = vec![0u8; HEADER_SIZE];
            file.read_exact(&mut head).map_err(|e| Error::Io(path.clone(), e))?;
            let base = cache::resource_section(&head).ok_or_else(|| {
                Error::Format(format!(
                    "{}: not a valid Gen 4 MCC shared cache header",
                    path.display()
                ))
            })?;
            self.shared.insert(index, (file, base));
        }
        let (f, base) = self.shared.get_mut(&index).unwrap();
        Ok((f, *base))
    }
}

/// Extract a safe single-component filename from a Gen 4 `play` shared-file
/// path (e.g. `maps\shared.map` -> `shared.map`), rejecting parent traversal
/// (`..`), drive prefixes (`C:...`), colons, and empty/non-normal components.
pub(crate) fn validate_shared_basename(raw_name: &str) -> Result<&str, Error> {
    if raw_name.is_empty() || raw_name.contains(':') {
        return Err(Error::Format(format!(
            "unsafe Gen 4 shared file path {raw_name:?}"
        )));
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err(Error::Format(format!(
            "absolute Gen 4 shared file path {raw_name:?} refused"
        )));
    }
    let mut last: Option<&str> = None;
    for part in raw_name.split(['\\', '/']) {
        if part == ".." || part == "." {
            return Err(Error::Format(format!(
                "path traversal in Gen 4 shared file path {raw_name:?}"
            )));
        }
        if !part.is_empty() {
            last = Some(part);
        }
    }
    let basename = last.ok_or_else(|| {
        Error::Format(format!("empty Gen 4 shared file basename in {raw_name:?}"))
    })?;
    let mut comps = Path::new(basename).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(basename),
        _ => Err(Error::Format(format!(
            "invalid Gen 4 shared file basename {basename:?}"
        ))),
    }
}
