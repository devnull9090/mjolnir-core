//! CU5 keeps finished films under PersistentDownloadDir/SavedFilms in
//! HceSvFlm envelopes. The inner stream is the same BLF Theater plays.
//! Read a single block to index a film and expand the rest only on demand.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use super::MAX_DECOMPRESSED_REPLAY_BYTES;

const MAGIC: &[u8] = b"HceSvFlm\x01\0\0\0";
const PACKAGE: &[u8] = b"\xc1\x83\x2a\x9e\x22\x22\x22\x22";
const BLOCK: usize = 128 * 1024;
const DIRECTORY_LIMIT: u64 = 64 * 1024;
const BAD: &str = "This CU5 recording is incomplete or uses an unsupported format.";

pub(super) fn packed(name: &str) -> bool {
    name.len() > 8 && name.as_bytes()[name.len() - 8..].eq_ignore_ascii_case(b".filmhce")
}

fn size(buf: &[u8], i: usize) -> Result<usize, String> {
    let value = u64::from_le_bytes(buf.get(i..i + 8).ok_or(BAD)?.try_into().unwrap());
    value.try_into().map_err(|_| BAD.to_owned())
}

struct Table {
    start: u64,
    blocks: Vec<(usize, usize)>,
    length: u64,
}

fn table(buf: &[u8], file_size: u64) -> Result<Table, String> {
    if !buf.starts_with(MAGIC) {
        return Err(BAD.into());
    }
    let length = size(buf, 12)?;
    if length == 0 || length as u64 > MAX_DECOMPRESSED_REPLAY_BYTES {
        return Err("This CU5 recording has an invalid size or exceeds 256 MiB.".into());
    }
    // The UE tagged-property metadata varies with the recorded map.
    let header = buf
        .windows(PACKAGE.len())
        .position(|w| w == PACKAGE)
        .ok_or(BAD)?;
    if header < 20
        || size(buf, header + 8)? != BLOCK
        || buf.get(header + 16) != Some(&2)
        || size(buf, header + 25)? != length
    {
        return Err(BAD.into());
    }
    let count = length.div_ceil(BLOCK);
    let first = header + 33;
    let start = first + count * 16;
    let payload = size(buf, header + 17)?;
    if start > buf.len() || payload.checked_add(start).map(|v| v as u64) != Some(file_size) {
        return Err(BAD.into());
    }
    let mut blocks = Vec::with_capacity(count);
    let mut remaining = payload;
    for idx in 0..count {
        let offset = first + idx * 16;
        let input = size(buf, offset)?;
        let output = size(buf, offset + 8)?;
        if !(1..=BLOCK * 2).contains(&input) || output != (length - idx * BLOCK).min(BLOCK) {
            return Err(BAD.into());
        }
        remaining = remaining.checked_sub(input).ok_or(BAD)?;
        blocks.push((input, output));
    }
    if remaining != 0 {
        return Err(BAD.into());
    }
    Ok(Table {
        start: start as u64,
        blocks,
        length: length as u64,
    })
}

pub(super) fn unpack(
    file: &mut File,
    target: &mut impl Write,
    first_only: bool,
) -> Result<u64, String> {
    let mut buf = Vec::new();
    file.rewind().map_err(|e| e.to_string())?;
    file.take(DIRECTORY_LIMIT)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    let info = table(&buf, file.metadata().map_err(|e| e.to_string())?.len())?;
    file.seek(SeekFrom::Start(info.start))
        .map_err(|e| e.to_string())?;
    for (index, (input, output)) in info.blocks.iter().enumerate() {
        buf.resize(*input, 0);
        file.read_exact(&mut buf).map_err(|_| BAD)?;
        // Empty search roots select the launcher's bundled Rust decoder.
        let decoded =
            std::panic::catch_unwind(|| ue_iostore::oodle::decompress(&buf, *output, &[]))
                .map_err(|_| BAD)?
                .map_err(|_| BAD)?;
        if decoded.len() != *output || (index == 0 && !decoded.starts_with(b"_blf")) {
            return Err(BAD.into());
        }
        target
            .write_all(&decoded)
            .map_err(|e| format!("Could not unpack this recording. {e}"))?;
        if first_only {
            break;
        }
    }
    Ok(info.length)
}

pub(super) fn header(file: &mut File) -> Result<(Vec<u8>, u64), String> {
    let mut data = Vec::new();
    let len = unpack(file, &mut data, true)?;
    Ok((data, len))
}

pub(super) fn reader(mut file: File, path: &Path) -> Result<File, String> {
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(packed)
    {
        return Ok(file);
    }
    let mut tmp = tempfile::tempfile().map_err(|e| format!("Unable to stage the film. {e}"))?;
    unpack(&mut file, &mut tmp, false)?;
    tmp.rewind().map_err(|e| e.to_string())?;
    Ok(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replays::{
        film_dirs_for,
        fixtures::{archive, film},
        library, resolve_profile,
    };
    use std::fs;

    #[test]
    fn decodes_the_first_block_for_listing_and_the_entire_original_on_demand() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path();
        let wrapped = archive(&film(true));
        for folder in ["Saved", "Saved_Solo"] {
            let dir = local
                .join("Meteorite")
                .join(folder)
                .join("PersistentDownloadDir/SavedFilms");
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("recording.filmhce");
            fs::write(&path, &wrapped).unwrap();
            let mut f = File::open(&path).unwrap();
            let (prefix, total) = header(&mut f).unwrap();
            assert_eq!(prefix.len(), BLOCK);
            assert_eq!(total, film(true).len() as u64);
            let mut full = Vec::new();
            reader(f, &path).unwrap().read_to_end(&mut full).unwrap();
            assert_eq!(full, film(true));
            assert_eq!(fs::read(&path).unwrap(), wrapped);
        }
        let rows = library(local, &film_dirs_for(local, false)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].revision, rows[1].revision);
        assert!(rows
            .iter()
            .all(|r| r.map_code.as_deref() == Some("BGL") && r.duration_ms == Some(90000)));
        assert_eq!(resolve_profile(local, "Saved_Solo").unwrap().len(), 1);
    }

    #[test]
    fn rejects_truncated_or_invalid_block_tables_before_allocating() {
        let wrapper = archive(&film(true));
        let header = wrapper.windows(8).position(|w| w == PACKAGE).unwrap();
        for end in [
            0,
            8,
            15,
            20,
            header + 8,
            header + 17,
            header + 56,
            wrapper.len() - 1,
        ] {
            assert!(table(&wrapper[..end], end as u64).is_err());
        }
        for idx in [
            0,
            8,
            12,
            header,
            header + 8,
            header + 16,
            header + 17,
            header + 25,
            header + 33,
            header + 41,
        ] {
            let mut bad = wrapper.clone();
            bad[idx] ^= 0xff;
            assert!(table(&bad, bad.len() as u64).is_err(), "offset {idx}");
        }
        let mut huge = wrapper;
        huge[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(table(&huge, huge.len() as u64).is_err());
    }
}
