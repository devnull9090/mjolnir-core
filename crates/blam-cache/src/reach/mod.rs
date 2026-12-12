//! MCC Halo: Reach cache file reader, DEFLATE `play`/`zone` resource engine,
//! shader/material parser, bitmap decoder, and scenario/BSP inspector.

pub mod atmosphere;
pub mod bitmap;
pub mod cache;
pub mod cinematic;
pub mod collision;
pub mod decorator;
pub mod device;
pub mod effect;
pub mod geometry;
pub mod model;
pub mod phantom;
pub mod props;
pub mod scenario;
pub mod scenario_ai;
pub mod script;
pub mod shader;
pub mod sound;
pub mod stage;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use cache::{CacheFile, Page, Resource, Segment, TagEntry};
pub use crate::h2::cache::Group;

use crate::Error;

/// Target area decoded from the top 3 bits of a Reach resource fixup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Control(u32),
    Primary(u32),
    Secondary(u32),
}

impl Location {
    pub fn decode(value: u32) -> Option<Self> {
        let at = value & 0x1FFF_FFFF;
        match value >> 29 {
            1 => Some(Self::Control(at)),
            2 => Some(Self::Primary(at)),
            3 => Some(Self::Secondary(at)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Control,
    Primary,
    Secondary,
}

/// Decompressed view of a single Reach `zone` resource (control + primary/secondary pages).
pub struct ResourceView {
    pub control: Vec<u8>,
    primary: Option<(Arc<Vec<u8>>, usize)>,
    secondary: Option<(Arc<Vec<u8>>, usize)>,
    fixups: HashMap<u32, u32>,
    root: u32,
    pub interops: Vec<(u32, u32)>,
}

impl ResourceView {
    pub fn area(&self, area: Area) -> &[u8] {
        match area {
            Area::Control => &self.control,
            Area::Primary => self
                .primary
                .as_ref()
                .and_then(|(p, at)| p.get(*at..))
                .unwrap_or(&[]),
            Area::Secondary => self
                .secondary
                .as_ref()
                .and_then(|(p, at)| p.get(*at..))
                .unwrap_or(&[]),
        }
    }

    pub fn resolve(&self, value: u32) -> Option<RStruct<'_>> {
        let (area, at) = match Location::decode(value)? {
            Location::Control(o) => (Area::Control, o as usize),
            Location::Primary(o) => (Area::Primary, o as usize),
            Location::Secondary(o) => (Area::Secondary, o as usize),
        };
        (at <= self.area(area).len()).then_some(RStruct { view: self, area, at })
    }

    pub fn root(&self) -> Option<RStruct<'_>> {
        self.resolve(self.root)
    }
}

/// Bounds-safe struct cursor inside a [`ResourceView`].
#[derive(Clone, Copy)]
pub struct RStruct<'a> {
    pub view: &'a ResourceView,
    pub area: Area,
    pub at: usize,
}

impl<'a> RStruct<'a> {
    fn buf(&self) -> &'a [u8] {
        self.view.area(self.area)
    }

    pub fn at(&self, off: usize) -> Self {
        Self { at: self.at.saturating_add(off), ..*self }
    }

    pub fn bytes(&self, off: usize, len: usize) -> &'a [u8] {
        let b = self.buf();
        let start = self.at.saturating_add(off).min(b.len());
        let end = start.saturating_add(len).min(b.len());
        &b[start..end]
    }

    fn fixed<const N: usize>(&self, off: usize) -> [u8; N] {
        let mut out = [0u8; N];
        let b = self.bytes(off, N);
        out[..b.len()].copy_from_slice(b);
        out
    }

    pub fn u8(&self, off: usize) -> u8 {
        self.fixed::<1>(off)[0]
    }

    pub fn u16(&self, off: usize) -> u16 {
        u16::from_le_bytes(self.fixed(off))
    }

    pub fn i16(&self, off: usize) -> i16 {
        i16::from_le_bytes(self.fixed(off))
    }

    pub fn u32(&self, off: usize) -> u32 {
        u32::from_le_bytes(self.fixed(off))
    }

    pub fn f32(&self, off: usize) -> f32 {
        f32::from_le_bytes(self.fixed(off))
    }

    pub fn vec3(&self, off: usize) -> [f32; 3] {
        [self.f32(off), self.f32(off + 4), self.f32(off + 8)]
    }

    pub fn pointer(&self, off: usize) -> Option<Self> {
        if self.area != Area::Control {
            return None;
        }
        let key = u32::try_from(self.at.checked_add(off)?).ok()?;
        let value = *self.view.fixups.get(&key)?;
        self.view.resolve(value)
    }

    /// Data reference (`u32 size` at `off`, pointer fixup at `off + 0x0C`) inside control data.
    pub fn data(&self, off: usize) -> &'a [u8] {
        let len = self.u32(off) as usize;
        if len == 0 {
            return &[];
        }
        let Some(ptr_off) = off.checked_add(0x0C) else {
            return &[];
        };
        match self.pointer(ptr_off) {
            Some(target) => target.bytes(0, len),
            None => &[],
        }
    }
}

const MAX_PAGE_BYTES: usize = 384 * 1024 * 1024;
const PAGE_CACHE_SLOTS: usize = 4;

struct SharedFile {
    path: PathBuf,
    resource_section: u32,
}

/// An open MCC Halo: Reach scenario map plus its companion resource files
/// (`shared.map`, `mainmenu.map`, `english.map`) and a bounded LRU page cache.
pub struct Cache {
    pub map: CacheFile,
    shared: Vec<Option<SharedFile>>,
    pages: Vec<(usize, Arc<Vec<u8>>)>,
}

impl Cache {
    pub fn open(map_path: &Path, resources_dir: Option<&Path>) -> Result<Self, Error> {
        let map = CacheFile::open(map_path)?;
        let dir = resources_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| map_path.parent().unwrap_or(Path::new(".")).to_path_buf());
        let shared = map
            .shared_files
            .iter()
            .map(|rel| {
                let name = Path::new(&rel.replace('\\', "/"))
                    .file_name()?
                    .to_os_string();
                let candidate = dir.join(&name);
                if !candidate.is_file() {
                    return None;
                }
                let mut f = File::open(&candidate).ok()?;
                let mut head = vec![0u8; cache::HEADER_SIZE];
                f.read_exact(&mut head).ok()?;
                let rs = cache::resource_section(&head)?;
                Some(SharedFile { path: candidate, resource_section: rs })
            })
            .collect();
        Ok(Self { map, shared, pages: Vec::with_capacity(PAGE_CACHE_SLOTS) })
    }

    pub fn from_map(map: CacheFile) -> Self {
        let shared = (0..map.shared_files.len()).map(|_| None).collect();
        Self { map, shared, pages: Vec::with_capacity(PAGE_CACHE_SLOTS) }
    }

    fn cache_page(&mut self, index: usize, data: Arc<Vec<u8>>) {
        if self.pages.len() >= PAGE_CACHE_SLOTS {
            self.pages.remove(0);
        }
        self.pages.push((index, data));
    }

    /// Decompress and cache `play` page `index` (bounded raw DEFLATE when
    /// `compressed_size != uncompressed_size`, verifying exact inflated size).
    pub fn page(&mut self, index: usize) -> Result<Arc<Vec<u8>>, Error> {
        if let Some(pos) = self.pages.iter().position(|(i, _)| *i == index) {
            let entry = self.pages.remove(pos);
            let arc = Arc::clone(&entry.1);
            self.pages.push(entry);
            return Ok(arc);
        }
        let page = *self
            .map
            .pages
            .get(index)
            .ok_or_else(|| Error::Format(format!("Reach page {index} out of range")))?;
        if page.compressed_size == 0 {
            let empty = Arc::new(Vec::new());
            self.cache_page(index, Arc::clone(&empty));
            return Ok(empty);
        }
        let comp_sz = page.compressed_size as usize;
        let expected = page.uncompressed_size as usize;
        if comp_sz > MAX_PAGE_BYTES || expected > MAX_PAGE_BYTES {
            return Err(Error::Format(format!(
                "Reach page {index} exceeds maximum page size ({comp_sz} -> {expected}, cap {MAX_PAGE_BYTES})"
            )));
        }

        let raw: Vec<u8> = match page.shared_file {
            None => {
                let start = (self.map.resource_section as u64)
                    .checked_add(u64::from(page.offset))
                    .and_then(|v| usize::try_from(v).ok())
                    .ok_or_else(|| Error::Format(format!("Reach page {index} offset overflow")))?;
                let end = start
                    .checked_add(comp_sz)
                    .ok_or_else(|| Error::Format(format!("Reach page {index} size overflow")))?;
                self.map
                    .data
                    .get(start..end)
                    .ok_or_else(|| Error::Format(format!("Reach page {index} runs past EOF")))?
                    .to_vec()
            }
            Some(sf_idx) => {
                let sf = self
                    .shared
                    .get(sf_idx)
                    .and_then(Option::as_ref)
                    .ok_or_else(|| {
                        let name = self
                            .map
                            .shared_files
                            .get(sf_idx)
                            .map(String::as_str)
                            .unwrap_or("shared.map");
                        Error::Format(format!("Reach page {index} requires companion {name}"))
                    })?;
                let start = u64::from(sf.resource_section)
                    .checked_add(u64::from(page.offset))
                    .ok_or_else(|| Error::Format(format!("Reach shared page {index} offset overflow")))?;
                let mut f = File::open(&sf.path).map_err(|e| Error::Io(sf.path.clone(), e))?;
                let file_len = f.metadata().map_err(|e| Error::Io(sf.path.clone(), e))?.len();
                let end = start
                    .checked_add(u64::from(page.compressed_size))
                    .ok_or_else(|| Error::Format(format!("Reach shared page {index} end overflow")))?;
                if end > file_len {
                    return Err(Error::Format(format!(
                        "Reach shared page {index} runs past EOF ({end} > {file_len})"
                    )));
                }
                f.seek(SeekFrom::Start(start))
                    .map_err(|e| Error::Io(sf.path.clone(), e))?;
                let mut buf = vec![0u8; comp_sz];
                f.read_exact(&mut buf)
                    .map_err(|e| Error::Io(sf.path.clone(), e))?;
                buf
            }
        };

        let inflated = if comp_sz == expected {
            raw
        } else {
            let cap = expected.min(raw.len().saturating_mul(8)).min(16 * 1024 * 1024);
            let mut out = Vec::with_capacity(cap);
            let dec = flate2::read::DeflateDecoder::new(&raw[..]);
            dec.take((expected as u64).saturating_add(1))
                .read_to_end(&mut out)
                .map_err(|e| Error::Format(format!("Reach page {index} DEFLATE failed: {e}")))?;
            if out.len() != expected {
                return Err(Error::Format(format!(
                    "Reach page {index} inflated to {} bytes, header expected {expected}",
                    out.len()
                )));
            }
            out
        };
        let arc = Arc::new(inflated);
        self.cache_page(index, Arc::clone(&arc));
        Ok(arc)
    }

    /// Open `zone` resource `index` control data only (zero page I/O or DEFLATE).
    pub fn resource_control(&self, index: usize) -> Result<ResourceView, Error> {
        let r = self
            .map
            .resources
            .get(index)
            .ok_or_else(|| Error::Format(format!("Reach resource {index} out of range")))?;
        let control = self.map.control(r).to_vec();
        Ok(ResourceView {
            control,
            primary: None,
            secondary: None,
            fixups: r.fixups.iter().copied().collect(),
            root: r.root,
            interops: r.interops.clone(),
        })
    }

    /// Open `zone` resource `index` (control data + primary/secondary page slices).
    pub fn resource(&mut self, index: usize) -> Result<ResourceView, Error> {
        let r = self
            .map
            .resources
            .get(index)
            .ok_or_else(|| Error::Format(format!("Reach resource {index} out of range")))?
            .clone();
        let control = self.map.control(&r).to_vec();
        let mut primary = None;
        let mut secondary = None;
        if let Some(seg_idx) = r.segment {
            if let Some(seg) = self.map.segments.get(seg_idx).copied() {
                if let Some(p_idx) = seg.primary_page {
                    let bytes = self.page(p_idx)?;
                    let off = (seg.primary_offset as usize).min(bytes.len());
                    primary = Some((bytes, off));
                }
                if let Some(s_idx) = seg.secondary_page {
                    let bytes = self.page(s_idx)?;
                    let off = (seg.secondary_offset as usize).min(bytes.len());
                    secondary = Some((bytes, off));
                }
            }
        }
        let fixups = r.fixups.into_iter().collect();
        Ok(ResourceView {
            control,
            primary,
            secondary,
            fixups,
            root: r.root,
            interops: r.interops,
        })
    }
}
