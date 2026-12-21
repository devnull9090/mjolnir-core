//! Prepare unsigned CU containers for inspection before ZIP compression and signing.
//! Block numbers and decompressed contents are unchanged, so the chunk directory,
//! hashes, perfect hash slots and virtual offsets remain valid.

use crate::{
    pack::Container, toc::Toc, FLAG_COMPRESSED, FLAG_INDEXED, TOC_MAGIC,
    VER_REPLACE_CHUNK_HASH_WITH_IO_HASH,
};

const BAD: &str = "Cannot inspect this IoStore container. Rebuild it as an unsigned PC mod.";
const LIMIT: &str = "The unpacked content exceeds the Hub size limit.";

/// Return a replacement only for containers with internal compression.
pub fn inspectable(utoc: &[u8], ucas: &[u8], budget: usize) -> Result<Option<Container>, String> {
    if utoc.len() < 144
        || !utoc.starts_with(TOC_MAGIC)
        || utoc[16] != VER_REPLACE_CHUNK_HASH_WITH_IO_HASH
        || utoc[80] & !(FLAG_INDEXED | FLAG_COMPRESSED) != 0
        || utoc[64..80].iter().any(|&b| b != 0)
    {
        return Err(BAD.into());
    }
    let word = |at: usize| u32::from_le_bytes(utoc[at..at + 4].try_into().unwrap()) as u64;
    // Bound the table dimensions before multiplying values from the file.
    if word(36) > 255 || (word(36) > 0 && !(1..=64).contains(&word(40))) {
        return Err(BAD.into());
    }
    let minimum = word(20)
        + word(24) * 46
        + word(28) * 12
        + word(36) * word(40)
        + word(48)
        + (word(84) + word(96)) * 4;
    if word(20) < 144
        || word(24) == 0
        || word(28) == 0
        || word(32) != 12
        || !(1..=1_048_576).contains(&word(44))
        || word(52) != 1
        || minimum > utoc.len() as u64
    {
        return Err(BAD.into());
    }
    let mut toc = Toc::parse(utoc).map_err(|_| BAD)?;
    let mut size = 0usize;
    for block in &toc.blocks {
        if block.compressed_size == 0
            || block.uncompressed_size == 0
            || block.uncompressed_size > toc.compression_block_size
            || block.offset + u64::from(block.compressed_size) > ucas.len() as u64
            || usize::from(block.method_index) > toc.methods.len()
            || (block.method_index == 0 && block.uncompressed_size != block.compressed_size)
        {
            return Err(BAD.into());
        }
        size = size
            .checked_add((block.uncompressed_size as usize).next_multiple_of(16))
            .ok_or(LIMIT)?;
        if size > budget {
            return Err(LIMIT.into());
        }
    }
    if toc.methods.is_empty() && toc.flags & FLAG_COMPRESSED == 0 {
        return Ok(None);
    }

    let mut bytes = Vec::with_capacity(size);
    for block in &mut toc.blocks {
        let n = block.uncompressed_size as usize;
        let start = block.offset as usize;
        let src = &ucas[start..start + block.compressed_size as usize];
        block.offset = bytes.len() as u64;
        if block.method_index == 0 {
            bytes.extend_from_slice(src);
        } else {
            // No dynamic decoder search paths. Only the bundled decoder is used.
            let method = &toc.methods[usize::from(block.method_index) - 1];
            if !method.eq_ignore_ascii_case("oodle") {
                return Err(BAD.into());
            }
            let decoded = std::panic::catch_unwind(|| crate::oodle::decompress(src, n, &[]))
                .map_err(|_| BAD)?
                .map_err(|_| BAD)?;
            if decoded.len() != n {
                return Err(BAD.into());
            }
            bytes.extend_from_slice(&decoded);
        }
        bytes.resize(bytes.len().next_multiple_of(16), 0);
        block.compressed_size = block.uncompressed_size;
        block.method_index = 0;
    }
    toc.flags &= !FLAG_COMPRESSED;
    toc.methods.clear();
    for meta in toc.chunk_meta.chunks_exact_mut(crate::toc::CHUNK_META) {
        meta[20] &= !1;
    }
    Ok(Some(Container {
        utoc: toc.write(),
        ucas: bytes,
    }))
}
