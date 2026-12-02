//! Developer logs (docs/log_reports.md, #499): the account menu's "Send
//! developer logs". Zips the logs the game's MJOLNIR mods write, masks
//! Windows user names, and files them with the hub (`POST /log-reports`, then
//! `PUT` the zip), where the admins are mailed and can download them.
//!
//! What goes is an allow-list, never "everything in the folder": every `*.log`
//! under the game's `ue4ss` folder, a few named text files beside them, the
//! UE4SS logs kept beside past crashes (the game overwrites `UE4SS.log` at
//! every launch, so those are the only copies of older sessions), and the
//! game's own `Saved\Logs\Meteorite.log`. Nothing else in `ue4ss` goes: the
//! Lobby's request, reply, connection and session `.txt` files carry join
//! strings, and the launcher's own hub key lives elsewhere entirely.
//!
//! The mods' logs are local time with no date or zone (fireteam.log), so the
//! sender's clock and UTC offset ride along in `report.json` and the request.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::crash::{iso8601, mask_users, unix};

/// The most of one file that goes, from its end. fireteam.log only grows (17
/// MB after a few weeks of play on the dev PC, about 0.4 MB an evening), so
/// this reaches back well past a playtest a player is asked about days later.
const FILE_TAIL: u64 = 48 * 1024 * 1024;
/// The most that goes in all, before zipping. Text zips to about a tenth.
const TOTAL_CAP: u64 = 256 * 1024 * 1024;
/// Text files beside the logs that are worth sending, relative to `ue4ss`.
const NAMED: &[&str] = &[
    "Mods/MJOLNIRLevelLoader/breadcrumbs.txt",
    "Mods/MJOLNIRHud/last_match.txt",
    "Mods/mods.txt",
];
/// How deep under `ue4ss` to look for `*.log` (Mods/<mod>/native/x.log is 3).
const DEPTH: usize = 5;
/// The webview listens for progress on this event.
const EVENT: &str = "dev-logs";
/// Often enough for a smooth bar, rare enough not to flood the event bus.
const EMIT_EVERY: Duration = Duration::from_millis(100);
/// An error the webview answers with the sign-in button.
const SIGNED_OUT: &str = "signed_out: Sign in to the MJOLNIR hub to send logs.";

/// One file that will go.
#[derive(Debug, Clone, Serialize)]
pub struct LogFile {
    /// Its name in the zip, forward slashes: `ue4ss/Mods/MJOLNIRLobby/native/fireteam.log`.
    pub name: String,
    #[serde(skip)]
    pub path: PathBuf,
    /// Its size on disk.
    pub size: u64,
    /// What of it goes: the tail, at most `FILE_TAIL`.
    pub sent: u64,
    /// Last written, Unix seconds.
    pub modified: u64,
}

/// What "Send developer logs" would send, for the dialog to show first.
#[derive(Debug, Serialize)]
pub struct Preview {
    pub files: Vec<LogFile>,
    /// Bytes on disk, and bytes that go.
    pub size: u64,
    pub sent: u64,
    /// The game's folder was found (no `ue4ss` logs otherwise).
    pub game_found: bool,
}

/// Where the logs are, so tests can point at a folder of their own.
struct Roots {
    ue4ss: Option<PathBuf>,
    /// (crash id, its kept UE4SS.log).
    kept: Vec<(String, PathBuf)>,
    /// `Saved\Logs\Meteorite.log`, per Saved folder.
    saved: Vec<PathBuf>,
}

fn roots() -> Roots {
    let ue4ss = crate::find_game_install()
        .map(|(root, _)| crate::binaries_dir(&root).join("ue4ss"))
        .filter(|d| d.is_dir());
    Roots { ue4ss, kept: crate::crash::kept_logs(), saved: crate::crash::saved_logs() }
}

fn file(name: String, path: PathBuf) -> Option<LogFile> {
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let modified = meta.modified().map(unix).unwrap_or(0);
    Some(LogFile { name, path, size: meta.len(), sent: meta.len(), modified })
}

/// Every `*.log` under `dir`, `depth` folders down, named by `prefix` + its path below `dir`.
fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<LogFile>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if kind.is_dir() && depth > 0 {
            walk(&e.path(), &format!("{prefix}{name}/"), depth - 1, out);
        } else if kind.is_file() && Path::new(&name).extension().is_some_and(|x| x.eq_ignore_ascii_case("log")) {
            out.extend(file(format!("{prefix}{name}"), e.path()));
        }
    }
}

/// The files that go and how much of each: every file's tail up to
/// `file_tail`, and `total_cap` in all, the smallest files first so a huge
/// log is cut rather than the small ones dropped.
fn collect(roots: &Roots, file_tail: u64, total_cap: u64) -> Vec<LogFile> {
    let mut files = Vec::new();
    if let Some(ue4ss) = &roots.ue4ss {
        walk(ue4ss, "ue4ss/", DEPTH, &mut files);
        for rel in NAMED {
            files.extend(file(format!("ue4ss/{rel}"), ue4ss.join(rel)));
        }
    }
    for (id, path) in &roots.kept {
        files.extend(file(format!("crash-reports/{id}/UE4SS.log"), path.clone()));
    }
    for (i, path) in roots.saved.iter().enumerate() {
        let name = if i == 0 { "Saved/Logs/Meteorite.log".to_string() } else { format!("Saved{i}/Logs/Meteorite.log") };
        files.extend(file(name, path.clone()));
    }

    files.sort_by_key(|f| f.size);
    let mut left = total_cap;
    for f in &mut files {
        f.sent = f.size.min(file_tail).min(left);
        left -= f.sent;
    }
    files.retain(|f| f.sent > 0);
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}

pub fn preview() -> Preview {
    let roots = roots();
    let files = collect(&roots, FILE_TAIL, TOTAL_CAP);
    Preview {
        size: files.iter().map(|f| f.size).sum(),
        sent: files.iter().map(|f| f.sent).sum(),
        game_found: roots.ue4ss.is_some(),
        files,
    }
}

/// The last `sent` bytes of the file, from a line start when cut.
fn read_tail(path: &Path, sent: u64) -> io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(sent);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(sent.min(len) as usize);
    f.take(sent).read_to_end(&mut buf)?;
    if start > 0 {
        if let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            buf.drain(..=nl);
        }
    }
    Ok(buf)
}

/// What the player's clock says, passed in by the webview, which knows the zone.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Clock {
    /// Minutes east of UTC (the negation of JS `getTimezoneOffset()`).
    pub utc_offset_minutes: Option<i32>,
    /// The local time as the player reads it.
    pub sent_local: Option<String>,
}

/// Progress for the webview: what is happening, and how far along.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Zipping,
    Uploading,
}

/// Writes the zip to `out`: every file's tail with user names masked, and
/// `report.json`. Calls `progress` with bytes read so far of the bytes that go.
/// Returns the files that went and the bytes they came to.
fn build_zip(
    files: &[LogFile],
    note: &str,
    clock: &Clock,
    out: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(Vec<serde_json::Value>, u64), String> {
    let err = |e: &dyn std::fmt::Display| format!("Zipping the logs: {e}");
    let total: u64 = files.iter().map(|f| f.sent).sum();
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let handle = File::create(out).map_err(|e| err(&e))?;
    let mut zip = zip::ZipWriter::new(io::BufWriter::new(handle));
    // `base`: the bytes of the files already zipped, counted as they are on
    // disk, since masking can change a text's length.
    let (mut base, mut raw) = (0u64, 0u64);
    let mut listed = Vec::new();
    progress(0, total);

    for f in files {
        match read_tail(&f.path, f.sent) {
            Ok(bytes) => {
                let text = mask_users(&String::from_utf8_lossy(&bytes));
                zip.start_file(f.name.as_str(), opts).map_err(|e| err(&e))?;
                let mut written = 0u64;
                for chunk in text.as_bytes().chunks(1 << 20) {
                    zip.write_all(chunk).map_err(|e| err(&e))?;
                    written += chunk.len() as u64;
                    progress((base + written.min(f.sent)).min(total), total);
                }
                raw += text.len() as u64;
                listed.push(serde_json::json!({
                    "name": f.name,
                    "size": f.size,
                    "sent": bytes.len(),
                    "truncated": f.size > bytes.len() as u64,
                    "modified_utc": iso8601(f.modified),
                }));
            }
            // A log the game holds shut is noted, not fatal.
            Err(e) => listed.push(serde_json::json!({ "name": f.name, "size": f.size, "error": e.to_string() })),
        }
        base += f.sent;
    }

    let report = serde_json::json!({
        "kind": "developer-logs",
        "launcher_version": env!("CARGO_PKG_VERSION"),
        "sent_at_utc": iso8601(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)),
        "sent_local": clock.sent_local,
        "utc_offset_minutes": clock.utc_offset_minutes,
        "note": note,
        "installed": crate::hub::installed_summary(),
        "files": listed,
    });
    zip.start_file("report.json", opts).map_err(|e| err(&e))?;
    zip.write_all(&serde_json::to_vec_pretty(&report).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
    zip.finish().map_err(|e| err(&e))?.flush().map_err(|e| err(&e))?;
    progress(total, total);
    Ok((listed, raw))
}

/// The hub's answer to `POST /log-reports`.
#[derive(Debug, Deserialize)]
struct Created {
    id: String,
    bundle_upload: Upload,
}

#[derive(Debug, Deserialize)]
struct Upload {
    url: String,
    #[serde(default)]
    max_bytes: Option<u64>,
}

/// What the dialog shows when it is done.
#[derive(Debug, Serialize)]
pub struct Sent {
    pub report_id: String,
    pub files: usize,
    pub raw_bytes: u64,
    pub bundle_bytes: u64,
}

/// The hub's own words when it refuses, if it sent any.
fn refusal(resp: reqwest::blocking::Response) -> String {
    let status = resp.status();
    match status.as_u16() {
        401 => return SIGNED_OUT.to_string(),
        404 => return "This hub does not take developer logs yet.".to_string(),
        429 => return "You have sent logs several times this hour. Try again later.".to_string(),
        _ => {}
    }
    let body: serde_json::Value = resp.json().unwrap_or(serde_json::Value::Null);
    match body["message"].as_str().or_else(|| body["error"].as_str()) {
        Some(msg) => format!("The hub refused the logs ({status}): {msg}"),
        None => format!("The hub refused the logs ({status})"),
    }
}

/// Counts what goes up the wire.
struct Counting<R> {
    inner: R,
    sent: u64,
    total: u64,
    progress: Box<dyn FnMut(u64, u64) + Send>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sent += n as u64;
        (self.progress)(self.sent, self.total);
        Ok(n)
    }
}

/// What `POST /log-reports` says about a zip, beside its size and hash.
struct Announce<'a> {
    files: usize,
    raw_bytes: u64,
    note: &'a str,
    clock: &'a Clock,
}

/// `POST /log-reports`, then the zip where the hub said.
fn upload(
    api: &str,
    key: &str,
    zip_path: &Path,
    what: &Announce,
    progress: Box<dyn FnMut(u64, u64) + Send>,
) -> Result<String, String> {
    let Announce { files, raw_bytes, note, clock } = *what;
    let bytes = fs::metadata(zip_path).map_err(|e| e.to_string())?.len();
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(zip_path).map_err(|e| e.to_string())?, &mut hasher).map_err(|e| e.to_string())?;
    let body = serde_json::json!({
        "note": (!note.trim().is_empty()).then(|| note.trim()),
        "launcher_version": env!("CARGO_PKG_VERSION"),
        "file_count": files.max(1),
        "raw_bytes": raw_bytes,
        "utc_offset_minutes": clock.utc_offset_minutes,
        "sent_local": clock.sent_local,
        "bundle_bytes": bytes,
        "bundle_sha256": hex::encode(hasher.finalize()),
    });

    // Slow uplinks: tens of megabytes at a few Mbit/s is minutes.
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30 * 60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let resp = http
        .post(format!("{api}/log-reports"))
        .bearer_auth(key)
        .json(&body)
        .send()
        .map_err(|e| format!("Cannot reach the hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(refusal(resp));
    }
    let created: Created = resp.json().map_err(|e| format!("The hub's answer: {e}"))?;
    if let Some(max) = created.bundle_upload.max_bytes.filter(|&max| bytes > max) {
        return Err(format!("The logs come to {bytes} bytes zipped, more than the hub takes ({max})"));
    }
    // A path under the API, with the key; nothing else is accepted.
    let url = &created.bundle_upload.url;
    if !url.starts_with('/') || url.starts_with("//") {
        return Err(format!("The hub asked for an upload to {url:?}"));
    }
    let reader = Counting { inner: File::open(zip_path).map_err(|e| e.to_string())?, sent: 0, total: bytes, progress };
    let resp = http
        .put(format!("{api}{url}"))
        .bearer_auth(key)
        .header(reqwest::header::CONTENT_TYPE, "application/zip")
        .body(reqwest::blocking::Body::sized(reader, bytes))
        .send()
        .map_err(|e| format!("Cannot reach the hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(refusal(resp));
    }
    Ok(created.id)
}

/// Progress events at most every `EMIT_EVERY`, and always at the ends.
fn emitter(app: AppHandle, stage: Stage) -> impl FnMut(u64, u64) + Send {
    let mut last: Option<Instant> = None;
    move |done, total| {
        let now = Instant::now();
        if done != 0 && done != total && last.is_some_and(|t| now - t < EMIT_EVERY) {
            return;
        }
        last = Some(now);
        let _ = app.emit(EVENT, serde_json::json!({ "stage": stage, "done": done, "total": total }));
    }
}

/// One send at a time: a second click while one runs is refused.
static SENDING: AtomicBool = AtomicBool::new(false);

pub fn send(app: AppHandle, note: String, clock: Clock) -> Result<Sent, String> {
    let key = crate::hub::auth_key().ok_or(SIGNED_OUT)?;
    if SENDING.swap(true, Ordering::SeqCst) {
        return Err("Logs are already being sent.".to_string());
    }
    let work = crate::hub::config_dir().join("dev-logs");
    let zip_path = work.join(format!("logs-{}.zip", std::process::id()));
    let result = (|| {
        let files = collect(&roots(), FILE_TAIL, TOTAL_CAP);
        if files.is_empty() {
            return Err("No logs found. Is the game's folder set in Settings?".to_string());
        }
        fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let mut zipping = emitter(app.clone(), Stage::Zipping);
        let (listed, raw) = build_zip(&files, &note, &clock, &zip_path, &mut zipping)?;
        let bundle_bytes = fs::metadata(&zip_path).map_err(|e| e.to_string())?.len();
        let what = Announce { files: listed.len(), raw_bytes: raw, note: &note, clock: &clock };
        let report_id = upload(
            &crate::hub::hub_api(),
            &key,
            &zip_path,
            &what,
            Box::new(emitter(app.clone(), Stage::Uploading)),
        )?;
        Ok(Sent { report_id, files: listed.len(), raw_bytes: raw, bundle_bytes })
    })();
    let _ = fs::remove_file(&zip_path);
    SENDING.store(false, Ordering::SeqCst);
    result
}

// ─── Commands ───────────────────────────────────────────────────────────

#[tauri::command]
pub async fn dev_logs_preview() -> Result<Preview, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(preview()))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
pub async fn dev_logs_send(app: AppHandle, note: String, clock: Clock) -> Result<Sent, String> {
    tauri::async_runtime::spawn_blocking(move || send(app, note, clock))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::sync::{Arc, Mutex};

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mjolnir-devlogs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A game folder as a player's looks, with the files that must stay home.
    fn game(root: &Path) -> Roots {
        let u = root.join("ue4ss");
        put(&u.join("UE4SS.log"), "[2026-11-28 17:02:50.0000000] Loaded C:\\Users\\Someone\\mod.lua\n");
        put(&u.join("Mods/MJOLNIRLobby/native/fireteam.log"), "17:54:10 sim: send connect-closed\n");
        put(&u.join("Mods/MJOLNIRLevelLoader/native/map_registry.log"), "registry C:/Users/Someone/x\n");
        put(&u.join("Mods/MJOLNIRHud/hitches.log"), "hitch\n");
        put(&u.join("Mods/MJOLNIRHud/last_match.txt"), "match\n");
        put(&u.join("Mods/MJOLNIRLevelLoader/breadcrumbs.txt"), "load\n");
        put(&u.join("Mods/mods.txt"), "MJOLNIRLobby : 1\n");
        // Must stay home: join strings, sessions, unknown text, other extensions.
        put(&u.join("Mods/MJOLNIRLobby/native/lobby_connection.txt"), "cv2:secret\n");
        put(&u.join("Mods/MJOLNIRLobby/native/discord_session.txt"), "session\n");
        put(&u.join("Mods/MJOLNIRLobby/native/hub_reply_g1.txt"), "reply\n");
        put(&u.join("UE4SS.log.pre-coop8"), "old\n");
        put(&u.join("crash_2026.dmp"), "dump\n");
        put(&u.join("UE4SS-settings.ini"), "ini\n");
        put(&u.join("a/b/c/d/e/f/too_deep.log"), "deep\n");
        put(&u.join("Mods/Empty/empty.log"), "");
        let kept = root.join("crash-reports/UECC-Windows-ABC_0000/UE4SS.log");
        put(&kept, "[2026-11-28 18:55:00.0000000] the crashed session\n");
        let saved = root.join("Saved/Logs/Meteorite.log");
        put(&saved, "Log file open\n");
        Roots { ue4ss: Some(u), kept: vec![("UECC-Windows-ABC_0000".into(), kept)], saved: vec![saved] }
    }

    #[test]
    fn collects_the_allow_list_and_nothing_else() {
        let root = temp("collect");
        let names: Vec<String> = collect(&game(&root), FILE_TAIL, TOTAL_CAP).into_iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "Saved/Logs/Meteorite.log",
                "crash-reports/UECC-Windows-ABC_0000/UE4SS.log",
                "ue4ss/Mods/MJOLNIRHud/hitches.log",
                "ue4ss/Mods/MJOLNIRHud/last_match.txt",
                "ue4ss/Mods/MJOLNIRLevelLoader/breadcrumbs.txt",
                "ue4ss/Mods/MJOLNIRLevelLoader/native/map_registry.log",
                "ue4ss/Mods/MJOLNIRLobby/native/fireteam.log",
                "ue4ss/Mods/mods.txt",
                "ue4ss/UE4SS.log",
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn long_logs_send_their_tail_and_the_total_is_capped() {
        let root = temp("tail");
        let u = root.join("ue4ss");
        let line = "17:54:10 sim: send connect-closed (size 12), from sim+4cfebe\n";
        put(&u.join("big.log"), &line.repeat(2000));
        put(&u.join("small.log"), "one line\n");
        let roots = Roots { ue4ss: Some(u.clone()), kept: vec![], saved: vec![] };
        let files = collect(&roots, 10_000, 1_000_000);
        let big = files.iter().find(|f| f.name == "ue4ss/big.log").unwrap();
        assert_eq!(big.sent, 10_000);
        let tail = read_tail(&big.path, big.sent).unwrap();
        assert!(tail.len() <= 10_000 && tail.starts_with(b"17:54:10") && tail.ends_with(b"\n"), "cut at a line start");
        // The cap cuts the biggest file, never drops the small one.
        let files = collect(&roots, 1 << 30, 5_000);
        assert_eq!(files.iter().find(|f| f.name == "ue4ss/small.log").unwrap().sent, 9);
        assert_eq!(files.iter().map(|f| f.sent).sum::<u64>(), 5_000);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_zip_masks_user_names_and_carries_the_clock() {
        let root = temp("zip");
        let files = collect(&game(&root), FILE_TAIL, TOTAL_CAP);
        let out = root.join("logs.zip");
        let clock = Clock { utc_offset_minutes: Some(-360), sent_local: Some("2026-11-29 14:05:10".into()) };
        let mut calls = Vec::new();
        let (listed, raw) = build_zip(&files, "dropped at 5:54", &clock, &out, &mut |d, t| calls.push((d, t))).unwrap();
        assert_eq!(listed.len(), files.len());
        assert!(raw > 0);
        let total: u64 = files.iter().map(|f| f.sent).sum();
        assert_eq!(calls.first(), Some(&(0, total)));
        assert_eq!(calls.last(), Some(&(total, total)));

        let mut zip = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
        let mut log = String::new();
        zip.by_name("ue4ss/UE4SS.log").unwrap().read_to_string(&mut log).unwrap();
        assert!(log.contains("C:\\Users\\<user>\\mod.lua") && !log.contains("Someone"));
        let mut reg = String::new();
        zip.by_name("ue4ss/Mods/MJOLNIRLevelLoader/native/map_registry.log").unwrap().read_to_string(&mut reg).unwrap();
        assert!(reg.contains("C:/Users/<user>/x"));
        assert!(zip.by_name("ue4ss/Mods/MJOLNIRLobby/native/lobby_connection.txt").is_err());
        let mut report = String::new();
        zip.by_name("report.json").unwrap().read_to_string(&mut report).unwrap();
        let report: serde_json::Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["kind"], "developer-logs");
        assert_eq!(report["utc_offset_minutes"], -360);
        assert_eq!(report["sent_local"], "2026-11-29 14:05:10");
        assert_eq!(report["note"], "dropped at 5:54");
        assert_eq!(report["files"].as_array().unwrap().len(), files.len());
        let _ = fs::remove_dir_all(&root);
    }

    /// A request the stand-in hub got: method, path, Authorization, body.
    type Seen = (String, String, String, Vec<u8>);

    /// A stand-in hub on localhost answering as docs/log_reports.md says.
    fn stand_in_hub(post_status: &'static str) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::<Seen>::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut reader = io::BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let (mut len, mut auth) = (0usize, String::new());
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => len = value.trim().parse().unwrap(),
                        "authorization" => auth = value.trim().to_string(),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let mut words = request.split_whitespace();
                let (method, path) = (words.next().unwrap().to_string(), words.next().unwrap().to_string());
                let (status, answer) = if method == "POST" && path == "/api/v1/log-reports" {
                    let json = serde_json::json!({
                        "id": "L1",
                        "bundle_upload": { "method": "PUT", "url": "/log-reports/L1/bundle", "max_bytes": 64 << 20 },
                    });
                    (post_status, json.to_string())
                } else {
                    ("200 OK", r#"{"sha256":"x","bytes":1}"#.to_string())
                };
                log.lock().unwrap().push((method, path, auth, body));
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        (base, seen)
    }

    #[test]
    fn upload_announces_then_puts_the_zip() {
        let root = temp("upload");
        let files = collect(&game(&root), FILE_TAIL, TOTAL_CAP);
        let out = root.join("logs.zip");
        let clock = Clock { utc_offset_minutes: Some(570), sent_local: Some("2026-11-29 05:35".into()) };
        let (listed, raw) = build_zip(&files, "  host side  ", &clock, &out, &mut |_, _| {}).unwrap();
        let (base, seen) = stand_in_hub("201 Created");
        let progress = Arc::new(Mutex::new((0u64, 0u64)));
        let p = progress.clone();
        let what = Announce { files: listed.len(), raw_bytes: raw, note: "  host side  ", clock: &clock };
        let id = upload(&base, "test-key", &out, &what, Box::new(move |d, t| {
            *p.lock().unwrap() = (d, t);
        }))
        .unwrap();
        assert_eq!(id, "L1");

        let zip_bytes = fs::read(&out).unwrap();
        assert_eq!(*progress.lock().unwrap(), (zip_bytes.len() as u64, zip_bytes.len() as u64));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        let (method, path, auth, body) = &seen[0];
        assert_eq!((method.as_str(), path.as_str(), auth.as_str()), ("POST", "/api/v1/log-reports", "Bearer test-key"));
        let body: serde_json::Value = serde_json::from_slice(body).unwrap();
        assert_eq!(body["note"], "host side");
        assert_eq!(body["file_count"], listed.len());
        assert_eq!(body["raw_bytes"], raw);
        assert_eq!(body["utc_offset_minutes"], 570);
        assert_eq!(body["bundle_bytes"], zip_bytes.len());
        assert_eq!(body["bundle_sha256"], hex::encode(Sha256::digest(&zip_bytes)).as_str());
        let (method, path, auth, body) = &seen[1];
        assert_eq!((method.as_str(), path.as_str(), auth.as_str()), ("PUT", "/api/v1/log-reports/L1/bundle", "Bearer test-key"));
        assert_eq!(body, &zip_bytes);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_hub_says_so() {
        let root = temp("old-hub");
        let out = root.join("logs.zip");
        fs::write(&out, b"PK\x03\x04zip").unwrap();
        let clock = Clock::default();
        let what = Announce { files: 1, raw_bytes: 1, note: "", clock: &clock };
        let (base, _) = stand_in_hub("404 Not Found");
        let e = upload(&base, "k", &out, &what, Box::new(|_, _| {})).unwrap_err();
        assert_eq!(e, "This hub does not take developer logs yet.");
        let (base, _) = stand_in_hub("401 Unauthorized");
        assert_eq!(upload(&base, "k", &out, &what, Box::new(|_, _| {})).unwrap_err(), SIGNED_OUT);
        let _ = fs::remove_dir_all(&root);
    }

    /// This PC's own logs: what would go, how big it zips, nothing private.
    /// With MJOLNIR_LOGS_HUB (an API base, such as a local `pnpm dev` hub's)
    /// and MJOLNIR_LOGS_KEY set, it is also sent there.
    #[test]
    #[ignore = "reads this PC's game logs; run with --ignored --nocapture"]
    fn real_logs_zip_and_send() {
        let roots = roots();
        assert!(roots.ue4ss.is_some(), "no game folder on this PC");
        let files = collect(&roots, FILE_TAIL, TOTAL_CAP);
        for f in &files {
            println!("{:>12} of {:>12}  {}", f.sent, f.size, f.name);
        }
        let out = std::env::temp_dir().join(format!("mjolnir-devlogs-real-{}.zip", std::process::id()));
        let started = Instant::now();
        let clock = Clock { utc_offset_minutes: Some(-360), sent_local: Some("test".into()) };
        let (listed, raw) = build_zip(&files, "real logs test", &clock, &out, &mut |_, _| {}).unwrap();
        let zipped = fs::metadata(&out).unwrap().len();
        println!("{} files, {raw} bytes, zipped to {zipped} in {:?}", listed.len(), started.elapsed());
        assert!(zipped < 64 << 20);
        let mut zip = zip::ZipArchive::new(File::open(&out).unwrap()).unwrap();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            assert!(!entry.name().ends_with("lobby_connection.txt"));
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            assert!(!text.contains("mjc_"), "{} holds a hub key", entry.name());
            if let Ok(user) = std::env::var("USERNAME") {
                for path in [format!("Users\\{user}\\"), format!("Users/{user}/")] {
                    assert!(!text.contains(&path), "{} names the Windows user", entry.name());
                }
            }
        }
        drop(zip);
        if let (Ok(base), Ok(key)) = (std::env::var("MJOLNIR_LOGS_HUB"), std::env::var("MJOLNIR_LOGS_KEY")) {
            let what = Announce { files: listed.len(), raw_bytes: raw, note: "real logs test", clock: &clock };
            let id = upload(&base, &key, &out, &what, Box::new(|_, _| {})).unwrap();
            println!("hub log report {id}");
        }
        let _ = fs::remove_file(&out);
    }
}
