//! Local Theater library, reviewed uploads and Hub replay downloads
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

mod archive;
#[cfg(test)]
mod fixtures;
pub mod playback;
pub mod upload;

pub const MAX_COMPRESSED_REPLAY_BYTES: u64 = 24 * 1024 * 1024;
pub use mjolnir_film::MAX_DECOMPRESSED_REPLAY_BYTES;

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
    pub revision: String,
    pub film_path: String,
    pub bookmarks_path: String,
    pub bytes: u64,
    pub bookmark_count: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct LocalReplayEntry {
    pub film_name: String,
    pub revision: String,
    /// An alternate Halo Saved_* directory, never a path supplied by the webview.
    pub profile: Option<String>,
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
    pub modified_at: u64,
    pub upload_issue: Option<String>,
    pub recording_build: Option<FilmBuild>,
    pub play_issue: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilmBuild {
    CU4,
    CU5,
}

impl FilmBuild {
    fn installed() -> Option<Self> {
        let paks = hub::paks_dir().ok()?;
        if hub::is_cu5_or_newer(&paks) || paks.join("pakchunk600-WinGDK.ucas").is_file() {
            Some(Self::CU5)
        } else if paks.join("pakchunk0-Windows.ucas").is_file() {
            Some(Self::CU4)
        } else {
            None
        }
    }

    fn issue(self, installed: Option<Self>) -> Option<String> {
        let game = installed?;
        (self != game).then(|| {
            format!("This {self:?} recording needs a matching game build. You have {game:?}.")
        })
    }
}

#[derive(Default)]
pub struct FilmHeaderMeta {
    build: Option<FilmBuild>,
    map_code: Option<String>,
    game_type: Option<String>,
    duration_ms: Option<u64>,
    tick_count: Option<u64>,
    tick_rate: u32,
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
    if bytes.get(0..4) != Some(b"_blf") || bytes.len() < 0x1ecc {
        return FilmHeaderMeta::default();
    }
    // CU5 shortened the chdr chunk. The old description offset now
    // points into the author chunk, so never decode it as a label.
    let cu5 = bytes.get(0x210..0x214) == Some(b"flmh");
    let (ticks, options, scenario) = if cu5 {
        (0x32c, 0x7b8, 0x7f8)
    } else {
        (0x45c, 0x8e8, 0x92c)
    };
    let tick_count = read_le_i32(bytes, ticks)
        .filter(|t| *t > 0)
        .map(|t| t as u64);
    let tick_rate = read_le_u16(bytes, options + 6)
        .filter(|r| (1..=240).contains(r))
        .unwrap_or(60) as u32;
    let duration_ms = tick_count.map(|t| (t * 1000) / u64::from(tick_rate));

    let recorded_label = if cu5 {
        None
    } else {
        parse_utf16le_z(bytes, 0x1c0, 128)
    }
    .and_then(|s| {
        let cleaned = if let Some(rest) = s.strip_prefix("on ") {
            rest.split_once(',')
                .map(|(_, tail)| tail.trim())
                .unwrap_or(&s)
        } else {
            s.as_str()
        };
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned.to_string())
        }
    });

    let map_code = bytes.get(scenario..scenario + 256).and_then(|slice| {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        let raw = std::str::from_utf8(&slice[..end]).ok()?.trim();
        let leaf = raw.rsplit(['\\', '/']).next()?.trim();
        if leaf.is_empty() {
            None
        } else {
            Some(leaf.to_ascii_uppercase())
        }
    });

    let game_type = if cu5 {
        // Game mode is stored separately from the engine (e.g. Megalo).
        match bytes[options] {
            1 => Some("Campaign"),
            3 => Some("Multiplayer"),
            _ => None,
        }
    } else {
        match read_le_u32(bytes, options + 0x15e0) {
            Some(1) => Some("Forge"),
            Some(2) => Some("Multiplayer"),
            Some(3) => Some("Campaign"),
            Some(4) => Some("Firefight"),
            _ => None,
        }
    }
    .map(str::to_string);

    FilmHeaderMeta {
        build: if cu5 {
            Some(FilmBuild::CU5)
        } else if bytes.get(0x340..0x344) == Some(b"flmh") {
            Some(FilmBuild::CU4)
        } else {
            None
        },
        map_code,
        game_type,
        duration_ms,
        tick_count,
        tick_rate,
        recorded_label,
    }
}

fn read_film_header_meta(path: &Path) -> FilmHeaderMeta {
    let Ok(mut f) = fs::File::open(path) else {
        return FilmHeaderMeta::default();
    };
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(archive::packed)
    {
        return archive::header(&mut f)
            .map(|(data, _)| parse_film_header_meta(&data))
            .unwrap_or_default();
    }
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

fn sidecar(path: &Path) -> Option<serde_json::Value> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 256 * 1024 {
        return None;
    }
    serde_json::from_reader(file.take(256 * 1024)).ok()
}

fn replay_url(api: &str, id: &str) -> String {
    let site = api.trim_end_matches('/').trim_end_matches("/api/v1");
    format!("{site}/replays/{id}")
}

fn read_uploaded_url(dir: &Path, film_name: &str) -> Option<String> {
    let marker = dir.join(format!("{film_name}.uploaded.json"));
    let v = sidecar(&marker)?;
    // Autosave names can be reused by the game. An old link must never
    // hide the Upload action for a newer recording in the same slot.
    if fs::metadata(&marker).ok()?.modified().ok()?
        < fs::metadata(dir.join(film_name)).ok()?.modified().ok()?
    {
        return None;
    }
    let url = v.get("url").or_else(|| v.get("replay_url"))?.as_str()?;
    let id = url.rsplit('/').next()?;
    // A local sidecar is not a trusted source of URLs for the OS opener.
    let expected = replay_url(&hub::hub_api(), validate_replay_id(id).ok()?);
    (url == expected).then_some(expected)
}

pub fn validate_replay_id(id: &str) -> Result<&str, String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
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
    let stem = clean
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit();
    if clean.is_empty() || clean == "." || clean == ".." || device {
        return Err("Invalid replay filename".to_string());
    }
    Ok(if is_strict_film_name(clean) {
        clean.to_string()
    } else {
        format!("{clean}.film")
    })
}

fn theater_native_dir() -> Option<PathBuf> {
    let p = crate::get_bin_dir()?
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
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    use std::io::Write;
    let mut tmp =
        tempfile::NamedTempFile::new_in(dest.parent().ok_or("Missing destination folder")?)
            .map_err(|e| format!("Failed staging {}: {e}", dest.display()))?;
    tmp.write_all(bytes)
        .map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    tmp.persist(dest)
        .map_err(|e| format!("Failed replacing {}: {e}", dest.display()))?;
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
    let mut film_name = validate_film_name(&meta.film_name)?;
    if payload.is_empty() || payload.len() as u64 != meta.compressed_bytes {
        return Err("Downloaded size does not match the recording.".into());
    }
    if meta.compressed_bytes > MAX_COMPRESSED_REPLAY_BYTES
        || meta.raw_bytes > MAX_DECOMPRESSED_REPLAY_BYTES
    {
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
        let mut decoder = GzDecoder::new(payload).take(meta.raw_bytes + 1);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("Failed decompressing gzip replay: {e}"))?;
        if (out.len() as u64) > MAX_DECOMPRESSED_REPLAY_BYTES {
            return Err("Decompressed replay exceeds 256 MiB safety limit".to_string());
        }
        out
    } else if meta.encoding == "raw" {
        payload.to_vec()
    } else {
        return Err("Unsupported replay encoding.".into());
    };

    if raw_bytes.len() as u64 != meta.raw_bytes {
        return Err("Replay size does not match Hub metadata.".into());
    }
    if !raw_bytes.starts_with(b"_blf") {
        return Err("The download is not a Halo saved film.".into());
    }
    // A community download must never replace a local recording or its
    // bookmarks just because both players used the same filename.
    let url = replay_url(&hub::hub_api(), &meta.id);
    let taken = |name: &str| {
        ["", ".bookmarks.json", ".uploaded.json", ".match.json"]
            .iter()
            .any(|ext| fs::symlink_metadata(films_dir.join(format!("{name}{ext}"))).is_ok())
    };
    if taken(&film_name) {
        if read_uploaded_url(films_dir, &film_name).as_deref() == Some(&url) {
            return Err("This recording is already in Theater.".into());
        }
        film_name = format!("replay-{}.film", meta.id);
        if taken(&film_name) {
            return Err("A recording with this name is already in Theater.".into());
        }
    }
    let film_path = films_dir.join(&film_name);
    fs::create_dir_all(films_dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(films_dir).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut temp, &raw_bytes).map_err(|e| e.to_string())?;
    temp.persist_noclobber(&film_path)
        .map_err(|e| format!("Could not save recording. {e}"))?;

    let bm_path = films_dir.join(format!("{film_name}.bookmarks.json"));
    let bm_json = serde_json::to_vec_pretty(&meta.bookmarks)
        .map_err(|e| format!("Failed serializing bookmarks: {e}"))?;
    write_atomic(&bm_path, &bm_json)?;
    let marker = serde_json::json!({ "id": meta.id, "url": url });
    write_atomic(
        &films_dir.join(format!("{film_name}.uploaded.json")),
        marker.to_string().as_bytes(),
    )?;

    if let Some(native_dir) = notify_native_dir {
        let _ = write_atomic(
            &native_dir.join("last_film.txt"),
            format!("{}\n", film_path.display()).as_bytes(),
        );
    }

    Ok(InstalledReplayResult {
        id: meta.id.clone(),
        revision: playback::revision(
            &film_path,
            &film_path.metadata().map_err(|e| e.to_string())?,
        ),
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

fn fetch_metadata(id: String) -> Result<HubReplayMeta, String> {
    let id = validate_replay_id(&id)?;
    let url = format!("{}/matches/replays/{id}", hub::hub_api());
    let resp = http_client()?
        .get(&url)
        .send()
        .map_err(|e| format!("Failed reaching Hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Replay {id} unavailable (HTTP {})",
            resp.status().as_u16()
        ));
    }
    let meta = resp
        .json::<HubReplayMeta>()
        .map_err(|e| format!("Invalid replay metadata: {e}"))?;
    if meta.id != id {
        return Err("The Hub returned a different recording.".into());
    }
    Ok(meta)
}

#[tauri::command]
pub async fn fetch_hub_replay(id: String) -> Result<HubReplayMeta, String> {
    tauri::async_runtime::spawn_blocking(move || fetch_metadata(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_hub_replay(id: String) -> Result<InstalledReplayResult, String> {
    tauri::async_runtime::spawn_blocking(move || install_from_hub(id))
        .await
        .map_err(|e| e.to_string())?
}

fn install_from_hub(id: String) -> Result<InstalledReplayResult, String> {
    let meta = fetch_metadata(id)?;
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
    let films = film_dirs()?;
    let native = theater_native_dir();
    install_replay_bytes(&films[0], &meta, &payload, native.as_deref())
}

fn is_strict_film_name(name: &str) -> bool {
    name.len() > 5 && name.as_bytes()[name.len() - 5..].eq_ignore_ascii_case(b".film")
}

pub fn list_replays_in_dirs(dirs: &[PathBuf]) -> Result<Vec<LocalReplayEntry>, String> {
    let mut seen = HashSet::new();
    let mut items: Vec<(SystemTime, LocalReplayEntry)> = Vec::new();
    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        let entries =
            fs::read_dir(dir).map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if !entry.file_type().is_ok_and(|ty| ty.is_file()) {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                continue;
            };
            if !is_strict_film_name(&name) && !archive::packed(&name) {
                continue;
            }
            let key = name.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let meta = entry.metadata().ok();
            let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let revision = meta
                .as_ref()
                .map(|m| playback::revision(&p, m))
                .unwrap_or_default();
            let modified = meta
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let bm_path = dir.join(format!("{name}.bookmarks.json"));
            let has_bookmarks = bm_path.exists();
            let bookmark_count = if has_bookmarks {
                upload::bookmarks(&bm_path).len()
            } else {
                0
            };
            let header = read_film_header_meta(&p);
            let uploaded_url = read_uploaded_url(dir, &name);
            items.push((
                modified,
                LocalReplayEntry {
                    modified_at: modified
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    upload_issue: upload::issue(bytes, &header).map(str::to_owned),
                    recording_build: header.build,
                    play_issue: None,
                    revision,
                    film_name: name,
                    profile: None,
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
    items.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.film_name.cmp(&b.1.film_name))
    });
    Ok(items.into_iter().map(|(_, entry)| entry).collect())
}

fn game_roots(local: &Path) -> [PathBuf; 2] {
    let packaged = local
        .join("Packages")
        .join(crate::crash::XBOX_PACKAGE)
        .join("LocalCache/Local/Meteorite");
    [local.join("Meteorite"), packaged]
}

fn film_dirs_for(local: &Path, xbox: bool) -> [PathBuf; 3] {
    let [standard, packaged] = game_roots(local).map(|root| root.join("Saved/BlamData/autosave"));
    let legacy = local.join("HaloCampaignEvolved/Saved/SavedFilms");
    if xbox && packaged.is_dir() {
        [packaged, standard, legacy]
    } else {
        [standard, packaged, legacy]
    }
}

fn film_dirs() -> Result<[PathBuf; 3], String> {
    let local = dirs::data_local_dir().ok_or("Cannot find game data.")?;
    let xbox = crate::get_bin_dir().is_some_and(|path| path.ends_with("WinGDK"));
    Ok(film_dirs_for(&local, xbox))
}

fn real_directory(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            // FILE_ATTRIBUTE_REPARSE_POINT
            return false;
        }
    }
    meta.is_dir()
}

// Parallel game clients and custom launch profiles each get a sibling
// Saved_* tree. Only inspect the exact autosave location within each one.
// Never use these folders for installs or as paths in a Hub request.
fn recording_folders(profile: &Path) -> Vec<PathBuf> {
    if !real_directory(profile) {
        return vec![];
    }
    [
        ("BlamData", "autosave"),
        ("PersistentDownloadDir", "SavedFilms"),
    ]
    .into_iter()
    .filter_map(|(parent, child)| {
        let root = profile.join(parent);
        let path = root.join(child);
        (real_directory(&root) && real_directory(&path)).then_some(path)
    })
    .collect()
}

fn alternate_folders(local: &Path) -> Vec<(String, Vec<PathBuf>)> {
    let mut folders = Vec::new();
    for (root, prefix) in game_roots(local).into_iter().zip(["", "Xbox · "]) {
        if !real_directory(&root) {
            continue;
        }
        let Ok(entries) = root.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !name.starts_with("Saved_") || name.len() <= 6 {
                continue;
            }
            let dirs = recording_folders(&entry.path());
            if !dirs.is_empty() {
                folders.push((format!("{prefix}{name}"), dirs));
            }
        }
    }
    folders.sort_by(|a, b| a.0.cmp(&b.0));
    folders
}

fn resolve_profile(local: &Path, profile: &str) -> Result<Vec<PathBuf>, String> {
    alternate_folders(local)
        .into_iter()
        .find(|(id, _)| id == profile)
        .map(|(_, dir)| dir)
        .ok_or_else(|| "This save folder is no longer available. Refresh Theater.".into())
}

fn default_folders(local: &Path, defaults: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = defaults.to_vec();
    for root in game_roots(local) {
        if !real_directory(&root) {
            continue;
        }
        for dir in recording_folders(&root.join("Saved")) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

fn selected_dirs(profile: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let local = dirs::data_local_dir().ok_or("Cannot find game data.")?;
    match profile {
        Some(profile) => resolve_profile(&local, profile),
        None => Ok(default_folders(&local, &film_dirs()?)),
    }
}

fn library(local: &Path, defaults: &[PathBuf]) -> Result<Vec<LocalReplayEntry>, String> {
    let mut films = list_replays_in_dirs(&default_folders(local, defaults))?;
    for (profile, dirs) in alternate_folders(local) {
        // Files with the same name in separate game profiles can contain
        // different matches. Keep each distinct and retain its source.
        if let Ok(mut extra) = list_replays_in_dirs(&dirs) {
            for film in &mut extra {
                film.profile = Some(profile.clone());
            }
            films.extend(extra);
        }
    }
    films.sort_by_key(|film| std::cmp::Reverse(film.modified_at));
    Ok(films)
}

#[tauri::command]
pub async fn local_replay_bookmarks(
    film_name: String,
    profile: Option<String>,
) -> Result<Vec<ReplayBookmark>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = upload::find_film(&selected_dirs(profile.as_deref())?, &film_name)?;
        Ok(upload::bookmarks(
            &path.with_file_name(format!("{film_name}.bookmarks.json")),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_local_replays() -> Result<Vec<LocalReplayEntry>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let local = dirs::data_local_dir().ok_or("Cannot find game data.")?;
        let mut films = library(&local, &film_dirs()?)?;
        let game = FilmBuild::installed();
        for film in &mut films {
            film.play_issue = film.recording_build.and_then(|build| build.issue(game));
        }
        Ok(films)
    })
    .await
    .map_err(|e| e.to_string())?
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
        assert_eq!(
            validate_film_name("match_01.film.gz").unwrap(),
            "match_01.film"
        );
        assert_eq!(validate_film_name("match_02").unwrap(), "match_02.film");
        assert!(validate_film_name("..").is_err());
        assert!(validate_film_name("../evil.film").is_err());
    }

    #[test]
    fn installs_verified_gzip_replay_and_rejects_bad_hash_or_bomb() {
        let dir = std::env::temp_dir().join(format!("mjolnir-replay-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut raw = vec![0x66u8; 4096];
        raw[..4].copy_from_slice(b"_blf");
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
        assert!(install_replay_bytes(&dir, &meta, &gz, None).is_err());
        assert!(!dir.join("replay-rep-123.film").exists());

        // Corrupted payload must fail SHA-256 check
        let mut bad = gz.clone();
        bad[0] ^= 0xff;
        assert!(install_replay_bytes(&dir, &meta, &bad, None).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_never_clobbers_local_recordings_or_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("match.film"), b"local").unwrap();
        fs::write(root.join("match.film.bookmarks.json"), b"local markers").unwrap();
        let raw = b"_blf_sample_bytes";
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).unwrap();
        let gz = enc.finish().unwrap();
        let mut meta = sample_meta("hub-id", "match.film", raw, &gz);
        let installed = install_replay_bytes(root, &meta, &gz, None).unwrap();
        assert_eq!(installed.film_name, "replay-hub-id.film");
        assert_eq!(fs::read(root.join(&installed.film_name)).unwrap(), raw);
        assert_eq!(fs::read(root.join("match.film")).unwrap(), b"local");
        assert_eq!(
            fs::read(root.join("match.film.bookmarks.json")).unwrap(),
            b"local markers"
        );
        assert!(read_uploaded_url(root, &installed.film_name).is_some());
        assert!(install_replay_bytes(root, &meta, &gz, None).is_err());
        meta.film_name = "other.film".into();
        meta.raw_bytes -= 1;
        assert!(install_replay_bytes(root, &meta, &gz, None).is_err());
        meta.raw_bytes = MAX_DECOMPRESSED_REPLAY_BYTES + 1;
        assert!(install_replay_bytes(root, &meta, &gz, None).is_err());
        meta.raw_bytes = raw.len() as u64;
        meta.compressed_bytes += 1;
        assert!(install_replay_bytes(root, &meta, &gz, None).is_err());
        assert!(!root.join("other.film").exists());
    }

    #[test]
    fn only_valid_hub_links_and_supported_filenames_are_used() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let film = root.join("clip.film");
        fs::write(&film, b"_blf").unwrap();
        let marker = root.join("clip.film.uploaded.json");
        for url in [
            "file:///example",
            "https://example.com/replays/id",
            "https://mjolnircore.com/replays/../id",
        ] {
            fs::write(&marker, serde_json::json!({"url":url}).to_string()).unwrap();
            assert!(read_uploaded_url(root, "clip.film").is_none());
        }
        let url = replay_url(&hub::hub_api(), "abc-123");
        fs::write(&marker, serde_json::json!({"url":url}).to_string()).unwrap();
        assert_eq!(read_uploaded_url(root, "clip.film"), Some(url));
        fs::File::options()
            .write(true)
            .open(&marker)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH)
            .unwrap();
        assert!(read_uploaded_url(root, "clip.film").is_none());
        assert!(!is_strict_film_name("日本語"));
        assert!(is_strict_film_name("日本語.FILM"));
        for bad in [
            "CON.film",
            "com1.film",
            "NUL.film.gz",
            "lpt2.file",
            "a:b.film",
        ] {
            assert!(validate_film_name(bad).is_err());
        }
    }

    #[test]
    fn packaged_xbox_autosave_takes_priority_only_for_that_install() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path();
        let [usual, xbox, old] = film_dirs_for(local, false);
        assert_eq!(film_dirs_for(local, true)[0], usual);
        fs::create_dir_all(&xbox).unwrap();
        assert_eq!(film_dirs_for(local, false)[0], usual);
        assert_eq!(film_dirs_for(local, true), [xbox, usual, old]);
    }

    #[test]
    fn lists_films_across_primary_and_legacy_dirs_with_dedup_and_filtering() {
        let root =
            std::env::temp_dir().join(format!("mjolnir-replay-list-test-{}", std::process::id()));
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

        let entries =
            list_replays_in_dirs(&[primary.clone(), legacy, root.join("missing")]).unwrap();
        assert_eq!(entries.len(), 2);

        let a = entries
            .iter()
            .find(|e| e.film_name == "match_a.film")
            .unwrap();
        assert!(a.has_bookmarks);
        assert_eq!(a.bytes, 9);
        assert!(a.path.contains("autosave"));

        let b = entries
            .iter()
            .find(|e| e.film_name == "match_b.film")
            .unwrap();
        assert!(!b.has_bookmarks);
        assert_eq!(b.bytes, 8);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_blf_header_metadata_and_uploaded_sidecar() {
        let dir =
            std::env::temp_dir().join(format!("mjolnir-replay-blf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut film = vec![0u8; 0x2000];
        film[0..4].copy_from_slice(b"_blf");
        // UTF-16LE " on bgl, Saturday December 12, 2026" at 0x01c0
        for (idx, ch) in " on bgl, Saturday December 12, 2026"
            .encode_utf16()
            .enumerate()
        {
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

        let entries = list_replays_in_dirs(std::slice::from_ref(&dir)).unwrap();
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.map_code.as_deref(), Some("BGL"));
        assert_eq!(e.game_type.as_deref(), Some("Multiplayer"));
        assert_eq!(e.tick_count, Some(5400));
        assert_eq!(e.duration_ms, Some(90_000));
        assert_eq!(
            e.recorded_label.as_deref(),
            Some("Saturday December 12, 2026")
        );
        assert_eq!(
            e.uploaded_url.as_deref(),
            Some("https://mjolnircore.com/replays/rep-sat")
        );
        assert_eq!(e.bookmark_count, 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
