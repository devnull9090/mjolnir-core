//! One MCC Halo 3 cache file: header sections, tag index, names, string ids,
//! and the page, segment and resource tables of its `play` and `zone` tags.
//!
//! Offsets are those measured on the installed maps and written up in
//! docs/h3_cache_format.md. The file is not compressed as a whole (only its
//! resource pages are), so the image is the file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::h2::cache::{u16_at, u32_at, Group};
use crate::Error;

pub const HEADER_SIZE: usize = 0x4000;

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// A header section's file offset: its virtual offset plus its mask.
fn section(head: &[u8], i: usize) -> (u32, u32) {
    let mask = u32_at(head, 0x4CC + i * 4);
    let offset = u32_at(head, 0x4DC + i * 8);
    (offset.wrapping_add(mask), u32_at(head, 0x4E0 + i * 8))
}

/// Where a Halo 3 MCC file's resource section starts, from its header
/// (`None` when the bytes are not such a header).
pub fn resource_section(head: &[u8]) -> Option<u32> {
    (head.len() >= HEADER_SIZE && &head[0..4] == b"daeh" && u32_at(head, 4) == 13 && head[0x0C] == 2)
        .then(|| section(head, 1).0)
}

#[derive(Debug, Clone)]
pub struct TagEntry {
    pub group: Group,
    /// `salt << 16 | index`, as tag references store it.
    pub datum: u32,
    /// The file offset of the tag's root struct.
    pub offset: Option<usize>,
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Page {
    /// The entry of [`CacheFile::shared_files`] holding the page, or `None`
    /// for this map.
    pub shared_file: Option<usize>,
    /// From the holding file's resource section.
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
    /// The owning tag's datum (`None` on an unused entry).
    pub owner: Option<u32>,
    pub owner_group: Group,
    /// An index into [`CacheFile::resource_types`].
    pub kind: Option<usize>,
    pub control_offset: u32,
    pub control_size: u32,
    pub flags: u16,
    pub segment: Option<usize>,
    /// Where the control data's root struct is (a fixup value).
    pub root: u32,
    /// `(offset in the control data, value)`: see [`super::Location`].
    pub fixups: Vec<(u32, u32)>,
    pub interops: Vec<(u32, u32)>,
}

pub struct CacheFile {
    pub path: PathBuf,
    pub data: Vec<u8>,
    pub name: String,
    pub scenario: String,
    pub build: String,
    /// File offsets of the debug, resource, tag and localization sections.
    pub debug_section: u32,
    pub resource_section: u32,
    pub tag_section: u32,
    pub tag_section_size: u32,
    /// The tag section's 64-bit virtual base.
    pub virtual_base: u64,
    pub groups: Vec<Group>,
    pub tags: Vec<TagEntry>,
    /// Strings per string id set.
    set_counts: Vec<u32>,
    string_count: usize,
    string_index: usize,
    string_buffer: usize,
    pub shared_files: Vec<String>,
    pub pages: Vec<Page>,
    pub segments: Vec<Segment>,
    /// Resource type names (`bitmap_texture_interop_resource`, ...).
    pub resource_types: Vec<String>,
    pub resources: Vec<Resource>,
    /// The file range of the blob holding every resource's control data.
    control: (usize, usize),
    by_owner: HashMap<u32, Vec<usize>>,
}

fn cstr(b: &[u8], o: usize, max: usize) -> String {
    let end = o.saturating_add(max).min(b.len());
    let s = &b[o.min(end)..end];
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..n]).into_owned()
}

fn index16(v: u16) -> Option<usize> {
    (v != u16::MAX).then_some(v as usize)
}

impl CacheFile {
    pub fn open(path: &Path) -> Result<CacheFile, Error> {
        let data = std::fs::read(path).map_err(|e| Error::Io(path.to_path_buf(), e))?;
        CacheFile::from_image(path.to_path_buf(), data)
    }

    pub fn from_image(path: PathBuf, data: Vec<u8>) -> Result<CacheFile, Error> {
        if resource_section(&data).is_none() {
            return Err(Error::Format(format!("{}: not an MCC Halo 3 cache file", path.display())));
        }
        let d = &data;
        let (debug_section, _) = section(d, 0);
        let (resource_section, _) = section(d, 1);
        let (tag_section, tag_section_size) = section(d, 2);
        let set_count = (u32_at(d, 0x40) as usize).min(256);
        let sets_at = u32_at(d, 0x44).wrapping_add(u32_at(d, 0x4CC)) as usize;
        let mut file = CacheFile {
            path,
            name: cstr(d, 0xC0, 32),
            scenario: cstr(d, 0xE0, 256),
            build: cstr(d, 0xA0, 32),
            debug_section,
            resource_section,
            tag_section,
            tag_section_size,
            virtual_base: u64_at(d, 0x2E0),
            groups: Vec::new(),
            tags: Vec::new(),
            set_counts: Vec::new(),
            string_count: u32_at(d, 0x30) as usize,
            string_buffer: u32_at(d, 0x34).wrapping_add(u32_at(d, 0x4CC)) as usize,
            string_index: u32_at(d, 0x3C).wrapping_add(u32_at(d, 0x4CC)) as usize,
            shared_files: Vec::new(),
            pages: Vec::new(),
            segments: Vec::new(),
            resource_types: Vec::new(),
            resources: Vec::new(),
            control: (0, 0),
            by_owner: HashMap::new(),
            data: Vec::new(),
        };
        file.set_counts = (0..set_count)
            .map(|i| d.get(sets_at + i * 4..sets_at + i * 4 + 4).map(|_| u32_at(d, sets_at + i * 4)).unwrap_or(0))
            .collect();
        if file.string_index + file.string_count * 4 > d.len() {
            return Err(Error::Format("string id table runs past the file".into()));
        }
        if file.virtual_base == 0 {
            // A resource-only file (shared.map): no tags to index.
            file.data = data;
            return Ok(file);
        }

        // Tags header: 64-bit addresses.
        let bad = |what: &str| Error::Format(format!("{what} lies outside the tag section"));
        let head = file.offset64(u64_at(d, 0x2E8), d.len(), 0x50).ok_or_else(|| bad("tags header"))?;
        if &d[head + 0x44..head + 0x48] != b"sgat" {
            return Err(Error::Format(format!("no tag index ('tags') at {head:#x}")));
        }
        let group_count = u64_at(d, head) as usize;
        let instance_count = u64_at(d, head + 0x10) as usize;
        if group_count > 0x1000 || instance_count > 0x10000 {
            return Err(Error::Format("tag index counts are out of range".into()));
        }
        let groups_at = file.offset64(u64_at(d, head + 8), d.len(), group_count * 16).ok_or_else(|| bad("group table"))?;
        let inst_at =
            file.offset64(u64_at(d, head + 0x18), d.len(), instance_count * 8).ok_or_else(|| bad("instance table"))?;
        file.groups = (0..group_count).map(|i| Group(u32_at(d, groups_at + i * 16))).collect();

        let name_count = (u32_at(d, 0x20) as usize).min(instance_count);
        let name_buffer = u32_at(d, 0x24).wrapping_add(u32_at(d, 0x4CC)) as usize;
        let name_index = u32_at(d, 0x2C).wrapping_add(u32_at(d, 0x4CC)) as usize;
        if name_index + name_count * 4 > d.len() {
            return Err(Error::Format("tag name table runs past the file".into()));
        }
        for i in 0..instance_count {
            let e = inst_at + i * 8;
            let group_index = u16_at(d, e);
            let salt = u16_at(d, e + 2) as u32;
            let pointer = u32_at(d, e + 4);
            let group = index16(group_index).and_then(|g| file.groups.get(g)).copied().unwrap_or(Group(u32::MAX));
            let name = if i < name_count {
                match u32_at(d, name_index + i * 4) {
                    u32::MAX => String::new(),
                    rel => cstr(d, name_buffer.saturating_add(rel as usize), 512),
                }
            } else {
                String::new()
            };
            let offset = if pointer == 0 { None } else { file.offset64((pointer as u64) << 2, d.len(), 0) };
            file.tags.push(TagEntry { group, datum: salt << 16 | i as u32, offset, name });
        }
        file.data = data;
        file.read_layout()?;
        file.read_resources()?;
        Ok(file)
    }

    fn offset64(&self, address: u64, file_len: usize, need: usize) -> Option<usize> {
        let rel = address.checked_sub(self.virtual_base)?;
        if rel.checked_add(need as u64)? > self.tag_section_size as u64 {
            return None;
        }
        let at = self.tag_section as usize + rel as usize;
        (at + need <= file_len).then_some(at)
    }

    /// The file offset of a pointer stored in tag data (the address shifted
    /// right by two).
    pub fn offset(&self, pointer: u32) -> Option<usize> {
        self.offset64((pointer as u64) << 2, self.data.len(), 0)
    }

    /// A tag block field (`u32 count, u32 pointer, u32 zero`) at file offset
    /// `at`: the count and the first element's offset. Empty when the block
    /// is, or when its `size`-byte elements would not fit in the file.
    pub fn block(&self, at: usize, size: usize) -> (usize, usize) {
        let d = &self.data;
        if size == 0 || at.checked_add(12).is_none_or(|end| end > d.len()) {
            return (0, 0);
        }
        let count = u32_at(d, at) as usize;
        match self.offset(u32_at(d, at + 4)) {
            Some(first)
                if count > 0
                    && count
                        .checked_mul(size)
                        .and_then(|n| first.checked_add(n))
                        .is_some_and(|end| end <= d.len()) =>
            {
                (count, first)
            }
            _ => (0, 0),
        }
    }

    /// The first tag of a group that has data in this file.
    pub fn first(&self, group: Group) -> Option<&TagEntry> {
        self.tags.iter().find(|t| t.group == group && t.offset.is_some())
    }

    pub fn entry(&self, datum: u32) -> Option<&TagEntry> {
        self.tags.get((datum & 0xFFFF) as usize).filter(|t| t.datum == datum)
    }

    /// A string id's text; empty for an id the set table does not cover.
    pub fn string(&self, id: u32) -> &str {
        let (set, index) = ((id >> 16 & 0xFF) as usize, id & 0xFFFF);
        let Some(&first) = self.set_counts.first() else { return "" };
        let others: u32 = self.set_counts[1..].iter().sum();
        let i = match set {
            0 if index < first => index,
            0 => index + others,
            s if s < self.set_counts.len() && index < self.set_counts[s] => {
                first + self.set_counts[1..s].iter().sum::<u32>() + index
            }
            _ => return "",
        } as usize;
        if i >= self.string_count {
            return "";
        }
        let at = self.string_buffer + u32_at(&self.data, self.string_index + i * 4) as usize;
        let s = self.data.get(at..).unwrap_or(&[]);
        let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
        std::str::from_utf8(&s[..n]).unwrap_or("")
    }

    /// The `play` tag: shared files, pages and segments.
    fn read_layout(&mut self) -> Result<(), Error> {
        let Some(play) = self.first(Group::new(b"play")).and_then(|t| t.offset) else { return Ok(()) };
        let d = &self.data;
        let (n, at) = self.block(play + 0x0C, 0x108);
        let shared_files = (0..n).map(|i| cstr(d, at + i * 0x108, 256)).collect();
        let (n, at) = self.block(play + 0x18, 0x58);
        let pages = (0..n)
            .map(|i| {
                let e = at + i * 0x58;
                Page {
                    shared_file: index16(u16_at(d, e + 4)),
                    offset: u32_at(d, e + 8),
                    compressed_size: u32_at(d, e + 0x0C),
                    uncompressed_size: u32_at(d, e + 0x10),
                }
            })
            .collect();
        let (n, at) = self.block(play + 0x3C, 0x10);
        let segments = (0..n)
            .map(|i| {
                let e = at + i * 0x10;
                Segment {
                    primary_page: index16(u16_at(d, e)),
                    secondary_page: index16(u16_at(d, e + 2)),
                    primary_offset: u32_at(d, e + 4),
                    secondary_offset: u32_at(d, e + 8),
                }
            })
            .collect();
        self.shared_files = shared_files;
        self.pages = pages;
        self.segments = segments;
        Ok(())
    }

    /// The `zone` tag: resource types, resources and their control data.
    fn read_resources(&mut self) -> Result<(), Error> {
        let Some(zone) = self.first(Group::new(b"zone")).and_then(|t| t.offset) else { return Ok(()) };
        let d = &self.data;
        if zone + 0x15C > d.len() {
            return Err(Error::Format("the zone tag runs past the file".into()));
        }
        let (n, at) = self.block(zone + 0x04, 0x1C);
        let types: Vec<String> = (0..n).map(|i| self.string(u32_at(d, at + i * 0x1C + 0x18)).to_string()).collect();
        let size = u32_at(d, zone + 0x148) as usize;
        let control = match self.offset(u32_at(d, zone + 0x154)) {
            Some(at) if size > 0 && at + size <= d.len() => (at, size),
            _ => (0, 0),
        };
        let pairs = |at: usize| -> Vec<(u32, u32)> {
            let (n, first) = self.block(at, 8);
            (0..n).map(|i| (u32_at(d, first + i * 8), u32_at(d, first + i * 8 + 4))).collect()
        };
        let (n, at) = self.block(zone + 0x64, 0x40);
        let mut resources = Vec::with_capacity(n);
        let mut by_owner: HashMap<u32, Vec<usize>> = HashMap::new();
        for i in 0..n {
            let e = at + i * 0x40;
            let datum = u32_at(d, e + 0x0C);
            let owner = (datum != u32::MAX).then_some(datum);
            if let Some(o) = owner {
                by_owner.entry(o).or_default().push(i);
            }
            let kind = d[e + 0x12] as i8;
            resources.push(Resource {
                owner,
                owner_group: Group(u32_at(d, e)),
                kind: (kind >= 0).then_some(kind as usize),
                control_offset: u32_at(d, e + 0x14),
                control_size: u32_at(d, e + 0x18),
                flags: u16_at(d, e + 0x20),
                segment: index16(u16_at(d, e + 0x22)),
                root: u32_at(d, e + 0x24),
                fixups: pairs(e + 0x28),
                interops: pairs(e + 0x34),
            });
        }
        self.resource_types = types;
        self.control = control;
        self.resources = resources;
        self.by_owner = by_owner;
        Ok(())
    }

    /// A resource's control data (empty when it has none, as sounds do).
    pub fn control(&self, r: &Resource) -> &[u8] {
        let (at, size) = self.control;
        let (o, n) = (r.control_offset as usize, r.control_size as usize);
        let Some(rel_end) = o.checked_add(n) else {
            return &[];
        };
        if rel_end > size {
            return &[];
        }
        let Some(start) = at.checked_add(o) else {
            return &[];
        };
        let Some(end) = start.checked_add(n) else {
            return &[];
        };
        self.data.get(start..end).unwrap_or(&[])
    }

    /// The resources a tag owns, as positions in [`CacheFile::resources`].
    pub fn resources_of(&self, datum: u32) -> &[usize] {
        self.by_owner.get(&datum).map(Vec::as_slice).unwrap_or(&[])
    }

    #[cfg(test)]
    pub(crate) fn set_test_control(&mut self, offset: usize, size: usize) {
        self.control = (offset, size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A section sits at its virtual offset plus its mask, wrapping, and a
    /// header of another game is refused.
    #[test]
    fn sections_add_their_masks() {
        let mut h = vec![0u8; HEADER_SIZE];
        h[0..4].copy_from_slice(b"daeh");
        h[4] = 13;
        h[0x0C] = 2;
        h[0x4D0..0x4D4].copy_from_slice(&0xFFFF_F000u32.to_le_bytes());
        h[0x4E4..0x4E8].copy_from_slice(&0x5000u32.to_le_bytes());
        assert_eq!(resource_section(&h), Some(0x4000));
        h[0x0C] = 1;
        assert_eq!(resource_section(&h), None);
    }
}
