//! A small Halo 2 cache image for the readers' unit tests: a test lays out
//! the tags it needs, with values taken from MCC's maps, and reads them back
//! through the real [`Cache`].

use std::path::PathBuf;

use crate::h2::{Cache, CacheFile, Group};

/// The tag index sits right behind the header, and its room is fixed so tag
/// data can be laid out before the tag count is known.
const INDEX_AT: usize = 0x380;
const INDEX_SIZE: usize = 0x800;
const BASE: u32 = 0x320_0000;

pub(crate) struct TestMap {
    d: Vec<u8>,
    tags: Vec<(Group, usize, String)>,
    strings: Vec<String>,
}

impl TestMap {
    pub fn new() -> TestMap {
        TestMap { d: vec![0; INDEX_AT + INDEX_SIZE], tags: Vec::new(), strings: vec![String::new()] }
    }

    /// `size` zero bytes of tag data; its offset in the image.
    pub fn alloc(&mut self, size: usize) -> usize {
        let at = self.d.len().next_multiple_of(16);
        self.d.resize(at + size, 0);
        at
    }

    pub fn put(&mut self, at: usize, bytes: &[u8]) {
        self.d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    pub fn u32s(&mut self, at: usize, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            self.put(at + i * 4, &w.to_le_bytes());
        }
    }

    /// A block (or data) field at `at`: `count` elements of `size` bytes,
    /// newly laid out; the first one's offset.
    pub fn block(&mut self, at: usize, count: usize, size: usize) -> usize {
        let to = self.alloc(count * size);
        self.u32s(at, &[count as u32, (to - INDEX_AT) as u32 + BASE]);
        to
    }

    /// A new tag of `size` bytes; its datum and its root's offset.
    pub fn tag(&mut self, group: &[u8; 4], name: &str, size: usize) -> (u32, usize) {
        let at = self.alloc(size);
        self.tags.push((Group::new(group), at, name.to_string()));
        (0xE170_0000 | (self.tags.len() - 1) as u32, at)
    }

    pub fn tagref(&mut self, at: usize, group: &[u8; 4], datum: u32) {
        self.u32s(at, &[Group::new(group).0, datum]);
    }

    pub fn string_id(&mut self, at: usize, text: &str) {
        self.strings.push(text.to_string());
        self.u32s(at, &[(text.len() as u32) << 24 | (self.strings.len() - 1) as u32]);
    }

    pub fn open(mut self) -> Cache {
        let meta = self.d.len() - INDEX_AT - INDEX_SIZE;
        let table = |m: &mut TestMap, texts: Vec<String>| {
            let (mut text, mut offsets) = (Vec::new(), Vec::new());
            for t in &texts {
                offsets.push(text.len() as u32);
                text.extend_from_slice(t.as_bytes());
                text.push(0);
            }
            let (text_at, offsets_at) = (m.alloc(text.len()), m.alloc(offsets.len() * 4));
            m.put(text_at, &text);
            m.u32s(offsets_at, &offsets);
            (texts.len() as u32, text_at as u32, offsets_at as u32)
        };
        let names = self.tags.iter().map(|t| t.2.clone()).collect();
        let (name_count, names_at, name_index) = table(&mut self, names);
        let texts = std::mem::take(&mut self.strings);
        let (string_count, strings_at, string_index) = table(&mut self, texts);
        self.put(0, b"daeh");
        let size = self.d.len() as u32;
        self.u32s(0x08, &[size]);
        self.u32s(0x10, &[INDEX_AT as u32]);
        self.u32s(0x20, &[name_count, names_at, 0, name_index]);
        self.u32s(0x30, &[string_count, strings_at, 0, string_index]);
        self.u32s(0x2D0, &[BASE, INDEX_SIZE as u32, meta as u32]);
        self.u32s(INDEX_AT + 8, &[0x20]);
        self.u32s(INDEX_AT + 0x18, &[self.tags.len() as u32]);
        self.put(INDEX_AT + 0x1C, b"sgat");
        for (i, (group, at, _)) in self.tags.clone().into_iter().enumerate() {
            let entry = [group.0, 0xE170_0000 | i as u32, (at - INDEX_AT) as u32 + BASE, 0];
            self.u32s(INDEX_AT + 0x20 + i * 16, &entry);
        }
        let map = CacheFile::from_image(PathBuf::from("test.map"), self.d).expect("the test image reads");
        Cache { map, shared: None, single_player_shared: None, mainmenu: None, textures: None }
    }
}
