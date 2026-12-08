//! MCC Halo 3 maps: the container, tag index, names, string ids and the
//! resource system (docs/h3_cache_format.md).
//!
//! A Halo 3 map keeps pixels, vertex buffers, animation and sound data
//! outside its tags, in deflated pages that may sit in `shared.map` beside
//! it. [`Cache`] opens the map with the files its pages name and hands back
//! a resource's control data and page bytes; nothing past those raw bytes is
//! decoded yet, so there is no staging for this game.

pub mod bitmap;
pub mod cache;
pub mod cinematic;
pub mod collision;
pub mod geometry;
pub mod decal;
pub mod decorator;
pub mod device;
pub mod dynamic_light;
pub mod effect;
pub mod light_volume;
pub mod lighting;
pub mod model;
pub mod phantom;
pub mod props;
pub mod scenario;
pub mod scenario_ai;
pub mod script;
pub mod shader;
pub mod sky;
pub mod sound;
pub mod stage;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use cache::{CacheFile, Page, Resource, Segment, TagEntry};
pub use crate::h2::cache::Group;

use crate::h2::cache::{f32_at, i16_at, u16_at, u32_at};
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

/// Which of a resource's three byte ranges a struct lies in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Control,
    Primary,
    Secondary,
}

/// A resource with its fixups applied on demand: the control data, and the
/// two pages its segment names, each from the segment's offset on.
pub struct ResourceView {
    pub control: Vec<u8>,
    primary: Option<(Arc<Vec<u8>>, usize)>,
    secondary: Option<(Arc<Vec<u8>>, usize)>,
    /// Control offset of a pointer field -> where it points.
    fixups: HashMap<u32, u32>,
    root: u32,
    pub interops: Vec<(u32, u32)>,
}

impl ResourceView {
    pub fn area(&self, area: Area) -> &[u8] {
        match area {
            Area::Control => &self.control,
            Area::Primary => self.primary.as_ref().map(|(p, at)| &p[*at..]).unwrap_or(&[]),
            Area::Secondary => self.secondary.as_ref().map(|(p, at)| &p[*at..]).unwrap_or(&[]),
        }
    }

    /// The struct a fixup value points at.
    pub fn resolve(&self, value: u32) -> Option<RStruct<'_>> {
        let (area, at) = match Location::decode(value)? {
            Location::Control(o) => (Area::Control, o),
            Location::Primary(o) => (Area::Primary, o),
            Location::Secondary(o) => (Area::Secondary, o),
        };
        (at as usize <= self.area(area).len()).then_some(RStruct { view: self, area, at: at as usize })
    }

    /// The control data's root struct.
    pub fn root(&self) -> Option<RStruct<'_>> {
        self.resolve(self.root)
    }
}

/// A struct inside a resource. Pointer fields (blocks, data references) are
/// only meaningful in the control data, where the fixups are keyed.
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
    pub fn at(&self, off: usize) -> RStruct<'a> {
        RStruct { at: self.at + off, ..*self }
    }
    /// `len` bytes at `off`, or as many as the area still holds.
    pub fn bytes(&self, off: usize, len: usize) -> &'a [u8] {
        let b = self.buf();
        let start = (self.at + off).min(b.len());
        &b[start..(start + len).min(b.len())]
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
    /// What the pointer field at `off` points at (control data only).
    pub fn pointer(&self, off: usize) -> Option<RStruct<'a>> {
        if self.area != Area::Control {
            return None;
        }
        let value = *self.view.fixups.get(&((self.at + off) as u32))?;
        self.view.resolve(value)
    }
    /// A block field: `u32 count, u32 pointer, u32`.
    pub fn block(&self, off: usize, element_size: usize) -> RBlock<'a> {
        let count = self.u32(off) as usize;
        let first = if count == 0 || element_size == 0 {
            None
        } else {
            self.pointer(off + 4)
        };
        let fits = first.is_some_and(|f| {
            count
                .checked_mul(element_size)
                .and_then(|n| f.at.checked_add(n))
                .is_some_and(|end| end <= f.buf().len())
        });
        RBlock { first: first.filter(|_| fits), count: if fits { count } else { 0 }, element_size }
    }
    /// A data reference field: `u32 size, 8 bytes, u32 pointer, u32`.
    pub fn data(&self, off: usize) -> &'a [u8] {
        let size = self.u32(off) as usize;
        match self.pointer(off + 0x0C) {
            Some(p) if size > 0 && p.at + size <= p.buf().len() => p.bytes(0, size),
            _ => &[],
        }
    }
}

#[derive(Clone, Copy)]
pub struct RBlock<'a> {
    first: Option<RStruct<'a>>,
    pub count: usize,
    element_size: usize,
}

impl<'a> RBlock<'a> {
    pub fn get(&self, i: usize) -> Option<RStruct<'a>> {
        (i < self.count).then(|| self.first.map(|f| f.at(i * self.element_size))).flatten()
    }
    pub fn iter(&self) -> impl Iterator<Item = RStruct<'a>> + 'a {
        let b = *self;
        (0..b.count).filter_map(move |i| b.get(i))
    }
}

/// A view onto one struct in the map's tag data.
#[derive(Clone, Copy)]
pub struct Struct<'a> {
    pub file: &'a CacheFile,
    pub at: usize,
}

impl<'a> Struct<'a> {
    pub fn at(&self, off: usize) -> Struct<'a> {
        Struct { file: self.file, at: self.at + off }
    }
    pub fn bytes(&self, off: usize, len: usize) -> &'a [u8] {
        let d = &self.file.data;
        let start = (self.at + off).min(d.len());
        &d[start..(start + len).min(d.len())]
    }
    fn ok(&self, off: usize, len: usize) -> bool {
        self.at + off + len <= self.file.data.len()
    }
    pub fn u8(&self, off: usize) -> u8 {
        if self.ok(off, 1) { self.file.data[self.at + off] } else { 0 }
    }
    pub fn u16(&self, off: usize) -> u16 {
        if self.ok(off, 2) { u16_at(&self.file.data, self.at + off) } else { 0 }
    }
    pub fn i16(&self, off: usize) -> i16 {
        if self.ok(off, 2) { i16_at(&self.file.data, self.at + off) } else { 0 }
    }
    pub fn u32(&self, off: usize) -> u32 {
        if self.ok(off, 4) { u32_at(&self.file.data, self.at + off) } else { 0 }
    }
    pub fn f32(&self, off: usize) -> f32 {
        if self.ok(off, 4) { f32_at(&self.file.data, self.at + off) } else { 0.0 }
    }
    pub fn vec3(&self, off: usize) -> [f32; 3] {
        [self.f32(off), self.f32(off + 4), self.f32(off + 8)]
    }
    /// A string id field's text.
    pub fn sid(&self, off: usize) -> &'a str {
        self.file.string(self.u32(off))
    }
    /// A block field: `u32 count, u32 pointer, u32`.
    pub fn block(&self, off: usize, element_size: usize) -> Block<'a> {
        let (count, at) = if self.ok(off, 12) { self.file.block(self.at + off, element_size) } else { (0, 0) };
        Block { file: self.file, count, at, element_size }
    }
    /// A tag reference field (`fourcc, 8 bytes, datum`): the tag, when the
    /// reference is set and its data is in the map.
    pub fn tagref(&self, off: usize) -> Option<Tag<'a>> {
        let entry = self.file.entry(self.u32(off + 0x0C))?;
        Some(Tag { entry, root: Struct { file: self.file, at: entry.offset? } })
    }
    /// A data reference field (`u32 size, 8 bytes, u32 pointer, u32`).
    pub fn data(&self, off: usize) -> &'a [u8] {
        let size = self.u32(off) as usize;
        match self.file.offset(self.u32(off + 0x0C)) {
            Some(at) if size > 0 && at + size <= self.file.data.len() => &self.file.data[at..at + size],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Block<'a> {
    file: &'a CacheFile,
    pub count: usize,
    at: usize,
    element_size: usize,
}

impl<'a> Block<'a> {
    pub fn get(&self, i: usize) -> Option<Struct<'a>> {
        (i < self.count).then(|| Struct { file: self.file, at: self.at + i * self.element_size })
    }
    pub fn iter(&self) -> impl Iterator<Item = Struct<'a>> + 'a {
        let b = *self;
        (0..b.count).filter_map(move |i| b.get(i))
    }
}

/// A tag with its data located.
#[derive(Clone, Copy)]
pub struct Tag<'a> {
    pub entry: &'a TagEntry,
    pub root: Struct<'a>,
}

impl<'a> Tag<'a> {
    pub fn name(&self) -> &'a str {
        &self.entry.name
    }
    pub fn group(&self) -> Group {
        self.entry.group
    }
    pub fn datum(&self) -> u32 {
        self.entry.datum
    }
}

/// A scenario map with the shared files its pages live in.
pub struct Cache {
    pub map: CacheFile,
    dir: PathBuf,
    /// Shared files opened so far: the handle and where its resource
    /// section starts.
    shared: HashMap<usize, (File, u64)>,
    /// The pages inflated last (a tag's resources tend to share a page, and
    /// a map's own geometry page is over 100 MB).
    recent: Vec<(usize, Arc<Vec<u8>>)>,
}

impl Cache {
    /// Open a map; shared files are looked for in `resources` (the map's own
    /// folder when `None`).
    pub fn open(map: &Path, resources: Option<&Path>) -> Result<Cache, Error> {
        let dir = resources
            .map(Path::to_path_buf)
            .or_else(|| map.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(Cache { map: CacheFile::open(map)?, dir, shared: HashMap::new(), recent: Vec::new() })
    }

    /// The first tag of a group with data in the map.
    pub fn first(&self, group: Group) -> Option<Tag<'_>> {
        let entry = self.map.first(group)?;
        Some(Tag { entry, root: Struct { file: &self.map, at: entry.offset? } })
    }

    /// The tag a datum names.
    pub fn tag(&self, datum: u32) -> Option<Tag<'_>> {
        let entry = self.map.entry(datum)?;
        Some(Tag { entry, root: Struct { file: &self.map, at: entry.offset? } })
    }

    /// A page's uncompressed bytes.
    pub fn page(&mut self, index: usize) -> Result<Arc<Vec<u8>>, Error> {
        if let Some(i) = self.recent.iter().position(|p| p.0 == index) {
            let hit = self.recent.remove(i);
            self.recent.push(hit);
        } else {
            let bytes = Arc::new(self.read_page(index)?);
            if self.recent.len() >= 3 {
                self.recent.remove(0);
            }
            self.recent.push((index, bytes));
        }
        Ok(self.recent.last().unwrap().1.clone())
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

    fn tail(&mut self, page: Option<usize>, offset: u32) -> Result<Option<(Arc<Vec<u8>>, usize)>, Error> {
        let Some(page) = page else { return Ok(None) };
        let bytes = self.page(page)?;
        if offset as usize > bytes.len() {
            return Err(Error::Format(format!("offset {offset:#x} is past page {page}")));
        }
        Ok(Some((bytes, offset as usize)))
    }

    /// Resource `index` (a position in [`CacheFile::resources`]) with only its
    /// uncompressed control data (no primary/secondary page I/O or DEFLATE).
    pub fn resource_control(&self, index: usize) -> Result<ResourceView, Error> {
        let r = self.map.resources.get(index).ok_or_else(|| Error::Format(format!("no resource {index}")))?;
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

    /// Resource `index` (a position in [`CacheFile::resources`]) with its
    /// pages read.
    pub fn resource(&mut self, index: usize) -> Result<ResourceView, Error> {
        let r = self.map.resources.get(index).ok_or_else(|| Error::Format(format!("no resource {index}")))?.clone();
        let control = self.map.control(&r).to_vec();
        let (mut primary, mut secondary) = (None, None);
        if let Some(seg) = r.segment.and_then(|s| self.map.segments.get(s)).copied() {
            primary = self.tail(seg.primary_page, seg.primary_offset)?;
            secondary = self.tail(seg.secondary_page, seg.secondary_offset)?;
        }
        Ok(ResourceView { control, primary, secondary, fixups: r.fixups.iter().copied().collect(), root: r.root, interops: r.interops })
    }

    /// The resource of type `kind` (a name in [`CacheFile::resource_types`])
    /// that a tag owns.
    pub fn resource_of(&mut self, datum: u32, kind: &str) -> Result<Option<ResourceView>, Error> {
        let found = self.map.resources_of(datum).iter().copied().find(|&i| {
            self.map.resources[i].kind.and_then(|k| self.map.resource_types.get(k)).is_some_and(|n| n == kind)
        });
        found.map(|i| self.resource(i)).transpose()
    }
}
