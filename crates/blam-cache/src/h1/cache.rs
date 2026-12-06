//! Halo 1 (Classic PC/CE and MCC v13) `.map` cache container and companion
//! `bitmaps.map` reader.
//!
//! Classic PC/CE maps place tag metadata at virtual base `0x40440000`, whereas
//! retail MCC Halo 1 maps (`version = 13`, `0x0C = 0`) use `0x50000000`.
//! Computing `virtual_base = tag_array_va - 0x28` from the tag index header
//! supports both layouts transparently.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::detect::{self, Game};
use crate::Error;

/// Four-character tag group code in readable order (`scnr`, `sbsp`, `bitm`).
/// On disk, Halo 1 stores the four bytes reversed (`rncs`, `psbs`, `mtib`).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Group(pub [u8; 4]);

impl Group {
    pub const fn new(code: &[u8; 4]) -> Self {
        Self(*code)
    }

    pub fn from_disk(raw: [u8; 4]) -> Self {
        Self([raw[3], raw[2], raw[1], raw[0]])
    }

    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.0).trim_end().to_string()
    }
}

impl std::fmt::Debug for Group {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

/// Decoded Halo 1 `.map` header (`0x800` bytes).
#[derive(Debug, Clone)]
pub struct Header {
    pub version: u32,
    pub file_size: u32,
    pub index_offset: u32,
    pub meta_size: u32,
    pub name: String,
    pub build: String,
    pub map_type: u16,
    pub is_mcc: bool,
}

/// One entry in the Halo 1 tag index (`0x20` bytes each).
#[derive(Debug, Clone)]
pub struct TagEntry {
    pub index: usize,
    pub group: Group,
    pub parent: Group,
    pub grandparent: Group,
    pub datum: u32,
    pub name: String,
    pub data_va: u32,
    pub externally_indexed: bool,
}

/// Companion `bitmaps.map` resource archive used by PC/CE and MCC Halo 1 maps
/// whenever a bitmap's `flags & 0x100` (external) bit is set.
pub struct BitmapsFile {
    pub path: PathBuf,
    file: File,
    pub len: u64,
}

impl BitmapsFile {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let file = File::open(path).map_err(|e| Error::Io(path.to_path_buf(), e))?;
        let len = file.metadata().map_err(|e| Error::Io(path.to_path_buf(), e))?.len();
        Ok(Self { path: path.to_path_buf(), file, len })
    }

    /// Read `size` raw bytes at `offset` from `bitmaps.map`.
    pub fn read_slice(&mut self, offset: u64, size: usize) -> Result<Vec<u8>, Error> {
        let end = offset
            .checked_add(size as u64)
            .ok_or_else(|| Error::Format("bitmaps.map slice overflow".into()))?;
        if end > self.len {
            return Err(Error::Format(format!(
                "bitmaps.map slice {offset:#x}..{end:#x} exceeds file size {:#x}",
                self.len
            )));
        }
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        let mut buf = vec![0u8; size];
        self.file
            .read_exact(&mut buf)
            .map_err(|e| Error::Io(self.path.clone(), e))?;
        Ok(buf)
    }
}

/// Opened Halo 1 `.map` cache file.
pub struct CacheFile {
    pub path: PathBuf,
    pub header: Header,
    pub virtual_base: u32,
    pub scenario_datum: u32,
    /// File offset where `mod2` vertex buffers begin (index header `+0x14`).
    pub model_vertices_offset: usize,
    /// File offset where `mod2` index buffers begin (`model_vertices_offset + index_header[+0x1C]`).
    pub model_indices_offset: usize,
    pub tags: Vec<TagEntry>,
    by_datum: HashMap<u32, usize>,
    pub data: Vec<u8>,
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    let end = o.checked_add(2)?;
    Some(u16::from_le_bytes(b.get(o..end)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    let end = o.checked_add(4)?;
    Some(u32::from_le_bytes(b.get(o..end)?.try_into().ok()?))
}

fn cstr_at(b: &[u8], o: usize, max: usize) -> String {
    if o >= b.len() {
        return String::new();
    }
    let end = o.saturating_add(max).min(b.len());
    let s = &b[o..end];
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..n]).into_owned()
}

impl CacheFile {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let data = std::fs::read(path).map_err(|e| Error::Io(path.to_path_buf(), e))?;
        Self::from_bytes(path.to_path_buf(), data)
    }

    pub fn from_bytes(path: PathBuf, data: Vec<u8>) -> Result<Self, Error> {
        let probe_len = data.len().min(detect::HEADER_PROBE);
        let id = detect::identify(&data[..probe_len], data.len() as u64)
            .map_err(|e| Error::Format(format!("{}: {e}", path.display())))?;
        if id.game != Game::Halo1 {
            return Err(Error::Unsupported(format!(
                "{} is {} {}, expected Halo 1",
                path.display(),
                id.game.title(),
                id.build.slug()
            )));
        }
        if data.len() < 0x800 {
            return Err(Error::Format("Halo 1 cache shorter than 0x800 header".into()));
        }

        let version = u32_at(&data, 0x04).unwrap_or(0);
        let file_size = u32_at(&data, 0x08).unwrap_or(0);
        let index_offset = u32_at(&data, 0x10).unwrap_or(0);
        let meta_size = u32_at(&data, 0x14).unwrap_or(0);
        let name = cstr_at(&data, 0x20, 32);
        let build = cstr_at(&data, 0x40, 32);
        let map_type = u16_at(&data, 0x60).unwrap_or(1);
        let is_mcc = version == 13;

        let idx = index_offset as usize;
        if idx.checked_add(0x28).is_none_or(|end| end > data.len()) {
            return Err(Error::Format(format!(
                "tag index header at {idx:#x} out of bounds (len {:#x})",
                data.len()
            )));
        }

        let magic = &data[idx + 0x24..idx + 0x28];
        if magic != b"sgat" {
            return Err(Error::Format(format!(
                "expected 'sgat' at tag index +0x24 ({:#x}), got {magic:?}",
                idx + 0x24
            )));
        }

        let tag_array_va = u32_at(&data, idx).unwrap_or(0);
        let virtual_base = tag_array_va
            .checked_sub(0x28)
            .ok_or_else(|| Error::Format(format!("invalid Halo 1 tag_array_va {tag_array_va:#x}")))?;
        let scenario_datum = u32_at(&data, idx + 0x04).unwrap_or(u32::MAX);
        let tag_count = u32_at(&data, idx + 0x0C).unwrap_or(0) as usize;
        let model_vertices_offset = u32_at(&data, idx + 0x14).unwrap_or(0) as usize;
        let model_indices_rel = u32_at(&data, idx + 0x1C).unwrap_or(0) as usize;
        let model_indices_offset = model_vertices_offset
            .checked_add(model_indices_rel)
            .unwrap_or(0);

        let arr_start = idx + 0x28;
        let arr_bytes = tag_count
            .checked_mul(0x20)
            .ok_or_else(|| Error::Format("tag table size overflow".into()))?;
        let arr_end = arr_start
            .checked_add(arr_bytes)
            .ok_or_else(|| Error::Format("tag table end overflow".into()))?;
        if arr_end > data.len() {
            return Err(Error::Format(format!(
                "tag table ({tag_count} entries) runs past EOF ({arr_end:#x} > {:#x})",
                data.len()
            )));
        }

        let mut tags = Vec::with_capacity(tag_count);
        let mut by_datum = HashMap::with_capacity(tag_count);
        for i in 0..tag_count {
            let o = arr_start + i * 0x20;
            let group = Group::from_disk(data[o..o + 4].try_into().unwrap());
            let parent = Group::from_disk(data[o + 4..o + 8].try_into().unwrap());
            let grandparent = Group::from_disk(data[o + 8..o + 12].try_into().unwrap());
            let datum = u32_at(&data, o + 0x0C).unwrap_or(u32::MAX);
            let name_va = u32_at(&data, o + 0x10).unwrap_or(0);
            let data_va = u32_at(&data, o + 0x14).unwrap_or(0);
            let ext = u32_at(&data, o + 0x18).unwrap_or(0) != 0;

            let name = name_va
                .checked_sub(virtual_base)
                .and_then(|rel| idx.checked_add(rel as usize))
                .map(|off| cstr_at(&data, off, 256))
                .unwrap_or_default();

            by_datum.insert(datum, i);
            tags.push(TagEntry {
                index: i,
                group,
                parent,
                grandparent,
                datum,
                name,
                data_va,
                externally_indexed: ext,
            });
        }

        Ok(Self {
            path,
            header: Header {
                version,
                file_size,
                index_offset,
                meta_size,
                name,
                build,
                map_type,
                is_mcc,
            },
            virtual_base,
            scenario_datum,
            model_vertices_offset,
            model_indices_offset,
            tags,
            by_datum,
            data,
        })
    }

    /// Translate a metadata virtual address into a file byte offset.
    pub fn va_to_offset(&self, va: u32) -> Option<usize> {
        let rel = va.checked_sub(self.virtual_base)? as usize;
        let off = (self.header.index_offset as usize).checked_add(rel)?;
        (off < self.data.len()).then_some(off)
    }

    /// Look up a tag entry by full 32-bit datum ID.
    pub fn entry(&self, datum: u32) -> Option<&TagEntry> {
        if datum == u32::MAX || datum == 0 {
            return None;
        }
        self.by_datum.get(&datum).and_then(|&i| self.tags.get(i))
    }

    /// Open a tag's root [`Struct`] in the metadata region.
    pub fn tag(&self, datum: u32) -> Option<(&TagEntry, Struct<'_>)> {
        let e = self.entry(datum)?;
        if e.data_va == 0 {
            return None;
        }
        let at = self.va_to_offset(e.data_va)?;
        Some((
            e,
            Struct {
                data: &self.data,
                base_va: self.virtual_base,
                base_offset: self.header.index_offset as usize,
                at,
            },
        ))
    }

    /// Open a structure BSP block mapped at `(bsp_va, bsp_file_offset)`.
    pub fn bsp_struct(&self, bsp_va: u32, bsp_file_offset: usize, va: u32) -> Option<Struct<'_>> {
        let rel = va.checked_sub(bsp_va)? as usize;
        let at = bsp_file_offset.checked_add(rel)?;
        (at < self.data.len()).then_some(Struct {
            data: &self.data,
            base_va: bsp_va,
            base_offset: bsp_file_offset,
            at,
        })
    }

    /// Open the map's root `scnr` tag.
    pub fn scenario(&self) -> Result<(&TagEntry, Struct<'_>), Error> {
        self.tag(self.scenario_datum)
            .or_else(|| {
                self.tags
                    .iter()
                    .find(|t| t.group == Group::new(b"scnr"))
                    .and_then(|t| self.tag(t.datum))
            })
            .ok_or_else(|| Error::Format("Halo 1 cache has no scenario (scnr) tag".into()))
    }
}

/// Tag reference (16 bytes: reversed group fourcc, name VA, zero, datum ID).
#[derive(Debug, Clone, Copy)]
pub struct TagRef {
    pub group: Group,
    pub datum: u32,
}

/// Bounds-checked view into a Halo 1 tag struct (either in metadata or inside a BSP block).
#[derive(Clone, Copy)]
pub struct Struct<'a> {
    pub data: &'a [u8],
    pub base_va: u32,
    pub base_offset: usize,
    pub at: usize,
}

impl<'a> Struct<'a> {
    pub fn resolve_va(&self, va: u32) -> Option<usize> {
        let rel = va.checked_sub(self.base_va)? as usize;
        let off = self.base_offset.checked_add(rel)?;
        (off <= self.data.len()).then_some(off)
    }

    pub fn slice(&self, off: usize, len: usize) -> Option<&'a [u8]> {
        let start = self.at.checked_add(off)?;
        let end = start.checked_add(len)?;
        self.data.get(start..end)
    }

    pub fn u8(&self, off: usize) -> u8 {
        self.slice(off, 1).map(|s| s[0]).unwrap_or(0)
    }

    pub fn i16(&self, off: usize) -> i16 {
        self.slice(off, 2)
            .map(|s| i16::from_le_bytes(s.try_into().unwrap()))
            .unwrap_or(0)
    }

    pub fn u16(&self, off: usize) -> u16 {
        self.slice(off, 2)
            .map(|s| u16::from_le_bytes(s.try_into().unwrap()))
            .unwrap_or(0)
    }

    pub fn i32(&self, off: usize) -> i32 {
        self.slice(off, 4)
            .map(|s| i32::from_le_bytes(s.try_into().unwrap()))
            .unwrap_or(0)
    }

    pub fn u32(&self, off: usize) -> u32 {
        self.slice(off, 4)
            .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
            .unwrap_or(0)
    }

    pub fn f32(&self, off: usize) -> f32 {
        self.slice(off, 4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
            .unwrap_or(0.0)
    }

    pub fn vec2(&self, off: usize) -> [f32; 2] {
        let Some(o1) = off.checked_add(4) else {
            return [0.0; 2];
        };
        [self.f32(off), self.f32(o1)]
    }

    pub fn vec3(&self, off: usize) -> [f32; 3] {
        let (Some(o1), Some(o2)) = (off.checked_add(4), off.checked_add(8)) else {
            return [0.0; 3];
        };
        [self.f32(off), self.f32(o1), self.f32(o2)]
    }

    pub fn tagref(&self, off: usize) -> Option<TagRef> {
        let raw = self.slice(off, 16)?;
        let datum = u32::from_le_bytes(raw[12..16].try_into().unwrap());
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        let group = Group::from_disk(raw[0..4].try_into().unwrap());
        Some(TagRef { group, datum })
    }

    /// Read a tag reference only when its stored fourcc matches `expected`.
    pub fn tagref_group(&self, off: usize, expected: Group) -> Option<u32> {
        self.tagref(off).filter(|r| r.group == expected).map(|r| r.datum)
    }

    /// Read a Halo 1 reflexive block (`count: u32`, `va: u32`, `zero: u32`).
    pub fn block(&self, off: usize, elem_size: usize) -> Block<'a> {
        let count = self.u32(off) as usize;
        let va = off.checked_add(4).map(|o| self.u32(o)).unwrap_or(0);
        let start = if count > 0 && elem_size > 0 {
            self.resolve_va(va).filter(|&s| {
                count
                    .checked_mul(elem_size)
                    .and_then(|n| s.checked_add(n))
                    .is_some_and(|end| end <= self.data.len())
            })
        } else {
            None
        };
        Block {
            data: self.data,
            base_va: self.base_va,
            base_offset: self.base_offset,
            start: start.unwrap_or(0),
            count: if start.is_some() { count } else { 0 },
            elem_size,
        }
    }

    pub fn cstr(&self, off: usize, max: usize) -> String {
        let Some(start) = self.at.checked_add(off) else {
            return String::new();
        };
        cstr_at(self.data, start, max)
    }
}

/// Bounds-checked Halo 1 reflexive array view.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    data: &'a [u8],
    base_va: u32,
    base_offset: usize,
    pub start: usize,
    pub count: usize,
    pub elem_size: usize,
}

impl<'a> Block<'a> {
    pub fn get(&self, i: usize) -> Option<Struct<'a>> {
        if i >= self.count {
            return None;
        }
        let delta = i.checked_mul(self.elem_size)?;
        let at = self.start.checked_add(delta)?;
        let end = at.checked_add(self.elem_size)?;
        (end <= self.data.len()).then_some(Struct {
            data: self.data,
            base_va: self.base_va,
            base_offset: self.base_offset,
            at,
        })
    }

    pub fn raw_bytes(&self) -> &'a [u8] {
        if self.count == 0 {
            return &[];
        }
        let Some(len) = self.count.checked_mul(self.elem_size) else {
            return &[];
        };
        let Some(end) = self.start.checked_add(len) else {
            return &[];
        };
        self.data.get(self.start..end).unwrap_or(&[])
    }

    pub fn iter(&self) -> impl Iterator<Item = Struct<'a>> + '_ {
        (0..self.count).filter_map(|i| self.get(i))
    }
}
