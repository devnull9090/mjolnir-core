//! Launch a particular local film. Halo consumes one expiring request at
//! the signed-in main menu. Nothing is copied into the current autosave slot.
use super::{
    parse_film_header_meta, read_le_u32, real_directory, selected_dirs, upload, write_atomic,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const MOD: &str = "MJOLNIRReplay";
const SCRIPT: &str = include_str!("replay.lua");
const CAMPAIGN: &str = include_str!("../../../../../mods/MJOLNIRLobby/Scripts/campaign_launch.lua");
const REQUEST: &str = "play.json";
const REPLY: &str = "play_status.txt";
const TTL: u64 = 600;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Selection {
    film_name: String,
    profile: Option<String>,
    revision: String,
}

pub(super) fn revision(path: &Path, meta: &fs::Metadata) -> String {
    // Include the resolved directory. Even identical slot names in different
    // profiles must not be substituted if the original vanished during preflight.
    let mut digest = Sha256::new();
    digest.update(path.as_os_str().as_encoded_bytes());
    digest.update(meta.len().to_le_bytes());
    digest.update(
        meta.modified()
            .unwrap_or(UNIX_EPOCH)
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            .to_le_bytes(),
    );
    hex::encode(digest.finalize())
}

#[derive(Serialize, Deserialize, Debug)]
struct Request {
    // Only the launcher may expand an archive. The game receives a plain
    // validated BLF path, never the source archive or its wrapper metadata.
    #[serde(skip)]
    archive: Option<fs::File>,
    // The match's settings sit beside the archive. The unpacked copy carries
    // them after the film's end marker.
    #[serde(skip)]
    stamp: Vec<u8>,
    #[serde(default)]
    cu5: bool,
    id: String,
    at: u64,
    path: String,
    bytes: u64,
    map: String,
    ticks: u64,
    engine: u32,
    variant: String,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// Match the native Theater browser's engine / variant handoff to LevelLoader.
fn variant(engine: u32, name: &str) -> &'static str {
    match engine {
        1 => "forge",
        3 => "campaign",
        4 => "firefight",
        _ => {
            let name = name.to_ascii_lowercase();
            for mode in [
                "ctf",
                "koth",
                "king",
                "oddball",
                "infection",
                "zombie",
                "assault",
                "race",
                "juggernaut",
                "warfare",
                "forge",
            ] {
                if name.contains(mode) {
                    return match mode {
                        "king" => "koth",
                        "zombie" => "infection",
                        _ => mode,
                    };
                }
            }
            "slayer"
        }
    }
}

fn theater_path(path: &Path) -> Result<String, String> {
    // CreateFileA + the 256-byte saved film descriptor in mjolnir_theater.
    if path.file_name().is_none_or(|n| n.len() >= 128) {
        return Err("Theater needs a film name under 128 bytes.".into());
    }
    path.to_str()
        .filter(|p| {
            p.is_ascii() && p.len() < 256 && !p.bytes().any(|b| b.is_ascii_control() || b == b'"')
        })
        .map(str::to_owned)
        .ok_or_else(|| {
            "Halo’s Theater needs a shorter path using basic Latin characters (under 256 bytes)."
                .into()
        })
}

fn verified_prefix(file: &mut fs::File, length: u64) -> Result<Vec<u8>, String> {
    file.rewind().map_err(|e| e.to_string())?;
    let mut prefix = Vec::new();
    file.take(0x1f9b8)
        .read_to_end(&mut prefix)
        .map_err(|e| e.to_string())?;
    upload::check_complete(file, &prefix, length)?;
    Ok(prefix)
}

fn inspect(dirs: &[PathBuf], selection: &Selection) -> Result<Request, String> {
    let path = upload::find_film(dirs, &selection.film_name)?;
    let mut file = fs::File::open(&path).map_err(|e| format!("Unable to open the film. {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if revision(&path, &meta) != selection.revision {
        return Err("This recording changed. Refresh Theater and select it again.".into());
    }
    let stamp = mjolnir_film::stamp::trailer(&path);
    let (prefix, bytes, archive, path) = if super::archive::packed(&selection.film_name) {
        let (prefix, len) = super::archive::header(&mut file)?;
        (prefix, len, Some(file), String::new())
    } else {
        (
            verified_prefix(&mut file, meta.len())?,
            meta.len(),
            None,
            theater_path(&path)?,
        )
    };
    let header = parse_film_header_meta(&prefix);
    let ticks = header
        .tick_count
        .ok_or("This recording has no playable frames.")?;
    let map = header
        .map_code
        .filter(|code| {
            (1..=32).contains(&code.len())
                && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .ok_or("Halo could not identify the map in this recording.")?;
    let cu5 = header.build == Some(super::FilmBuild::CU5);
    let engine_offset = if cu5 { 0x1708 } else { 0x1ec8 };
    let engine = read_le_u32(&prefix, engine_offset).ok_or("Missing film engine.")?;
    if engine > 4 {
        return Err("This saved film engine is unsupported.".into());
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(Request {
        archive,
        stamp,
        cu5,
        id: format!("{:x}-{:x}", std::process::id(), time.as_nanos()),
        at: time.as_secs(),
        path,
        bytes,
        map,
        ticks,
        engine,
        variant: variant(engine, &selection.film_name).into(),
    })
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Setup {
    Ready,
    Install,
    Enable,
}

fn check_mods(mods: &Path) -> Result<Setup, String> {
    if !real_directory(mods) {
        return Err("Install the MJOLNIR runtime before playing recordings.".into());
    }
    let listed = crate::list_script_mods(mods);
    let enabled = |name: &str| listed.iter().any(|m| m.name == name && m.enabled);
    for (name, dependency) in [
        ("MJOLNIRLobby", "Scripts/ui.lua"),
        ("MJOLNIRLobby", "Scripts/maplive.lua"),
        ("MJOLNIRLobby", "Scripts/json.lua"),
        ("MJOLNIRTheater", "native/mjolnir_theater.dll"),
        ("MJOLNIRLevelLoader", "native/mjolnir_map_registry.dll"),
    ] {
        if !enabled(name) || !mods.join(name).join(dependency).is_file() {
            return Err(format!(
                "Install or enable {name} in My Mods before playing recordings."
            ));
        }
    }
    let dir = mods.join(MOD);
    match dir.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Setup::Install),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    let scripts = dir.join("Scripts");
    if !real_directory(&dir)
        || !real_directory(&scripts)
        || [("main.lua", SCRIPT), ("campaign_launch.lua", CAMPAIGN)]
            .iter()
            .any(|(name, data)| {
                let path = scripts.join(name);
                !path
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 2 * data.len() as u64)
                    // Git checkouts can differ in line endings across builds.
                    || !fs::read_to_string(path).is_ok_and(|s| s.lines().eq(data.lines()))
            })
    {
        return Err("The MJOLNIRReplay folder contains a different version or local changes. Back it up and remove it before enabling this helper.".into());
    }
    Ok(if enabled(MOD) {
        Setup::Ready
    } else {
        Setup::Enable
    })
}

fn ensure_helper(mods: &Path, setup: Setup, approved: bool) -> Result<(), String> {
    if setup == Setup::Ready {
        return Ok(());
    }
    if !approved {
        return Err("Select Play again to enable the replay helper.".into());
    }
    if setup == Setup::Install {
        let temp = tempfile::tempdir_in(mods)
            .map_err(|e| format!("Can't stage the replay helper. {e}"))?;
        let scripts = temp.path().join("Scripts");
        fs::create_dir(&scripts)
            .and_then(|_| fs::write(scripts.join("main.lua"), SCRIPT))
            .and_then(|_| fs::write(scripts.join("campaign_launch.lua"), CAMPAIGN))
            .and_then(|_| fs::rename(temp.path(), mods.join(MOD)))
            .map_err(|e| format!("Could not install the replay helper. {e}"))?;
    }
    crate::set_mod_enabled(mods, MOD, true)?;
    Ok(())
}

struct Context {
    mods: PathBuf,
    setup: Setup,
    running: bool,
}
fn context() -> Result<Context, String> {
    let launch = crate::LaunchContext::detect();
    if !launch.prepare_mods() || launch.status.mods_set_aside() {
        return Err("Playback needs modded play. Restore your mods and choose modded play in Launch method first.".into());
    }
    let bin = crate::ue4ss_settings_file(&launch.settings)
        .and_then(|p| p.parent()?.parent().map(Path::to_owned))
        .ok_or("Install UE4SS before playing a recording.")?;
    if !crate::check_ue4ss_dll(&bin).1 {
        return Err("Enable UE4SS in My Mods before playing a recording.".into());
    }
    let mods = bin.join("ue4ss/Mods");
    let setup = check_mods(&mods)?;
    let running = crate::game_running();
    if running && setup != Setup::Ready {
        return Err(
            "Close Halo once to enable direct replay playback, then select Play again.".into(),
        );
    }
    Ok(Context {
        mods,
        setup,
        running,
    })
}

fn resolve(selection: &Selection) -> Result<Request, String> {
    use super::FilmBuild;
    let request = inspect(&selected_dirs(selection.profile.as_deref())?, selection)?;
    let build = if request.cu5 {
        FilmBuild::CU5
    } else {
        FilmBuild::CU4
    };
    if let Some(issue) = build.issue(FilmBuild::installed()) {
        return Err(issue);
    }
    Ok(request)
}

#[tauri::command]
pub async fn check_replay_playback(selection: Selection) -> Result<Setup, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resolve(&selection)?;
        Ok(context()?.setup)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct Started {
    id: String,
    launched: bool,
}

struct Session {
    dir: PathBuf,
    id: String,
    at: u64,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn pending(dir: &Path) -> Option<Request> {
    serde_json::from_value(super::sidecar(&dir.join(REQUEST))?).ok()
}

fn remove_if_pending(session: &Session) -> bool {
    if let Some(p) = pending(&session.dir).filter(|p| p.id == session.id) {
        if fs::remove_file(session.dir.join(REQUEST)).is_ok() {
            let staged = staging_file(&session.dir, &session.id);
            if Path::new(&p.path) == staged {
                let _ = fs::remove_file(staged);
            }
            return true;
        }
    }
    false
}

fn state(session: &Session, time: u64) -> String {
    let value = super::sidecar(&session.dir.join(REPLY));
    let response = value
        .as_ref()
        .filter(|v| v["id"].as_str() == Some(&session.id))
        .and_then(|v| v["state"].as_str())
        .unwrap_or("waiting");
    // The helper can claim a request just before the menu timeout while
    // shaders are compiling. Allow its own loading deadline to finish.
    let deadline = if response == "loading" {
        TTL + 155
    } else {
        TTL
    };
    if time.saturating_sub(session.at) >= deadline
        && matches!(response, "waiting" | "waiting_menu" | "shaders" | "loading")
    {
        remove_if_pending(session);
        return "expired".into();
    }
    response.into()
}

fn staging_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("play-{id}.film"))
}

// A hard game exit can skip return-to-menu cleanup. Only consider the
// generated name for the last known request inside the helper directory.
fn discard_abandoned_stage(dir: &Path, id: &str) {
    let Some((pid, stamp)) = id.split_once('-') else {
        return;
    };
    if !(1..=8).contains(&pid.len())
        || !(1..=32).contains(&stamp.len())
        || !pid
            .bytes()
            .chain(stamp.bytes())
            .all(|b| b.is_ascii_hexdigit())
    {
        return;
    }
    let path = staging_file(dir, id);
    if path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        let _ = fs::remove_file(path);
    }
}

fn stage_archive(dir: &Path, request: &mut Request) -> Result<Option<PathBuf>, String> {
    let Some(mut source) = request.archive.take() else {
        return Ok(None);
    };
    let dest = staging_file(dir, &request.id);
    request.path = theater_path(&dest)?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("Cannot stage this film. {e}"))?;
    let len = super::archive::unpack(&mut source, tmp.as_file_mut(), false)?;
    let prefix = verified_prefix(tmp.as_file_mut(), len)?;
    let header = parse_film_header_meta(&prefix);
    if len != request.bytes
        || header.tick_count != Some(request.ticks)
        || header.map_code.as_ref() != Some(&request.map)
    {
        return Err("The recording changed while opening. Refresh Theater and try again.".into());
    }
    std::io::Seek::seek(tmp.as_file_mut(), std::io::SeekFrom::End(0))
        .and_then(|_| std::io::Write::write_all(tmp.as_file_mut(), &request.stamp))
        .map_err(|e| format!("Could not prepare playback. {e}"))?;
    request.bytes += request.stamp.len() as u64;
    tmp.persist_noclobber(&dest)
        .map_err(|e| format!("Could not prepare playback. {e}"))?;
    Ok(Some(dest))
}

fn send(
    dir: &Path,
    mut request: Request,
    running: bool,
    start: impl FnOnce() -> Result<(), String>,
) -> Result<Session, String> {
    if let Some(previous) = pending(dir) {
        if now().saturating_sub(previous.at) < TTL {
            return Err(
                "Another recording is waiting for Halo. Cancel it first or wait for it to expire."
                    .into(),
            );
        }
        if Path::new(&previous.path) == staging_file(dir, &previous.id) {
            discard_abandoned_stage(dir, &previous.id);
        }
    }
    if !running {
        if let Some(reply) = super::sidecar(&dir.join(REPLY)) {
            if let Some(id) = reply["id"].as_str() {
                discard_abandoned_stage(dir, id);
            }
        }
    }
    let staged = stage_archive(dir, &mut request)?;
    let launch = || -> Result<(), String> {
        if !running {
            start()?;
        }
        // Steam sign-in and launch preparation can take time. Start the expiry
        // window after launch succeeds. A failed launch leaves no play request.
        request.at = now();
        let bytes = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
        write_atomic(&dir.join(REQUEST), &bytes)
    };
    if let Err(e) = launch() {
        if let Some(file) = staged {
            let _ = fs::remove_file(file);
        }
        return Err(e);
    }
    Ok(Session {
        dir: dir.to_path_buf(),
        id: request.id,
        at: request.at,
    })
}

#[tauri::command]
pub async fn play_local_replay(
    selection: Selection,
    enable_helper: bool,
) -> Result<Started, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut session = SESSION.lock().map_err(|_| "Replay player unavailable.")?;
        if let Some(previous) = session.as_ref() {
            if matches!(
                state(previous, now()).as_str(),
                "waiting" | "waiting_menu" | "shaders" | "loading"
            ) {
                return Err("Another recording is already starting.".into());
            }
        }
        // Preflight may have just updated mods or changed the active install.
        let ctx = context()?;
        let request = resolve(&selection)?;
        ensure_helper(&ctx.mods, ctx.setup, enable_helper)?;
        let started = send(&ctx.mods.join(MOD), request, ctx.running, || crate::start_game(false, || Ok(())))?;
        let result = Started {
            id: started.id.clone(),
            launched: !ctx.running,
        };
        *session = Some(started);
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn replay_playback_status(id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let guard = SESSION.lock().map_err(|_| "Replay player unavailable.")?;
        let session = guard
            .as_ref()
            .filter(|s| s.id == id)
            .ok_or("Recording request replaced.")?;
        Ok(state(session, now()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cancel_replay_playback(id: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = SESSION.lock().map_err(|_| "Replay player unavailable.")?;
        let removed = guard
            .as_ref()
            .is_some_and(|s| s.id == id && remove_if_pending(s));
        if removed {
            *guard = None;
        }
        Ok(removed)
    })
    .await
    .map_err(|e| e.to_string())?
}
