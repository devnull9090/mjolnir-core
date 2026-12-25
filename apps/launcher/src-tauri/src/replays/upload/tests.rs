use super::*;
use crate::replays::fixtures::film;
use flate2::read::GzDecoder;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;
use tempfile::TempDir;

const NAME: &str = "match.film";
const MARKER: &str = "match.film.uploaded.json";
const BOOKMARKS: &str = "match.film.bookmarks.json";

fn sample() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(NAME), film(true)).unwrap();
    fs::write(
        dir.path().join(BOOKMARKS),
        json!([
            { "label": " Flag ", "kind": "capture", "player_index": 2, "t_ms": 1000, "tick": 60 },
            { "label": "No", "kind": "invalid kind", "player_index": 19, "t_ms": 1000, "tick": 60 },
            { "label": "" }, "malformed"
        ])
        .to_string(),
    )
    .unwrap();
    dir
}

fn review(dir: &TempDir) -> Prepared {
    prepare(&[dir.path().to_owned()], NAME).unwrap()
}

#[test]
fn each_save_folder_keeps_its_own_recording_and_bookmarks() {
    use crate::replays::{film_dirs_for, game_roots, library, resolve_profile};
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path();
    let [steam, xbox] = game_roots(local);
    let defaults = film_dirs_for(local, false);
    let first = steam.join("Saved__mj1/BlamData/autosave");
    let second = xbox.join("Saved__mj1/BlamData/autosave");
    let unrelated = steam.join("Other/BlamData/autosave");
    for (n, dir) in [&defaults[0], &first, &second, &unrelated]
        .iter()
        .enumerate()
    {
        fs::create_dir_all(dir).unwrap();
        let mut bytes = film(false);
        bytes[0x45c..0x460].copy_from_slice(&(600_u32 * (1 + n as u32)).to_le_bytes());
        fs::write(dir.join(NAME), bytes).unwrap();
        fs::write(
            dir.join(BOOKMARKS),
            json!([{
                "label":format!("Player {n}"), "kind":"kill", "player_index":0,
                "t_ms":100,"tick":6
            }])
            .to_string(),
        )
        .unwrap();
    }
    let entries = library(local, &defaults).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries.iter().filter(|r| r.profile.is_none()).count(), 1);
    for (profile, expected, label, duration) in [
        ("Saved__mj1", &first, "Player 1", 20000),
        ("Xbox · Saved__mj1", &second, "Player 2", 30000),
    ] {
        let row = entries
            .iter()
            .find(|e| e.profile.as_deref() == Some(profile))
            .unwrap();
        assert_eq!(row.duration_ms, Some(duration));
        let selected = resolve_profile(local, profile).unwrap();
        assert_eq!(&selected, std::slice::from_ref(expected));
        let reviewed = prepare(&selected, NAME).unwrap();
        assert_eq!(reviewed.preview.duration_ms, duration);
        assert_eq!(reviewed.preview.bookmarks[0].label, label);
        let json = serde_json::to_string(&reviewed.preview).unwrap();
        assert!(!json.contains("Saved__mj1"));
        assert!(!expected.join(MARKER).exists());
    }
    for invalid in ["", "Other", "Saved__mj1/../Other", "Saved__mj2", "Saved"] {
        assert!(resolve_profile(local, invalid).is_err());
    }
    fs::rename(&first, first.with_file_name("old")).unwrap();
    assert!(resolve_profile(local, "Saved__mj1").is_err());
    assert_eq!(library(local, &defaults).unwrap().len(), 2);
    assert_eq!(film_dirs_for(local, false), defaults);
}

#[test]
fn local_review_preserves_native_identity_and_both_film_layouts() {
    let dir = sample();
    for cu5 in [false, true] {
        let mut raw = film(cu5);
        let stamp = if cu5 { 0x2a4 } else { 0x3d4 };
        raw[stamp..stamp + 11].copy_from_slice(b"workstation");
        fs::write(dir.path().join(NAME), &raw).unwrap();
        let prepared = review(&dir);
        let p = prepared.preview;
        assert_eq!(
            p.host_match_id,
            hex::encode(Sha256::digest(&raw[..ID_PREFIX]))[..32]
        );
        assert_eq!(p.map_code, "BGL");
        assert_eq!(p.game_type, "multiplayer");
        assert_eq!(
            (p.tick_rate, p.tick_count, p.duration_ms),
            (60, 5400, 90000)
        );
        assert_eq!(p.bookmarks.len(), 1);
        assert_eq!(p.bookmarks[0].label, "Flag");
        assert_eq!(p.compressed_bytes, prepared.payload.len() as u64);
        assert_eq!(p.sha256, hex::encode(Sha256::digest(&prepared.payload)));
        let mut decoded = vec![];
        GzDecoder::new(&prepared.payload[..])
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, film(cu5));
        assert_eq!(fs::read(dir.path().join(NAME)).unwrap(), raw);
        assert!(!dir.path().join(MARKER).exists());
    }
}

#[test]
fn upload_requires_a_complete_local_recording_within_the_hub_limits() {
    let dir = sample();
    let folders = [dir.path().to_owned()];
    for name in [
        "../match.film",
        "C:\\match.film",
        "match.film.temp",
        ".film",
    ] {
        assert!(prepare(&folders, name).is_err());
    }
    let header = parse_film_header_meta(&film(true));
    assert!(issue(MAX_DECOMPRESSED_REPLAY_BYTES + 1, &header).is_some());
    let mut raw = film(true);
    raw[0x32c..0x330].copy_from_slice(&1_329_295_u32.to_le_bytes());
    fs::write(dir.path().join(NAME), &raw).unwrap();
    assert!(prepare(&folders, NAME).err().unwrap().contains("six hours"));
    for offset in [0, 0x30, 0x210, 0x1f1f0, 0x20400 - 21] {
        let mut broken = film(true);
        broken[offset] = 0;
        fs::write(dir.path().join(NAME), &broken).unwrap();
        assert!(prepare(&folders, NAME).is_err(), "Offset {offset:#x}");
    }
    fs::write(dir.path().join("夏.film"), film(true)).unwrap();
    let preview = prepare(&folders, "夏.film").unwrap().preview;
    assert!(preview.film_name.starts_with("replay-"));
    assert!(preview.film_name.ends_with(".film"));
}

#[test]
fn only_the_latest_review_can_publish_and_only_once() {
    let dir = sample();
    let pending = Pending::default();
    let old = pending.begin().unwrap();
    let current = pending.begin().unwrap();
    let second = pending.stage(current, review(&dir)).unwrap();
    assert!(pending.stage(old, review(&dir)).is_err());
    assert!(pending.take(old).is_err());
    let selected = pending.take(second.ticket).unwrap();
    assert!(pending.take(second.ticket).is_err());
    fs::write(dir.path().join(NAME), b"changed").unwrap();
    assert!(publish("invalid", "", selected, false)
        .err()
        .unwrap()
        .contains("changed after review"));
}

struct Request {
    line: String,
    headers: String,
    body: Vec<u8>,
}

fn server(responses: Vec<(u16, Value)>) -> (String, thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut requests = vec![];
        for (status, response) in responses {
            let (mut conn, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&conn);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = String::new();
            let mut size = 0;
            loop {
                let mut raw = String::new();
                reader.read_line(&mut raw).unwrap();
                let header = raw.to_ascii_lowercase();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(length) = header.strip_prefix("content-length:") {
                    size = length.trim().parse().unwrap();
                }
                headers.push_str(&header);
            }
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            requests.push(Request {
                line,
                headers,
                body,
            });
            let json = response.to_string();
            write!(conn, "HTTP/1.1 {status} Result\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len()).unwrap();
        }
        requests
    });
    (api, handle)
}

fn announce() -> Value {
    json!({"id": "test-1", "upload": {
        "url": "/matches/replays/test-1/file", "method": "PUT", "max_bytes": 24 * 1024 * 1024
    }})
}

#[test]
fn manual_share_sends_only_the_reviewed_bytes_and_chosen_bookmarks() {
    for include in [false, true] {
        let dir = sample();
        let film = review(&dir);
        let bytes = film.payload.clone();
        let receipt = json!({"id": "test-1", "bytes": bytes.len(), "sha256": film.preview.sha256});
        let (api, handle) = server(vec![(201, announce()), (200, receipt)]);
        let result = publish(&api, "test-key", film, include).unwrap();
        let requests = handle.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0]
            .line
            .starts_with("POST /api/v1/matches/replays "));
        assert!(requests[1]
            .line
            .starts_with("PUT /api/v1/matches/replays/test-1/file "));
        assert!(requests
            .iter()
            .all(|r| r.headers.contains("authorization: bearer test-key")));
        assert!(requests[1]
            .headers
            .contains("content-type: application/octet-stream"));
        let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
        assert_eq!(body["auto_uploaded"], false);
        assert_eq!(body["encoding"], "gzip");
        assert_eq!(body["film_name"], format!("replay-{}.film", &body["host_match_id"].as_str().unwrap()[..12]));
        assert!(body.get("path").is_none() && body.get("ticket").is_none());
        assert_eq!(
            body["bookmarks"].as_array().unwrap().len(),
            usize::from(include)
        );
        assert_eq!(requests[1].body, bytes);
        assert!(result.marker_saved);
        assert_eq!(result.url, replay_url(&api, "test-1"));
        let marker = sidecar(&dir.path().join(MARKER)).unwrap();
        assert_eq!(marker["url"], result.url);
    }
}

#[test]
fn rejects_a_different_destination_or_receipt_without_marking_the_film_shared() {
    let dir = sample();
    let mut wrong = announce();
    wrong["upload"]["url"] = json!("https://not-the-hub.invalid/");
    for (responses, expected) in [
        (vec![(201, wrong)], "destination"),
        (vec![(201, json!({"id":"test-1"}))], "destination"),
        (vec![(401, json!({}))], "Sign in"),
        (vec![(409, json!({}))], "Another account"),
        (
            vec![
                (201, announce()),
                (200, json!({"id":"test-1","sha256":"wrong","bytes":1})),
            ],
            "receipt",
        ),
    ] {
        let (api, handle) = server(responses);
        let reason = publish(&api, "test", review(&dir), false).err().unwrap();
        assert!(reason.contains(expected), "{reason}");
        handle.join().unwrap();
        assert!(!dir.path().join(MARKER).exists());
    }
    // A successful retry for the same account needs no PUT.
    let (api, handle) = server(vec![(200, json!({"id":"test-1"}))]);
    let result = publish(&api, "test", review(&dir), false).unwrap();
    assert!(result.marker_saved);
    assert_eq!(handle.join().unwrap().len(), 1);
}

#[test]
fn archived_films_review_only_the_inner_game_film() {
    let tmp = tempfile::tempdir().unwrap();
    let raw = film(true);
    let saved = crate::replays::fixtures::archive(&raw);
    let path = tmp.path().join("archive.filmhce");
    fs::write(&path, &saved).unwrap();
    let reviewed = prepare(&[tmp.path().to_owned()], "archive.filmhce").unwrap();
    assert!(reviewed.preview.film_name.starts_with("replay-"));
    assert_eq!(reviewed.source_bytes, saved.len() as u64);
    assert_eq!(reviewed.preview.raw_bytes, raw.len() as u64);
    let mut content = Vec::new();
    GzDecoder::new(reviewed.payload.as_slice())
        .read_to_end(&mut content)
        .unwrap();
    assert_eq!(content, raw);
    assert_eq!(fs::read(&path).unwrap(), saved);

    // With the match's settings beside it, the shared copy ends in them.
    let stamp = mjolnir_film::stamp::Stamp::from_line("BGL\tslayer\tbots=0", None).unwrap();
    stamp.save(&path).unwrap();
    let reviewed = prepare(&[tmp.path().to_owned()], "archive.filmhce").unwrap();
    content.clear();
    GzDecoder::new(reviewed.payload.as_slice())
        .read_to_end(&mut content)
        .unwrap();
    assert!(content.starts_with(&raw));
    assert_eq!(reviewed.preview.raw_bytes, content.len() as u64);
    let shared = tmp.path().join("shared.film");
    fs::write(&shared, &content).unwrap();
    assert_eq!(mjolnir_film::stamp::load(&shared), Some(stamp));
}
