//! The same small prerequisite set for every modded launch and join.
//! Check locally even when the release servers cannot be reached. A deleted
//! folder has no version to update and no files left for the integrity pass.
use super::*;

/// A map record alone says nothing about the loader or the current game
/// folder. Both the pack buttons and the update manager use this local check.
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    NoGame,
    SetAside,
    Paused,
    Setup,
    Repair { detail: String, loader_missing: bool },
    Ready,
}

const ASIDE: &str = "Mods are set aside for protected play. Restore Mods before installing.";

pub fn require_not_set_aside() -> Result<(), String> {
    if crate::LaunchContext::detect().status.mods_set_aside() {
        return Err(ASIDE.into());
    }
    Ok(())
}

fn loader_ready(bin: &Path, manifest: Option<&crate::ModpackManifest>) -> bool {
    if !["dwmapi.dll", "ue4ss/UE4SS.dll", "ue4ss/UE4SS-settings.ini"]
        .iter()
        .all(|p| bin.join(p).is_file())
        || !bin.join("ue4ss/Mods").is_dir()
    {
        return false;
    }
    manifest.is_none_or(|manifest| {
        let result = crate::verify_runtime(bin, manifest);
        result.missing.is_empty() && result.failed.is_empty()
    })
}

fn status_at(
    bin: &Path,
    set_aside: bool,
    manifest: Option<&crate::ModpackManifest>,
    state: &HubState,
) -> Status {
    if set_aside {
        return Status::SetAside;
    }
    if crate::ue4ss_paused(bin) {
        return Status::Paused;
    }
    if !loader_ready(bin, manifest) {
        return if state.installed.iter().any(|m| m.map_code.is_some() || m.slug == RUNTIME_SLUG) {
            Status::Repair {
                detail: "Restore UE4SS and the multiplayer mods for your installed maps.".into(),
                loader_missing: true,
            }
        } else {
            Status::Setup
        };
    }
    let loader = bin.join("ue4ss");
    let ready = needs(&loader.join("Mods"), state).check()
        .and_then(|_| check_menu(&loader, state));
    match ready {
        Ok(()) => Status::Ready,
        Err(detail) => Status::Repair { detail, loader_missing: false },
    }
}

fn check_menu(loader: &Path, state: &HubState) -> Result<(), String> {
    let active = enabled_maps(state)?;
    let maps = loader.join(blam_pack::maps::MAPS_DIR);
    if !crate::maps::menu_covers(&maps, active.iter().map(|m| m.code.as_str())) {
        return Err("Restore the multiplayer map list from your installed maps.".into());
    }
    Ok(())
}

pub fn status() -> Status {
    status_for(&crate::LaunchContext::detect())
}

pub(crate) fn status_for(launch: &crate::LaunchContext) -> Status {
    let Some((root, _)) = &launch.install else {
        return Status::NoGame;
    };
    status_at(
        &crate::binaries_dir(root),
        launch.status.mods_set_aside(),
        crate::load_cached_manifest().as_ref(),
        &load_state(),
    )
}

/// Only a player's pack install or explicit repair can bootstrap a missing
/// loader. Re-check after the download, including the selected game copy.
pub fn prepare(install_loader: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let launch = crate::LaunchContext::detect();
    let (root, _) = launch.install.ok_or("Choose the game folder in Launcher settings first.")?;
    if crate::game_running() {
        return Err("Close Halo before installing multiplayer.".into());
    }
    if launch.status.mods_set_aside() {
        return Err(ASIDE.into());
    }
    let bin = crate::binaries_dir(&root);
    if crate::ue4ss_paused(&bin) {
        return Err("UE4SS is paused. Enable it in My Mods before installing multiplayer.".into());
    }
    if !loader_ready(&bin, crate::load_cached_manifest().as_ref()) {
        install_loader()?;
        if !loader_ready(&bin, crate::load_cached_manifest().as_ref()) {
            return Err("UE4SS setup did not finish. Retry the installation.".into());
        }
    }
    let dir = bin.join("ue4ss/Mods");
    repair_at(|| {
        if target()? != dir {
            return Err("The game folder changed. Try again.".into());
        }
        Ok(dir.clone())
    })
}

/// Re-create the map list too. Uninstall Mods removes it with UE4SS, even
/// when the cached maps and all their mounted containers are still present.
pub fn restore_maps() -> Result<(), String> {
    let dir = target()?;
    restore_paks(&paks_dir()?)?;
    check(&dir)?;
    check_menu(dir.parent().ok_or("UE4SS folder missing.")?, &load_state())?;
    verify_runtime_mounts()
}

#[derive(Default, Debug, PartialEq)]
struct Needs {
    install: Vec<&'static str>,
    enable: Vec<&'static str>,
    runtime_missing: bool,
    runtime_off: bool,
}

impl Needs {
    fn check(&self) -> Result<(), String> {
        let mut install = self.install.clone();
        let mut enable = self.enable.clone();
        if self.runtime_missing {
            install.push("CE runtime");
        } else if self.runtime_off {
            enable.push("CE runtime");
        }
        let mut actions = Vec::new();
        if !install.is_empty() {
            actions.push(format!("Install {}.", install.join(", ")));
        }
        if !enable.is_empty() {
            actions.push(format!("Enable {}.", enable.join(", ")));
        }
        if actions.is_empty() {
            Ok(())
        } else {
            Err(actions.join(" "))
        }
    }
}

fn needs(dir: &Path, state: &HubState) -> Needs {
    let listed = crate::list_script_mods(dir);
    let mut plan = Needs::default();
    for &id in MAP_CODE_MODS {
        let folder = dir.join(id);
        let native = match id {
            "MJOLNIRLevelLoader" => Some("native/mjolnir_map_registry.dll"),
            "MJOLNIRLobby" => Some("native/mjolnir_lobby.dll"),
            _ => None,
        };
        let present = |path: &str| {
            folder
                .join(path)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        };
        if !present("Scripts/main.lua") || native.is_some_and(|file| !present(file)) {
            plan.install.push(id);
        } else if !listed.iter().any(|m| m.name == id && m.enabled) {
            plan.enable.push(id);
        }
    }
    plan.runtime_missing = !state
        .installed
        .iter()
        .any(|m| m.slug == RUNTIME_SLUG && !m.containers.is_empty() && cache_complete(m));
    plan.runtime_off = !state
        .profiles
        .iter()
        .find(|p| p.name == state.active)
        .is_some_and(|p| {
            p.entries
                .iter()
                .any(|e| e.slug == RUNTIME_SLUG && e.enabled)
        });
    plan
}

pub fn check(dir: &Path) -> Result<(), String> {
    needs(dir, &load_state()).check()
}

/// Whether one more code mod is on disk and switched on, said as `check`
/// says it.
pub fn check_mod(dir: &Path, id: &'static str) -> Result<(), String> {
    let mut plan = Needs::default();
    let code = dir.join(id).join("Scripts/main.lua");
    if !code.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        plan.install.push(id);
    } else if !crate::list_script_mods(dir).iter().any(|m| m.name == id && m.enabled) {
        plan.enable.push(id);
    }
    plan.check()
}

/// A failure mounting an unrelated optional pack need not prevent launch.
/// Do stop if the shared runtime couldn't be put back into the game.
pub fn verify_runtime_mounts() -> Result<(), String> {
    let mut runtime = mounts(&load_state())?;
    runtime.retain(|m| m.slug == RUNTIME_SLUG);
    if runtime.is_empty() || !paks_gaps(&runtime, &paks_dir()?).is_empty() {
        return Err(
            "Halo could not load the CE runtime. Check your free space and try again.".into(),
        );
    }
    Ok(())
}

fn target() -> Result<PathBuf, String> {
    if crate::game_running() {
        return Err("Close Halo before repairing multiplayer.".into());
    }
    crate::LaunchContext::detect()
        .multiplayer_mods()
        .ok_or_else(|| "Multiplayer repair requires modded play with UE4SS enabled.".into())
}

/// The webview never chooses downloads or target paths. Recalculate after
/// normal updates and repairs, so they can already have satisfied the plan.
pub fn repair() -> Result<(), String> {
    repair_at(target)
}

/// `repair` where it is needed, then one more signed code mod.
pub fn repair_with(id: &'static str) -> Result<(), String> {
    let dir = target()?;
    if check(&dir).is_err() {
        repair()?;
    }
    if check_mod(&dir, id).is_err() {
        ensure_code_mods(&[id])?;
    }
    check_mod(&dir, id)
}

fn repair_at(target: impl Fn() -> Result<PathBuf, String>) -> Result<(), String> {
    let dir = target()?;
    let mut state = match fs::read(state_path()) {
        Ok(raw) => serde_json::from_slice(&raw)
            .map_err(|e| format!("Cannot read the active profile. {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HubState::default(),
        Err(e) => return Err(e.to_string()),
    };
    let plan = needs(&dir, &state);
    if !plan.install.is_empty() {
        let (manifest, verified) = fetch_code_mods_manifest()?;
        if !verified {
            return Err("The multiplayer mod manifest signature did not verify.".into());
        }
        if target()? != dir {
            return Err("The game folder changed. Try again.".into());
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for &id in &plan.install {
            let entry = manifest
                .mods
                .iter()
                .find(|entry| entry.id == id)
                .ok_or_else(|| format!("{id} is missing from the signed release."))?;
            install_entry(entry, &dir).map_err(|e| format!("Cannot install {id}. {e}"))?;
        }
    }
    // A folder can be gone while the old mods.txt line still says off.
    for id in plan.install.iter().chain(&plan.enable) {
        crate::set_mod_enabled(&dir, id, true)?;
    }
    if plan.runtime_missing || plan.runtime_off {
        if target()? != dir {
            return Err("The game folder changed. Try again.".into());
        }
        if plan.runtime_missing {
            state = install(RUNTIME_SLUG.into(), None)?;
        }
        if needs(&dir, &state).runtime_off {
            if let Some(m) = state.installed.iter().find(|m| m.slug == RUNTIME_SLUG) {
                if let Some(why) = needs_newer_launcher(&m.name, &m.version, &m.requires) {
                    return Err(why);
                }
            }
            enable_dependency(&mut state, RUNTIME_SLUG)?;
            validate_profile_dependencies(&state)?;
            preflight_forge_shaders(&state, true)?;
            save_state(&state)?;
            materialize(&state)?;
        }
    }
    check(&dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: PathBuf) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"fixture").unwrap();
    }

    #[test]
    fn missing_loader_is_setup_for_new_players_and_repair_for_saved_maps() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path();
        let mut state = HubState::default();
        assert_eq!(status_at(bin, false, None, &state), Status::Setup);
        state.installed.push(serde_json::from_value(serde_json::json!({
            "slug": "test-map", "name": "Test map", "map_code": "TEST", "version": "1.0.0",
            "release_id": "missing-map-test", "containers": [], "sha256": ""
        })).unwrap());
        assert!(matches!(status_at(bin, false, None, &state), Status::Repair { loader_missing: true, .. }));
        // A set-aside folder looks exactly like an uninstall on disk.
        assert_eq!(status_at(bin, true, None, &state), Status::SetAside);
        put(bin.join("dwmapi.dll.disabled"));
        assert_eq!(status_at(bin, false, None, &state), Status::Paused);
        assert_eq!(status_at(bin, true, None, &state), Status::SetAside);
        let launch = crate::LaunchContext::new(Default::default(), None);
        assert_eq!(status_for(&launch), Status::NoGame);
    }

    #[test]
    fn a_proxy_alone_is_not_a_loader_and_a_paused_proxy_is_still_verified() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path();
        put(bin.join("dwmapi.dll"));
        put(bin.join("ue4ss/UE4SS-settings.ini"));
        fs::create_dir_all(bin.join("ue4ss/Mods")).unwrap();
        assert!(!loader_ready(bin, None));
        put(bin.join("ue4ss/UE4SS.dll"));
        let manifest = crate::ModpackManifest {
            version: "test".into(),
            ue4ss_version: "test".into(),
            files: vec![
                crate::ManifestFile {
                    path: "dwmapi.dll".into(),
                    sha256: crate::sha256_file(&bin.join("dwmapi.dll")).unwrap(),
                    size: 7,
                    config: false,
                },
                crate::ManifestFile {
                    path: "ue4ss/UE4SS-settings.ini".into(),
                    sha256: "user settings may change".into(),
                    size: 7,
                    config: true,
                },
            ],
        };
        assert!(loader_ready(bin, Some(&manifest)));
        let disabled = bin.join("dwmapi.dll.disabled");
        fs::rename(bin.join("dwmapi.dll"), &disabled).unwrap();
        assert_eq!(crate::runtime_file(bin, "DWMAPI.dll", true), disabled);
        let result = crate::verify_runtime(bin, &manifest);
        assert_eq!((result.checked, result.passed), (1, 1));
        assert!(result.missing.is_empty() && result.failed.is_empty());
        fs::write(&disabled, b"damaged").unwrap();
        assert_eq!(crate::verify_runtime(bin, &manifest).failed, ["dwmapi.dll"]);
        assert!(!bin.join("dwmapi.dll").exists());
        fs::rename(disabled, bin.join("dwmapi.dll")).unwrap();
        assert!(!loader_ready(bin, Some(&manifest)));
    }

    #[test]
    fn core_only_needs_exactly_the_map_mods_and_the_shared_runtime() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        put(dir.join("MJOLNIRCore/Scripts/main.lua"));
        // Stale registration and a leftover settings file cannot stand in for code.
        fs::write(dir.join("mods.txt"), "MJOLNIRCore : 1\nMJOLNIRLobby : 1\n").unwrap();
        put(dir.join("MJOLNIRLevelLoader/settings.json"));
        let plan = needs(dir, &HubState::default());
        assert_eq!(
            plan.install,
            ["MJOLNIRLevelLoader", "MJOLNIRLobby", "MJOLNIRHud"]
        );
        assert!(plan.runtime_missing);
        assert!(plan.enable.is_empty());
        assert!(plan.check().unwrap_err().contains("CE runtime"));
    }

    #[test]
    fn missing_native_code_and_lost_registration_have_different_repairs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for id in MAP_CODE_MODS {
            put(dir.join(id).join("Scripts/main.lua"));
        }
        put(dir.join("MJOLNIRLevelLoader/native/mjolnir_map_registry.dll"));
        fs::write(
            dir.join("mods.txt"),
            "MJOLNIRCore : 1\nMJOLNIRHud : 0\nMJOLNIRLobby : 1\nCustomScript : 0\n",
        )
        .unwrap();
        let state = HubState::default();
        let plan = needs(dir, &state);
        assert_eq!(plan.install, ["MJOLNIRLobby"]);
        assert_eq!(plan.enable, ["MJOLNIRLevelLoader", "MJOLNIRHud"]);
        put(dir.join("MJOLNIRLobby/native/mjolnir_lobby.dll"));
        for id in &plan.enable {
            crate::set_mod_enabled(dir, id, true).unwrap();
        }
        let fixed = needs(dir, &state);
        assert!(fixed.install.is_empty() && fixed.enable.is_empty());
        assert!(fs::read_to_string(dir.join("mods.txt"))
            .unwrap()
            .contains("CustomScript : 0"));
        assert_eq!(fixed.check().unwrap_err(), "Install CE runtime.");
    }

    #[test]
    fn one_more_mod_must_be_installed_and_on() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(check_mod(dir, ARMORY_MOD).unwrap_err(), "Install MJOLNIRArmory.");
        put(dir.join(ARMORY_MOD).join("Scripts/main.lua"));
        fs::write(dir.join("mods.txt"), "MJOLNIRArmory : 0\n").unwrap();
        assert_eq!(check_mod(dir, ARMORY_MOD).unwrap_err(), "Enable MJOLNIRArmory.");
        crate::set_mod_enabled(dir, ARMORY_MOD, true).unwrap();
        assert_eq!(check_mod(dir, ARMORY_MOD), Ok(()));
    }

    #[test]
    fn runtime_uses_active_profile_and_checks_cache_even_when_enabled() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = HubState::default();
        let mut other = state.profiles[0].clone();
        other.name = "Other".into();
        state.profiles.push(other);
        enable_dependency(&mut state, RUNTIME_SLUG).unwrap();
        state.active = "Other".into();
        assert!(needs(tmp.path(), &state).runtime_off);
        enable_dependency(&mut state, RUNTIME_SLUG).unwrap();
        state.installed.push(serde_json::from_value(serde_json::json!({
            "slug": RUNTIME_SLUG, "name": "CE runtime", "version": "1.0.0",
            "release_id": "missing-runtime-test", "containers": ["missing-container"], "sha256": ""
        })).unwrap());
        let plan = needs(tmp.path(), &state);
        assert!(!plan.runtime_off);
        assert!(plan.runtime_missing);
    }

    #[test]
    fn opt_out_and_protected_sessions_do_not_reinstall_mods() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_owned();
        let bin = root.join("Meteorite/Binaries/Win64");
        fs::create_dir_all(bin.join("ue4ss/Mods")).unwrap();
        let launch = |method: &str| {
            crate::LaunchContext::new(
                crate::LauncherSettings {
                    launch_method: method.into(),
                    ..Default::default()
                },
                Some((root.clone(), "steam".into())),
            )
        };
        put(bin.join("dwmapi.dll.disabled"));
        assert!(launch("exe").multiplayer_mods().is_none());
        put(bin.join("dwmapi.dll"));
        assert_eq!(
            launch("exe").multiplayer_mods(),
            Some(bin.join("ue4ss/Mods"))
        );
        put(root.join("start_protected_game.exe"));
        // Mods in the folder start without Easy Anti-Cheat from either store.
        assert!(launch("steam_protected").multiplayer_mods().is_some());
        fs::remove_file(bin.join("dwmapi.dll")).unwrap();
        fs::remove_file(bin.join("dwmapi.dll.disabled")).unwrap();
        fs::remove_dir_all(bin.join("ue4ss")).unwrap();
        assert!(launch("steam_protected").multiplayer_mods().is_none());
    }
}
