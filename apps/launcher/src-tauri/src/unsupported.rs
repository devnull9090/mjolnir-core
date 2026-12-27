//! Single-player mods and reversible session isolation.
//!
//! Multiplayer checks the actual mounted files against the enabled maps,
//! dependencies and approved runtime scripts. The separate store/EAC scan
//! still identifies every mod container regardless of online eligibility.
//!
//! Moving aside is a rename into `<install>/MJOLNIR-set-aside/<unix time>/`,
//! on the same volume as the game, so it is instant and cannot half-copy a
//! multi-gigabyte container. Every move is written to `set_aside.json` in the
//! launcher's config folder before the next one starts, and appended to
//! `set_aside.log`. Nothing here deletes a file: a move back that would land
//! on a file of the same name (the player put the mod back by hand) leaves
//! the set-aside copy where it is and says so.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The folder beside `Meteorite` that holds set-aside mods.
pub const SET_ASIDE_DIR: &str = "MJOLNIR-set-aside";

// Only the helpers distributed with the runtime bundle.
const RUNTIME_HELPERS: &[&str] = &["BPML_GenericFunctions", "BPModLoaderMod", "Keybinds", "shared"];

const CONTAINER_EXTS: &[&str] = &["pak", "utoc", "ucas", "sig"];

/// One unsupported mod: a pak container (its files grouped by name) or a
/// UE4SS mod folder.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct UnsupportedMod {
    /// `"pak"`, `"hub"` or `"ue4ss"`.
    pub kind: String,
    /// The container's name without extension, or the mod folder's name.
    pub name: String,
    /// Paths relative to the install root, `/`-separated.
    pub files: Vec<String>,
    pub bytes: u64,
}

/// One file or folder moved aside.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
    pub kind: String,
    pub at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    entries: Vec<Moved>,
}

#[derive(Debug, Default, Serialize)]
pub struct SetAsideResult {
    pub moved: usize,
    /// What could not be moved, and why (the game holding it open).
    pub failed: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct RestoreResult {
    pub restored: usize,
    /// Left in the set-aside folder: something of the same name is back in
    /// its place. The path of the copy kept, for the player to sort out.
    pub kept: Vec<String>,
}

/// Where the ledger and its log live: the launcher's config folder, or a
/// scratch folder under test so a test run never touches a real ledger.
fn state_dir() -> PathBuf {
    #[cfg(test)]
    return std::env::temp_dir().join("mjolnir-unsupported-state");
    #[cfg(not(test))]
    crate::hub::config_dir()
}

fn ledger_path() -> PathBuf {
    state_dir().join("set_aside.json")
}

fn log_path() -> PathBuf {
    state_dir().join("set_aside.log")
}

fn load_ledger() -> Ledger {
    fs::read_to_string(ledger_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_ledger(ledger: &Ledger) -> Result<(), String> {
    fs::create_dir_all(state_dir()).map_err(|e| e.to_string())?;
    let tmp = ledger_path().with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(ledger).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, ledger_path()).map_err(|e| e.to_string())
}

fn log(line: &str) {
    let _ = fs::create_dir_all(state_dir());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{} {line}", now());
    }
    eprintln!("set aside: {line}");
}

/// Held across a whole move aside or move back: the watcher a launch starts
/// and the next launch's own restore can otherwise run at once.
static MOVING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn moving() -> std::sync::MutexGuard<'static, ()> {
    MOVING.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ─── Classification ─────────────────────────────────────────────────────

pub(crate) fn split_ext(name: &str) -> Option<(&str, String)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    CONTAINER_EXTS.contains(&ext.as_str()).then_some((stem, ext))
}

/// `pakchunk<digits>` at the start of `stem`, and what follows it.
fn after_chunk_number(stem: &str) -> Option<(&str, &str)> {
    let lower_ok = stem.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("pakchunk"));
    if !lower_ok {
        return None;
    }
    let rest = &stem[8..];
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    (digits > 0).then(|| rest.split_at(digits))
}

/// A container the game itself ships. Only in Paks itself, never a subfolder.
pub(crate) fn is_game_container(stem: &str, ext: &str) -> bool {
    if stem.eq_ignore_ascii_case("global") {
        return ext == "utoc" || ext == "ucas";
    }
    let Some((_, rest)) = after_chunk_number(stem) else {
        return false;
    };
    let rest = rest.to_ascii_lowercase();
    let rest = rest.strip_prefix("optional").unwrap_or(&rest);
    rest == "-windows" || rest == "-wingdk"
}

/// A container MJOLNIR put there: `pakchunk<N>-MJOLNIR…`, with any chunk
/// number. The number is no longer ours to reserve (the launcher hands out
/// local numbers from 10000 up, docs/chunk_numbering.md), so the marker is
/// what says whose a container is.
pub(crate) fn is_mjolnir_container(stem: &str) -> bool {
    let Some((_, rest)) = after_chunk_number(stem) else {
        return false;
    };
    rest.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("-MJOLNIR"))
}

/// Whether a container file is unsupported. `rel` is its path below Paks,
/// `/`-separated.
pub fn pak_file_unsupported(rel: &str) -> bool {
    let (dir, name) = match rel.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, rel),
    };
    let Some((stem, ext)) = split_ext(name) else {
        return false;
    };
    // MJOLNIR installs and mounts its containers in Paks itself, as the game
    // ships its own: one in a subfolder (`~mods`, `LogicMods`) is someone
    // else's, named to pass. The game mounts those folders too, so before
    // this a `pakchunk1-MJOLNIRx.pak` in `~mods` passed for ours.
    if dir.is_some() {
        return true;
    }
    !(is_mjolnir_container(stem) || is_game_container(stem, &ext))
}

type HelperFiles = BTreeMap<String, BTreeSet<String>>;

fn ue4ss_mod_unsupported(name: &str, enabled: bool, known: &HelperFiles) -> bool {
    enabled && !crate::hub::online::runtime_script(name) && !known.contains_key(name)
}

/// Every file below `dir`, as paths relative to it, `/`-separated.
pub(crate) fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, u64)>) {
    // Store cleanup and diagnostics still collect every readable entry.
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        match entry.file_type() {
            Ok(t) if t.is_dir() => walk(&entry.path(), &path, out),
            Ok(t) if t.is_file() => {
                out.push((path, entry.metadata().map(|m| m.len()).unwrap_or(0)))
            }
            _ => {}
        }
    }
}

fn walk_checked(dir: &Path, rel: &str, out: &mut Vec<(String, u64)>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().into_string()
            .map_err(|_| std::io::Error::other("Cannot read a game file name"))?;
        let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk_checked(&entry.path(), &path, out)?;
        } else if kind.is_file() {
            out.push((path, entry.metadata()?.len()));
        } else {
            return Err(std::io::Error::other("Cannot verify a linked game folder or file"));
        }
    }
    Ok(())
}

/// The unsupported containers under `paks`, grouped by directory and name.
pub(crate) fn scan_paks(paks: &Path, paks_rel: &str) -> Vec<UnsupportedMod> {
    let mut files = Vec::new();
    walk(paks, "", &mut files);
    group_containers(files, paks_rel, None)
}

/// The store scan keeps its own policy. Multiplayer only accepts a container
/// at its planned location, including the local chunk number and load order.
pub(crate) fn group_containers(
    files: Vec<(String, u64)>,
    paks_rel: &str,
    inventory: Option<&crate::hub::online::Inventory>,
) -> Vec<UnsupportedMod> {
    let mut groups: BTreeMap<String, UnsupportedMod> = BTreeMap::new();
    for (rel, size) in files {
        let Some((stem, ext)) = split_ext(&rel) else { continue };
        let root_file = !stem.contains('/');
        if root_file && is_game_container(stem, &ext) { continue; }
        if let Some(online) = inventory {
            if root_file && online.permits(stem, &ext) { continue; }
        } else if !pak_file_unsupported(&rel) {
            continue;
        }
        let (key, name, kind) = match inventory.and_then(|i| i.extra(stem)) {
            Some((slug, name)) => (format!("hub:{slug}"), name.clone(), "hub"),
            None => (stem.to_ascii_lowercase(), stem.rsplit('/').next().unwrap_or(stem).to_string(), "pak"),
        };
        let group = groups.entry(key).or_insert_with(|| UnsupportedMod {
            kind: kind.into(), name, files: Vec::new(), bytes: 0,
        });
        group.files.push(format!("{paks_rel}/{rel}"));
        group.bytes += size;
    }
    groups.into_values().collect()
}

fn enabled_in_mods_txt(mods: &Path) -> std::io::Result<BTreeSet<String>> {
    let text = match fs::read_to_string(mods.join("mods.txt")) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(e),
    };
    Ok(text.trim_start_matches('\u{feff}').lines()
        .filter(|l| !l.trim_start().starts_with(';'))
        .filter_map(|l| l.split_once(':'))
        .filter(|(_, v)| v.split([';', '#']).next().is_some_and(|s| s.trim() == "1"))
        .map(|(n, _)| n.trim().to_ascii_lowercase())
        .collect())
}

fn known_ue4ss_mods() -> HelperFiles {
    let mut known = HelperFiles::new();
    if let Some(manifest) = crate::load_cached_manifest() {
        for f in manifest.files {
            let path = f.path.replace('\\', "/");
            let Some((dir, file)) = path.strip_prefix("ue4ss/Mods/").and_then(|p| p.split_once('/'))
                else { continue };
            if RUNTIME_HELPERS.contains(&dir) {
                known.entry(dir.to_owned()).or_default().insert(file.to_ascii_lowercase());
            }
        }
    }
    known
}

fn scan_ue4ss(mods: &Path, mods_rel: &str, known: &HelperFiles) -> Result<Vec<UnsupportedMod>, String> {
    let failure = |e: std::io::Error| format!("Cannot check UE4SS mods: {e}");
    let listed = enabled_in_mods_txt(mods).map_err(failure)?;
    let rd = match fs::read_dir(mods) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failure(e)),
    };
    let mut out = Vec::new();
    let installed = crate::hub::load_installed_versions();
    for entry in rd {
        let entry = entry.map_err(failure)?;
        let ty = entry.file_type().map_err(failure)?;
        if ty.is_symlink() { return Err("Cannot verify linked UE4SS mods.".into()); }
        if !ty.is_dir() { continue; }
        let name = entry.file_name().into_string().map_err(|_| "Unreadable mod folder name")?;
        let enabled = listed.contains(&name.to_ascii_lowercase())
            || entry.path().join("enabled.txt").try_exists().map_err(failure)?
            || (name == "shared" && known.contains_key(&name));
        if !enabled { continue; }
        let mut files = Vec::new();
        walk_checked(&entry.path(), "", &mut files).map_err(failure)?;
        if ue4ss_mod_unsupported(&name, enabled, known) {
            out.push(UnsupportedMod {
                kind: "ue4ss".into(), files: vec![format!("{mods_rel}/{name}")],
                bytes: files.iter().map(|(_, s)| s).sum(), name,
            });
            continue;
        }
        let shipped;
        let allowed = match known.get(&name) {
            Some(paths) => paths,
            None => {
                shipped = crate::hub::online::verify_script(&entry.path(), &name, installed.get(&name))?;
                &shipped
            }
        };
        // A trusted folder can still hold a second entry point. Keep its
        // settings, runtime data and the approved mod itself in place.
        files.retain(|(file, _)| {
            let file = file.to_ascii_lowercase();
            file.rsplit_once('.').is_some_and(|(_, ext)| matches!(ext, "lua" | "luac" | "dll"))
                && !allowed.contains(&file)
        });
        if !files.is_empty() {
            out.push(UnsupportedMod {
                kind: "ue4ss".into(), name: format!("Extra scripts in {name}"),
                bytes: files.iter().map(|(_, s)| s).sum(),
                files: files.into_iter().map(|(file, _)| format!("{mods_rel}/{name}/{file}")).collect(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn rel_to(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every unsupported mod in an install.
fn scan_install(root: &Path) -> Result<Vec<UnsupportedMod>, String> {
    scan_at(root, false)
}

fn scan_at(root: &Path, verify: bool) -> Result<Vec<UnsupportedMod>, String> {
    let paks = root.join("Meteorite/Content/Paks");
    let mods = crate::mods_dir(root);
    let inventory = crate::hub::online::inventory(&paks, verify)?;
    let mut files = Vec::new();
    walk_checked(&paks, "", &mut files).map_err(|e| format!("Cannot check game containers: {e}"))?;
    let mut out = group_containers(files, &rel_to(root, &paks), Some(&inventory));
    out.extend(scan_ue4ss(&mods, &rel_to(root, &mods), &known_ue4ss_mods())?);
    // Tell players about active solo mods without first reading a new
    // installation's entire library. An empty scan must also pass integrity.
    if verify && out.is_empty() {
        inventory.verify_files(root)?;
    }
    Ok(out)
}

pub fn scan() -> Result<Vec<UnsupportedMod>, String> {
    let (root, _) = crate::find_game_install().ok_or("The game was not found.")?;
    scan_install(&root)
}

/// Only an in-game check or an explicit join can approve multiplayer.
/// Before a launch, missing files may still be restored during repair.
pub fn scan_online() -> Result<Vec<UnsupportedMod>, String> {
    let (root, _) = crate::find_game_install().ok_or("The game was not found.")?;
    scan_at(&root, true)
}

// ─── Moving aside and back ──────────────────────────────────────────────

/// Move every file of `mods` from `root` into a fresh set-aside folder,
/// recording each move before the next. A file the game holds open stays
/// put and is reported.
pub fn set_aside_in(root: &Path, mods: &[UnsupportedMod]) -> SetAsideResult {
    let _held = moving();
    let at = now();
    let mut dest_root = root.join(SET_ASIDE_DIR).join(at.to_string());
    let mut n = 1;
    while dest_root.exists() {
        dest_root = root.join(SET_ASIDE_DIR).join(format!("{at}-{n}"));
        n += 1;
    }
    let mut ledger = load_ledger();
    let mut result = SetAsideResult::default();
    for m in mods {
        for rel in &m.files {
            let from = root.join(rel);
            let to = dest_root.join(rel);
            // Record the destination before the rename. On a crash between
            // the two, restore simply finds no set-aside file at this path.
            ledger.entries.push(Moved {
                from: from.clone(), to: to.clone(), kind: m.kind.clone(), at,
            });
            if let Err(e) = save_ledger(&ledger) {
                ledger.entries.pop();
                result.failed.push(format!("Cannot record {rel} for restoration: {e}"));
                return result;
            }
            let moved = to.parent().map_or(Ok(()), fs::create_dir_all)
                .and_then(|_| fs::rename(&from, &to));
            match moved {
                Ok(()) => {
                    log(&format!("moved {} -> {}", from.display(), to.display()));
                    result.moved += 1;
                }
                Err(e) => {
                    ledger.entries.pop();
                    let _ = save_ledger(&ledger);
                    log(&format!("could not move {}: {e}", from.display()));
                    result.failed.push(format!("{rel}: {e}"));
                }
            }
        }
    }
    result
}

/// A running game's mounts cannot safely be changed underneath it.
pub fn require_clean() -> Result<(), String> {
    if scan_online()?.is_empty() { return Ok(()); }
    Err("Single-player mods are active. Close Halo and start it again with those mods set aside.".into())
}

/// Run last, after Hub repair and mount reconciliation, or those steps
/// would put the player's single-player mods straight back into the game.
pub fn start_without_extras(root: &Path, start: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    start_checked(root, start, crate::game_running)
}

fn start_checked(
    root: &Path,
    start: impl FnOnce() -> Result<(), String>,
    running: impl Fn() -> bool,
) -> Result<(), String> {
    if running() { return Err("Close Halo before setting mods aside.".into()); }
    let mods = scan_install(root)?;
    let result = set_aside_in(root, &mods);
    let launched = if let Some(error) = result.failed.first() {
        Err(format!("Could not set mods aside: {error}"))
    } else {
        scan_install(root).and_then(|left| {
            if !left.is_empty() { return Err("Mods changed during launch. Please try again.".into()); }
            start()
        })
    };
    if launched.is_err() && !running() { restore(); }
    launched
}

/// Move everything in the ledger back where it came from. An entry whose
/// original place is taken again stays set aside, and in the ledger, so a
/// later restore can try again once the player has chosen.
pub fn restore() -> RestoreResult {
    let _held = moving();
    let mut ledger = load_ledger();
    let mut result = RestoreResult::default();
    if ledger.entries.is_empty() {
        return result;
    }
    let mut left = Vec::new();
    let mut emptied = BTreeSet::new();
    for entry in ledger.entries.drain(..) {
        if !entry.to.exists() {
            log(&format!("{} is no longer in the set-aside folder; forgotten", entry.to.display()));
            continue;
        }
        if entry.from.exists() {
            log(&format!(
                "{} is back already; kept the set-aside copy at {}",
                entry.from.display(),
                entry.to.display()
            ));
            result.kept.push(entry.to.to_string_lossy().into_owned());
            left.push(entry);
            continue;
        }
        let moved = entry
            .from
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|_| fs::rename(&entry.to, &entry.from));
        match moved {
            Ok(()) => {
                log(&format!("moved back {} -> {}", entry.to.display(), entry.from.display()));
                if let Some(parent) = entry.to.parent() {
                    emptied.insert(parent.to_path_buf());
                }
                result.restored += 1;
            }
            Err(e) => {
                log(&format!("could not move back {}: {e}", entry.to.display()));
                left.push(entry);
            }
        }
    }
    ledger.entries = left;
    if let Err(e) = save_ledger(&ledger) {
        log(&format!("cannot record the restore: {e}"));
    }
    // Folders the moves made and left empty. `remove_dir` only ever removes
    // an empty folder, so nothing that is still in one can go with it.
    for dir in emptied {
        let mut d = dir.as_path();
        while d.file_name().is_some_and(|n| n != SET_ASIDE_DIR) && fs::remove_dir(d).is_ok() {
            match d.parent() {
                Some(p) => d = p,
                None => break,
            }
        }
    }
    result
}

/// What is set aside now.
pub fn status() -> Vec<Moved> {
    load_ledger().entries
}

/// Move everything back once the game exits: wait for it to appear (a
/// launch through Steam takes a while), then for it to go. A launcher closed
/// in between leaves the ledger, and its next start restores (lib.rs setup).
pub fn restore_after_game() {
    std::thread::spawn(|| {
        let poll = std::time::Duration::from_secs(3);
        let mut seen = false;
        for _ in 0..100 {
            if crate::game_running() {
                seen = true;
                break;
            }
            std::thread::sleep(poll);
        }
        if seen {
            while crate::game_running() {
                std::thread::sleep(poll);
            }
        }
        let r = restore();
        log(&format!("after the game: {} moved back, {} kept", r.restored, r.kept.len()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pcs_game_and_mjolnir_containers_are_known() {
        for name in [
            "global.ucas",
            "global.utoc",
            "pakchunk0-Windows.pak",
            "pakchunk115-Windows.utoc",
            "pakchunk530-Windows.ucas",
            "pakchunk12optional-Windows.pak",
            "pakchunk3-WinGDK.ucas",
            "pakchunk900-MJOLNIRHUB-mjolnir-ce-runtime-10_P.pak",
            "pakchunk902-MJOLNIRHUB-ce-blood-gulch-2_2_P.utoc",
            "pakchunk969-MJOLNIRLAND-Windows.pak",
            "pakchunk985-MJOLNIRCOOK-ASC_P.ucas",
            "pakchunk996-MJOLNIRREG_P.utoc",
            "pakchunk9001-MJOLNIRFAKE.pak",
            "pakchunk800-MJOLNIRX_P.pak",
            "pakchunk10042-MJOLNIRHUB-ce-blood-gulch-0_2000_P.ucas",
            "pakchunk20001-mjolnirtst_P.utoc",
            "pakchunk5000000-MJOLNIRDEV-MJOLNIRMAP-BGL_1000000_P.ucas",
            "readme.txt",
            "LogicMods/notes.md",
        ] {
            assert!(!pak_file_unsupported(name), "{name} must be known");
        }
    }

    #[test]
    fn other_containers_are_unsupported() {
        for name in [
            "z_BetterHUD_P.pak",
            "pakchunk99-Mod_P.utoc",
            "pakchunk42-Windows_P.pak",
            "pakchunk10042-MJOLNI_P.pak",
            "pakchunk10042MJOLNIRHUB_P.pak",
            "pakchunk-MJOLNIRHUB_P.pak",
            "~mods/CoolMod.pak",
            "~mods/pakchunk0-Windows.pak",
            "~mods/pakchunk1-MJOLNIRx_P.pak",
            "LogicMods/pakchunk900-MJOLNIRHUB-fast-guns_P.utoc",
            "LogicMods/SomeBlueprint.pak",
            "global2.utoc",
            "global.pak",
        ] {
            assert!(pak_file_unsupported(name), "{name} must be unsupported");
        }
    }

    #[test]
    fn ue4ss_mods_are_judged_by_name_and_whether_they_run() {
        let known = HelperFiles::new();
        assert!(ue4ss_mod_unsupported("InfiniteAmmo", true, &known));
        assert!(!ue4ss_mod_unsupported("InfiniteAmmo", false, &known));
        assert!(!ue4ss_mod_unsupported("MJOLNIRLobby", true, &known));
        assert!(ue4ss_mod_unsupported("SomeCodeMod", true, &known));
        assert!(ue4ss_mod_unsupported("MJOLNIRUnknown", true, &known));
        assert!(ue4ss_mod_unsupported("MJOLNIRBlamConsole", true, &known));
        assert!(ue4ss_mod_unsupported("BPModLoaderMod", true, &known));
        let bundle = HelperFiles::from([("Keybinds".to_string(), BTreeSet::new())]);
        assert!(!ue4ss_mod_unsupported("Keybinds", true, &bundle));
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mjolnir-unsupported-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Meteorite/Content/Paks/~mods")).unwrap();
        fs::create_dir_all(root.join("Meteorite/Binaries/Win64/ue4ss/Mods/InfiniteAmmo/Scripts")).unwrap();
        fs::create_dir_all(root.join("Meteorite/Binaries/Win64/ue4ss/Mods/OffMod/Scripts")).unwrap();
        for f in [
            "Meteorite/Content/Paks/pakchunk0-Windows.pak",
            "Meteorite/Content/Paks/pakchunk996-MJOLNIRREG_P.pak",
            "Meteorite/Content/Paks/z_Mod_P.pak",
            "Meteorite/Content/Paks/z_Mod_P.utoc",
            "Meteorite/Content/Paks/z_Mod_P.ucas",
            "Meteorite/Content/Paks/~mods/Other.pak",
            "Meteorite/Binaries/Win64/ue4ss/Mods/InfiniteAmmo/Scripts/main.lua",
            "Meteorite/Binaries/Win64/ue4ss/Mods/OffMod/Scripts/main.lua",
        ] {
            fs::write(root.join(f), b"x").unwrap();
        }
        fs::write(
            root.join("Meteorite/Binaries/Win64/ue4ss/Mods/mods.txt"),
            "InfiniteAmmo : 1\nOffMod : 0\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn standalone_hub_content_is_not_a_multiplayer_map() {
        let root = scratch("standalone");
        let paks = root.join("Meteorite/Content/Paks");
        for ext in ["utoc", "ucas", "pak"] {
            fs::write(paks.join(format!("pakchunk10000-MJOLNIRHUB-training-0_1000_P.{ext}")), b"fixture").unwrap();
        }
        let found = scan_install(&root).unwrap();
        assert!(found.iter().any(|m| m.files.len() == 3 && m.files[0].contains("training")));
    }

    #[test]
    fn a_scan_groups_a_containers_files_and_finds_running_ue4ss_mods() {
        let root = scratch("scan");
        let paks = root.join("Meteorite/Content/Paks");
        let mods = root.join("Meteorite/Binaries/Win64/ue4ss/Mods");
        let found = scan_paks(&paks, "Meteorite/Content/Paks");
        let names: Vec<&str> = found.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["z_Mod_P", "Other"]);
        assert_eq!(found[0].files.len(), 3);
        assert_eq!(found[0].bytes, 3);
        let ue = scan_ue4ss(&mods, "Meteorite/Binaries/Win64/ue4ss/Mods", &HelperFiles::new()).unwrap();
        assert_eq!(ue.len(), 1);
        assert_eq!(ue[0].name, "InfiniteAmmo");
        assert_eq!(ue[0].files, ["Meteorite/Binaries/Win64/ue4ss/Mods/InfiniteAmmo"]);
    }

    #[test]
    fn extra_code_inside_a_helper_is_separate_from_settings_and_shipped_scripts() {
        let root = scratch("helper");
        let mods = crate::mods_dir(&root);
        let dir = mods.join("Keybinds");
        fs::create_dir_all(dir.join("Scripts")).unwrap();
        fs::write(dir.join("Scripts/main.lua"), b"-- main").unwrap();
        fs::write(dir.join("Scripts/other.LUA"), b"-- extra").unwrap();
        fs::write(dir.join("settings.json"), b"{}").unwrap();
        fs::write(mods.join("mods.txt"), "\u{feff}KEYBINDS : 1 ; enabled\nOffMod : 0\n").unwrap();
        let known = HelperFiles::from([("Keybinds".into(), BTreeSet::from(["scripts/main.lua".into()]))]);
        let found = scan_ue4ss(&mods, "Mods", &known).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].files, ["Mods/Keybinds/Scripts/other.LUA"]);
        assert_eq!(found[0].bytes, 8);
        fs::write(mods.join("mods.txt"), [0xff, 0xfe, 0x0]).unwrap();
        assert!(scan_ue4ss(&mods, "Mods", &known).is_err());
    }

    /// The only test that writes the ledger (a scratch one, `state_dir`).
    #[test]
    fn set_aside_then_restore_round_trips_and_never_overwrites() {
        let _ = fs::remove_dir_all(state_dir());
        let root = scratch("roundtrip");
        let initial = scan_install(&root).unwrap();
        assert!(start_checked(&root, || panic!("must not start twice"), || true).is_err());
        assert_eq!(scan_install(&root).unwrap(), initial);
        let failed = start_checked(&root, || {
            assert!(scan_install(&root).unwrap().is_empty());
            assert!(crate::mods_dir(&root).join("OffMod/Scripts/main.lua").is_file());
            Err("test launch failed".into())
        }, || false);
        assert_eq!(failed, Err("test launch failed".into()));
        assert!(status().is_empty());
        assert_eq!(scan_install(&root).unwrap(), initial);
        start_checked(&root, || Ok(()), || false).unwrap();
        assert!(scan_install(&root).unwrap().is_empty());
        assert!(!status().is_empty());
        restore();
        assert_eq!(scan_install(&root).unwrap(), initial);
        let paks = root.join("Meteorite/Content/Paks");
        let mut mods = scan_paks(&paks, "Meteorite/Content/Paks");
        mods.extend(scan_ue4ss(
            &root.join("Meteorite/Binaries/Win64/ue4ss/Mods"),
            "Meteorite/Binaries/Win64/ue4ss/Mods",
            &HelperFiles::new(),
        ).unwrap());
        let r = set_aside_in(&root, &mods);
        assert_eq!(r.moved, 5);
        assert!(r.failed.is_empty());
        assert!(!paks.join("z_Mod_P.pak").exists());
        assert!(!root.join("Meteorite/Binaries/Win64/ue4ss/Mods/InfiniteAmmo").exists());
        assert!(paks.join("pakchunk0-Windows.pak").exists());

        // The player puts one back by hand: that one is kept, not replaced.
        fs::write(paks.join("z_Mod_P.utoc"), b"new").unwrap();
        let back = restore();
        assert_eq!(back.restored, 4);
        assert_eq!(back.kept.len(), 1);
        assert_eq!(fs::read(paks.join("z_Mod_P.utoc")).unwrap(), b"new");
        assert!(paks.join("~mods/Other.pak").exists());
        assert!(root.join("Meteorite/Binaries/Win64/ue4ss/Mods/InfiniteAmmo/Scripts/main.lua").exists());
        let kept = PathBuf::from(&back.kept[0]);
        assert_eq!(fs::read(&kept).unwrap(), b"x");

        // Sorted out: the kept copy goes back once its place is free.
        fs::remove_file(paks.join("z_Mod_P.utoc")).unwrap();
        assert_eq!(restore().restored, 1);
        assert_eq!(fs::read(paks.join("z_Mod_P.utoc")).unwrap(), b"x");
        assert!(status().iter().all(|m| !m.from.starts_with(&root)));
        assert!(fs::read_dir(root.join(SET_ASIDE_DIR)).unwrap().next().is_none());
    }
}
