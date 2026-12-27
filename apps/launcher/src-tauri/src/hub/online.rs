//! Online play uses a subset of the active profile. A successful Hub
//! download confirms which bytes arrived, not what those bytes do.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Inventory {
    /// Exact container basenames planned by this launcher, in ASCII lowercase.
    allowed: BTreeSet<String>,
    /// Group a pack's containers into one choice in the launch dialog.
    extras: BTreeMap<String, (String, String)>,
    files: integrity::Plan,
}

impl Inventory {
    pub(crate) fn verify_files(self, root: &Path) -> Result<(), String> {
        self.files.verify(root)
    }

    pub(crate) fn permits(&self, stem: &str, ext: &str) -> bool {
        matches!(ext, "utoc" | "ucas" | "pak") && self.allowed.contains(&stem.to_ascii_lowercase())
    }

    pub(crate) fn extra(&self, stem: &str) -> Option<&(String, String)> {
        self.extras.get(&stem.to_ascii_lowercase())
    }
}

pub(super) fn permitted_slugs(
    state: &HubState,
    pins: &[forge_packs::LayoutPin],
) -> Result<BTreeSet<String>, String> {
    validate_profile_dependencies(state)?;
    let profile = state
        .profiles
        .iter()
        .find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;
    let mut allowed = BTreeSet::new();
    for entry in profile.entries.iter().filter(|e| e.enabled) {
        let item = state
            .installed
            .iter()
            .find(|m| m.slug == entry.slug)
            .ok_or("Missing installed pack")?;
        // map_code comes from a validated map archive, never a listing category.
        // A Forge kit can also be required by a saved, playable layout.
        let required_kit = item.forge_pack.is_some()
            && pins.iter().any(|pin| {
                pin.slug == item.slug
                    && forge_packs::matches(&forge_packs::layout_range(pin), &item.version)
                        .unwrap_or(false)
            });
        if item.slug == RUNTIME_SLUG
            || item
                .map_code
                .as_deref()
                .is_some_and(crate::maps::valid_code)
            || required_kit
        {
            allowed.extend(dependency_closure(state, &item.slug)?);
        }
    }
    Ok(allowed)
}

fn inventory_for(state: &HubState, paks: &Path, verify: bool) -> Result<Inventory, String> {
    let cu5 = is_cu5_or_newer(paks);
    let allowed = permitted_slugs(state, &saved_layout_pins(paks)?)?;
    let mut inventory = Inventory::default();
    if verify {
        for pack in state.installed.iter().filter(|m| allowed.contains(&m.slug)) {
            inventory.files.pack(pack, paks)?;
        }
    }
    if !cu5
        && state
            .installed
            .iter()
            .any(|m| m.map_code.is_some() && allowed.contains(&m.slug))
    {
        inventory
            .allowed
            .insert(crate::maps::REG_CONTAINER.to_ascii_lowercase());
    }
    for mount in mount_plan_with_cu5(state, cu5)? {
        let stem = mount.base.to_ascii_lowercase();
        if allowed.contains(&mount.slug) {
            inventory.allowed.insert(stem);
            if verify {
                let base = verify_mount(&mut inventory, &mount, paks)?;
                let pack = state
                    .installed
                    .iter()
                    .find(|m| m.slug == mount.slug)
                    .ok_or("Missing installed pack")?;
                inventory.files.mounted(pack, &mount, paks, &base)?;
            }
        } else if let Some(item) = state.installed.iter().find(|m| m.slug == mount.slug) {
            inventory
                .extras
                .insert(stem, (item.slug.clone(), item.name.clone()));
        }
    }
    Ok(inventory)
}

/// Prefer the installed copy. A live map update may need the next patch
/// number because Halo still holds the base open. A patch-like filename
/// alone is never sufficient. Stale, unverified copies require a restart.
fn verify_mount(inventory: &mut Inventory, mount: &Mount, paks: &Path) -> Result<String, String> {
    if mounted_copy(mount, paks, &mount.base)? {
        return Ok(mount.base.clone());
    }
    if crate::game_running() {
        let patch = patch_name(&mount.base, 1);
        if mounted_copy(mount, paks, &patch)? {
            inventory.allowed.insert(patch.to_ascii_lowercase());
            return Ok(patch);
        }
    }
    Err(format!("Restart Halo and repair {} from the launcher. Its mounted files differ from the installed pack.", mount.slug))
}

/// Match the large data file by the same size/time stamp as reconciliation.
/// Check the smaller, locally renumbered sidecars against their actual bytes.
fn mounted_copy(mount: &Mount, paks: &Path, base: &str) -> Result<bool, String> {
    let path = |ext: &str| paks.join(format!("{base}.{ext}"));
    let cached = stamp_of(&mount.cached("ucas"));
    if cached.is_none() || cached != stamp_of(&path("ucas")) {
        return Ok(false);
    }
    let toc = mount.utoc()?;
    let pak = mount.pak(base)?;
    Ok(fs::read(path("utoc")).is_ok_and(|b| b == toc)
        && fs::read(path("pak")).is_ok_and(|b| b == pak))
}

pub(crate) fn inventory(paks: &Path, verify: bool) -> Result<Inventory, String> {
    let state = match fs::read(state_path()) {
        Ok(raw) => {
            serde_json::from_slice(&raw).map_err(|_| "Cannot read your active mod profile.")?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HubState::default(),
        Err(e) => return Err(format!("Cannot open your active mod profile: {e}")),
    };
    inventory_for(&state, paks, verify)
}

/// Only runtime scripts used in multiplayer, plus the optional presentation
/// and Forge components. Installing a signed developer tool is not approval
/// to use it online.
pub(crate) fn runtime_script(id: &str) -> bool {
    MAP_CODE_MODS.contains(&id)
        || matches!(
            id,
            "MJOLNIRArmory" | "MJOLNIRForge" | "MJOLNIRHudColor" | "MJOLNIRTheater"
        )
}

/// Allow only the files shipped for this particular runtime component.
/// Player settings and data files live alongside those scripts and survive.
pub(crate) fn verify_script(
    dir: &Path,
    id: &str,
    record: Option<&InstallRecord>,
) -> Result<BTreeSet<String>, String> {
    let record = record
        .filter(|rec| !rec.shipped.is_empty())
        .ok_or_else(|| {
            format!("Reinstall {id} from the signed mod set before playing multiplayer.")
        })?;
    if !shipped_changes(dir, &record.shipped).is_empty() {
        return Err(format!("Repair {id} before playing multiplayer."));
    }
    Ok(record
        .shipped
        .keys()
        .map(|s| s.replace('\\', "/").to_ascii_lowercase())
        .collect())
}

/// The native Lobby requests an answer alongside its DLL. A machine
/// with two installs must not use the other one's clean result. A manual
/// --out check.json still checks the launcher's selected install.
pub(crate) fn verify_lobby(out: &Path) -> Result<(), String> {
    let lobby = multiplayer_ready()?;
    if out
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("update_check.json"))
    {
        let native = lobby
            .join("native")
            .canonicalize()
            .map_err(|_| "Cannot read the Lobby folder.")?;
        if out
            .parent()
            .and_then(|dir| dir.canonicalize().ok())
            .as_ref()
            != Some(&native)
        {
            return Err(
                "Choose this Halo install in the MJOLNIR launcher and restart Halo.".into(),
            );
        }
    }
    multiplayer::verify_runtime_mounts()?;
    let runtime = crate::verify_install()?;
    if runtime.checked == 0 || runtime.passed != runtime.checked {
        return Err("Repair the UE4SS runtime in the launcher before playing multiplayer.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> HubState {
        let source = [
            ("arena", true, Some("AAA"), vec!["kit"]),
            ("kit", true, None, vec!["base-kit"]),
            ("base-kit", true, None, vec![]),
            ("campaign", true, None, vec![]),
            ("old-arena", false, Some("OLD"), vec!["standalone"]),
            ("standalone", true, None, vec![]),
            (RUNTIME_SLUG, true, None, vec![]),
        ];
        let mut state = HubState::default();
        for (slug, enabled, code, deps) in source {
            state.profiles[0].entries.push(ProfileEntry {
                slug: slug.into(),
                enabled,
            });
            state.installed.push(serde_json::from_value(serde_json::json!({
                "name": slug, "slug": slug, "release_id": format!("sample-{slug}"),
                "containers": ["pakchunk900-TEST_P"], "sha256": "", "version":"1.2.0",
                "category": "maps", "map_code":code,
                "deps": deps.into_iter().map(|d| serde_json::json!({"slug": d, "range": "^1.0.0"})).collect::<Vec<_>>()
            })).unwrap());
        }
        state
    }

    #[test]
    fn allow_maps_their_transitive_dependencies_and_the_runtime_only() {
        let state = example();
        let slugs = permitted_slugs(&state, &[]).unwrap();
        assert_eq!(
            slugs,
            ["arena", "kit", "base-kit", RUNTIME_SLUG]
                .map(String::from)
                .into()
        );
        assert!(
            state.profiles[0].entries[3].enabled,
            "keep single-player profile intact"
        );
        let dir = std::env::temp_dir().join("mjolnir-empty-allowlist-test/Meteorite/Content/Paks");
        let inv = inventory_for(&state, &dir, false).unwrap();
        let mounts = mount_plan_with_cu5(&state, false).unwrap();
        for m in mounts {
            assert_eq!(inv.permits(&m.base, "ucas"), slugs.contains(&m.slug));
            assert_eq!(inv.extra(&m.base).is_some(), !slugs.contains(&m.slug));
            assert!(!inv.permits(&format!("{}-extra", m.base), "pak"));
        }
    }

    #[test]
    fn an_enabled_hub_gameplay_pack_is_a_single_finding_even_if_listed_under_maps() {
        let mut state = example();
        state.installed[3]
            .containers
            .push("pakchunk901-TEST_P".into());
        let dir = std::env::temp_dir().join("mjolnir-hub-inventory-test/Meteorite/Content/Paks");
        let inv = inventory_for(&state, &dir, false).unwrap();
        let mounts = mount_plan_with_cu5(&state, false).unwrap();
        let files = mounts
            .iter()
            .flat_map(|m| ["pak", "utoc", "ucas"].map(|ext| (format!("{}.{ext}", m.base), 1)))
            .collect();
        let out = crate::unsupported::group_containers(files, "Paks", Some(&inv));
        let pack = out.iter().find(|m| m.name == "campaign").unwrap();
        assert_eq!(pack.kind, "hub");
        assert_eq!(pack.files.len(), 6);
        assert_eq!(pack.bytes, 6);
        assert_eq!(out.len(), 2); // The disabled map's standalone dependency is unrelated.
        assert!(out
            .iter()
            .all(|m| m.name == "campaign" || m.name == "standalone"));
        assert!(state.profiles[0].entries[3].enabled);
    }

    #[test]
    fn a_planned_name_does_not_approve_unrelated_mounted_data() {
        let root =
            std::env::temp_dir().join(format!("mjolnir-online-mount-{}", std::process::id()));
        let cache = root.join("cache");
        let paks = root.join("paks");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&paks).unwrap();
        fs::write(cache.join("test.ucas"), b"install").unwrap();
        fs::write(cache.join("test.utoc"), b"toc").unwrap();
        let m = Mount {
            slug: "arena".into(),
            cache,
            container: "test".into(),
            base: "pakchunk10000-MJOLNIRHUB-arena-0_1000_P".into(),
            library: None,
        };
        let patch = patch_name(&m.base, 1);
        for base in [&m.base, &patch] {
            m.write(&paks, base).unwrap();
            assert!(mounted_copy(&m, &paks, base).unwrap());
            for ext in ["utoc", "pak", "ucas"] {
                fs::write(paks.join(format!("{base}.{ext}")), b"unexpected content").unwrap();
                assert!(!mounted_copy(&m, &paks, base).unwrap());
                m.write(&paks, base).unwrap();
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_or_incompatible_dependencies_and_missing_profiles_fail_closed() {
        let mut state = example();
        state.installed[2].version = "2.0.0".into();
        assert!(permitted_slugs(&state, &[]).is_err());
        state.installed.remove(2);
        assert!(permitted_slugs(&state, &[]).is_err());
        state.active = "unknown".into();
        assert!(permitted_slugs(&state, &[]).is_err());
    }

    #[test]
    fn approved_scripts_need_a_record_and_the_actual_shipped_bytes() {
        let dir =
            std::env::temp_dir().join(format!("mjolnir-approved-script-{}", std::process::id()));
        fs::create_dir_all(dir.join("Scripts")).unwrap();
        let path = dir.join("Scripts/main.lua");
        fs::write(&path, b"-- shipped").unwrap();
        let id = "MJOLNIRLobby";
        assert!(verify_script(&dir, id, None).is_err());
        let mut record = InstallRecord::default();
        assert!(verify_script(&dir, id, Some(&record)).is_err());
        record
            .shipped
            .insert("Scripts/main.lua".into(), sha256_hex(b"-- shipped"));
        fs::write(dir.join("settings.json"), b"{}").unwrap();
        assert!(verify_script(&dir, id, Some(&record))
            .unwrap()
            .contains("scripts/main.lua"));
        fs::write(&path, b"-- changed").unwrap();
        assert!(verify_script(&dir, id, Some(&record)).is_err());
        fs::remove_file(&path).unwrap();
        assert!(verify_script(&dir, id, Some(&record)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_approved_scripts_can_be_verified_for_multiplayer() {
        assert!(MAP_CODE_MODS.iter().all(|id| runtime_script(id)));
        assert!(runtime_script("MJOLNIRTheater"));
        assert!(!runtime_script("MJOLNIRBlamConsole"));
        assert!(!runtime_script("MJOLNIROther"));
    }
}
