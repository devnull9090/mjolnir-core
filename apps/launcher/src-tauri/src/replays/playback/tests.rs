use super::*;
use crate::replays::{fixtures::film, library, resolve_profile};
use serde_json::json;
use std::cell::Cell;
use tempfile::TempDir;

const NAME: &str = "capture_ctf.film";

fn select(dir: &Path, name: &str, data: &[u8]) -> Selection {
    let file = dir.join(name);
    fs::create_dir_all(dir).unwrap();
    fs::write(&file, data).unwrap();
    Selection {
        film_name: name.to_owned(),
        profile: None,
        revision: revision(&file, &fs::metadata(&file).unwrap()),
    }
}

fn sample(cu5: bool) -> (TempDir, Request) {
    let temp = tempfile::tempdir().unwrap();
    let selection = select(temp.path(), NAME, &film(cu5));
    let req = inspect(&[temp.path().to_owned()], &selection).unwrap();
    (temp, req)
}

#[test]
fn film_layout_matches_the_game_before_queuing_a_request() {
    use super::super::FilmBuild::{CU4, CU5};
    for (data, build, other) in [(film(true), CU5, CU4), (film(false), CU4, CU5)] {
        assert_eq!(parse_film_header_meta(&data).build, Some(build));
        assert!(build.issue(Some(other)).is_some());
        assert!(build.issue(Some(build)).is_none());
        assert!(build.issue(None).is_none());
    }
}

#[test]
fn launch_targets_the_exact_profile_and_never_moves_a_film() {
    use crate::replays::{film_dirs_for, game_roots};
    let temp = tempfile::tempdir().unwrap();
    let local = temp.path();
    let roots = game_roots(local);
    let defaults = film_dirs_for(local, false);
    let alt = roots[0].join("Saved__mj2/BlamData/autosave");
    let xbox = roots[1].join("Saved__mj2/BlamData/autosave");
    for path in [&defaults[0], &alt, &xbox] {
        select(path, NAME, &film(false));
    }
    let bookmarks = alt.join(format!("{NAME}.bookmarks.json"));
    fs::write(&bookmarks, b"[]").unwrap();
    let entries = library(local, &defaults).unwrap();
    assert_eq!(entries.len(), 3);
    for (profile, path) in [("Saved__mj2", &alt), ("Xbox · Saved__mj2", &xbox)] {
        let row = entries
            .iter()
            .find(|r| r.profile.as_deref() == Some(profile))
            .unwrap();
        let sel = Selection {
            film_name: row.film_name.clone(),
            profile: row.profile.clone(),
            revision: row.revision.clone(),
        };
        let dirs = resolve_profile(local, profile).unwrap();
        let req = inspect(&dirs, &sel).unwrap();
        assert_eq!(Path::new(&req.path), path.join(NAME));
        assert_eq!(req.map, "BGL");
        assert!(
            inspect(&defaults, &sel).is_err(),
            "namesakes must never be substituted"
        );
        assert_eq!(fs::read(path.join(NAME)).unwrap(), film(false));
    }
    assert_eq!(fs::read(&bookmarks).unwrap(), b"[]");
    assert_eq!(fs::read_dir(&defaults[0]).unwrap().count(), 1);
}

#[test]
fn native_handoff_reads_both_envelopes_and_does_not_apply_upload_limits() {
    for cu5 in [false, true] {
        let (temp, req) = sample(cu5);
        assert_eq!(req.engine, 2);
        assert_eq!(req.ticks, 5400);
        assert_eq!(req.map, "BGL");
        assert_eq!(req.variant, "ctf");
        assert_eq!(req.bytes, film(cu5).len() as u64);
        let mut long = film(cu5);
        let offset = if cu5 { 0x32c } else { 0x45c };
        let ticks = 7u32 * 60 * 60 * 60;
        long[offset..offset + 4].copy_from_slice(&ticks.to_le_bytes());
        let selection = select(temp.path(), NAME, &long);
        let result = inspect(&[temp.path().to_owned()], &selection).unwrap();
        assert_eq!(result.ticks, u64::from(ticks));
    }
    assert_eq!(variant(1, NAME), "forge");
    assert_eq!(variant(3, NAME), "campaign");
    assert_eq!(variant(4, NAME), "firefight");
    assert_eq!(variant(2, "king.film"), "koth");
    assert_eq!(variant(2, "zombie.film"), "infection");
    assert_eq!(variant(2, "match.film"), "slayer");
}

#[test]
fn validation_rejects_replaced_missing_incomplete_and_invalid_films() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let dirs = [dir.to_owned()];
    let mut selection = select(dir, NAME, &film(false));
    fs::write(dir.join(NAME), b"swapped").unwrap();
    assert!(inspect(&dirs, &selection).unwrap_err().contains("changed"));
    fs::remove_file(dir.join(NAME)).unwrap();
    assert!(inspect(&dirs, &selection).is_err());
    selection.film_name = "../capture_ctf.film".into();
    assert!(inspect(&dirs, &selection).is_err());
    let long_name = format!("{}.film", "x".repeat(123));
    assert!(inspect(&dirs, &select(dir, &long_name, &film(true)))
        .unwrap_err()
        .contains("128"));
    for offset in [0, 0x30, 0x340, 0x1f9a8, film(false).len() - 21, 0x1ec8] {
        let mut bytes = film(false);
        bytes[offset] = 0xff;
        assert!(
            inspect(&dirs, &select(dir, NAME, &bytes)).is_err(),
            "offset {offset:#x}"
        );
    }
    let mut bytes = film(true);
    bytes[0x7f8..0x7fc].copy_from_slice(b"A B\0");
    assert!(inspect(&dirs, &select(dir, NAME, &bytes)).is_err());
    let mut bytes = film(true);
    bytes[0x32c..0x330].fill(0);
    assert!(inspect(&dirs, &select(dir, NAME, &bytes)).is_err());
}

#[test]
fn replay_request_waits_for_successful_start_and_is_single_use() {
    let (temp, req) = sample(false);
    let dir = temp.path();
    assert!(send(dir, req, false, || Err("launch failed".into())).is_err());
    assert!(!dir.join(REQUEST).exists());
    let (_second, req) = sample(true);
    let started = Cell::new(false);
    let session = send(dir, req, false, || {
        assert!(!dir.join(REQUEST).exists());
        started.set(true);
        Ok(())
    })
    .unwrap();
    assert!(started.get());
    assert_eq!(pending(dir).unwrap().id, session.id);
    let (_more, next) = sample(false);
    assert!(send(dir, next, false, || panic!("queued twice")).is_err());
    let other = Session {
        id: "old".into(),
        dir: dir.into(),
        at: session.at,
    };
    assert!(!remove_if_pending(&other));
    assert!(remove_if_pending(&session));
    assert!(!remove_if_pending(&session));
    let (_more, req) = sample(false);
    send(dir, req, true, || panic!("started a second game")).unwrap();
}

#[test]
fn stale_responses_do_not_report_success_and_pending_requests_expire() {
    let (temp, req) = sample(true);
    let dir = temp.path();
    let session = send(dir, req, true, || unreachable!()).unwrap();
    let respond = |id: &str, status: &str| {
        write_atomic(
            &dir.join(REPLY),
            &serde_json::to_vec(&json!({"id":id,"state":status})).unwrap(),
        )
        .unwrap();
    };
    respond("different", "playing");
    assert_eq!(state(&session, session.at), "waiting");
    respond(&session.id, "shaders");
    assert_eq!(state(&session, session.at + TTL - 1), "shaders");
    respond(&session.id, "loading");
    assert_eq!(state(&session, session.at + TTL), "loading");
    respond(&session.id, "shaders");
    assert_eq!(state(&session, session.at + TTL), "expired");
    assert!(!dir.join(REQUEST).exists());
    respond(&session.id, "playing");
    assert_eq!(state(&session, session.at + TTL), "playing");
}

#[test]
fn interrupted_archive_cleanup_only_touches_the_previous_staged_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let film = dir.join("saved.film");
    let staged = staging_file(dir, "a1-3f");
    let next = staging_file(dir, "a1-42");
    for path in [&film, &staged, &next] {
        fs::write(path, "data").unwrap();
    }
    discard_abandoned_stage(dir, "../saved");
    write_atomic(&dir.join(REPLY), br#"{"id":"a1-3f","state":"playing"}"#).unwrap();
    let (_first, req) = sample(true);
    let active = send(dir, req, true, || unreachable!()).unwrap();
    assert!(staged.is_file());
    assert!(remove_if_pending(&active));
    let (_second, req) = sample(true);
    send(dir, req, false, || Ok(())).unwrap();
    assert!(!staged.exists());
    assert!(film.is_file() && next.is_file());
}

fn fake_mods() -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("mods.txt"),
        "; custom\r\nMJOLNIRLobby : 1\r\nMJOLNIRTheater : 1\r\nMJOLNIRLevelLoader : 1\r\n",
    )
    .unwrap();
    for file in [
        "MJOLNIRLobby/Scripts/ui.lua",
        "MJOLNIRLobby/Scripts/maplive.lua",
        "MJOLNIRLobby/Scripts/json.lua",
        "MJOLNIRTheater/native/mjolnir_theater.dll",
        "MJOLNIRLevelLoader/native/mjolnir_map_registry.dll",
    ] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"placeholder").unwrap();
    }
    temp
}

#[test]
fn enabling_requires_consent_preserves_user_mods_and_never_overwrites_edits() {
    let temp = fake_mods();
    let mods = temp.path();
    let list = mods.join("mods.txt");
    let original = fs::read_to_string(&list).unwrap();
    assert_eq!(check_mods(mods).unwrap(), Setup::Install);
    assert!(ensure_helper(mods, Setup::Install, false).is_err());
    assert!(!mods.join(MOD).exists());
    assert_eq!(fs::read_to_string(&list).unwrap(), original);
    ensure_helper(mods, Setup::Install, true).unwrap();
    assert_eq!(check_mods(mods).unwrap(), Setup::Ready);
    assert_eq!(
        fs::read_to_string(&list).unwrap(),
        format!("{original}MJOLNIRReplay : 1\r\n")
    );
    crate::set_mod_enabled(mods, MOD, false).unwrap();
    assert_eq!(check_mods(mods).unwrap(), Setup::Enable);
    assert!(ensure_helper(mods, Setup::Enable, false).is_err());
    ensure_helper(mods, Setup::Enable, true).unwrap();
    assert_eq!(check_mods(mods).unwrap(), Setup::Ready);
    let main = mods.join(MOD).join("Scripts/main.lua");
    fs::write(&main, SCRIPT.lines().collect::<Vec<_>>().join("\r\n")).unwrap();
    assert_eq!(check_mods(mods).unwrap(), Setup::Ready);
    fs::write(&main, b"user edits").unwrap();
    assert!(check_mods(mods).unwrap_err().contains("local changes"));
    assert_eq!(fs::read(&main).unwrap(), b"user edits");
}

#[test]
fn dependency_checks_block_disabled_or_missing_mods() {
    let temp = fake_mods();
    let mods = temp.path();
    crate::set_mod_enabled(mods, "MJOLNIRTheater", false).unwrap();
    assert!(check_mods(mods).unwrap_err().contains("MJOLNIRTheater"));
    crate::set_mod_enabled(mods, "MJOLNIRTheater", true).unwrap();
    fs::remove_file(mods.join("MJOLNIRLobby/Scripts/ui.lua")).unwrap();
    assert!(check_mods(mods).unwrap_err().contains("MJOLNIRLobby"));
    assert!(!mods.join(MOD).exists());
}

#[test]
fn cu5_archive_queues_only_validated_blf_and_removes_cancelled_staging() {
    let local = tempfile::tempdir().unwrap();
    let helper = tempfile::tempdir().unwrap();
    let dir = local.path();
    let raw = film(true);
    let wrapped = crate::replays::fixtures::archive(&raw);
    let name = "test.filmhce";
    let selected = select(dir, name, &wrapped);
    let request = || inspect(&[dir.to_owned()], &selected).unwrap();
    let movie = request();
    assert!(movie.cu5);
    assert_eq!(movie.bytes, raw.len() as u64);
    assert_eq!(movie.map, "BGL");
    let standalone = helper.path();
    let stage = staging_file(standalone, &movie.id);
    let session = send(standalone, movie, true, || unreachable!()).unwrap();
    let queued = pending(standalone).unwrap();
    assert_eq!(Path::new(&queued.path), stage);
    assert_eq!(fs::read(&stage).unwrap(), raw);
    assert!(remove_if_pending(&session));
    assert!(!stage.exists());
    assert!(send(standalone, request(), false, || Err("cancelled".into())).is_err());
    assert_eq!(standalone.read_dir().unwrap().count(), 0);
    assert_eq!(fs::read(dir.join(name)).unwrap(), wrapped);

    // The staged copy carries the match's settings, and its size says so.
    let stamp = mjolnir_film::stamp::Stamp::from_line("BGL\tslayer\tbots=0", None).unwrap();
    stamp.save(&dir.join(name)).unwrap();
    let session = send(standalone, request(), true, || unreachable!()).unwrap();
    let queued = pending(standalone).unwrap();
    let staged = fs::read(&queued.path).unwrap();
    assert!(staged.starts_with(&raw));
    assert_eq!(queued.bytes, staged.len() as u64);
    assert_eq!(
        mjolnir_film::stamp::load(Path::new(&queued.path)),
        Some(stamp)
    );
    assert!(remove_if_pending(&session));
    let mut bad = film(true);
    let end = bad.len() - 21;
    bad[end] = 0;
    let broken = select(dir, name, &crate::replays::fixtures::archive(&bad));
    let movie = inspect(&[dir.to_owned()], &broken).unwrap();
    assert!(send(standalone, movie, false, || panic!(
        "launched a broken stream"
    ))
    .is_err());
    assert_eq!(standalone.read_dir().unwrap().count(), 0);
}

#[test]
fn a_downloaded_film_plays_with_the_stamp_at_its_end() {
    let local = tempfile::tempdir().unwrap();
    let helper = tempfile::tempdir().unwrap();
    let source = local.path().join("source.film");
    let stamp = mjolnir_film::stamp::Stamp::from_line("BGL\tslayer\tbots=0", None).unwrap();
    fs::write(&source, b"x").unwrap();
    stamp.save(&source).unwrap();
    let mut data = film(true);
    data.extend(mjolnir_film::stamp::trailer(&source));

    let selected = select(local.path(), "replay-1.film", &data);
    let request = inspect(&[local.path().to_owned()], &selected).unwrap();
    let session = send(helper.path(), request, true, || unreachable!()).unwrap();
    let queued = pending(helper.path()).unwrap();
    assert_eq!(queued.bytes, data.len() as u64);
    assert_eq!(
        mjolnir_film::stamp::load(Path::new(&queued.path)),
        Some(stamp)
    );
    assert!(remove_if_pending(&session));
}
