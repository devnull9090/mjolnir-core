//! Easy Anti-Cheat (EAC) protection for CU5+ installs.
//!
//! CU5 ships `start_protected_game.exe` and `EasyAntiCheat/Settings.json`, and
//! `Build/Config/anticheat_integritytool.cfg` does NOT exclude `.dll`, `.pak`,
//! `.utoc`, `.ucas`, or `.sig`. Launching Steam or Game Pass with UE4SS or mod
//! containers inside the game folder risks an EAC integrity violation.
//!
//! This module detects EAC and all conflicting mod files, moves them cleanly
//! outside the game install root (`<parent>/.mjolnir-eac-set-aside/<ts>/`)
//! via atomic rename on the same volume, records every move in
//! `eac_set_aside.json`, and restores them without clobbering on request.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Sibling folder outside `install_root` where mods are staged for online play.
pub const EAC_SET_ASIDE_DIR: &str = ".mjolnir-eac-set-aside";

const BINARIES_DIRS: &[&str] = &["Meteorite/Binaries/Win64", "Meteorite/Binaries/WinGDK"];
const PAKS_REL: &str = "Meteorite/Content/Paks";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EacStatus {
    pub eac_present: bool,
    pub active_ue4ss_files: Vec<String>,
    pub active_mod_paks: Vec<String>,
    pub active_bytes: u64,
    pub set_aside_count: usize,
    pub set_aside_active: bool,
    pub set_aside_dir: Option<String>,
    pub safe_for_online: bool,
}

impl EacStatus {
    /// A partial restore can leave a backup in the ledger even after the
    /// player has returned to modded play.
    pub fn mods_set_aside(&self) -> bool {
        self.set_aside_active && self.safe_for_online
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EacSetAsideResult {
    pub moved: usize,
    pub failed: Vec<String>,
    pub backup_dir: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EacRestoreResult {
    pub restored: usize,
    pub kept: Vec<String>,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct MovedEntry {
    from: PathBuf,
    to: PathBuf,
    backup_root: PathBuf,
    kind: String,
    at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct EacLedger {
    entries: Vec<MovedEntry>,
}

/// Serializes ledger reads/writes and filesystem moves across commands/threads.
static EAC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn eac_lock() -> std::sync::MutexGuard<'static, ()> {
    EAC_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn state_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(path) = std::env::var_os("MJOLNIR_TEST_CONFIG_DIR") {
            return PathBuf::from(path);
        }
        return std::env::temp_dir().join(format!("mjolnir-eac-state-{}", std::process::id()));
    }
    #[cfg(not(test))]
    crate::hub::config_dir()
}

fn ledger_path() -> PathBuf {
    state_dir().join("eac_set_aside.json")
}

fn load_ledger() -> EacLedger {
    fs::read_to_string(ledger_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_ledger(ledger: &EacLedger) -> Result<(), String> {
    fs::create_dir_all(state_dir()).map_err(|e| e.to_string())?;
    let path = ledger_path();
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(ledger).map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn dir_bytes(dir: &Path) -> u64 {
    let mut files = Vec::new();
    crate::unsupported::walk(dir, "", &mut files);
    files.into_iter().map(|(_, s)| s).sum()
}

fn is_ue4ss_or_mod_dll(lower_name: &str) -> bool {
    lower_name == "dwmapi.dll"
        || lower_name == "dwmapi.dll.disabled"
        || lower_name == "xinput1_3.dll"
        || lower_name == "xinput1_3.dll.disabled"
        || lower_name == "ue4ss.dll"
        || (lower_name.starts_with("mjolnir_") && lower_name.ends_with(".dll"))
}

fn scan_binaries(install_root: &Path) -> (Vec<String>, u64) {
    let mut items = Vec::new();
    let mut bytes = 0u64;

    for bin_rel in BINARIES_DIRS {
        let bin_dir = install_root.join(bin_rel);
        let Ok(rd) = fs::read_dir(&bin_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() && lower == "ue4ss" {
                items.push(format!("{bin_rel}/{name}"));
                bytes += dir_bytes(&entry.path());
            } else if ft.is_file() && is_ue4ss_or_mod_dll(&lower) {
                items.push(format!("{bin_rel}/{name}"));
                bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }

    items.sort();
    items.dedup();
    (items, bytes)
}

fn scan_mod_paks(install_root: &Path) -> (Vec<String>, u64) {
    let mut files = BTreeSet::new();
    let mut bytes = 0u64;
    let paks_dir = install_root.join(PAKS_REL);
    if paks_dir.is_dir() {
        // 1. Unsupported pak containers anywhere under Meteorite/Content/Paks/
        //    (reuses unsupported::scan_paks classification rules directly).
        let unsupported = crate::unsupported::scan_paks(&paks_dir, PAKS_REL);
        for m in unsupported {
            for f in m.files {
                files.insert(f);
            }
            bytes += m.bytes;
        }

        // 2. MJOLNIR containers directly inside Meteorite/Content/Paks/
        //    (subfolders are already covered by unsupported::scan_paks above).
        if let Ok(rd) = fs::read_dir(&paks_dir) {
            for entry in rd.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some((stem, _ext)) = crate::unsupported::split_ext(&name) else {
                    continue;
                };
                if crate::unsupported::is_mjolnir_container(stem) {
                    let rel = format!("{PAKS_REL}/{name}");
                    if files.insert(rel) {
                        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
            }
        }
    }

    // 3. Any in-install MJOLNIR-set-aside folder (unsupported.rs stages inside install_root).
    let in_install_aside = install_root.join(crate::unsupported::SET_ASIDE_DIR);
    if in_install_aside.is_dir() {
        let aside_bytes = dir_bytes(&in_install_aside);
        if aside_bytes > 0 {
            files.insert(crate::unsupported::SET_ASIDE_DIR.to_string());
            bytes += aside_bytes;
        }
    }

    (files.into_iter().collect(), bytes)
}

fn detect_eac_status_unlocked(install_root: &Path) -> EacStatus {
    // Fall back to CU5's shipped Firefight chunk during a partial install
    // or repair. Missing bootstrapper files must not disable the guard.
    let eac_present = crate::hub::is_cu5_or_newer(&install_root.join(PAKS_REL))
        || install_root.join("start_protected_game.exe").exists()
        || install_root
            .join("EasyAntiCheat")
            .join("Settings.json")
            .exists();

    let (active_ue4ss_files, ue4ss_bytes) = scan_binaries(install_root);
    let (active_mod_paks, pak_bytes) = scan_mod_paks(install_root);
    let active_bytes = ue4ss_bytes + pak_bytes;

    let ledger = load_ledger();
    let active_entries: Vec<&MovedEntry> = ledger
        .entries
        .iter()
        .filter(|e| e.from.starts_with(install_root) && e.to.exists())
        .collect();
    let set_aside_count = active_entries.len();
    let set_aside_active = set_aside_count > 0;
    let set_aside_dir = active_entries
        .last()
        .map(|e| e.backup_root.to_string_lossy().into_owned());

    let safe_for_online =
        !eac_present || (active_ue4ss_files.is_empty() && active_mod_paks.is_empty());

    EacStatus {
        eac_present,
        active_ue4ss_files,
        active_mod_paks,
        active_bytes,
        set_aside_count,
        set_aside_active,
        set_aside_dir,
        safe_for_online,
    }
}

/// Inspect `install_root` for Easy Anti-Cheat presence, conflicting mod files,
/// and any mods currently set aside outside the game folder.
pub fn detect_eac_status(install_root: &Path) -> EacStatus {
    let _held = eac_lock();
    detect_eac_status_unlocked(install_root)
}

fn is_cross_device(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(17) | Some(18))
}

fn copy_dir_all(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst_path)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

/// Move a file or directory atomically via `fs::rename`, falling back to
/// copy+remove only if the OS reports a cross-device rename error.
fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if is_cross_device(&e) => {
            if from.is_dir() {
                copy_dir_all(from, to)?;
                fs::remove_dir_all(from)
            } else {
                if let Err(copy_err) = fs::copy(from, to) {
                    let _ = fs::remove_file(to);
                    return Err(copy_err);
                }
                fs::remove_file(from)
            }
        }
        Err(e) => Err(e),
    }
}

/// Move all active UE4SS files/directories and mod pak containers into a
/// sibling `.mjolnir-eac-set-aside/<timestamp>/` directory outside `install_root`.
pub fn set_aside_all_for_online(install_root: &Path) -> Result<EacSetAsideResult, String> {
    let _held = eac_lock();
    let status = detect_eac_status_unlocked(install_root);

    let targets: Vec<(String, &str)> = status
        .active_ue4ss_files
        .into_iter()
        .map(|f| (f, "ue4ss"))
        .chain(status.active_mod_paks.into_iter().map(|f| (f, "pak")))
        .collect();

    if targets.is_empty() {
        return Ok(EacSetAsideResult::default());
    }

    let parent = install_root.parent().unwrap_or(install_root);
    let staging_base = parent.join(EAC_SET_ASIDE_DIR);
    let ts = now();
    let mut dest_root = staging_base.join(ts.to_string());
    let mut n = 1usize;
    while dest_root.exists() {
        dest_root = staging_base.join(format!("{ts}-{n}"));
        n += 1;
    }

    let mut ledger = load_ledger();
    let mut result = EacSetAsideResult::default();

    for (rel, kind) in targets {
        let from = install_root.join(&rel);
        if !from.exists() {
            continue;
        }
        let to = dest_root.join(&rel);
        if let Some(p) = to.parent() {
            if let Err(e) = fs::create_dir_all(p) {
                result.failed.push(format!("{rel}: {e}"));
                continue;
            }
        }

        // Persist the entry before executing the move so nothing can ever be lost.
        ledger.entries.push(MovedEntry {
            from: from.clone(),
            to: to.clone(),
            backup_root: dest_root.clone(),
            kind: kind.to_string(),
            at: ts,
        });
        if let Err(e) = save_ledger(&ledger) {
            ledger.entries.pop();
            return Err(format!("Failed to record EAC set-aside ledger: {e}"));
        }

        match move_path(&from, &to) {
            Ok(()) => {
                result.moved += 1;
            }
            Err(e) => {
                ledger.entries.pop();
                let _ = save_ledger(&ledger);
                result.failed.push(format!("{rel}: {e}"));
            }
        }
    }

    if result.moved > 0 {
        result.backup_dir = Some(dest_root.to_string_lossy().into_owned());
    } else {
        let _ = fs::remove_dir(&dest_root);
        let _ = fs::remove_dir(&staging_base);
    }

    Ok(result)
}

/// Restore all entries recorded in `eac_set_aside.json` for `install_root`,
/// skipping any path whose destination already exists so nothing is clobbered.
pub fn restore_all_from_online(install_root: &Path) -> Result<EacRestoreResult, String> {
    let _held = eac_lock();
    let mut ledger = load_ledger();
    let mut result = EacRestoreResult::default();
    if ledger.entries.is_empty() {
        return Ok(result);
    }

    let mut left = Vec::new();
    let mut emptied = BTreeSet::new();

    for entry in ledger.entries.drain(..) {
        if !entry.from.starts_with(install_root) {
            left.push(entry);
            continue;
        }
        if !entry.to.exists() {
            continue;
        }
        if entry.from.exists() {
            result.kept.push(entry.to.to_string_lossy().into_owned());
            left.push(entry);
            continue;
        }
        let moved = entry
            .from
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|_| move_path(&entry.to, &entry.from));
        match moved {
            Ok(()) => {
                if let Some(parent) = entry.to.parent() {
                    emptied.insert(parent.to_path_buf());
                }
                emptied.insert(entry.backup_root.clone());
                result.restored += 1;
            }
            Err(e) => {
                result.failed.push(format!("{}: {e}", entry.to.display()));
                left.push(entry);
            }
        }
    }

    ledger.entries = left;
    if ledger.entries.is_empty() {
        let path = ledger_path();
        if path.exists() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    } else {
        save_ledger(&ledger)?;
    }

    let staging_base = install_root
        .parent()
        .unwrap_or(install_root)
        .join(EAC_SET_ASIDE_DIR);
    for dir in emptied {
        let mut d = dir.as_path();
        while d.starts_with(&staging_base) && fs::remove_dir(d).is_ok() {
            if d == staging_base {
                break;
            }
            match d.parent() {
                Some(p) => d = p,
                None => break,
            }
        }
    }

    Ok(result)
}

/// Enforce EAC launch safety before starting the game through Steam or Game Pass.
pub fn check_launch_safety(status: &EacStatus, launch_method: &str) -> Result<(), String> {
    if launch_method == "exe" {
        return Ok(());
    }
    if status.eac_present && !status.safe_for_online {
        let store = if launch_method == "gamepass" {
            "Game Pass"
        } else {
            "Steam"
        };
        return Err(format!(
            "Easy Anti-Cheat is active in this install, and {} mod pak file(s) and {} UE4SS/DLL item(s) \
             are still inside the game folder. Click \"Set Aside Mods for Safe Online Play\" first \
             before launching via {store} so you don't risk an EAC integrity violation.",
            status.active_mod_paks.len(),
            status.active_ue4ss_files.len(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that read/write `eac_set_aside.json` in `state_dir()`.
    static TEST_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn make_install(name: &str, with_eac: bool) -> (PathBuf, PathBuf) {
        let outer = std::env::temp_dir().join(format!("mjolnir-eac-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&outer);
        let root = outer.join("Halo Campaign Evolved");
        fs::create_dir_all(root.join("Meteorite/Binaries/Win64/ue4ss/Mods/MJOLNIRLobby")).unwrap();
        fs::create_dir_all(root.join("Meteorite/Content/Paks/~mods")).unwrap();
        fs::write(root.join("Meteorite/Binaries/Win64/HaloCampaignEvolved.exe"), b"exe").unwrap();
        fs::write(root.join("Meteorite/Content/Paks/global.ucas"), b"global").unwrap();
        fs::write(root.join("Meteorite/Content/Paks/global.utoc"), b"global").unwrap();
        fs::write(root.join("Meteorite/Content/Paks/pakchunk0-Windows.pak"), b"shipped").unwrap();
        fs::write(root.join("Meteorite/Content/Paks/pakchunk0-Windows.utoc"), b"shipped").unwrap();
        fs::write(root.join("Meteorite/Content/Paks/pakchunk0-Windows.ucas"), b"shipped").unwrap();
        if with_eac {
            fs::create_dir_all(root.join("EasyAntiCheat")).unwrap();
            fs::write(root.join("start_protected_game.exe"), b"eac").unwrap();
            fs::write(root.join("EasyAntiCheat/Settings.json"), b"{}").unwrap();
        }
        (outer, root)
    }

    fn reset_state() {
        let _ = fs::remove_dir_all(state_dir());
    }

    #[test]
    fn cu4_vs_cu5_eac_detection() {
        let _g = TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();

        let (outer4, cu4) = make_install("cu4", false);
        let s4 = detect_eac_status(&cu4);
        assert!(!s4.eac_present);
        assert!(s4.safe_for_online);

        let (outer5_exe, cu5_exe) = make_install("cu5-exe", false);
        fs::write(cu5_exe.join("start_protected_game.exe"), b"eac").unwrap();
        assert!(detect_eac_status(&cu5_exe).eac_present);

        let (outer5_json, cu5_json) = make_install("cu5-json", false);
        fs::create_dir_all(cu5_json.join("EasyAntiCheat")).unwrap();
        fs::write(cu5_json.join("EasyAntiCheat/Settings.json"), b"{}").unwrap();
        assert!(detect_eac_status(&cu5_json).eac_present);

        let _ = fs::remove_dir_all(outer4);
        let _ = fs::remove_dir_all(outer5_exe);
        let _ = fs::remove_dir_all(outer5_json);
    }

    #[test]
    fn scans_ue4ss_dlls_mjolnir_and_unsupported_paks_without_touching_shipped() {
        let _g = TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();

        let (outer, root) = make_install("scan", true);
        let bin = root.join("Meteorite/Binaries/Win64");
        let paks = root.join("Meteorite/Content/Paks");

        fs::write(bin.join("dwmapi.dll"), b"12").unwrap();
        fs::write(bin.join("dwmapi.dll.disabled"), b"123").unwrap();
        fs::write(bin.join("xinput1_3.dll"), b"x").unwrap();
        fs::write(bin.join("UE4SS.dll"), b"1234").unwrap();
        fs::write(bin.join("mjolnir_native.dll"), b"12345").unwrap();
        fs::write(bin.join("unrelated.dll"), b"ignored").unwrap();
        fs::write(bin.join("ue4ss/UE4SS.dll"), b"123456").unwrap();

        fs::create_dir_all(root.join("MJOLNIR-set-aside/123")).unwrap();
        fs::write(root.join("MJOLNIR-set-aside/123/old.pak"), b"12").unwrap();

        fs::write(paks.join("pakchunk900-MJOLNIRHUB-test-0_1000_P.pak"), b"a").unwrap();
        fs::write(paks.join("pakchunk900-MJOLNIRHUB-test-0_1000_P.utoc"), b"ab").unwrap();
        fs::write(paks.join("pakchunk900-MJOLNIRHUB-test-0_1000_P.ucas"), b"abc").unwrap();
        fs::write(paks.join("pakchunk996-MJOLNIRREG_P.sig"), b"abcd").unwrap();
        fs::write(paks.join("z_Custom_P.pak"), b"abcde").unwrap();
        fs::write(paks.join("~mods/ThirdParty.ucas"), b"abcdef").unwrap();
        fs::write(paks.join("notes.txt"), b"excluded").unwrap();

        let status = detect_eac_status(&root);
        assert!(status.eac_present);
        assert!(!status.safe_for_online);
        assert_eq!(
            status.active_ue4ss_files,
            vec![
                "Meteorite/Binaries/Win64/UE4SS.dll",
                "Meteorite/Binaries/Win64/dwmapi.dll",
                "Meteorite/Binaries/Win64/dwmapi.dll.disabled",
                "Meteorite/Binaries/Win64/mjolnir_native.dll",
                "Meteorite/Binaries/Win64/ue4ss",
                "Meteorite/Binaries/Win64/xinput1_3.dll",
            ]
        );
        assert_eq!(
            status.active_mod_paks,
            vec![
                "MJOLNIR-set-aside",
                "Meteorite/Content/Paks/pakchunk900-MJOLNIRHUB-test-0_1000_P.pak",
                "Meteorite/Content/Paks/pakchunk900-MJOLNIRHUB-test-0_1000_P.ucas",
                "Meteorite/Content/Paks/pakchunk900-MJOLNIRHUB-test-0_1000_P.utoc",
                "Meteorite/Content/Paks/pakchunk996-MJOLNIRREG_P.sig",
                "Meteorite/Content/Paks/z_Custom_P.pak",
                "Meteorite/Content/Paks/~mods/ThirdParty.ucas",
            ]
        );
        // 2+3+1+4+5+6 (binaries/ue4ss) + 2 (MJOLNIR-set-aside) + 1+2+3+4+5+6 (paks) = 44
        assert_eq!(status.active_bytes, 44);

        let _ = fs::remove_dir_all(outer);
    }

    #[test]
    fn set_aside_moves_outside_install_root_and_restore_never_clobbers() {
        let _g = TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        reset_state();

        let (outer, root) = make_install("roundtrip", true);
        let bin = root.join("Meteorite/Binaries/Win64");
        let paks = root.join("Meteorite/Content/Paks");

        fs::write(bin.join("dwmapi.dll"), b"proxy").unwrap();
        fs::write(bin.join("ue4ss/Mods/MJOLNIRLobby/main.lua"), b"lua").unwrap();
        fs::write(paks.join("pakchunk900-MJOLNIRHUB-map-0_1000_P.ucas"), b"mapdata").unwrap();
        fs::write(paks.join("~mods/Custom.pak"), b"custom").unwrap();

        let current = detect_eac_status(&root);
        let pre = check_launch_safety(&current, "steam");
        assert!(pre.is_err());
        let pre_gp = check_launch_safety(&current, "gamepass");
        assert!(pre_gp.is_err());
        assert!(check_launch_safety(&current, "exe").is_ok());

        let moved = set_aside_all_for_online(&root).unwrap();
        assert_eq!(moved.moved, 4);
        assert!(moved.failed.is_empty());
        let backup_dir = PathBuf::from(moved.backup_dir.expect("backup_dir"));
        assert!(!backup_dir.starts_with(&root), "backup must live outside install_root");
        assert!(backup_dir.starts_with(outer.join(EAC_SET_ASIDE_DIR)));
        assert!(backup_dir.join("Meteorite/Binaries/Win64/dwmapi.dll").is_file());
        assert!(backup_dir.join("Meteorite/Binaries/Win64/ue4ss/Mods/MJOLNIRLobby/main.lua").is_file());
        assert!(backup_dir.join("Meteorite/Content/Paks/pakchunk900-MJOLNIRHUB-map-0_1000_P.ucas").is_file());
        assert!(backup_dir.join("Meteorite/Content/Paks/~mods/Custom.pak").is_file());

        // Shipped game files untouched
        assert!(paks.join("pakchunk0-Windows.pak").is_file());
        assert!(paks.join("global.ucas").is_file());

        // Status transitions to safe_for_online + set_aside_active
        let after_aside = detect_eac_status(&root);
        assert!(after_aside.eac_present);
        assert!(after_aside.safe_for_online);
        assert!(after_aside.set_aside_active);
        assert_eq!(after_aside.set_aside_count, 4);
        assert!(after_aside.active_ue4ss_files.is_empty());
        assert!(after_aside.active_mod_paks.is_empty());
        assert!(check_launch_safety(&after_aside, "steam").is_ok());
        assert!(check_launch_safety(&after_aside, "gamepass").is_ok());
        let launch = || crate::LaunchContext::new(Default::default(), Some((root.clone(), "steam".into())));
        assert!(!launch().direct() && !launch().prepare_mods());

        // Simulate user manually putting dwmapi.dll back before restore: must not clobber!
        fs::write(bin.join("dwmapi.dll"), b"hand-placed").unwrap();
        let restored = restore_all_from_online(&root).unwrap();
        assert_eq!(restored.restored, 3);
        assert_eq!(restored.kept.len(), 1);
        assert!(launch().direct() && launch().prepare_mods());
        assert!(restored.failed.is_empty());
        assert_eq!(fs::read(bin.join("dwmapi.dll")).unwrap(), b"hand-placed");
        assert_eq!(fs::read(&restored.kept[0]).unwrap(), b"proxy");
        assert!(bin.join("ue4ss/Mods/MJOLNIRLobby/main.lua").is_file());
        assert!(paks.join("pakchunk900-MJOLNIRHUB-map-0_1000_P.ucas").is_file());
        assert!(paks.join("~mods/Custom.pak").is_file());

        // Remove the hand-placed file and restore again: cleans up the last entry and staging dir
        fs::remove_file(bin.join("dwmapi.dll")).unwrap();
        let restored2 = restore_all_from_online(&root).unwrap();
        assert_eq!(restored2.restored, 1);
        assert!(restored2.kept.is_empty());
        assert_eq!(fs::read(bin.join("dwmapi.dll")).unwrap(), b"proxy");
        assert!(!ledger_path().exists());
        assert!(!outer.join(EAC_SET_ASIDE_DIR).exists());

        let final_status = detect_eac_status(&root);
        assert!(!final_status.safe_for_online);
        assert!(!final_status.set_aside_active);
        assert_eq!(final_status.set_aside_count, 0);

        let _ = fs::remove_dir_all(outer);
    }
}
