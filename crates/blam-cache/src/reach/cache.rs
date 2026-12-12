//! MCC Halo: Reach cache file container, tag index, string IDs, and `play`/`zone`
//! resource tables.
//!
//! Verified on live MCC Halo: Reach maps (`20_sword_slayer.map`, `forge_halo.map`):
//! - Header size `0xA000`, `daeh` magic, cache version `13`, MCC game index `6` at `+0x0C`.
//! - Section masks at `+0x4CC` (4 × `u32`), section table at `+0x4DC` (4 × `(raw_off, size)`).
//!   Real section file offset = `raw_off.wrapping_add(mask)`.
//! - Virtual base (`u64`) at `+0x2E0`, tag index header VA (`u64`) at `+0x2E8`.
//! - Tag index header is `0x4C` bytes with `b"sgat"` at `+0x48` and 4-byte padding before
//!   64-bit VAs (`group_count: u32 @ 0x00`, `groups_va: u64 @ 0x08`, `tag_count: u32 @ 0x10`,
//!   `tags_va: u64 @ 0x18`).
//! - Compressed 32-bit tag pointers decode relative to `pointer_base = 0x1_8000_0000 - tag_section_size`:
//!   `file_offset = ((ptr as u64) << 2) - pointer_base + tag_section`.
//! - `tag_names` at `+0x20..+0x30`, `string_ids` at `+0x30..+0x48` (same formula as Halo 3).
//! - `play` (`+0x0C` shared files `0x108` B, `+0x18` pages `0x58` B, `+0x3C` segments `0x10` B)
//!   and `zone` (`+0x04` types `0x1C` B, `+0x64` resources `0x40` B, `+0x148/+0x154` control blob).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::h2::cache::Group;
use crate::Error;

pub const HEADER_SIZE: usize = 0xA000;
const POINTER_ADDRESS_CEILING: u64 = 0x1_8000_0000;

pub(crate) fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}

pub(crate) fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    let s = b.get(o..o.checked_add(8)?)?;
    Some(u64::from_le_bytes(s.try_into().ok()?))
}

pub(crate) fn f32_at(b: &[u8], o: usize) -> Option<f32> {
    u32_at(b, o).map(f32::from_bits)
}

fn cstr(b: &[u8], o: usize, max: usize) -> String {
    let Some(tail) = b.get(o..) else {
        return String::new();
    };
    let slice = &tail[..tail.len().min(max)];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn index16(v: u16) -> Option<usize> {
    (v != u16::MAX).then_some(usize::from(v))
}

/// Section `(file_offset, byte_size)` from a Reach MCC header (`i in 0..4`).
fn section(head: &[u8], i: usize) -> Option<(u32, u32)> {
    let mask = u32_at(head, 0x4CC + i * 4)?;
    let raw_off = u32_at(head, 0x4DC + i * 8)?;
    let size = u32_at(head, 0x4E0 + i * 8)?;
    Some((raw_off.wrapping_add(mask), size))
}

/// Resource section file offset of an MCC Halo: Reach cache file, or `None` when
/// `head` is not an MCC Halo: Reach header.
pub fn resource_section(head: &[u8]) -> Option<u32> {
    if head.len() < HEADER_SIZE {
        return None;
    }
    if &head[0..4] != b"daeh" || u32_at(head, 4)? != 13 || head[0x0C] != 6 {
        return None;
    }
    Some(section(head, 1)?.0)
}

#[derive(Debug, Clone)]
pub struct TagEntry {
    pub group: Group,
    /// `(stamp << 16) | index`, matching tag references inside the cache.
    pub datum: u32,
    /// File offset of the tag's root struct (`None` when unloaded / null pointer).
    pub offset: Option<usize>,
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Page {
    /// Entry in [`CacheFile::shared_files`], or `None` when stored in this map.
    pub shared_file: Option<usize>,
    /// Offset relative to the holding file's resource section.
    pub offset: u32,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub primary_page: Option<usize>,
    pub primary_offset: u32,
    pub secondary_page: Option<usize>,
    pub secondary_offset: u32,
}

#[derive(Debug, Clone)]
pub struct Resource {
    pub owner: Option<u32>,
    pub owner_group: Group,
    pub kind: Option<usize>,
    pub control_offset: u32,
    pub control_size: u32,
    pub flags: u16,
    pub segment: Option<usize>,
    pub root: u32,
    pub fixups: Vec<(u32, u32)>,
    pub interops: Vec<(u32, u32)>,
}

pub struct CacheFile {
    pub path: PathBuf,
    pub data: Vec<u8>,
    pub name: String,
    pub scenario: String,
    pub build: String,
    pub debug_section: u32,
    pub resource_section: u32,
    pub tag_section: u32,
    pub tag_section_size: u32,
    pub virtual_base: u64,
    pub pointer_base: u64,
    pub groups: Vec<Group>,
    pub tags: Vec<TagEntry>,
    set_counts: Vec<u32>,
    string_count: usize,
    string_index: usize,
    string_buffer: usize,
    pub shared_files: Vec<String>,
    pub pages: Vec<Page>,
    pub segments: Vec<Segment>,
    pub resource_types: Vec<String>,
    pub resources: Vec<Resource>,
    control: (usize, usize),
    by_owner: HashMap<u32, Vec<usize>>,
}

impl CacheFile {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let data = std::fs::read(path).map_err(|e| Error::Io(path.to_path_buf(), e))?;
        Self::from_image(path.to_path_buf(), data)
    }

    pub fn from_image(path: PathBuf, data: Vec<u8>) -> Result<Self, Error> {
        if resource_section(&data).is_none() {
            return Err(Error::Format(format!(
                "{}: not an MCC Halo: Reach cache file",
                path.display()
            )));
        }
        let d = &data;
        let (debug_section, _) = section(d, 0).ok_or_else(|| Error::Format("missing debug section".into()))?;
        let (resource_section_off, _) =
            section(d, 1).ok_or_else(|| Error::Format("missing resource section".into()))?;
        let (tag_section, tag_section_size) =
            section(d, 2).ok_or_else(|| Error::Format("missing tag section".into()))?;
        let debug_mask = u32_at(d, 0x4CC).ok_or_else(|| Error::Format("missing debug mask".into()))?;

        let virtual_base = u64_at(d, 0x2E0).ok_or_else(|| Error::Format("missing virtual_base".into()))?;
        let pointer_base = POINTER_ADDRESS_CEILING
            .checked_sub(u64::from(tag_section_size))
            .ok_or_else(|| Error::Format("tag section size exceeds 64-bit pointer ceiling".into()))?;

        let set_count = (u32_at(d, 0x40).unwrap_or(0) as usize).min(256);
        let sets_at = u32_at(d, 0x44).unwrap_or(0).wrapping_add(debug_mask) as usize;
        let string_count = u32_at(d, 0x30).unwrap_or(0) as usize;
        let string_buffer = u32_at(d, 0x34).unwrap_or(0).wrapping_add(debug_mask) as usize;
        let string_index = u32_at(d, 0x3C).unwrap_or(0).wrapping_add(debug_mask) as usize;

        let mut file = Self {
            path,
            data: Vec::new(),
            name: cstr(d, 0xC0, 32),
            scenario: cstr(d, 0xE0, 256),
            build: cstr(d, 0xA0, 32),
            debug_section,
            resource_section: resource_section_off,
            tag_section,
            tag_section_size,
            virtual_base,
            pointer_base,
            groups: Vec::new(),
            tags: Vec::new(),
            set_counts: Vec::new(),
            string_count,
            string_index,
            string_buffer,
            shared_files: Vec::new(),
            pages: Vec::new(),
            segments: Vec::new(),
            resource_types: Vec::new(),
            resources: Vec::new(),
            control: (0, 0),
            by_owner: HashMap::new(),
        };

        if string_count > 0 {
            let sid_bytes = string_count
                .checked_mul(4)
                .and_then(|n| string_index.checked_add(n))
                .ok_or_else(|| Error::Format("string id index overflow".into()))?;
            if sid_bytes > d.len() {
                return Err(Error::Format("string id table runs past EOF".into()));
            }
            file.set_counts = (0..set_count)
                .map(|i| sets_at.checked_add(i * 4).and_then(|o| u32_at(d, o)).unwrap_or(0))
                .collect();
        }

        if virtual_base == 0 || tag_section_size == 0 {
            // Resource-only companion cache (`shared.map`, `mainmenu.map`, `english.map`).
            file.data = data;
            return Ok(file);
        }

        let bad = |what: &str| Error::Format(format!("{what} lies outside the Reach tag section"));
        let ih_va = u64_at(d, 0x2E8).ok_or_else(|| bad("index header VA"))?;
        let head = file.offset64(ih_va, d.len(), 0x4C).ok_or_else(|| bad("tags header"))?;
        if d.get(head + 0x48..head + 0x4C) != Some(b"sgat") {
            return Err(Error::Format(format!("no Reach tag index ('sgat') at {head:#x}")));
        }

        let group_count = u32_at(d, head).ok_or_else(|| bad("group_count"))? as usize;
        let groups_va = u64_at(d, head + 0x08).ok_or_else(|| bad("groups_va"))?;
        let instance_count = u32_at(d, head + 0x10).ok_or_else(|| bad("instance_count"))? as usize;
        let inst_va = u64_at(d, head + 0x18).ok_or_else(|| bad("inst_va"))?;

        if group_count > 0x2000 || instance_count > 0x10000 {
            return Err(Error::Format(format!(
                "Reach tag index counts out of range (groups={group_count}, tags={instance_count})"
            )));
        }

        let groups_bytes = group_count.checked_mul(16).ok_or_else(|| bad("group table size"))?;
        let inst_bytes = instance_count.checked_mul(8).ok_or_else(|| bad("instance table size"))?;
        let groups_at = file.offset64(groups_va, d.len(), groups_bytes).ok_or_else(|| bad("group table"))?;
        let inst_at = file.offset64(inst_va, d.len(), inst_bytes).ok_or_else(|| bad("instance table"))?;

        file.groups = (0..group_count)
            .filter_map(|i| u32_at(d, groups_at + i * 16).map(Group))
            .collect();

        let name_count = (u32_at(d, 0x20).unwrap_or(0) as usize).min(instance_count);
        let name_buffer = u32_at(d, 0x24).unwrap_or(0).wrapping_add(debug_mask) as usize;
        let name_index = u32_at(d, 0x2C).unwrap_or(0).wrapping_add(debug_mask) as usize;
        let name_table_ok = name_count
            .checked_mul(4)
            .and_then(|n| name_index.checked_add(n))
            .is_some_and(|end| end <= d.len());

        file.tags.reserve(instance_count);
        for i in 0..instance_count {
            let e = inst_at + i * 8;
            let group_index = u16_at(d, e).unwrap_or(u16::MAX);
            let stamp = u32::from(u16_at(d, e + 2).unwrap_or(0));
            let pointer = u32_at(d, e + 4).unwrap_or(0);
            let group = index16(group_index)
                .and_then(|g| file.groups.get(g))
                .copied()
                .unwrap_or(Group(u32::MAX));
            let name = if name_table_ok && i < name_count {
                match u32_at(d, name_index + i * 4).unwrap_or(u32::MAX) {
                    u32::MAX => String::new(),
                    rel => cstr(d, name_buffer.saturating_add(rel as usize), 512),
                }
            } else {
                String::new()
            };
            let offset = if pointer == 0 {
                None
            } else {
                file.offset_ptr_in(pointer, d.len())
            };
            file.tags.push(TagEntry {
                group,
                datum: (stamp << 16) | (i as u32),
                offset,
                name,
            });
        }

        file.data = data;
        file.read_layout()?;
        file.read_resources()?;
        Ok(file)
    }

    fn offset64(&self, address: u64, file_len: usize, need: usize) -> Option<usize> {
        let rel = address.checked_sub(self.virtual_base)?;
        if rel.checked_add(need as u64)? > u64::from(self.tag_section_size) {
            return None;
        }
        let at = usize::try_from(u64::from(self.tag_section).checked_add(rel)?).ok()?;
        let end = at.checked_add(need)?;
        (end <= file_len).then_some(at)
    }

    fn offset_ptr_in(&self, pointer: u32, file_len: usize) -> Option<usize> {
        if pointer == 0 {
            return None;
        }
        let addr = u64::from(pointer) << 2;
        let rel = addr.checked_sub(self.pointer_base)?;
        if rel >= u64::from(self.tag_section_size) {
            return None;
        }
        let at = usize::try_from(u64::from(self.tag_section).checked_add(rel)?).ok()?;
        (at < file_len).then_some(at)
    }

    /// Decode a compressed 32-bit Reach tag pointer (`(ptr << 2) - pointer_base + tag_section`).
    pub fn offset(&self, pointer: u32) -> Option<usize> {
        self.offset_ptr_in(pointer, self.data.len())
    }

    /// Read a Reach tag block `(count, ptr, _)` at file offset `at` with element size `elem_size`.
    pub fn block(&self, at: usize, elem_size: usize) -> (usize, usize) {
        if elem_size == 0 {
            return (0, 0);
        }
        let Some(end_hdr) = at.checked_add(12) else {
            return (0, 0);
        };
        if end_hdr > self.data.len() {
            return (0, 0);
        }
        let count = u32_at(&self.data, at).unwrap_or(0) as usize;
        if count == 0 {
            return (0, 0);
        }
        let ptr = u32_at(&self.data, at + 4).unwrap_or(0);
        let Some(first) = self.offset(ptr) else {
            return (0, 0);
        };
        let Some(total) = count.checked_mul(elem_size) else {
            return (0, 0);
        };
        match first.checked_add(total) {
            Some(end) if end <= self.data.len() => (count, first),
            _ => (0, 0),
        }
    }

    /// Read a 16-byte TagRef at file offset `at`, returning `(Group, datum)` when valid.
    pub fn tagref(&self, at: usize) -> Option<(Group, u32)> {
        let grp = Group(u32_at(&self.data, at)?);
        let datum = u32_at(&self.data, at.checked_add(12)?)?;
        if datum == u32::MAX || datum == 0 {
            return None;
        }
        Some((grp, datum))
    }

    /// First loaded tag matching `group`.
    pub fn first(&self, group: Group) -> Option<&TagEntry> {
        self.tags.iter().find(|t| t.group == group && t.offset.is_some())
    }

    /// Look up a tag by its 32-bit datum `(stamp << 16 | index)`.
    pub fn entry(&self, datum: u32) -> Option<&TagEntry> {
        self.tags.get((datum & 0xFFFF) as usize).filter(|t| t.datum == datum)
    }

    /// Resolve a Reach string ID to its string table entry (empty when unknown).
    pub fn string(&self, id: u32) -> &str {
        let set = ((id >> 16) & 0xFF) as usize;
        let index = id & 0xFFFF;
        let Some(&first) = self.set_counts.first() else {
            return "";
        };
        let others: u32 = self.set_counts[1..].iter().copied().fold(0u32, u32::saturating_add);
        let i = match set {
            0 if index < first => index,
            0 => index.saturating_add(others),
            s if s < self.set_counts.len() && index < self.set_counts[s] => {
                let prefix = self.set_counts[1..s].iter().copied().fold(0u32, u32::saturating_add);
                first.saturating_add(prefix).saturating_add(index)
            }
            _ => return "",
        } as usize;
        if i >= self.string_count {
            return "";
        }
        let Some(idx_off) = i.checked_mul(4).and_then(|o| self.string_index.checked_add(o)) else {
            return "";
        };
        let Some(rel) = u32_at(&self.data, idx_off) else {
            return "";
        };
        let Some(at) = self.string_buffer.checked_add(rel as usize) else {
            return "";
        };
        let Some(tail) = self.data.get(at..) else {
            return "";
        };
        let end = tail.iter().position(|&c| c == 0).unwrap_or(tail.len());
        std::str::from_utf8(&tail[..end]).unwrap_or("")
    }

    fn read_layout(&mut self) -> Result<(), Error> {
        let Some(play) = self.first(Group::new(b"play")).and_then(|t| t.offset) else {
            return Ok(());
        };
        let (n, at) = self.block(play.saturating_add(0x0C), 0x108);
        let shared_files = (0..n).map(|i| cstr(&self.data, at + i * 0x108, 256)).collect();

        let (n, at) = self.block(play.saturating_add(0x18), 0x58);
        let mut pages = Vec::with_capacity(n);
        for i in 0..n {
            let e = at + i * 0x58;
            pages.push(Page {
                shared_file: index16(u16_at(&self.data, e + 4).unwrap_or(u16::MAX)),
                offset: u32_at(&self.data, e + 8).unwrap_or(0),
                compressed_size: u32_at(&self.data, e + 0x0C).unwrap_or(0),
                uncompressed_size: u32_at(&self.data, e + 0x10).unwrap_or(0),
            });
        }

        let (n, at) = self.block(play.saturating_add(0x3C), 0x10);
        let mut segments = Vec::with_capacity(n);
        for i in 0..n {
            let e = at + i * 0x10;
            segments.push(Segment {
                primary_page: index16(u16_at(&self.data, e).unwrap_or(u16::MAX)),
                secondary_page: index16(u16_at(&self.data, e + 2).unwrap_or(u16::MAX)),
                primary_offset: u32_at(&self.data, e + 4).unwrap_or(0),
                secondary_offset: u32_at(&self.data, e + 8).unwrap_or(0),
            });
        }

        self.shared_files = shared_files;
        self.pages = pages;
        self.segments = segments;
        Ok(())
    }

    fn read_resources(&mut self) -> Result<(), Error> {
        let Some(zone) = self.first(Group::new(b"zone")).and_then(|t| t.offset) else {
            return Ok(());
        };
        let Some(zone_end) = zone.checked_add(0x15C) else {
            return Err(Error::Format("Reach zone tag offset overflow".into()));
        };
        if zone_end > self.data.len() {
            return Err(Error::Format("Reach zone tag runs past EOF".into()));
        }

        let (n, at) = self.block(zone + 0x04, 0x1C);
        let types: Vec<String> = (0..n)
            .map(|i| {
                u32_at(&self.data, at + i * 0x1C + 0x18)
                    .map(|sid| self.string(sid).to_string())
                    .unwrap_or_default()
            })
            .collect();

        let ctrl_size = u32_at(&self.data, zone + 0x148).unwrap_or(0) as usize;
        let ctrl_ptr = u32_at(&self.data, zone + 0x154).unwrap_or(0);
        let control = match self.offset(ctrl_ptr) {
            Some(c_at) if ctrl_size > 0 && c_at.checked_add(ctrl_size).is_some_and(|e| e <= self.data.len()) => {
                (c_at, ctrl_size)
            }
            _ => (0, 0),
        };

        const MAX_TOTAL_RESOURCE_PAIRS: usize = 4_000_000;
        let (n, at) = self.block(zone + 0x64, 0x40);
        let mut resources = Vec::with_capacity(n);
        let mut by_owner: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut total_pairs = 0usize;
        for i in 0..n {
            let e = at + i * 0x40;
            let owner_datum = u32_at(&self.data, e + 0x0C).unwrap_or(u32::MAX);
            let owner = (owner_datum != u32::MAX).then_some(owner_datum);
            if let Some(o) = owner {
                by_owner.entry(o).or_default().push(i);
            }
            let kind = self.data[e + 0x12] as i8;
            let mut read_pairs = |field_off: usize| -> Result<Vec<(u32, u32)>, Error> {
                let (pn, pat) = self.block(field_off, 8);
                total_pairs = total_pairs
                    .checked_add(pn)
                    .ok_or_else(|| Error::Format("Reach zone resource pair count overflow".into()))?;
                if total_pairs > MAX_TOTAL_RESOURCE_PAIRS {
                    return Err(Error::Format(format!(
                        "Reach zone resource fixup/interop pair budget exceeded ({total_pairs} > {MAX_TOTAL_RESOURCE_PAIRS})"
                    )));
                }
                Ok((0..pn)
                    .map(|k| {
                        (
                            u32_at(&self.data, pat + k * 8).unwrap_or(0),
                            u32_at(&self.data, pat + k * 8 + 4).unwrap_or(0),
                        )
                    })
                    .collect())
            };
            let fixups = read_pairs(e + 0x28)?;
            let interops = read_pairs(e + 0x34)?;
            resources.push(Resource {
                owner,
                owner_group: Group(u32_at(&self.data, e).unwrap_or(0)),
                kind: (kind >= 0).then_some(kind as usize),
                control_offset: u32_at(&self.data, e + 0x14).unwrap_or(0),
                control_size: u32_at(&self.data, e + 0x18).unwrap_or(0),
                flags: u16_at(&self.data, e + 0x20).unwrap_or(0),
                segment: index16(u16_at(&self.data, e + 0x22).unwrap_or(u16::MAX)),
                root: u32_at(&self.data, e + 0x24).unwrap_or(0),
                fixups,
                interops,
            });
        }

        self.resource_types = types;
        self.control = control;
        self.resources = resources;
        self.by_owner = by_owner;
        Ok(())
    }

    pub fn control(&self, r: &Resource) -> &[u8] {
        let (at, size) = self.control;
        let o = r.control_offset as usize;
        let n = r.control_size as usize;
        let Some(end) = o.checked_add(n) else {
            return &[];
        };
        if end > size {
            return &[];
        }
        self.data.get(at + o..at + end).unwrap_or(&[])
    }

    pub fn resources_of(&self, datum: u32) -> &[usize] {
        self.by_owner.get(&datum).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Find the first resource owned by `datum` whose `zone` type name equals `kind_name`.
    pub fn resource_of(&self, datum: u32, kind_name: &str) -> Option<usize> {
        self.resources_of(datum).iter().copied().find(|&ri| {
            self.resources
                .get(ri)
                .and_then(|r| r.kind)
                .and_then(|k| self.resource_types.get(k))
                .is_some_and(|name| name == kind_name)
        })
    }

    #[cfg(test)]
    pub(crate) fn set_test_control(&mut self, offset: usize, size: usize) {
        self.control = (offset, size);
    }
}
