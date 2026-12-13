//! Hub Theater Saved Film replay downloader & SavedFilms installer
//! (`mjolnir://replay/<id>`).
//!
//! Enforces strict SHA-256 verification against the Hub metadata, caps
//! compressed downloads at `24 MiB` and gunzipped `.film` output at `256 MiB`
//! (preventing zip bombs), validates film filenames without path separators,
//! and writes `<film_name>` + `<film_name>.bookmarks.json` atomically.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hub;

pub const MAX_COMPRESSED_REPLAY_BYTES: u64 = 24 * 1024 * 1024;
pub const MAX_DECOMPRESSED_REPLAY_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ReplayBookmark {
    pub t_ms: u64,
    pub tick: u64,
    pub kind: String,
    pub label: String,
    pub player_index: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HubReplayMeta {
    pub id: String,
    pub host_match_id: String,
    pub film_name: String,
    pub encoding: String,
    pub raw_bytes: u64,
    pub compressed_bytes: u64,
    pub sha256: String,
    pub duration_ms: u64,
    pub tick_count: u64,
    pub tick_rate: u32,
    pub auto_uploaded: bool,
    pub downloads: u64,
    pub bookmarks: Vec<ReplayBookmark>,
    pub download_url: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstalledReplayResult {
    pub id: String,
    pub film_name: String,
    pub film_path: String,
    pub bookmarks_path: String,
    pub bytes: u64,
    pub bookmark_count: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct LocalReplayEntry {
    pub film_name: String,
    pub path: String,
    pub bytes: u64,
    pub has_bookmarks: bool,
    pub map_code: Option<String>,
    pub game_type: Option<String>,
    pub duration_ms: Option<u64>,
    pub tick_count: Option<u64>,
    pub recorded_label: Option<String>,
    pub uploaded_url: Option<String>,
    pub bookmark_count: usize,
}

#[derive(Default)]
pub struct FilmHeaderMeta {
    map_code: Option<String>,
    game_type: Option<String>,
    duration_ms: Option<u64>,
    tick_count: Option<u64>,
    recorded_label: Option<String>,
}

fn read_le_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let b = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_le_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let b = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_le_i32(bytes: &[u8], off: usize) -> Option<i32> {
    let b = bytes.get(off..off + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn parse_utf16le_z(bytes: &[u8], off: usize, max_units: usize) -> Option<String> {
    let mut units = Vec::with_capacity(max_units);
    for idx in 0..max_units {
        let Some(u) = read_le_u16(bytes, off + idx * 2) else {
            break;
        };
        if u == 0 {
            break;
        }
        units.push(u);
    }
    if units.is_empty() {
        return None;
    }
    let s = String::from_utf16_lossy(&units);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn parse_film_header_meta(bytes: &[u8]) -> FilmHeaderMeta {
    const BLF_HEADER_READ_BYTES: usize = 0x2000;
    const OFF_CHDR_DESC_UTF16: usize = 0x01c0;
    const OFF_FLMH_TICKS: usize = 0x045c;
    const OFF_GAME_OPTIONS: usize = 0x08e8;
    const OFF_TICK_RATE: usize = OFF_GAME_OPTIONS + 0x06;
    const OFF_SCENARIO_PATH: usize = OFF_GAME_OPTIONS + 0x44;
    const OFF_ENGINE_INDEX: usize = OFF_GAME_OPTIONS + 0x15e0;

    let _ = BLF_HEADER_READ_BYTES;
    if bytes.get(0..4) != Some(b"_blf") || bytes.len() < OFF_ENGINE_INDEX + 4 {
        return FilmHeaderMeta::default();
    }

    let raw_ticks = read_le_i32(bytes, OFF_FLMH_TICKS).unwrap_or(0);
    let tick_count = if raw_ticks > 0 { Some(raw_ticks as u64) } else { None };
    let tick_rate = read_le_u16(bytes, OFF_TICK_RATE).filter(|&r| r > 0).unwrap_or(60) as u64;
    let duration_ms = tick_count.map(|t| (t * 1000) / tick_rate);

    let recorded_label = parse_utf16le_z(bytes, OFF_CHDR_DESC_UTF16, 128).and_then(|s| {
        let cleaned = if let Some(rest) = s.strip_prefix("on ") {
            rest.split_once(',').map(|(_, tail)| tail.trim()).unwrap_or(&s)
        } else {
            s.as_str()
        };
        if cleaned.is_empty() { None } else { Some(cleaned.to_string()) }
    });

    let map_code = bytes.get(OFF_SCENARIO_PATH..OFF_SCENARIO_PATH + 256).and_then(|slice| {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        let raw = std::str::from_utf8(&slice[..end]).ok()?.trim();
        let leaf = raw.rsplit(['\\', '/']).next()?.trim();
        if leaf.is_empty() {
            None
        } else {
            Some(leaf.to_ascii_uppercase())
        }
    });

    let game_type = match read_le_u32(bytes, OFF_ENGINE_INDEX) {
        Some(1) => Some("Campaign".to_string()),
        Some(2) => Some("Multiplayer".to_string()),
        Some(3) => Some("Forge".to_string()),
        _ => None,
    };

    FilmHeaderMeta {
        map_code,
        game_type,
        duration_ms,
        tick_count,
        recorded_label,
    }
}

fn read_film_header_meta(path: &Path) -> FilmHeaderMeta {
    let Ok(mut f) = fs::File::open(path) else {
        return FilmHeaderMeta::default();
    };
    let mut buf = [0u8; 0x2000];
    let mut filled = 0;
    while filled < buf.len() {
        match f.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return FilmHeaderMeta::default(),
        }
    }
    parse_film_header_meta(&buf[..filled])
}

fn read_uploaded_url(dir: &Path, film_name: &str) -> Option<String> {
    let raw = fs::read_to_string(dir.join(format!("{film_name}.uploaded.json"))).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let url = v
        .get("url")
        .or_else(|| v.get("replay_url"))?
        .as_str()?
        .trim();
    if url.starts_with("https://") {
        Some(url.to_string())
    } else {
        None
    }
}

fn read_bookmark_count(bm_path: &Path) -> usize {
    let Ok(raw) = fs::read_to_string(bm_path) else {
        return 0;
    };
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.as_array().map(|a| a.len()))
        .unwrap_or(0)
}

pub fn validate_replay_id(id: &str) -> Result<&str, String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("Invalid replay identifier".to_string());
    }
    Ok(id)
}

pub fn validate_film_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 120
        || trimmed == "."
        || trimmed == ".."
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
    {
        return Err("Invalid replay filename".to_string());
    }
    let clean = trimmed.strip_suffix(".gz").unwrap_or(trimmed);
    if clean.is_empty() || clean == "." || clean == ".." {
        return Err("Invalid replay filename".to_string());
    }
    Ok(if clean.ends_with(".film") {
        clean.to_string()
    } else {
        format!("{clean}.film")
    })
}

pub fn saved_films_dir() -> Result<PathBuf, String> {
    let base = dirs::data_local_dir().ok_or_else(|| "Could not resolve %LOCALAPPDATA%".to_string())?;
    Ok(base.join("Meteorite").join("Saved").join("BlamData").join("autosave"))
}

pub fn legacy_saved_films_dir() -> Result<PathBuf, String> {
    let base = dirs::data_local_dir().ok_or_else(|| "Could not resolve %LOCALAPPDATA%".to_string())?;
    Ok(base.join("HaloCampaignEvolved").join("Saved").join("SavedFilms"))
}

fn theater_native_dir() -> Option<PathBuf> {
    let (root, _) = crate::find_game_install()?;
    let p = root
        .join("Meteorite")
        .join("Binaries")
        .join("Win64")
        .join("ue4ss")
        .join("Mods")
        .join("MJOLNIRTheater")
        .join("native");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Failed writing {}: {e}", tmp.display()))?;
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| format!("Failed finalizing {}: {e}", dest.display()))?;
    Ok(())
}

/// Verifies SHA-256 + bounded gunzip cap and installs `<film_name>` & `.bookmarks.json` into `films_dir`.
pub fn install_replay_bytes(
    films_dir: &Path,
    meta: &HubReplayMeta,
    payload: &[u8],
    notify_native_dir: Option<&Path>,
) -> Result<InstalledReplayResult, String> {
    validate_replay_id(&meta.id)?;
    let film_name = validate_film_name(&meta.film_name)?;
    if payload.is_empty() || (payload.len() as u64) > MAX_COMPRESSED_REPLAY_BYTES {
        return Err("Downloaded replay exceeds size limits".to_string());
    }

    let actual_sha = hex::encode(Sha256::digest(payload));
    if !actual_sha.eq_ignore_ascii_case(&meta.sha256) {
        return Err(format!(
            "Replay SHA-256 mismatch (expected {}, got {actual_sha})",
            meta.sha256
        ));
    }

    let raw_bytes: Vec<u8> = if meta.encoding == "gzip" {
        let mut decoder = GzDecoder::new(payload).take(MAX_DECOMPRESSED_REPLAY_BYTES + 1);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("Failed decompressing gzip replay: {e}"))?;
        if (out.len() as u64) > MAX_DECOMPRESSED_REPLAY_BYTES {
            return Err("Decompressed replay exceeds 256 MiB safety limit".to_string());
        }
        out
    } else {
        payload.to_vec()
    };

    let film_path = films_dir.join(&film_name);
    write_atomic(&film_path, &raw_bytes)?;

    let bm_path = films_dir.join(format!("{film_name}.bookmarks.json"));
    let bm_json = serde_json::to_vec_pretty(&meta.bookmarks)
        .map_err(|e| format!("Failed serializing bookmarks: {e}"))?;
    write_atomic(&bm_path, &bm_json)?;

    if let Some(native_dir) = notify_native_dir {
        let _ = write_atomic(
            &native_dir.join("last_film.txt"),
            format!("{}\n", film_path.display()).as_bytes(),
        );
    }

    Ok(InstalledReplayResult {
        id: meta.id.clone(),
        film_name,
        film_path: film_path.display().to_string(),
        bookmarks_path: bm_path.display().to_string(),
        bytes: raw_bytes.len() as u64,
        bookmark_count: meta.bookmarks.len(),
    })
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

#[tauri::command]
pub fn fetch_hub_replay(id: String) -> Result<HubReplayMeta, String> {
    let id = validate_replay_id(&id)?;
    let url = format!("{}/matches/replays/{id}", hub::hub_api());
    let resp = http_client()?
        .get(&url)
        .send()
        .map_err(|e| format!("Failed reaching Hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Replay {id} unavailable (HTTP {})", resp.status().as_u16()));
    }
    resp.json::<HubReplayMeta>()
        .map_err(|e| format!("Invalid replay metadata: {e}"))
}

#[tauri::command]
pub fn install_hub_replay(id: String) -> Result<InstalledReplayResult, String> {
    let meta = fetch_hub_replay(id)?;
    if meta.compressed_bytes > MAX_COMPRESSED_REPLAY_BYTES {
        return Err("Replay exceeds 24 MiB ceiling".to_string());
    }
    let dl_url = format!("{}/matches/replays/{}/download", hub::hub_api(), meta.id);
    let resp = http_client()?
        .get(&dl_url)
        .send()
        .map_err(|e| format!("Failed downloading replay: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed (HTTP {})", resp.status().as_u16()));
    }
    let mut payload = Vec::new();
    resp.take(MAX_COMPRESSED_REPLAY_BYTES + 1)
        .read_to_end(&mut payload)
        .map_err(|e| format!("Failed reading replay download: {e}"))?;
    let films = saved_films_dir()?;
    let native = theater_native_dir();
    install_replay_bytes(&films, &meta, &payload, native.as_deref())
}

fn is_strict_film_name(name: &str) -> bool {
    name.len() > 5 && name[name.len() - 5..].eq_ignore_ascii_case(".film")
}

pub fn list_replays_in_dirs(dirs: &[PathBuf]) -> Result<Vec<LocalReplayEntry>, String> {
    let mut seen = HashSet::new();
    let mut items: Vec<(SystemTime, LocalReplayEntry)> = Vec::new();
    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        let entries = fs::read_dir(dir).map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                continue;
            };
            if !is_strict_film_name(&name) {
                continue;
            }
            let key = name.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let meta = entry.metadata().ok();
            let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let bm_path = dir.join(format!("{name}.bookmarks.json"));
            let has_bookmarks = bm_path.exists();
            let bookmark_count = if has_bookmarks { read_bookmark_count(&bm_path) } else { 0 };
            let header = read_film_header_meta(&p);
            let uploaded_url = read_uploaded_url(dir, &name);
            items.push((
                modified,
                LocalReplayEntry {
                    film_name: name,
                    path: p.display().to_string(),
                    bytes,
                    has_bookmarks,
                    map_code: header.map_code,
                    game_type: header.game_type,
                    duration_ms: header.duration_ms,
                    tick_count: header.tick_count,
                    recorded_label: header.recorded_label,
                    uploaded_url,
                    bookmark_count,
                },
            ));
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.film_name.cmp(&b.1.film_name)));
    Ok(items.into_iter().map(|(_, entry)| entry).collect())
}

#[tauri::command]
pub fn list_local_replays() -> Result<Vec<LocalReplayEntry>, String> {
    list_replays_in_dirs(&[saved_films_dir()?, legacy_saved_films_dir()?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn sample_meta(id: &str, name: &str, raw: &[u8], gz: &[u8]) -> HubReplayMeta {
        HubReplayMeta {
            id: id.to_string(),
            host_match_id: "a1b2c3d4e5f60708".to_string(),
            film_name: name.to_string(),
            encoding: "gzip".to_string(),
            raw_bytes: raw.len() as u64,
            compressed_bytes: gz.len() as u64,
            sha256: hex::encode(Sha256::digest(gz)),
            duration_ms: 185_000,
            tick_count: 11_100,
            tick_rate: 60,
            auto_uploaded: true,
            downloads: 3,
            bookmarks: vec![ReplayBookmark {
                t_ms: 42_500,
                tick: 2550,
                kind: "medal".to_string(),
                label: "Double Kill".to_string(),
                player_index: 0,
            }],
            download_url: format!("/api/v1/matches/replays/{id}/download"),
            created_at: "2026-12-12 00:00:00".to_string(),
        }
    }

    #[test]
    fn validates_ids_and_film_names_against_traversal() {
        assert!(validate_replay_id("abc-123").is_ok());
        assert!(validate_replay_id("../bad").is_err());
        assert_eq!(validate_film_name("match_01.film.gz").unwrap(), "match_01.film");
        assert_eq!(validate_film_name("match_02").unwrap(), "match_02.film");
        assert!(validate_film_name("..").is_err());
        assert!(validate_film_name("../evil.film").is_err());
    }

    #[test]
    fn installs_verified_gzip_replay_and_rejects_bad_hash_or_bomb() {
        let dir = std::env::temp_dir().join(format!("mjolnir-replay-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let raw = vec![0x66u8; 4096];
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&raw).unwrap();
        let gz = enc.finish().unwrap();

        let meta = sample_meta("rep-123", "blood_gulch.film.gz", &raw, &gz);
        let native_dir = dir.join("native");
        fs::create_dir_all(&native_dir).unwrap();

        let res = install_replay_bytes(&dir, &meta, &gz, Some(&native_dir)).unwrap();
        assert_eq!(res.film_name, "blood_gulch.film");
        assert_eq!(fs::read(dir.join("blood_gulch.film")).unwrap(), raw);
        assert!(dir.join("blood_gulch.film.bookmarks.json").exists());
        assert!(native_dir.join("last_film.txt").exists());

        // Corrupted payload must fail SHA-256 check
        let mut bad = gz.clone();
        bad[0] ^= 0xff;
        assert!(install_replay_bytes(&dir, &meta, &bad, None).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_films_across_primary_and_legacy_dirs_with_dedup_and_filtering() {
        let root = std::env::temp_dir().join(format!("mjolnir-replay-list-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let primary = root.join("autosave");
        let legacy = root.join("SavedFilms");
        fs::create_dir_all(&primary).unwrap();
        fs::create_dir_all(&legacy).unwrap();

        fs::write(primary.join("match_a.film"), b"primary-a").unwrap();
        fs::write(primary.join("match_a.film.bookmarks.json"), b"[]").unwrap();
        fs::write(primary.join("in_progress.temp"), b"temp").unwrap();
        fs::write(primary.join("companion.film-unreal"), b"unreal").unwrap();
        fs::write(primary.join(".film"), b"dot").unwrap();

        fs::write(legacy.join("match_a.film"), b"legacy-duplicate").unwrap();
        fs::write(legacy.join("match_b.film"), b"legacy-b").unwrap();

        let entries = list_replays_in_dirs(&[primary.clone(), legacy, root.join("missing")]).unwrap();
        assert_eq!(entries.len(), 2);

        let a = entries.iter().find(|e| e.film_name == "match_a.film").unwrap();
        assert!(a.has_bookmarks);
        assert_eq!(a.bytes, 9);
        assert!(a.path.contains("autosave"));

        let b = entries.iter().find(|e| e.film_name == "match_b.film").unwrap();
        assert!(!b.has_bookmarks);
        assert_eq!(b.bytes, 8);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_blf_header_metadata_and_uploaded_sidecar() {
        let dir = std::env::temp_dir().join(format!("mjolnir-replay-blf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut film = vec![0u8; 0x2000];
        film[0..4].copy_from_slice(b"_blf");
        // UTF-16LE " on bgl, Saturday December 12, 2026" at 0x01c0
        for (idx, ch) in " on bgl, Saturday December 12, 2026".encode_utf16().enumerate() {
            film[0x01c0 + idx * 2..0x01c0 + idx * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        film[0x045c..0x0460].copy_from_slice(&(5400i32).to_le_bytes()); // 90s at 60Hz
        film[0x08e8 + 0x06..0x08e8 + 0x08].copy_from_slice(&(60u16).to_le_bytes());
        let scen = b"levels\\multi\\bgl\\bgl";
        film[0x08e8 + 0x44..0x08e8 + 0x44 + scen.len()].copy_from_slice(scen);
        film[0x08e8 + 0x15e0..0x08e8 + 0x15e4].copy_from_slice(&(2u32).to_le_bytes());

        fs::write(dir.join("saturday.film"), &film).unwrap();
        fs::write(
            dir.join("saturday.film.uploaded.json"),
            br#"{"replay_id":"rep-sat","replay_url":"https://mjolnircore.com/replays/rep-sat"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("saturday.film.bookmarks.json"),
            br#"[{"t_ms":1000,"tick":60,"kind":"kill","label":"First","player_index":0}]"#,
        )
        .unwrap();

        let entries = list_replays_in_dirs(&[dir.clone()]).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.map_code.as_deref(), Some("BGL"));
        assert_eq!(e.game_type.as_deref(), Some("Multiplayer"));
        assert_eq!(e.tick_count, Some(5400));
        assert_eq!(e.duration_ms, Some(90_000));
        assert_eq!(e.recorded_label.as_deref(), Some("Saturday December 12, 2026"));
        assert_eq!(e.uploaded_url.as_deref(), Some("https://mjolnircore.com/replays/rep-sat"));
        assert_eq!(e.bookmark_count, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
