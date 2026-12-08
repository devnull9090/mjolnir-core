//! Halo 4 and Halo 2: Anniversary multiplayer (`groundhog`) MCC cache container,
//! tag index, string-id table, and `play`/`zone` resource tables.
//!
//! Both titles share MCC's 64-bit Gen 4 cache layout (`0x1E000`-byte header,
//! version `13`, `0x4C`-byte `sgat` tag index, `0x180000000 - tag_section_size`
//! shifted-32-bit pointer base, `0x18`-byte 3-tier `play` segments, and
//! `0x44`-byte `zone` resource entries) differing at `header[0x0C]` (`3` = Halo 4,
//! `4` = H2A MP) and a `+4`-byte placement-struct delta in `scnr`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::detect::Game;
use crate::h2::Group;
use crate::Error;

/// MCC Gen 4 cache header size (`foot` at `0x1DFFC`).
pub const HEADER_SIZE: usize = 0x1E000;

/// Gen 4 compressed 32-bit tag pointer ceiling (`pointer_base = 0x180000000 - tag_section_size`).
const POINTER_ADDRESS_CEILING: u64 = 0x1_8000_0000;

/// Cumulative cap on fixup + interop + control-offset entries parsed across all
/// `zone` resources so crafted caches with aliased tag blocks cannot trigger OOM.
const MAX_TOTAL_RESOURCE_ENTRIES: usize = 4_000_000;

pub(crate) fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes(s.try_into().ok()?))
}

pub(crate) fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}

pub(crate) fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes(s.try_into().ok()?))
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

/// Section `(file_offset, byte_size)` from a Gen 4 MCC header (`i in 0..4`).
fn section(head: &[u8], i: usize) -> Option<(u32, u32)> {
    let mask = u32_at(head, 0x4C4 + i * 4)?;
    let raw_off = u32_at(head, 0x4D4 + i * 8)?;
    let size = u32_at(head, 0x4D8 + i * 8)?;
    Some((raw_off.wrapping_add(mask), size))
}

/// Identify which Gen 4 MCC title `head` belongs to, if any.
pub fn gen4_game(head: &[u8]) -> Option<Game> {
    if head.len() < HEADER_SIZE || &head[0..4] != b"daeh" || u32_at(head, 4)? != 13 {
        return None;
    }
    match head[0x0C] {
        3 => Some(Game::Halo4),
        4 => Some(Game::Halo2Anniversary),
        _ => None,
    }
}

/// Resource section file offset of an MCC Halo 4 or H2A MP cache file.
pub fn resource_section(head: &[u8]) -> Option<u32> {
    gen4_game(head)?;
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

/// Gen 4 24-byte (`0x18`) 3-tier resource segment (`play + 0x30`).
///
/// Tier `0` = primary (low-res / shared packed page), tier `1` = secondary
/// (mid-res streaming page), tier `2` = tertiary (high-res top-mip page).
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub pages: [Option<usize>; 3],
    pub offsets: [u32; 3],
}

#[derive(Debug, Clone)]
pub struct Resource {
    pub owner: Option<u32>,
    pub owner_group: Group,
    pub kind: Option<usize>,
    pub control_offset: Option<u32>,
    pub control_size: u32,
    pub flags: u16,
    pub segment: Option<usize>,
    pub root: u32,
    pub fixups: Vec<(u32, u32)>,
    pub interops: Vec<(u32, u32)>,
}

pub struct CacheFile {
    pub path: PathBuf,
    pub game: Game,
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
        let game = gen4_game(&data).ok_or_else(|| {
            Error::Format(format!(
                "{}: not an MCC Halo 4 or H2A MP cache file",
                path.display()
            ))
        })?;
        let d = &data;
        let (debug_section, _) = section(d, 0).ok_or_else(|| Error::Format("missing debug section".into()))?;
        let (resource_section_off, _) =
            section(d, 1).ok_or_else(|| Error::Format("missing resource section".into()))?;
        let (tag_section, tag_section_size) =
            section(d, 2).ok_or_else(|| Error::Format("missing tag section".into()))?;
        let debug_mask = u32_at(d, 0x4C4).ok_or_else(|| Error::Format("missing debug mask".into()))?;

        let virtual_base = u64_at(d, 0x2D8).ok_or_else(|| Error::Format("missing virtual_base".into()))?;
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
            game,
            data: Vec::new(),
            name: cstr(d, 0xB8, 32),
            scenario: cstr(d, 0xD8, 256),
            build: cstr(d, 0x98, 32),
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
            // Resource-only companion cache (`shared.map`, `mainmenu.map`).
            file.data = data;
            return Ok(file);
        }

        let bad = |what: &str| Error::Format(format!("{what} lies outside the Gen 4 tag section"));
        let ih_va = u64_at(d, 0x2E0).ok_or_else(|| bad("index header VA"))?;
        let head = file.offset64(ih_va, d.len(), 0x4C).ok_or_else(|| bad("tags header"))?;
        if d.get(head + 0x48..head + 0x4C) != Some(b"sgat") {
            return Err(Error::Format(format!("no Gen 4 tag index ('sgat') at {head:#x}")));
        }

        let group_count = u32_at(d, head).ok_or_else(|| bad("group_count"))? as usize;
        let groups_va = u64_at(d, head + 0x08).ok_or_else(|| bad("groups_va"))?;
        let instance_count = u32_at(d, head + 0x10).ok_or_else(|| bad("instance_count"))? as usize;
        let inst_va = u64_at(d, head + 0x18).ok_or_else(|| bad("inst_va"))?;

        if group_count > 0x2000 || instance_count > 0x10000 {
            return Err(Error::Format(format!(
                "Gen 4 tag index counts out of range (groups={group_count}, tags={instance_count})"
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

    /// Resolve a Gen 4 shifted 32-bit tag pointer into a file offset.
    pub fn offset_ptr(&self, pointer: u32) -> Option<usize> {
        self.offset_ptr_in(pointer, self.data.len())
    }

    /// File slice `[off..off + len)` if fully within the cache image.
    pub fn slice(&self, off: usize, len: usize) -> Option<&[u8]> {
        let end = off.checked_add(len)?;
        self.data.get(off..end)
    }

    /// Tag entry for `datum`, rejecting null (`0` / `u32::MAX`) and requiring
    /// an exact match on both 16-bit index and 16-bit stamp.
    pub fn entry(&self, datum: u32) -> Option<&TagEntry> {
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        let entry = self.tags.get((datum & 0xFFFF) as usize)?;
        (entry.datum == datum).then_some(entry)
    }

    /// File offset of a loaded tag's root struct.
    pub fn tag_offset(&self, datum: u32) -> Option<usize> {
        self.entry(datum)?.offset
    }

    /// Tag name for `datum`, or empty string when absent.
    pub fn tag_name(&self, datum: u32) -> &str {
        self.entry(datum).map(|e| e.name.as_str()).unwrap_or("")
    }

    /// All loaded tags belonging to `group`.
    pub fn tags_of(&self, group: Group) -> impl Iterator<Item = &TagEntry> {
        self.tags.iter().filter(move |t| t.group == group && t.offset.is_some())
    }

    /// First loaded tag belonging to `group`.
    pub fn singleton(&self, group: Group) -> Option<&TagEntry> {
        self.tags_of(group).next()
    }

    /// `(count, file_offset)` of a Gen 4 12-byte tag block `(count, ptr, 0xCDCDCDCD)`.
    pub fn block(&self, at: usize) -> Option<(usize, usize)> {
        let b = self.slice(at, 12)?;
        let count = u32_at(b, 0)? as usize;
        if count == 0 {
            return Some((0, 0));
        }
        let off = self.offset_ptr(u32_at(b, 4)?)?;
        Some((count, off))
    }

    /// `(count, file_offset)` of a tag block whose `count * stride` bytes fit in the tag section.
    pub fn block_checked(&self, at: usize, stride: usize) -> Option<(usize, usize)> {
        if stride == 0 {
            return None;
        }
        let (count, off) = self.block(at)?;
        if count == 0 {
            return Some((0, 0));
        }
        let total = count.checked_mul(stride)?;
        let end = off.checked_add(total)?;
        let tag_end = (self.tag_section as usize)
            .checked_add(self.tag_section_size as usize)?
            .min(self.data.len());
        (end <= tag_end).then_some((count, off))
    }

    /// `(group, datum)` of a 16-byte Gen 4 tag reference `(group, pad, pad, datum)`.
    pub fn tagref(&self, at: usize) -> Option<(Group, u32)> {
        let b = self.slice(at, 16)?;
        let datum = u32_at(b, 12)?;
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        Some((Group(u32_at(b, 0)?), datum))
    }

    /// `(size, file_offset)` of a 20-byte Gen 4 `tag_data` reference `(size, ..., ptr @ +0x0C)`.
    pub fn data_ref(&self, at: usize) -> Option<(usize, usize)> {
        let b = self.slice(at, 20)?;
        let size = u32_at(b, 0)? as usize;
        if size == 0 {
            return Some((0, 0));
        }
        let off = self.offset_ptr(u32_at(b, 12)?)?;
        let end = off.checked_add(size)?;
        let tag_end = (self.tag_section as usize)
            .checked_add(self.tag_section_size as usize)?
            .min(self.data.len());
        (end <= tag_end).then_some((size, off))
    }

    /// Resolve a Gen 4 `string_id` `(set << 16) | index` via the header's set table.
    ///
    /// Blam Gen 3/4 stores `[set 0 built-ins (0..set_counts[0]), set 1, ..., set N-1,
    /// set 0 map-local strings (index >= set_counts[0])]` in the flat string table.
    pub fn string_id(&self, id: u32) -> Option<String> {
        if id == 0 || id == u32::MAX || self.string_count == 0 {
            return None;
        }
        let set = ((id >> 16) & 0xFF) as usize;
        let index = (id & 0xFFFF) as usize;
        let flat = if !self.set_counts.is_empty() {
            let first = self.set_counts[0] as usize;
            if set == 0 {
                if index < first {
                    index
                } else {
                    let mut rest = 0usize;
                    for &c in &self.set_counts[1..] {
                        rest = rest.checked_add(c as usize)?;
                    }
                    index.checked_add(rest)?
                }
            } else {
                let set_len = *self.set_counts.get(set)? as usize;
                if index >= set_len {
                    return None;
                }
                let mut base = 0usize;
                for &c in &self.set_counts[..set] {
                    base = base.checked_add(c as usize)?;
                }
                base.checked_add(index)?
            }
        } else if set == 0 {
            index
        } else {
            return None;
        };
        if flat >= self.string_count {
            return None;
        }
        let rel = u32_at(&self.data, self.string_index.checked_add(flat.checked_mul(4)?)?)?;
        if rel == u32::MAX {
            return None;
        }
        let pos = self.string_buffer.checked_add(rel as usize)?;
        (pos < self.data.len()).then(|| cstr(&self.data, pos, 256))
    }

    /// Indices into [`Self::resources`] owned by `owner_datum`.
    pub fn resources_of(&self, owner_datum: u32) -> &[usize] {
        self.by_owner.get(&owner_datum).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Find the first resource owned by `owner_datum` whose `zone` type name equals `kind_name`.
    pub fn resource_of(&self, owner_datum: u32, kind_name: &str) -> Option<usize> {
        self.resources_of(owner_datum).iter().copied().find(|&ri| {
            self.resources
                .get(ri)
                .and_then(|r| r.kind)
                .and_then(|k| self.resource_types.get(k))
                .is_some_and(|name| name == kind_name)
        })
    }

    /// Control-data slice for resource `index`, as stored inside `zone + 0x154`.
    pub fn resource_control(&self, index: usize) -> Option<&[u8]> {
        let res = self.resources.get(index)?;
        let rel = res.control_offset? as usize;
        let len = res.control_size as usize;
        let (base, total) = self.control;
        if rel.checked_add(len)? > total {
            return None;
        }
        self.slice(base.checked_add(rel)?, len)
    }

    /// Parse `play` (`cache_file_resource_layout_table`): shared files, pages, and 3-tier segments.
    fn read_layout(&mut self) -> Result<(), Error> {
        let Some(play_off) = self.singleton(Group::new(b"play")).and_then(|t| t.offset) else {
            return Ok(());
        };
        if let Some((n, off)) = self.block_checked(play_off + 0x0C, 0x108) {
            self.shared_files.reserve(n);
            for i in 0..n {
                self.shared_files.push(cstr(&self.data, off + i * 0x108, 0x100));
            }
        }
        if let Some((n, off)) = self.block_checked(play_off + 0x18, 0x58) {
            self.pages.reserve(n);
            for i in 0..n {
                let e = off + i * 0x58;
                let sf = i16_at(&self.data, e + 0x04).unwrap_or(-1);
                self.pages.push(Page {
                    shared_file: (sf >= 0).then_some(sf as usize),
                    offset: u32_at(&self.data, e + 0x08).unwrap_or(0),
                    compressed_size: u32_at(&self.data, e + 0x0C).unwrap_or(0),
                    uncompressed_size: u32_at(&self.data, e + 0x10).unwrap_or(0),
                });
            }
        }
        if let Some((n, off)) = self.block_checked(play_off + 0x30, 0x18) {
            self.segments.reserve(n);
            for i in 0..n {
                let e = off + i * 0x18;
                let offsets = [
                    u32_at(&self.data, e).unwrap_or(u32::MAX),
                    u32_at(&self.data, e + 0x04).unwrap_or(u32::MAX),
                    u32_at(&self.data, e + 0x08).unwrap_or(u32::MAX),
                ];
                let pages = [
                    index16(u16_at(&self.data, e + 0x0C).unwrap_or(u16::MAX)),
                    index16(u16_at(&self.data, e + 0x0E).unwrap_or(u16::MAX)),
                    index16(u16_at(&self.data, e + 0x10).unwrap_or(u16::MAX)),
                ];
                self.segments.push(Segment { pages, offsets });
            }
        }
        Ok(())
    }

    /// Parse `zone` (`cache_file_resource_gestalt`): resource types, `0x44`-byte entries, and control blob.
    fn read_resources(&mut self) -> Result<(), Error> {
        let Some(zone_off) = self.singleton(Group::new(b"zone")).and_then(|t| t.offset) else {
            return Ok(());
        };
        if let Some((n, off)) = self.block_checked(zone_off + 0x04, 0x20) {
            self.resource_types.reserve(n);
            for i in 0..n {
                let sid = u32_at(&self.data, off + i * 0x20 + 0x14).unwrap_or(0);
                let name = self.string_id(sid).unwrap_or_else(|| format!("type_{i}"));
                self.resource_types.push(name);
            }
        }
        if let Some((size, off)) = self.data_ref(zone_off + 0x154) {
            self.control = (off, size);
        }
        let Some((n, off)) = self.block_checked(zone_off + 0x58, 0x44) else {
            return Ok(());
        };
        self.resources.reserve(n);
        let mut total_entries = 0usize;
        for i in 0..n {
            let e = off + i * 0x44;
            let owner_group = Group(u32_at(&self.data, e).unwrap_or(u32::MAX));
            let owner_raw = u32_at(&self.data, e + 0x0C).unwrap_or(u32::MAX);
            let owner = (owner_raw != u32::MAX).then_some(owner_raw);
            let kind_byte = self.data.get(e + 0x12).copied().unwrap_or(u8::MAX);
            let kind = (kind_byte != u8::MAX).then_some(usize::from(kind_byte));
            let control_size = u32_at(&self.data, e + 0x14).unwrap_or(0);
            let flags = u16_at(&self.data, e + 0x18).unwrap_or(0);
            let segment = index16(u16_at(&self.data, e + 0x1A).unwrap_or(u16::MAX));
            let root = u32_at(&self.data, e + 0x1C).unwrap_or(0);

            let mut fixups = Vec::new();
            if let Some((fn_cnt, f_off)) = self.block_checked(e + 0x20, 8) {
                total_entries = total_entries
                    .checked_add(fn_cnt)
                    .filter(|&t| t <= MAX_TOTAL_RESOURCE_ENTRIES)
                    .ok_or_else(|| Error::Format("Gen 4 zone resource entry budget exceeded".into()))?;
                fixups.reserve(fn_cnt);
                for k in 0..fn_cnt {
                    let fe = f_off + k * 8;
                    fixups.push((
                        u32_at(&self.data, fe).unwrap_or(0),
                        u32_at(&self.data, fe + 4).unwrap_or(0),
                    ));
                }
            }

            let mut interops = Vec::new();
            if let Some((in_cnt, i_off)) = self.block_checked(e + 0x2C, 8) {
                total_entries = total_entries
                    .checked_add(in_cnt)
                    .filter(|&t| t <= MAX_TOTAL_RESOURCE_ENTRIES)
                    .ok_or_else(|| Error::Format("Gen 4 zone resource entry budget exceeded".into()))?;
                interops.reserve(in_cnt);
                for k in 0..in_cnt {
                    let ie = i_off + k * 8;
                    interops.push((
                        u32_at(&self.data, ie).unwrap_or(0),
                        u32_at(&self.data, ie + 4).unwrap_or(0),
                    ));
                }
            }

            let mut control_offset = None;
            if let Some((cn_cnt, c_off)) = self.block_checked(e + 0x38, 4) {
                total_entries = total_entries
                    .checked_add(cn_cnt)
                    .filter(|&t| t <= MAX_TOTAL_RESOURCE_ENTRIES)
                    .ok_or_else(|| Error::Format("Gen 4 zone resource entry budget exceeded".into()))?;
                if cn_cnt > 0 {
                    let raw = u32_at(&self.data, c_off).unwrap_or(u32::MAX);
                    if raw != u32::MAX {
                        control_offset = Some(raw);
                    }
                }
            }

            if let Some(d) = owner {
                self.by_owner.entry(d).or_default().push(i);
            }
            self.resources.push(Resource {
                owner,
                owner_group,
                kind,
                control_offset,
                control_size,
                flags,
                segment,
                root,
                fixups,
                interops,
            });
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn synthetic_for_test(game: Game, data: Vec<u8>, tags: Vec<TagEntry>) -> Self {
        let tag_section_size = data.len() as u32;
        Self {
            path: PathBuf::from("synthetic.map"),
            game,
            data,
            name: "synthetic".into(),
            scenario: "levels\\synthetic\\synthetic".into(),
            build: "synthetic".into(),
            debug_section: 0,
            resource_section: 0,
            tag_section: 0,
            tag_section_size,
            virtual_base: 0,
            pointer_base: 0,
            groups: Vec::new(),
            tags,
            set_counts: Vec::new(),
            string_count: 0,
            string_index: 0,
            string_buffer: 0,
            shared_files: Vec::new(),
            pages: Vec::new(),
            segments: Vec::new(),
            resource_types: Vec::new(),
            resources: Vec::new(),
            control: (0, 0),
            by_owner: HashMap::new(),
        }
    }
}
