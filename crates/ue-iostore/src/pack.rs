//! Building a small IoStore container to override chunks in a shipped one.
//!
//! The goal is narrow on purpose: hold a handful of chunks whose IDs already
//! exist in the game's containers, so the loader finds ours instead. It is not
//! a general cooker.
//!
//! What makes this tractable is that a chunk ID does not have to be *derived*.
//! It is twelve bytes read straight out of the shipped index, so an override
//! reuses them exactly and the hardest unknown disappears.
//!
//! The shape follows `pakchunk1-Windows`, the smallest shipped container, which
//! is a useful proof that several choices here are legal rather than guesses:
//! it stores its one chunk **uncompressed** (no compression methods at all), it
//! carries a 34-byte directory index describing only a root, and its
//! perfect-hash seed table is a single `-1`.
//!
//! See `docs/iostore_packaging.md`.

use crate::toc::{hash_chunk_id_with_seed, Block, ChunkId, ChunkOffset, Toc};

/// Blocks are stored 16-byte aligned in the `.ucas`; the reader reads the
/// padded length and trims, so the padding has to actually be there.
const ALIGN: usize = 16;

/// A chunk to put in the container: its ID, its bytes, and the metadata record
/// that goes with it.
pub struct Entry {
    pub id: ChunkId,
    pub data: Vec<u8>,
    /// The 24-byte metadata record. Carried over from the chunk being
    /// overridden, since its contents are not yet interpreted; see the
    /// packaging notes for why that is a candidate failure cause.
    pub meta: Vec<u8>,
}

/// A container ready to write: the index and the data blob.
pub struct Container {
    pub utoc: Vec<u8>,
    pub ucas: Vec<u8>,
}

/// The minimal directory index a container needs: mount point `/`, one root
/// directory with no name, and no files or strings.
///
/// Copied in shape from `pakchunk1-Windows`, which carries exactly this. The
/// override is found by chunk ID rather than by path, so there is nothing to
/// list.
fn empty_directory_index() -> Vec<u8> {
    let mut out = Vec::new();
    // FString "/" — length includes the terminator.
    out.extend_from_slice(&2i32.to_le_bytes());
    out.extend_from_slice(b"/\0");
    // One directory entry, every field "none".
    out.extend_from_slice(&1i32.to_le_bytes());
    for _ in 0..4 {
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    }
    out.extend_from_slice(&0i32.to_le_bytes()); // files
    out.extend_from_slice(&0i32.to_le_bytes()); // strings
    out
}

/// A directory index naming this container's files.
///
/// `FIoDirectoryIndexResource` as UE 5.5 stages it: the mount point, a table
/// of directory entries (name, first child, next sibling, first file), a
/// table of file entries (name, next file, user data = chunk index), and the
/// string table both name into. Entry 0 is the nameless root. Directories are
/// chained through their parent's first-child / next-sibling links, files
/// through their directory's first-file / next-file links — the same tree
/// [`crate::load_container`] walks back into a path map.
///
/// `mount` is the directory every path is relative to, with its trailing
/// slash, e.g. `../../../Meteorite/Content/`. A file path may carry
/// subdirectories (`Tags/objects/weapons/x-weapon.uasset`); each distinct
/// directory becomes one entry, in first-seen order.
pub fn directory_index(mount: &str, files: &[(String, u32)]) -> Vec<u8> {
    const NONE: u32 = 0xFFFF_FFFF;

    struct Dir {
        name: u32,
        children: Vec<usize>,
        files: Vec<usize>,
    }

    let mut strings: Vec<String> = Vec::new();
    let string_index = |s: &str, strings: &mut Vec<String>| -> u32 {
        match strings.iter().position(|x| x == s) {
            Some(i) => i as u32,
            None => {
                strings.push(s.to_string());
                (strings.len() - 1) as u32
            }
        }
    };

    let mut dirs: Vec<Dir> = vec![Dir {
        name: NONE,
        children: Vec::new(),
        files: Vec::new(),
    }];
    // (name string, next file, chunk index)
    let mut file_entries: Vec<(u32, u32, u32)> = Vec::new();

    for (path, chunk_index) in files {
        let mut dir = 0usize;
        let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let Some(leaf) = parts.pop() else {
            continue;
        };
        for part in parts {
            let name = string_index(part, &mut strings);
            let existing = dirs[dir]
                .children
                .iter()
                .copied()
                .find(|&c| dirs[c].name == name);
            dir = match existing {
                Some(c) => c,
                None => {
                    dirs.push(Dir {
                        name,
                        children: Vec::new(),
                        files: Vec::new(),
                    });
                    let c = dirs.len() - 1;
                    dirs[dir].children.push(c);
                    c
                }
            };
        }
        let name = string_index(leaf, &mut strings);
        file_entries.push((name, NONE, *chunk_index));
        dirs[dir].files.push(file_entries.len() - 1);
    }

    // Chain each directory's files.
    for d in &dirs {
        for pair in d.files.windows(2) {
            file_entries[pair[0]].1 = pair[1] as u32;
        }
    }

    let mut out = Vec::new();
    let put_string = |out: &mut Vec<u8>, s: &str| {
        out.extend_from_slice(&((s.len() + 1) as i32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    };
    put_string(&mut out, mount);

    out.extend_from_slice(&(dirs.len() as i32).to_le_bytes());
    for (i, d) in dirs.iter().enumerate() {
        let first_child = d.children.first().map_or(NONE, |&c| c as u32);
        // The sibling after this one in its parent's child list.
        let next_sibling = dirs
            .iter()
            .find_map(|parent| {
                let at = parent.children.iter().position(|&c| c == i)?;
                parent.children.get(at + 1).map(|&c| c as u32)
            })
            .unwrap_or(NONE);
        let first_file = d.files.first().map_or(NONE, |&f| f as u32);
        out.extend_from_slice(&d.name.to_le_bytes());
        out.extend_from_slice(&first_child.to_le_bytes());
        out.extend_from_slice(&next_sibling.to_le_bytes());
        out.extend_from_slice(&first_file.to_le_bytes());
    }

    out.extend_from_slice(&(file_entries.len() as i32).to_le_bytes());
    for (name, next, chunk_index) in &file_entries {
        out.extend_from_slice(&name.to_le_bytes());
        out.extend_from_slice(&next.to_le_bytes());
        out.extend_from_slice(&chunk_index.to_le_bytes());
    }

    out.extend_from_slice(&(strings.len() as i32).to_le_bytes());
    for name in &strings {
        put_string(&mut out, name);
    }
    out
}

/// The perfect-hash tables for a set of chunk IDs, plus the entry order they
/// imply.
///
/// The reader finds a chunk in two hops: `hash(0, id) % seed_count` picks a
/// seed, and the seed picks the entry slot — directly when negative
/// (`-seed - 1`), by rehash (`hash(seed, id) % entry_count`) when positive.
/// The consequence that makes this a *placement* problem rather than just a
/// table to emit: the TOC's per-chunk arrays must be ordered so each chunk
/// sits at the slot its seed sends the reader to.
///
/// The earlier version of this packer missed that. It wrote seed `-i - 1`
/// into table slot `i` in input order, which only agrees with the reader's
/// seed choice when there is one chunk — the reason multi-chunk containers
/// silently exposed a single chunk (`docs/iostore_packaging.md`).
struct PerfectHash {
    /// One signed seed per table slot; zero means no chunk hashes there.
    seeds: Vec<i32>,
    /// Slots findable only by scanning, for buckets no seed could place.
    overflow: Vec<u32>,
    /// `entry_at_slot[slot]` is the caller's entry index stored at that slot.
    entry_at_slot: Vec<usize>,
}

impl PerfectHash {
    /// How many seeds to try for one bucket before shunting it to the
    /// overflow list. Buckets average two chunks, so real searches end within
    /// a handful of iterations; the cap only bounds pathological inputs.
    const SEED_LIMIT: i32 = 1 << 20;

    /// How many table sizes `generate` tries before accepting a spill.
    const SIZE_LIMIT: usize = 64;

    /// Build the tables, growing the seed table until nothing has to spill.
    ///
    /// The engine's writer sizes the seed table at half the chunk count, and
    /// that is where this starts, so output stays comparable to shipped
    /// containers. It is not always *sufficient*, which is the bug this loop
    /// exists for: the rehash hop is `hash(seed, id) % n`, and modulo a power
    /// of two that sees only the hash's low bits — where FNV's multiply barely
    /// diffuses. Mod 2 the seed cancels out of the expression altogether, so
    /// two IDs agreeing there are inseparable by *any* seed and the bucket
    /// search cannot succeed however long it runs. At n = 2 and n = 4 that is
    /// common enough to hit an ordinary three-tag mod.
    ///
    /// Growing the seed table is the way out, and it is free: the reader takes
    /// the count from the header, and a bucket holding a single chunk is
    /// stored as a direct index that never rehashes at all. Splitting an
    /// inseparable pair into separate buckets sidesteps the dead bits
    /// entirely.
    ///
    /// Spilling is not a benign fallback. No shipped container uses the
    /// overflow list — 28 scanned, every one `without_hash = 0` — and a mod
    /// container that relied on it was not read by the game at all, silently
    /// reverting to shipped tags.
    fn generate(ids: &[ChunkId]) -> PerfectHash {
        let first = (ids.len() / 2).max(1);
        let mut spilled: Option<PerfectHash> = None;
        for seed_count in first..first + Self::SIZE_LIMIT {
            let attempt = PerfectHash::with_seed_count(ids, seed_count);
            if attempt.overflow.is_empty() {
                return attempt;
            }
            spilled.get_or_insert(attempt);
        }
        // Genuinely unplaceable; duplicate IDs are what reaches here. Keep the
        // engine-shaped table and leave them to the reader's scan.
        spilled.expect("at least one table size is tried")
    }

    fn with_seed_count(ids: &[ChunkId], seed_count: usize) -> PerfectHash {
        let n = ids.len();
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); seed_count];
        for (e, id) in ids.iter().enumerate() {
            buckets[(hash_chunk_id_with_seed(0, id) % seed_count as u64) as usize].push(e);
        }

        // Big buckets first, while free slots are plentiful.
        let mut order: Vec<usize> = (0..seed_count).collect();
        order.sort_by_key(|&b| std::cmp::Reverse(buckets[b].len()));

        let mut seeds = vec![0i32; seed_count];
        let mut entry_at_slot = vec![usize::MAX; n];
        let mut taken = vec![false; n];
        let mut singles: Vec<usize> = Vec::new();
        let mut spill: Vec<usize> = Vec::new();

        for &b in &order {
            let bucket = &buckets[b];
            match bucket.len() {
                0 => break, // sorted descending: the rest are empty too
                1 => singles.push(b),
                _ => {
                    // Identical IDs hash identically under every seed, so no
                    // search can separate them. Recognise that up front rather
                    // than burning the seed limit: `generate` calls this once
                    // per table size, and duplicates spill at every one.
                    let duplicated = (1..bucket.len())
                        .any(|i| bucket[..i].iter().any(|&e| ids[e] == ids[bucket[i]]));
                    let seed = if duplicated {
                        None
                    } else {
                        (1..=Self::SEED_LIMIT).find(|&seed| {
                            let mut slots = Vec::with_capacity(bucket.len());
                            bucket.iter().all(|&e| {
                                let s =
                                    (hash_chunk_id_with_seed(seed, &ids[e]) % n as u64) as usize;
                                let free = !taken[s] && !slots.contains(&s);
                                slots.push(s);
                                free
                            })
                        })
                    };
                    match seed {
                        Some(seed) => {
                            seeds[b] = seed;
                            for &e in bucket {
                                let s =
                                    (hash_chunk_id_with_seed(seed, &ids[e]) % n as u64) as usize;
                                taken[s] = true;
                                entry_at_slot[s] = e;
                            }
                        }
                        None => spill.extend_from_slice(bucket),
                    }
                }
            }
        }

        // Chunks alone in their bucket don't need a search: park each in the
        // next free slot and store the slot in the seed directly.
        let mut free = (0..n).filter(|&s| !taken[s]);
        for b in singles {
            let s = free.next().expect("as many free slots as chunks");
            entry_at_slot[s] = buckets[b][0];
            seeds[b] = -(s as i32) - 1;
        }

        // Unplaceable chunks still occupy slots; the reader finds them by
        // scanning the overflow list.
        let mut overflow = Vec::with_capacity(spill.len());
        for e in spill {
            let s = free.next().expect("as many free slots as chunks");
            entry_at_slot[s] = e;
            overflow.push(s as u32);
        }

        PerfectHash {
            seeds,
            overflow,
            entry_at_slot,
        }
    }
}

/// Build an override container.
///
/// `template` supplies the format-level settings — version, header size, block
/// size, partitioning — so the result matches the containers it sits beside
/// rather than inventing values. Its chunks are not used.
pub fn build(template: &Toc, container_id: u64, entries: &[Entry]) -> Container {
    build_indexed(template, container_id, entries, None)
}

/// [`build`], optionally naming files in a real directory index.
///
/// `index` is a mount directory plus (file name, input entry index) pairs; the
/// entry indices are remapped to final hash-slot order automatically.
pub fn build_indexed(
    template: &Toc,
    container_id: u64,
    entries: &[Entry],
    index: Option<(&str, &[(String, usize)])>,
) -> Container {
    let block_size = template.compression_block_size as usize;

    let mut ucas: Vec<u8> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut chunk_ids: Vec<ChunkId> = Vec::new();
    let mut chunk_offsets: Vec<ChunkOffset> = Vec::new();
    let mut chunk_meta: Vec<u8> = Vec::new();

    // Chunk offsets address an uncompressed stream, and the block index for a
    // chunk is its offset divided by the block size. Starting every chunk on a
    // block boundary keeps that mapping exact.
    let mut uncompressed_cursor = 0u64;

    for entry in entries {
        chunk_ids.push(entry.id);
        // The meta record is BLAKE3-160 of the uncompressed chunk data plus a
        // flags byte (1 = compressed; our blocks never are). The game verifies
        // it at least when it reads a ContainerHeader chunk at mount — a
        // copied-from-donor hash was exactly why a mod container's own header
        // was ignored. The caller's meta is disregarded on purpose.
        let _ = &entry.meta;
        let mut meta = [0u8; crate::toc::CHUNK_META];
        let hash = blake3::hash(&entry.data);
        meta[..20].copy_from_slice(&hash.as_bytes()[..20]);
        chunk_meta.extend_from_slice(&meta);
        chunk_offsets.push(ChunkOffset {
            offset: uncompressed_cursor,
            length: entry.data.len() as u64,
        });

        for piece in entry.data.chunks(block_size) {
            blocks.push(Block {
                offset: ucas.len() as u64,
                compressed_size: piece.len() as u32,
                uncompressed_size: piece.len() as u32,
                // Index 0 is the implicit "None"; the container declares no
                // compression methods at all.
                method_index: 0,
            });
            ucas.extend_from_slice(piece);
            let pad = (ALIGN - ucas.len() % ALIGN) % ALIGN;
            ucas.resize(ucas.len() + pad, 0);
        }

        // Round the stream cursor up to a whole number of blocks.
        let used = entry.data.len().div_ceil(block_size).max(1) * block_size;
        uncompressed_cursor += used as u64;
    }

    // Build the perfect-hash tables and reorder every per-chunk array to
    // match: the entry index *is* the hash slot, so the arrays cannot stay in
    // input order once more than one chunk is present.
    let hash = PerfectHash::generate(&chunk_ids);
    // Where each input entry landed, for the directory index's chunk refs.
    let mut slot_of_entry = vec![0u32; entries.len()];
    for (slot, &e) in hash.entry_at_slot.iter().enumerate() {
        slot_of_entry[e] = slot as u32;
    }
    let chunk_ids: Vec<ChunkId> = hash.entry_at_slot.iter().map(|&e| chunk_ids[e]).collect();
    let chunk_offsets: Vec<ChunkOffset> = hash
        .entry_at_slot
        .iter()
        .map(|&e| chunk_offsets[e])
        .collect();
    let chunk_meta: Vec<u8> = hash
        .entry_at_slot
        .iter()
        .flat_map(|&e| {
            chunk_meta[e * crate::toc::CHUNK_META..(e + 1) * crate::toc::CHUNK_META].to_vec()
        })
        .collect();

    let mut perfect_hash = Vec::with_capacity(4 * (hash.seeds.len() + hash.overflow.len()));
    for s in &hash.seeds {
        perfect_hash.extend_from_slice(&s.to_le_bytes());
    }
    for o in &hash.overflow {
        perfect_hash.extend_from_slice(&o.to_le_bytes());
    }

    let toc = Toc {
        version: template.version,
        reserved0: template.reserved0,
        header_size: template.header_size,
        block_entry_size: template.block_entry_size,
        method_name_length: template.method_name_length,
        compression_block_size: template.compression_block_size,
        partition_count: 1,
        container_id,
        encryption_guid: [0; 16],
        flags: crate::FLAG_INDEXED,
        reserved1: template.reserved1,
        perfect_hash_seed_count: hash.seeds.len() as u32,
        partition_size: template.partition_size,
        chunks_without_perfect_hash: hash.overflow.len() as u32,
        header_tail: template.header_tail.clone(),
        chunk_ids,
        chunk_offsets,
        perfect_hash,
        blocks,
        // No compression methods: every block is stored as-is.
        methods: Vec::new(),
        signature: Vec::new(),
        directory_index: match index {
            Some((mount, files)) => {
                let mapped: Vec<(String, u32)> = files
                    .iter()
                    .map(|(name, entry)| (name.clone(), slot_of_entry[*entry]))
                    .collect();
                directory_index(mount, &mapped)
            }
            None => empty_directory_index(),
        },
        chunk_meta,
        trailing: Vec::new(),
    };

    Container {
        utoc: toc.write(),
        ucas,
    }
}

/// Give chunks new IDs without touching the `.ucas`.
///
/// A chunk's place in the TOC's per-chunk arrays is its perfect-hash slot, so
/// a new ID moves it: the seed table is rebuilt and the ID, offset and
/// metadata arrays reordered to match. The directory index names files by
/// that slot, so its file entries are remapped too. Blocks address the data
/// stream, not the chunk arrays, and stay as they are.
///
/// `changes` pairs each old ID with its new one. Fails, leaving `toc`
/// untouched, when an old ID is absent, a new one is already present, or the
/// directory index does not parse.
pub fn rekey(toc: &mut Toc, changes: &[(ChunkId, ChunkId)]) -> Result<(), String> {
    let mut ids = toc.chunk_ids.clone();
    for (old, new) in changes {
        if ids.contains(new) {
            return Err(format!("chunk {:016x} is already in the container", new.id));
        }
        let at = ids
            .iter()
            .position(|c| c == old)
            .ok_or_else(|| format!("chunk {:016x} is not in the container", old.id))?;
        ids[at] = *new;
    }

    let hash = PerfectHash::generate(&ids);
    if !hash.overflow.is_empty() {
        return Err("the new IDs do not fit a perfect hash".into());
    }
    let mut slot_of_old = vec![0u32; ids.len()];
    for (slot, &e) in hash.entry_at_slot.iter().enumerate() {
        slot_of_old[e] = slot as u32;
    }
    let directory_index = remap_directory_index(&toc.directory_index, &slot_of_old)?;

    let meta = crate::toc::CHUNK_META;
    toc.chunk_meta = hash
        .entry_at_slot
        .iter()
        .flat_map(|&e| toc.chunk_meta[e * meta..(e + 1) * meta].to_vec())
        .collect();
    toc.chunk_offsets = hash.entry_at_slot.iter().map(|&e| toc.chunk_offsets[e]).collect();
    toc.chunk_ids = hash.entry_at_slot.iter().map(|&e| ids[e]).collect();
    toc.perfect_hash = hash.seeds.iter().flat_map(|s| s.to_le_bytes()).collect();
    toc.perfect_hash_seed_count = hash.seeds.len() as u32;
    toc.chunks_without_perfect_hash = 0;
    toc.directory_index = directory_index;
    Ok(())
}

/// A directory index with each file entry's chunk slot sent through `slot_of_old`.
fn remap_directory_index(index: &[u8], slot_of_old: &[u32]) -> Result<Vec<u8>, String> {
    if index.is_empty() {
        return Ok(Vec::new());
    }
    let bad = || "the directory index does not parse".to_string();
    let i32_at = |pos: usize| -> Result<i32, String> {
        index
            .get(pos..pos + 4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
            .ok_or_else(bad)
    };
    // The mount point: an FString, UTF-16 when its length is negative.
    let len = i32_at(0)?;
    let mut pos = 4 + if len < 0 { 2 * len.unsigned_abs() as usize } else { len as usize };
    let dirs = usize::try_from(i32_at(pos)?).map_err(|_| bad())?;
    pos += 4 + 16 * dirs;
    let files = usize::try_from(i32_at(pos)?).map_err(|_| bad())?;
    pos += 4;
    if index.len() < pos + 12 * files {
        return Err(bad());
    }
    let mut out = index.to_vec();
    for f in 0..files {
        let at = pos + 12 * f + 8;
        let old = u32::from_le_bytes(out[at..at + 4].try_into().unwrap());
        if old == 0xFFFF_FFFF {
            continue;
        }
        let new = slot_of_old.get(old as usize).ok_or_else(bad)?;
        out[at..at + 4].copy_from_slice(&new.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> Toc {
        Toc {
            version: 8,
            reserved0: [0; 3],
            header_size: 144,
            block_entry_size: 12,
            method_name_length: 32,
            compression_block_size: 65536,
            partition_count: 1,
            container_id: 0,
            encryption_guid: [0; 16],
            flags: crate::FLAG_INDEXED,
            reserved1: [0; 3],
            perfect_hash_seed_count: 0,
            partition_size: u64::MAX,
            chunks_without_perfect_hash: 0,
            header_tail: vec![0; 44],
            chunk_ids: Vec::new(),
            chunk_offsets: Vec::new(),
            perfect_hash: Vec::new(),
            blocks: Vec::new(),
            methods: Vec::new(),
            signature: Vec::new(),
            directory_index: Vec::new(),
            chunk_meta: Vec::new(),
            trailing: Vec::new(),
        }
    }

    fn id(n: u64) -> ChunkId {
        ChunkId {
            id: n,
            index: 0,
            pad: 0,
            kind: 2,
        }
    }

    #[test]
    fn the_index_it_writes_parses_back() {
        let built = build(
            &template(),
            0x1234,
            &[Entry {
                id: id(7),
                data: vec![0xAB; 100],
                meta: vec![0; 24],
            }],
        );
        let toc = Toc::parse(&built.utoc).expect("must parse");
        assert_eq!(toc.chunk_ids.len(), 1);
        assert_eq!(toc.chunk_ids[0], id(7));
        assert_eq!(toc.chunk_offsets[0].length, 100);
        assert_eq!(toc.container_id, 0x1234);
        assert_eq!(toc.blocks.len(), 1);
        assert_eq!(toc.blocks[0].uncompressed_size, 100);
        assert_eq!(toc.blocks[0].method_index, 0);
    }

    #[test]
    fn a_nested_directory_index_parses_back_to_its_paths() {
        let files = vec![
            (
                "Tags/objects/weapons/rifle/ar-weapon.uasset".to_string(),
                1u32,
            ),
            ("Tags/objects/weapons/rifle/ar-weapon.ubulk".to_string(), 2),
            (
                "Tags/objects/weapons/rifle/projectiles/ar_bullet-projectile.uasset".to_string(),
                3,
            ),
            (
                "Tags/objects/weapons/rifle/projectiles/ar_bullet-projectile.ubulk".to_string(),
                4,
            ),
            (
                "Tags/levels/a30/_Generated_/lz-scenario_structure_lighting_info.uasset"
                    .to_string(),
                5,
            ),
            ("root.bin".to_string(), 6),
        ];
        let blob = directory_index("../../../Meteorite/Content/", &files);
        let (mount, map) = crate::parse_directory_index(&blob).expect("parses");
        assert_eq!(mount, "../../../Meteorite/Content/");
        assert_eq!(map.len(), files.len());
        for (path, chunk) in &files {
            assert_eq!(map.get(path).copied(), Some(*chunk as usize), "{path}");
        }
        // Shared directories are one entry each: root, Tags, objects, weapons,
        // rifle, projectiles, levels, a30, _Generated_.
        let mount_len = 4 + "../../../Meteorite/Content/".len() + 1;
        let dir_count = i32::from_le_bytes(blob[mount_len..mount_len + 4].try_into().unwrap());
        assert_eq!(dir_count, 9);
    }

    #[test]
    fn a_flat_directory_index_is_the_old_shape() {
        let files = vec![("a.uasset".to_string(), 1u32), ("a.ubulk".to_string(), 2)];
        let blob = directory_index("../../../Meteorite/Content/Tags/x/", &files);
        let (_, map) = crate::parse_directory_index(&blob).unwrap();
        assert_eq!(map.get("a.uasset"), Some(&1));
        assert_eq!(map.get("a.ubulk"), Some(&2));
        // One root directory, two files, two strings.
        let mount_len = 4 + "../../../Meteorite/Content/Tags/x/".len() + 1;
        assert_eq!(
            i32::from_le_bytes(blob[mount_len..mount_len + 4].try_into().unwrap()),
            1
        );
    }

    #[test]
    fn public_container_keeps_the_original_game_data() {
        let built = build(
            &template(),
            42,
            &[Entry {
                id: id(1),
                data: vec![71; 81920],
                meta: vec![0; 24],
            }],
        );
        let check = crate::share::inspectable;
        let size = built.ucas.len();
        assert!(check(&built.utoc, &built.ucas, size).unwrap().is_none());
        assert!(check(&built.utoc, &built.ucas, size - 1).is_err());
        assert!(check(&built.utoc, &built.ucas[..size - 1], size).is_err());

        let mut toc = Toc::parse(&built.utoc).unwrap();
        toc.flags |= crate::FLAG_COMPRESSED;
        toc.methods.push("Oodle".into());
        let raw = check(&toc.write(), &built.ucas, size).unwrap().unwrap();
        assert_eq!(raw.ucas, built.ucas);
        assert!(check(&raw.utoc, &raw.ucas, size).unwrap().is_none());
        let result = Toc::parse(&raw.utoc).unwrap();
        assert_eq!(result.chunk_ids, toc.chunk_ids);
        assert_eq!(result.flags, crate::FLAG_INDEXED);
        assert!(result.methods.is_empty());

        toc.blocks[0].method_index = 2;
        assert!(check(&toc.write(), &built.ucas, size).is_err());
        let mut invalid = built.utoc;
        invalid[36..44].fill(255);
        assert!(check(&invalid, &built.ucas, size).is_err());
    }

    #[test]
    fn block_data_is_sixteen_byte_aligned() {
        // The reader reads each block padded up to 16 bytes, so the padding has
        // to exist or the last block runs off the end of the file.
        let built = build(
            &template(),
            0,
            &[Entry {
                id: id(1),
                data: vec![1u8; 100],
                meta: vec![0; 24],
            }],
        );
        assert_eq!(built.ucas.len(), 112, "100 bytes padded to a 16-byte bound");
        assert_eq!(&built.ucas[..100], &[1u8; 100]);
        assert!(built.ucas[100..].iter().all(|b| *b == 0));
    }

    #[test]
    fn a_chunk_larger_than_one_block_splits() {
        let mut t = template();
        t.compression_block_size = 64;
        let built = build(
            &t,
            0,
            &[Entry {
                id: id(1),
                data: vec![9u8; 200],
                meta: vec![0; 24],
            }],
        );
        let toc = Toc::parse(&built.utoc).unwrap();
        assert_eq!(toc.blocks.len(), 4, "200 bytes over 64-byte blocks");
        assert_eq!(toc.blocks[3].uncompressed_size, 8);
        assert_eq!(toc.chunk_offsets[0].length, 200);
    }

    #[test]
    fn each_chunk_starts_on_a_block_boundary() {
        let mut t = template();
        t.compression_block_size = 64;
        let built = build(
            &t,
            0,
            &[
                Entry {
                    id: id(1),
                    data: vec![1u8; 10],
                    meta: vec![0; 24],
                },
                Entry {
                    id: id(2),
                    data: vec![2u8; 10],
                    meta: vec![0; 24],
                },
            ],
        );
        let toc = Toc::parse(&built.utoc).unwrap();
        // The reader finds a chunk's blocks by dividing its offset by the block
        // size, so a chunk starting mid-block would read the wrong data. The
        // perfect hash decides which chunk sits at which slot, so assert on
        // the set of offsets rather than their order.
        let mut offsets: Vec<u64> = toc.chunk_offsets.iter().map(|o| o.offset).collect();
        offsets.sort_unstable();
        assert_eq!(offsets, vec![0, 64]);
    }

    /// Read a chunk's bytes back out of a built container, resolving it the
    /// way the engine would.
    fn read_back(toc: &Toc, ucas: &[u8], cid: ChunkId) -> Option<Vec<u8>> {
        let slot = toc.find_chunk(&cid)?;
        assert_eq!(
            toc.chunk_ids[slot], cid,
            "slot must hold the chunk asked for"
        );
        let off = toc.chunk_offsets[slot];
        let bs = toc.compression_block_size as usize;
        let mut out = Vec::new();
        let mut block = off.offset as usize / bs;
        let mut remaining = off.length as usize;
        while remaining > 0 {
            let b = &toc.blocks[block];
            let take = remaining.min(b.uncompressed_size as usize);
            out.extend_from_slice(&ucas[b.offset as usize..b.offset as usize + take]);
            remaining -= take;
            block += 1;
        }
        Some(out)
    }

    #[test]
    fn a_single_chunk_container_matches_the_shipped_shape() {
        // pakchunk1-Windows carries exactly this: one seed, and it is -1.
        let built = build(
            &template(),
            0,
            &[Entry {
                id: id(7),
                data: vec![3u8; 8],
                meta: vec![0; 24],
            }],
        );
        let toc = Toc::parse(&built.utoc).unwrap();
        assert_eq!(toc.perfect_hash_seed_count, 1);
        assert_eq!(toc.perfect_hash_seeds(), vec![-1]);
        assert_eq!(toc.chunks_without_perfect_hash, 0);
        assert_eq!(toc.find_chunk(&id(7)), Some(0));
    }

    #[test]
    fn every_chunk_in_a_multi_chunk_container_resolves() {
        // The old writer emitted seeds the reader's hash never selects, so a
        // multi-chunk container silently exposed one chunk. Resolve every
        // chunk through the reader's own algorithm and check its bytes.
        let mut t = template();
        t.compression_block_size = 64;

        // Powers of two are in here on purpose: the rehash modulo degenerates
        // there, and 2 and 4 are the sizes an ordinary mod actually has.
        for n in [2usize, 3, 4, 7, 8, 16, 25, 32, 200] {
            let entries: Vec<Entry> = (0..n)
                .map(|i| Entry {
                    // Vary every field that feeds the hash, and size chunks
                    // across block boundaries.
                    id: ChunkId {
                        id: 0x1000 + 37 * i as u64,
                        index: (i % 5) as u16,
                        pad: 0,
                        kind: if i % 3 == 0 { 1 } else { 2 },
                    },
                    data: vec![i as u8; 40 + (i % 4) * 64],
                    meta: vec![0; 24],
                })
                .collect();

            let built = build(&t, 0xC0FFEE, &entries);
            let toc = Toc::parse(&built.utoc).unwrap();
            assert_eq!(toc.chunk_ids.len(), n);
            // The table starts at the engine's half-count and only grows when
            // a size cannot place every chunk.
            assert!(toc.perfect_hash_seed_count as usize >= (n / 2).max(1));
            assert_eq!(
                toc.chunks_without_perfect_hash, 0,
                "distinct IDs must all get a hash slot at n = {n}; the overflow \
                 list is not read by the game"
            );

            for e in &entries {
                toc.find_chunk_by_hash(&e.id)
                    .unwrap_or_else(|| panic!("chunk {:?} of {n} must resolve by hash", e.id));
                let data = read_back(&toc, &built.ucas, e.id)
                    .unwrap_or_else(|| panic!("chunk {:?} of {n} must resolve", e.id));
                assert_eq!(data, e.data, "chunk {:?} of {n} must round-trip", e.id);
            }
        }
    }

    #[test]
    fn the_four_tag_mod_that_spilled_every_chunk_now_places_them() {
        // Real IDs, from a mod editing the spartans biped, both fall-damage
        // effects and globals. At four entries every one of them landed in the
        // overflow list and none resolved, so the game read no edit at all and
        // the mod appeared to do nothing.
        //
        // These four are also a genuine worst case: they pair up under the
        // mod-2 invariant the rehash cannot see past, two to each value.
        let entries: Vec<Entry> = [
            0x8da5_079f_be94_7049u64,
            0x98d9_2e76_d077_0f80,
            0xe4f5_53b7_d393_5d5c,
            0x78be_a50c_1f97_0461,
        ]
        .iter()
        .map(|&pkg| Entry {
            id: ChunkId {
                id: pkg,
                index: 0,
                pad: 0,
                kind: 2,
            },
            data: vec![0xAB; 32],
            meta: vec![0; 24],
        })
        .collect();

        let built = build(&template(), 0, &entries);
        let toc = Toc::parse(&built.utoc).unwrap();
        assert_eq!(
            toc.chunks_without_perfect_hash, 0,
            "every chunk must get a hash slot"
        );
        for e in &entries {
            assert!(
                toc.find_chunk_by_hash(&e.id).is_some(),
                "chunk {:?} must resolve without the overflow scan",
                e.id
            );
        }
    }

    #[test]
    fn metadata_records_follow_their_chunks_through_the_permutation() {
        // Meta is computed from each chunk's data (BLAKE3-160 + flags), so
        // distinct data makes each record recognisable.
        let entries: Vec<Entry> = (0..8u8)
            .map(|i| Entry {
                id: id(100 + i as u64),
                data: vec![i; 4],
                meta: Vec::new(),
            })
            .collect();
        let built = build(&template(), 0, &entries);
        let toc = Toc::parse(&built.utoc).unwrap();
        for e in &entries {
            let slot = toc.find_chunk(&e.id).expect("resolves");
            let mut want = [0u8; crate::toc::CHUNK_META];
            want[..20].copy_from_slice(&blake3::hash(&e.data).as_bytes()[..20]);
            assert_eq!(
                toc.meta(slot).unwrap(),
                &want[..],
                "meta must be the chunk's own hash, at the chunk's slot"
            );
        }
    }

    #[test]
    fn duplicate_ids_fall_back_to_the_overflow_list() {
        // Two entries with the same ID can never both get a perfect-hash
        // slot. They must not wedge the seed search; they land in the
        // overflow list and the scan finds the first.
        let built = build(
            &template(),
            0,
            &[
                Entry {
                    id: id(5),
                    data: vec![1; 4],
                    meta: vec![0; 24],
                },
                Entry {
                    id: id(5),
                    data: vec![2; 4],
                    meta: vec![0; 24],
                },
            ],
        );
        let toc = Toc::parse(&built.utoc).unwrap();
        assert_eq!(toc.chunks_without_perfect_hash, 2);
        let slot = toc.find_chunk(&id(5)).expect("still findable");
        assert_eq!(toc.chunk_ids[slot], id(5));
    }

    /// The chunk slot each file in a directory index points at, by file name.
    fn file_slots(index: &[u8]) -> Vec<(String, u32)> {
        let i32_at = |p: usize| i32::from_le_bytes(index[p..p + 4].try_into().unwrap()) as usize;
        let mut pos = 4 + i32_at(0);
        pos += 4 + 16 * i32_at(pos);
        let files = i32_at(pos);
        let entries = pos + 4;
        pos = entries + 12 * files;
        let mut strings = Vec::new();
        let count = i32_at(pos);
        pos += 4;
        for _ in 0..count {
            let len = i32_at(pos);
            strings.push(String::from_utf8(index[pos + 4..pos + 4 + len - 1].to_vec()).unwrap());
            pos += 4 + len;
        }
        (0..files)
            .map(|f| {
                let at = entries + 12 * f;
                let name = u32::from_le_bytes(index[at..at + 4].try_into().unwrap());
                let slot = u32::from_le_bytes(index[at + 8..at + 12].try_into().unwrap());
                (strings[name as usize].clone(), slot)
            })
            .collect()
    }

    #[test]
    fn a_rekeyed_chunk_keeps_its_data_and_its_file_name() {
        let entries: Vec<Entry> = (0..40u64)
            .map(|i| Entry {
                id: id(i + 1),
                data: vec![i as u8; 64 + i as usize],
                meta: vec![0; 24],
            })
            .collect();
        let names: Vec<(String, usize)> = (0..40).map(|i| (format!("f{i}.uasset"), i)).collect();
        let built = build_indexed(&template(), 9, &entries, Some(("../../../X/", &names)));
        let before = Toc::parse(&built.utoc).unwrap();
        let mut toc = before.clone();

        rekey(&mut toc, &[(id(7), id(7000)), (id(30), id(30000))]).unwrap();
        let toc = Toc::parse(&toc.write()).expect("still parses");

        assert_eq!(toc.blocks, before.blocks, "the data file is not touched");
        assert!(toc.find_chunk_by_hash(&id(7)).is_none());
        let slots = file_slots(&toc.directory_index);
        for (i, e) in entries.iter().enumerate() {
            let now = match i + 1 {
                7 => id(7000),
                30 => id(30000),
                _ => e.id,
            };
            let slot = toc.find_chunk_by_hash(&now).expect("resolves by hash");
            let was = before.find_chunk_by_hash(&e.id).unwrap();
            assert_eq!(toc.chunk_offsets[slot], before.chunk_offsets[was]);
            assert_eq!(toc.meta(slot), before.meta(was));
            let (_, named) = slots.iter().find(|(n, _)| *n == format!("f{i}.uasset")).unwrap();
            assert_eq!(*named as usize, slot, "f{i} still names its chunk");
        }
    }

    #[test]
    fn rekey_refuses_an_id_the_container_already_has() {
        let entries: Vec<Entry> = (1..4u64)
            .map(|i| Entry { id: id(i), data: vec![0; 8], meta: vec![0; 24] })
            .collect();
        let mut toc = Toc::parse(&build(&template(), 0, &entries).utoc).unwrap();
        let before = toc.write();
        assert!(rekey(&mut toc, &[(id(1), id(2))]).is_err());
        assert!(rekey(&mut toc, &[(id(9), id(10))]).is_err());
        assert_eq!(toc.write(), before, "a refused rekey changes nothing");
    }
}
