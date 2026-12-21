//! Open either a raw replay or the inner stream of a CU5 recording.
pub(super) use mjolnir_film::{header, packed, unpack};
use std::{fs::File, io::Seek, path::Path};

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
    use std::{fs, io::Read};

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
            assert_eq!(prefix.len(), 128 * 1024);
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
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bad.filmhce");
        let rejects = |bytes: &[u8]| {
            fs::write(&path, bytes).unwrap();
            header(&mut File::open(&path).unwrap()).is_err()
        };
        let header = wrapper
            .windows(8)
            .position(|w| w == b"\xc1\x83\x2a\x9e\x22\x22\x22\x22")
            .unwrap();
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
            assert!(rejects(&wrapper[..end]));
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
            assert!(rejects(&bad), "offset {idx}");
        }
        let mut huge = wrapper;
        huge[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(rejects(&huge));
    }
}
