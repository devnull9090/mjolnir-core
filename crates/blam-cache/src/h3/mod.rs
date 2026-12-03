//! MCC Halo 3 maps: the container, tag index, names, string ids and the
//! resource system (docs/h3_cache_format.md).
//!
//! A Halo 3 map keeps pixels, vertex buffers, animation and sound data
//! outside its tags, in deflated pages that may sit in `shared.map` beside
//! it. [`Cache`] opens the map with the files its pages name and hands back
//! a resource's control data and page bytes; nothing past those raw bytes is
//! decoded yet, so there is no staging for this game.

pub mod cache;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub use cache::{CacheFile, Page, Resource, Segment, TagEntry};
pub use crate::h2::cache::Group;

use crate::Error;

/// Where a fixup value points (its top three bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Control(u32),
    Primary(u32),
    Secondary(u32),
}

impl Location {
    pub fn decode(value: u32) -> Option<Location> {
        let at = value & 0x1FFF_FFFF;
        match value >> 29 {
            1 => Some(Location::Control(at)),
            2 => Some(Location::Primary(at)),
            3 => Some(Location::Secondary(at)),
            _ => None,
        }
    }
}

/// A resource's bytes: its control data, and its segment's two page tails
/// (each runs from the segment's offset to the end of its page, since the
/// map records no sizes; the control data's own counts say how much is used).
pub struct ResourceData {
    pub control: Vec<u8>,
    pub primary: Option<Vec<u8>>,
    pub secondary: Option<Vec<u8>>,
}

/// A scenario map with the shared files its pages live in.
pub struct Cache {
    pub map: CacheFile,
    dir: PathBuf,
    /// Shared files opened so far: the handle and where its resource
    /// section starts.
    shared: HashMap<usize, (File, u64)>,
    /// The page inflated last (resources of one tag tend to share a page).
    last_page: Option<(usize, Vec<u8>)>,
}

impl Cache {
    /// Open a map; shared files are looked for in `resources` (the map's own
    /// folder when `None`).
    pub fn open(map: &Path, resources: Option<&Path>) -> Result<Cache, Error> {
        let dir = resources
            .map(Path::to_path_buf)
            .or_else(|| map.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(Cache { map: CacheFile::open(map)?, dir, shared: HashMap::new(), last_page: None })
    }

    /// A page's uncompressed bytes.
    pub fn page(&mut self, index: usize) -> Result<&[u8], Error> {
        if self.last_page.as_ref().map(|p| p.0) != Some(index) {
            let bytes = self.read_page(index)?;
            self.last_page = Some((index, bytes));
        }
        Ok(&self.last_page.as_ref().unwrap().1)
    }

    fn read_page(&mut self, index: usize) -> Result<Vec<u8>, Error> {
        let page = *self.map.pages.get(index).ok_or_else(|| Error::Format(format!("no page {index}")))?;
        let stored = page.compressed_size as usize;
        let raw: Vec<u8> = match page.shared_file {
            None => {
                let at = self.map.resource_section as usize + page.offset as usize;
                self.map
                    .data
                    .get(at..at + stored)
                    .ok_or_else(|| Error::Format(format!("page {index} at {at:#x} runs past the map")))?
                    .to_vec()
            }
            Some(s) => {
                if !self.shared.contains_key(&s) {
                    let name = self
                        .map
                        .shared_files
                        .get(s)
                        .ok_or_else(|| Error::Format(format!("page {index} names shared file {s}, which the map does not list")))?;
                    // The map records `maps\shared.map`; the file is beside it.
                    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
                    let path = self.dir.join(base);
                    let mut f = File::open(&path).map_err(|e| Error::Io(path.clone(), e))?;
                    let mut head = vec![0u8; cache::HEADER_SIZE];
                    f.read_exact(&mut head).map_err(|e| Error::Io(path.clone(), e))?;
                    let start = cache::resource_section(&head)
                        .ok_or_else(|| Error::Format(format!("{}: not a Halo 3 cache file", path.display())))?;
                    self.shared.insert(s, (f, start as u64));
                }
                let (f, start) = self.shared.get_mut(&s).unwrap();
                let io = |e| Error::Io(PathBuf::from(format!("shared file {s}")), e);
                f.seek(SeekFrom::Start(*start + page.offset as u64)).map_err(io)?;
                let mut raw = vec![0u8; stored];
                f.read_exact(&mut raw).map_err(io)?;
                raw
            }
        };
        if page.compressed_size == page.uncompressed_size {
            return Ok(raw);
        }
        let mut out = Vec::with_capacity(page.uncompressed_size as usize);
        flate2::read::DeflateDecoder::new(&raw[..])
            .read_to_end(&mut out)
            .map_err(|e| Error::Format(format!("page {index}: {e}")))?;
        if out.len() != page.uncompressed_size as usize {
            return Err(Error::Format(format!(
                "page {index} inflated to {} bytes, the map says {}",
                out.len(),
                page.uncompressed_size
            )));
        }
        Ok(out)
    }

    fn tail(&mut self, page: Option<usize>, offset: u32) -> Result<Option<Vec<u8>>, Error> {
        let Some(page) = page else { return Ok(None) };
        let bytes = self.page(page)?;
        bytes
            .get(offset as usize..)
            .map(|b| Some(b.to_vec()))
            .ok_or_else(|| Error::Format(format!("offset {offset:#x} is past page {page}")))
    }

    /// The bytes of resource `index` (a position in [`CacheFile::resources`]).
    pub fn resource(&mut self, index: usize) -> Result<ResourceData, Error> {
        let r = self.map.resources.get(index).ok_or_else(|| Error::Format(format!("no resource {index}")))?.clone();
        let control = self.map.control(&r).to_vec();
        let (mut primary, mut secondary) = (None, None);
        if let Some(seg) = r.segment.and_then(|s| self.map.segments.get(s)).copied() {
            primary = self.tail(seg.primary_page, seg.primary_offset)?;
            secondary = self.tail(seg.secondary_page, seg.secondary_offset)?;
        }
        Ok(ResourceData { control, primary, secondary })
    }
}
