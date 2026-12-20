//! Manual, two-stage sharing. The review step is completely local. Keep at
//! most one bounded, compressed film in Rust until the player confirms.
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use flate2::{read::GzEncoder, Compression};
use reqwest::blocking::Response;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    is_strict_film_name, parse_film_header_meta, read_le_u32, read_uploaded_url, replay_url,
    selected_dirs, sidecar, validate_film_name, validate_replay_id, write_atomic, FilmHeaderMeta,
    ReplayBookmark, MAX_COMPRESSED_REPLAY_BYTES, MAX_DECOMPRESSED_REPLAY_BYTES,
};
use crate::hub;

#[cfg(test)]
mod tests;

// The native Theater mod identifies a standalone share by the first 32 hex
// characters of the SHA-256 of this prefix. Keep retries interoperable.
const ID_PREFIX: usize = 0x1f9b8;
const MAX_MS: u64 = 6 * 60 * 60 * 1000;

#[derive(Clone, Serialize)]
pub struct Preview {
    host_match_id: String,
    film_name: String,
    map_code: String,
    game_type: String,
    raw_bytes: u64,
    compressed_bytes: u64,
    duration_ms: u64,
    tick_count: u64,
    tick_rate: u32,
    sha256: String,
    bookmarks: Vec<ReplayBookmark>,
    encoding: &'static str,
    auto_uploaded: bool,
}

struct Prepared {
    path: PathBuf,
    modified: SystemTime,
    source_bytes: u64,
    preview: Preview,
    payload: Vec<u8>,
}

#[derive(Default)]
struct ReviewSlot {
    ticket: u64,
    film: Option<Prepared>,
}

#[derive(Default)]
pub struct Pending(Mutex<ReviewSlot>);

#[derive(Serialize)]
pub struct Review {
    ticket: u64,
    #[serde(flatten)]
    preview: Preview,
}

pub(super) fn issue(bytes: u64, header: &FilmHeaderMeta) -> Option<&'static str> {
    if bytes > MAX_DECOMPRESSED_REPLAY_BYTES {
        Some("The original film exceeds the Hub’s 256 MiB limit.")
    } else if bytes < 0x1f200 || header.tick_count.is_none() {
        Some("This recording is incomplete or uses an unsupported film format.")
    } else if header.duration_ms.is_some_and(|ms| ms > MAX_MS) {
        Some("The Hub accepts recordings up to six hours long.")
    } else {
        None
    }
}

pub(super) fn bookmarks(path: &Path) -> Vec<ReplayBookmark> {
    let Some(serde_json::Value::Array(items)) = sidecar(path) else {
        return vec![];
    };
    items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<ReplayBookmark>(item).ok())
        .map(|mut b| {
            b.label = b.label.trim().to_owned();
            b
        })
        .filter(|b| {
            b.t_ms <= MAX_MS
                && b.tick <= MAX_MS * 240 / 1000
                && (1..=24).contains(&b.kind.len())
                && b.kind
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                && (1..=64).contains(&b.label.encode_utf16().count())
                && (-1..=15).contains(&b.player_index)
        })
        .take(256)
        .collect()
}

/// Compare exact directory entries instead of joining an IPC string to a
/// path. No temporary files, directory traversal, symlinks or reparse files.
pub(super) fn find_film(dirs: &[PathBuf], name: &str) -> Result<PathBuf, String> {
    if is_strict_film_name(name) || super::archive::packed(name) {
        for dir in dirs {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_name() == name && entry.file_type().is_ok_and(|t| t.is_file()) {
                    return Ok(entry.path());
                }
            }
        }
    }
    Err("Recording not found. Refresh Theater and select a local film.".into())
}

pub(super) fn check_complete(file: &mut File, prefix: &[u8], raw_bytes: u64) -> Result<(), String> {
    // PC saved films end in an _eof chunk. A growing autosave can already
    // have a plausible header even when its stream is not complete.
    let data = if prefix.get(0x210..0x214) == Some(b"flmh") {
        0x1f1f0
    } else if prefix.get(0x340..0x344) == Some(b"flmh") {
        0x1f9a8
    } else {
        return Err("Unrecognized film header.".into());
    };
    // The flmd length (little-endian) includes 12 of its 16 header bytes.
    let stream_len = read_le_u32(prefix, data + 4).unwrap_or_default();
    let eof = data as u64 + u64::from(stream_len) + 4;
    let mut tag = [0u8; 4];
    if prefix.get(0x30..0x34) != Some(b"chdr")
        || prefix.get(data..data + 4) != Some(b"flmd")
        || stream_len <= 12
        || eof + 17 > raw_bytes
        || file.seek(SeekFrom::Start(eof)).is_err()
        || file.read_exact(&mut tag).is_err()
        || &tag != b"_eof"
    {
        return Err("This recording is incomplete or damaged.".into());
    }
    Ok(())
}

fn prepare(dirs: &[PathBuf], name: &str) -> Result<Prepared, String> {
    let path = find_film(dirs, name)?;
    if path
        .parent()
        .and_then(|dir| read_uploaded_url(dir, name))
        .is_some()
    {
        return Err("This recording is already on the Hub. Refresh Theater.".into());
    }
    let file = File::open(&path).map_err(|e| format!("Could not open the recording. {e}"))?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    let modified = info.modified().map_err(|e| e.to_string())?;
    let source_bytes = info.len();
    let mut file = super::archive::reader(file, &path)?;
    let raw_bytes = file.metadata().map_err(|e| e.to_string())?.len();
    let mut prefix = Vec::new();
    (&mut file)
        .take(ID_PREFIX as u64)
        .read_to_end(&mut prefix)
        .map_err(|e| e.to_string())?;
    let header = parse_film_header_meta(&prefix);
    if let Some(reason) = issue(raw_bytes, &header) {
        return Err(reason.into());
    }
    check_complete(&mut file, &prefix, raw_bytes)?;
    let host_match_id = hex::encode(Sha256::digest(&prefix))[..32].to_owned();
    // The Hub accepts the inner BLF, never the UE metadata wrapper.
    let raw_name = if super::archive::packed(name) {
        &name[..name.len() - 3]
    } else {
        name
    };
    let film_name = validate_film_name(raw_name)
        .ok()
        .filter(|s| s == raw_name)
        .unwrap_or_else(|| format!("replay-{}.film", &host_match_id[..12]));
    let mut map_code = header
        .map_code
        .as_deref()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(3)
        .collect::<String>();
    if map_code.len() != 3 {
        map_code = "UNK".into();
    }
    let game_type = header
        .game_type
        .unwrap_or_else(|| "unknown".into())
        .to_ascii_lowercase();

    // Compress directly from the file. Even a very large incompressible
    // film can't make the launcher allocate its entire raw length.
    file.rewind().map_err(|e| e.to_string())?;
    let mut gzip = GzEncoder::new((&mut file).take(raw_bytes), Compression::default());
    let mut payload = Vec::new();
    (&mut gzip)
        .take(MAX_COMPRESSED_REPLAY_BYTES + 1)
        .read_to_end(&mut payload)
        .map_err(|e| format!("Could not compress the recording. {e}"))?;
    let compressed_bytes = payload.len() as u64;
    if compressed_bytes > MAX_COMPRESSED_REPLAY_BYTES {
        return Err("The compressed film exceeds 24 MiB. You can still watch it locally.".into());
    }
    if gzip.into_inner().limit() != 0 || !unchanged(&path, modified, source_bytes) {
        return Err("Recording changed while reading. Refresh Theater and try again.".into());
    }
    let preview = Preview {
        host_match_id,
        film_name,
        map_code,
        game_type,
        raw_bytes,
        compressed_bytes,
        duration_ms: header.duration_ms.unwrap_or_default(),
        tick_count: header.tick_count.unwrap_or_default(),
        tick_rate: header.tick_rate,
        sha256: hex::encode(Sha256::digest(&payload)),
        bookmarks: bookmarks(&path.with_file_name(format!("{name}.bookmarks.json"))),
        encoding: "gzip",
        auto_uploaded: false,
    };
    Ok(Prepared {
        path,
        modified,
        source_bytes,
        preview,
        payload,
    })
}

fn unchanged(path: &Path, modified: SystemTime, len: u64) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_file() && m.len() == len && m.modified().ok() == Some(modified))
}

#[derive(Deserialize)]
struct Announcement {
    id: String,
    upload: Option<Destination>,
}

#[derive(Deserialize)]
struct Destination {
    method: String,
    url: String,
    max_bytes: u64,
}

#[derive(Deserialize)]
struct Receipt {
    id: String,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
pub struct Published {
    url: String,
    marker_saved: bool,
}

fn check(response: Result<Response, reqwest::Error>) -> Result<Response, String> {
    let response = response.map_err(|e| format!("Could not reach the Hub. {e}"))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(match status.as_u16() {
        401 | 403 => "Sign in to the Hub again to share recordings.".into(),
        409 => "Another account has already shared this recording.".into(),
        413 => "The film is larger than the Hub allows.".into(),
        429 => "Too many uploads. Wait a few minutes before trying again.".into(),
        _ => format!(
            "The Hub did not accept the recording (HTTP {}).",
            status.as_u16()
        ),
    })
}

fn publish(
    api: &str,
    key: &str,
    mut film: Prepared,
    include_bookmarks: bool,
) -> Result<Published, String> {
    if !unchanged(&film.path, film.modified, film.source_bytes) {
        return Err("The recording changed after review. Please refresh Theater.".into());
    }
    if !include_bookmarks {
        film.preview.bookmarks.clear();
    }
    // The key and binary stay on the configured Hub even if a response
    // tries to redirect the upload or offers a different PUT path.
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("MJOLNIR-Launcher/", env!("CARGO_PKG_VERSION")))
        .default_headers(hub::launcher_headers())
        .build()
        .map_err(|e| e.to_string())?;
    let response = check(
        client
            .post(format!("{api}/matches/replays"))
            .bearer_auth(key)
            .json(&film.preview)
            .send(),
    )?;
    let existing = response.status() == reqwest::StatusCode::OK;
    let result: Announcement = response
        .json()
        .map_err(|e| format!("Invalid Hub upload instructions. {e}"))?;
    let id = validate_replay_id(&result.id)?;
    if let Some(dest) = result.upload {
        let expected = format!("/matches/replays/{id}/file");
        if dest.method != "PUT"
            || dest.url != expected
            || film.preview.compressed_bytes > dest.max_bytes
        {
            return Err("Invalid Hub upload destination or size limit.".into());
        }
        let receipt: Receipt = check(
            client
                .put(format!("{api}{expected}"))
                .bearer_auth(key)
                .header("Content-Type", "application/octet-stream")
                .body(film.payload)
                .send(),
        )?
        .json()
        .map_err(|e| format!("Invalid Hub receipt. {e}"))?;
        if receipt.id != id
            || receipt.bytes != film.preview.compressed_bytes
            || receipt.sha256 != film.preview.sha256
        {
            return Err("The Hub’s receipt did not match the recording.".into());
        }
    } else if !existing {
        // Only an HTTP 200 with no upload step confirms a previously stored film.
        return Err("Missing Hub upload destination.".into());
    }
    let url = replay_url(api, id);
    let marker = serde_json::json!({ "id": id, "url": url });
    let source_name = film
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Missing film name.")?;
    let marker_saved = unchanged(&film.path, film.modified, film.source_bytes)
        && write_atomic(
            &film
                .path
                .with_file_name(format!("{source_name}.uploaded.json")),
            marker.to_string().as_bytes(),
        )
        .is_ok();
    Ok(Published { url, marker_saved })
}

// A cancelled compression may finish after another review has opened. A
// monotonically increasing ticket prevents it from replacing or discarding
// even a byte-identical film with a different filename or bookmark list.
impl Pending {
    fn begin(&self) -> Result<u64, String> {
        let mut slot = self.0.lock().map_err(|_| "Theater unavailable.")?;
        slot.ticket = slot.ticket.wrapping_add(1);
        slot.film = None;
        Ok(slot.ticket)
    }

    fn stage(&self, ticket: u64, film: Prepared) -> Result<Review, String> {
        let mut slot = self.0.lock().map_err(|_| "Theater unavailable.")?;
        if slot.ticket != ticket {
            return Err("Another recording was selected.".into());
        }
        let preview = film.preview.clone();
        slot.film = Some(film);
        Ok(Review { ticket, preview })
    }

    fn take(&self, ticket: u64) -> Result<Prepared, String> {
        let mut slot = self.0.lock().map_err(|_| "Theater unavailable.")?;
        if slot.ticket == ticket {
            if let Some(film) = slot.film.take() {
                return Ok(film);
            }
        }
        Err("Review this recording again before sharing.".into())
    }
}

#[tauri::command]
pub async fn prepare_replay_upload(
    film_name: String,
    profile: Option<String>,
    pending: tauri::State<'_, Pending>,
) -> Result<Review, String> {
    let ticket = pending.begin()?;
    let film = tauri::async_runtime::spawn_blocking(move || {
        prepare(&selected_dirs(profile.as_deref())?, &film_name)
    })
    .await
    .map_err(|e| e.to_string())??;
    pending.stage(ticket, film)
}

#[tauri::command]
pub fn discard_replay_upload(ticket: u64, pending: tauri::State<'_, Pending>) {
    let _ = pending.take(ticket);
}

#[tauri::command]
pub async fn upload_local_replay(
    ticket: u64,
    account: String,
    include_bookmarks: bool,
    pending: tauri::State<'_, Pending>,
) -> Result<Published, String> {
    let film = pending.take(ticket)?;
    tauri::async_runtime::spawn_blocking(move || {
        let key = hub::replay_key(&account).ok_or("Sign in again to share this recording.")?;
        publish(&hub::hub_api(), &key, film, include_bookmarks)
    })
    .await
    .map_err(|e| e.to_string())?
}
