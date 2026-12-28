//! Hub integration: browse and install content mods, keep profiles with a
//! load order, and install the Ed25519-signed code-mod set.
//!
//! Content mods arrive as `.mjolnir` archives from mjolnircore.com. Installing
//! one downloads it, checks its SHA-256 against what the hub recorded at scan
//! time, and unpacks its IoStore containers into a local cache. A *profile*
//! decides what actually reaches the game: materializing writes each enabled
//! container into `Meteorite/Content/Paks` as the verified override triple —
//! stub `.pak` (an empty archive written by `ue_iostore::pak`; a bare
//! `.utoc`/`.ucas` pair does not mount, see docs/iostore_packaging.md),
//! `.utoc`, `.ucas` — named `pakchunk<N>-MJOLNIRHUB-<slug>-<j>_<v>_P`.
//!
//! Load order is the `_<v>_P` suffix, the engine's own priority field: a
//! later entry in the profile wins shared chunks over an earlier one, and
//! within one entry a later container over an earlier one. `N` is a local
//! chunk number from 10000 up, one per container, with the container's
//! shader library renamed to it as it is copied, so two mods cooked under
//! the same number both keep their shaders. Both numbers, the fixed ones
//! that keep their cooked number, and the evidence from the game are in
//! `chunk_numbers` and docs/chunk_numbering.md.
//!
//! Code mods (UE4SS Lua) are different on purpose: they only ever install
//! from the signed set that mjolnir-core CI publishes. The manifest signature
//! is checked against a public key compiled into this binary, so neither a
//! compromised bucket nor a tampered download can put unreviewed code in the
//! game (docs/hub_architecture.md §2).

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::forge_packs::{self, Dependency, ForgePack};

mod integrity;
pub(crate) mod multiplayer;
pub(crate) mod online;

/// Where a release's cache keeps banks, by container: `banks/<container>/<id>.bnk`.
const BANKS_DIR: &str = "banks";

/// The hub API. Override with MJOLNIR_HUB_URL for local development.
pub(crate) fn hub_api() -> String {
    std::env::var("MJOLNIR_HUB_URL").unwrap_or_else(|_| "https://mjolnircore.com/api/v1".into())
}

const CODE_MODS_BASE: &str = "https://releases.mjolnircore.com/mods";

/// The mod-release signing key, pinned at compile time. Matches the private
/// key held only in mjolnir-core's CI secrets.
const MOD_SIGNING_PUB_PEM: &str = include_str!("../../../../keys/mod-signing.pub");

/// Marker distinguishing containers this module manages from everything else
/// in Paks, including hand-placed experiment containers named plain MJOLNIR.
const MARKER: &str = "MJOLNIRHUB";

// ─── State ──────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstalledHubMod {
    pub slug: String,
    pub name: String,
    pub release_id: String,
    pub version: String,
    /// The archive hash the hub published, checked at download time.
    pub sha256: String,
    /// Basenames (no extension) of the containers in this release's cache.
    pub containers: Vec<String>,
    /// Fields added after the first shipping format; defaulted so an older
    /// hub_state.json still loads instead of resetting somebody's profiles.
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    /// Unix seconds; the webview formats it.
    #[serde(default)]
    pub installed_at: Option<u64>,
    /// Whether the release carried an Ed25519 signature this launcher
    /// checked against its pinned key. False means hash-pinning only, which
    /// is all a community content upload has.
    #[serde(default)]
    pub signature_verified: bool,
    /// `<container>.<ext>` → SHA-256 of the unpacked file, recorded at
    /// install so a later verify can tell a cache that rotted or was edited
    /// from one that still holds what the hub shipped.
    #[serde(default)]
    pub container_hashes: std::collections::BTreeMap<String, String>,
    /// Fingerprint of the author key whose signature this launcher verified
    /// against the archive contents. The pin: a later install of the same
    /// mod under a different key raises `signature_notice`.
    #[serde(default)]
    pub signer_fingerprint: Option<String>,
    /// Hub account id that published the installed release.
    #[serde(default)]
    pub published_by: Option<String>,
    /// A trust observation worth keeping in front of the user: the signing
    /// key changed, disappeared, or was revoked. None when all is well.
    #[serde(default)]
    pub signature_notice: Option<String>,
    /// The scenario codename when this is a map pack; its `map/` data sits
    /// in the release cache beside the containers.
    #[serde(default)]
    pub map_code: Option<String>,
    /// What the release needs of the launcher, as the hub measured it
    /// (`LAUNCHER_FEATURES`).
    #[serde(default)]
    pub requires: Vec<String>,
    /// Whether the install kept every file of the pack's `map/` folder. Set
    /// from launcher 0.14.1. Launchers up to 0.13 kept only `level.json` and
    /// `registration.json`, so a remastered map they installed has no
    /// `foliage.bin` or decals, and nothing in the record shows it
    /// (`map_gaps`).
    #[serde(default)]
    pub map_files_kept: bool,
    /// Requirements from the verified archive, checked again before mounting.
    #[serde(default)]
    pub deps: Vec<Dependency>,
    #[serde(default)]
    pub forge_pack: Option<ForgePack>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProfileEntry {
    pub slug: String,
    pub enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Profile {
    pub name: String,
    /// Load order: index 0 mounts first; later entries win shared chunks.
    pub entries: Vec<ProfileEntry>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HubState {
    pub installed: Vec<InstalledHubMod>,
    pub profiles: Vec<Profile>,
    pub active: String,
}

impl Default for HubState {
    fn default() -> Self {
        HubState {
            installed: Vec::new(),
            profiles: vec![Profile {
                name: "Default".into(),
                entries: Vec::new(),
            }],
            active: "Default".into(),
        }
    }
}

pub(crate) fn config_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("MJOLNIR_TEST_CONFIG_DIR") {
        return PathBuf::from(path);
    }
    let mut dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("com.devnull9090.mjolnir-launcher");
    dir
}

fn state_path() -> PathBuf {
    config_dir().join("hub_state.json")
}

fn cache_dir() -> PathBuf {
    config_dir().join("hub-cache")
}

fn load_state() -> HubState {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(state: &HubState) -> Result<(), String> {
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(
        state_path(),
        serde_json::to_string_pretty(state).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// The installed map pack's name for a scenario code, for naming the map a
/// crash happened on.
pub(crate) fn map_name(code: &str) -> Option<String> {
    load_state()
        .installed
        .into_iter()
        .find(|m| m.map_code.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(code)))
        .map(|m| m.name)
}

/// What is installed, for a crash report: each hub mod at its version and
/// whether the active profile enables it, and each code mod's version.
pub(crate) fn installed_summary() -> serde_json::Value {
    let state = load_state();
    let profile = state.profiles.iter().find(|p| p.name == state.active);
    let enabled = |slug: &str| profile.is_some_and(|p| p.entries.iter().any(|e| e.slug == slug && e.enabled));
    let hub_mods: Vec<serde_json::Value> = state
        .installed
        .iter()
        .map(|m| {
            serde_json::json!({
                "slug": m.slug,
                "version": m.version,
                "release_id": m.release_id,
                "enabled": enabled(&m.slug),
                "map_code": m.map_code,
            })
        })
        .collect();
    let code_mods: std::collections::BTreeMap<String, String> = load_installed_versions()
        .into_iter()
        .map(|(id, record)| (id, record.version))
        .collect();
    serde_json::json!({ "hub_mods": hub_mods, "code_mods": code_mods })
}

pub(crate) fn paks_dir() -> Result<PathBuf, String> {
    let (install, _) =
        crate::find_game_install().ok_or("Game not found. Install Halo Campaign Evolved first.")?;
    let paks = install.join("Meteorite/Content/Paks");
    if !paks.exists() {
        return Err(format!("Paks directory not found: {}", paks.display()));
    }
    Ok(paks)
}

/// The one client for the hub. Clones share its connection pool, so a run of
/// requests pays for one TLS handshake rather than one each.
fn http() -> Result<reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .user_agent(format!("MJOLNIR-Launcher/{}", env!("CARGO_PKG_VERSION")))
        .default_headers(launcher_headers())
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    Ok(CLIENT.get_or_init(|| client).clone())
}

/// What a release can need of the launcher, beyond what every launcher
/// does. The hub measures a release's needs when it scans it (`requires`)
/// and leaves out of its answers to a launcher what that launcher lacks.
///
/// - `local-chunk-numbers`: a container whose shader library was cooked
///   under a number outside 900 to 999, or under a number another mod's
///   library already uses. Launchers before local chunk numbers
///   (`chunk_numbers`) set the first aside as unsupported and open only one
///   of the second.
pub(crate) const LAUNCHER_FEATURES: &[&str] = &["local-chunk-numbers"];

/// The headers that tell the hub this is a launcher and what it supports.
/// Launchers before these sent no headers at all, not even a User-Agent,
/// which is how the hub tells them apart from browsers.
pub(crate) fn launcher_headers() -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(env!("CARGO_PKG_VERSION")) {
        headers.insert("X-MJOLNIR-Launcher", v);
    }
    if let Ok(v) = reqwest::header::HeaderValue::from_str(&LAUNCHER_FEATURES.join(",")) {
        headers.insert("X-MJOLNIR-Features", v);
    }
    headers
}

/// The features `requires` names that this launcher lacks.
fn unmet(requires: &[String]) -> Vec<String> {
    requires.iter().filter(|f| !LAUNCHER_FEATURES.contains(&f.as_str())).cloned().collect()
}

/// Why `name` `version` cannot be used here, when it needs what this
/// launcher lacks.
fn needs_newer_launcher(name: &str, version: &str, requires: &[String]) -> Option<String> {
    let missing = unmet(requires);
    (!missing.is_empty()).then(|| {
        format!(
            "{name} {version} needs a newer MJOLNIR launcher (it uses {}; this is launcher {}). \
             Update the launcher, then try again.",
            missing.join(", "),
            env!("CARGO_PKG_VERSION")
        )
    })
}

/// The releases this launcher can install.
fn usable(releases: &[HubRelease]) -> Vec<HubRelease> {
    releases.iter().filter(|r| unmet(&r.requires).is_empty()).cloned().collect()
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// ─── Materialization ────────────────────────────────────────────────────

fn sanitize(slug: &str) -> String {
    slug.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

/// The project name UE builds shader library names from.
const PROJECT: &str = "Meteorite";

/// A container's shader library: the chunk number it was cooked under, and
/// the one it takes in Paks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Library {
    cooked: u32,
    number: u32,
    /// Whether the engine opens it under `number`: it is named for the
    /// number in its container's file name. One that is not never opens,
    /// whatever else carries the number.
    opens: bool,
}

/// The shader library of the cached container `stem`, when it has one, and
/// the number it goes into Paks under: its cooked number when it is one of
/// the fixed ones (`chunk_numbers::fixed_number`), otherwise `local`.
///
/// UE opens a mounted pak's library by the number in the pak's file name
/// (ShaderCodeLibrary.cpp, `OnPakFileMounted`), and the library chunk's ID
/// is derived from that number, so a new number needs the ID rewritten
/// (`Mount::utoc`). A library that is not named for the number in its own
/// file name cannot be renamed; it keeps that number, as every library did
/// before local numbers.
fn library_of(stem: &str, utoc: &Path, local: u32) -> Option<Library> {
    let toc = ue_iostore::toc::Toc::read(utoc).ok()?;
    if !ue_iostore::shader_library::has_library(&toc) {
        return None;
    }
    let (cooked, _) = crate::chunk_numbers::split_number(stem)?;
    let named_for_cooked = toc
        .chunk_ids
        .iter()
        .filter(|c| c.kind == ue_iostore::shader_library::LIBRARY)
        .all(|id| {
            ue_iostore::shader_library::FORMATS
                .iter()
                .any(|f| ue_iostore::shader_library::library_id(PROJECT, cooked, f) == *id)
        });
    let fixed = crate::chunk_numbers::fixed_number(stem).is_some();
    let number = if named_for_cooked && !fixed { local } else { cooked };
    Some(Library { cooked, number, opens: named_for_cooked })
}

/// One container the active profile mounts: where the cache holds it, and
/// the name it takes in Paks.
struct Mount {
    slug: String,
    /// The release cache directory.
    cache: PathBuf,
    /// The container's basename in the cache.
    container: String,
    /// `pakchunk<N>-MJOLNIRHUB-<slug>-<j>_<v>_P`, its basename in Paks.
    base: String,
    /// Its shader library, when it has one.
    library: Option<Library>,
}

impl Mount {
    fn cached(&self, ext: &str) -> PathBuf {
        self.cache.join(format!("{}.{ext}", self.container))
    }

    fn in_paks(&self, paks: &Path, ext: &str) -> PathBuf {
        paks.join(format!("{}.{ext}", self.base))
    }

    /// The `.utoc` as it goes into Paks: the cached one, with its shader
    /// library renamed when the container takes a number other than the one
    /// it was cooked under. Only the library chunk's ID changes; the `.ucas`
    /// is copied as it is, and the cache keeps the bytes the hub shipped
    /// (`verify_installed` hashes the cache, never Paks).
    fn utoc(&self) -> Result<Vec<u8>, String> {
        let bytes = fs::read(self.cached("utoc")).map_err(|e| format!("{}: {e}", self.slug))?;
        let Some(lib) = self.library.filter(|l| l.cooked != l.number) else {
            return Ok(bytes);
        };
        let mut toc = ue_iostore::toc::Toc::parse(&bytes).map_err(|e| format!("{}: {e}", self.slug))?;
        ue_iostore::shader_library::renumber(&mut toc, PROJECT, lib.cooked, lib.number)
            .map_err(|e| format!("{}: {e}", self.slug))?;
        Ok(toc.write())
    }

    /// Write the container into Paks under `base`: `.ucas` first (the file
    /// the engine holds open), then `.utoc`, then the `.pak` it is found by.
    /// Returns the bytes written.
    fn write(&self, paks: &Path, base: &str) -> Result<u64, String> {
        let at = |ext: &str| paks.join(format!("{base}.{ext}"));
        let utoc = self.utoc()?;
        let mut written = self.copy_ucas(&at("ucas"))?;
        fs::write(at("utoc"), &utoc).map_err(|e| format!("{}: {e}", self.slug))?;
        written += utoc.len() as u64;
        // A container without a `.pak` sibling is never discovered, so one
        // rides along, empty unless the container has banks.
        let pak = self.pak(base)?;
        fs::write(at("pak"), &pak).map_err(|e| format!("{}: {e}", self.slug))?;
        Ok(written + pak.len() as u64)
    }

    /// Copy the `.ucas` to `target` and give it the cached file's time, which
    /// is how `reconcile` knows the copy later. The time goes on last, so a
    /// copy that was cut short never passes for a whole one.
    fn copy_ucas(&self, target: &Path) -> Result<u64, String> {
        let copy = || -> std::io::Result<u64> {
            let source = self.cached("ucas");
            let written = fs::copy(&source, target)?;
            let modified = fs::metadata(&source)?.modified()?;
            // Windows copies the time along with the bytes; others do not.
            if fs::metadata(target)?.modified()? != modified {
                fs::File::options().write(true).open(target)?.set_modified(modified)?;
            }
            Ok(written)
        };
        copy().map_err(|e| format!("{}: {e}", self.slug))
    }

    /// Bring the small files beside a `.ucas` that is already in place up to
    /// date: they carry the container's number and name, so they are built
    /// for `base` and written only where Paks differs. One that differs is
    /// removed first, never written over: Paks files can be hard links that
    /// another copy of the game shares. Returns the bytes written.
    fn refresh_sidecars(&self, paks: &Path) -> Result<u64, String> {
        let mut written = 0;
        for (ext, bytes) in [("utoc", self.utoc()?), ("pak", self.pak(&self.base)?)] {
            let target = self.in_paks(paks, ext);
            if fs::read(&target).is_ok_and(|have| have == bytes) {
                continue;
            }
            match fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("Cannot replace {}: {e}. Is the game running?", target.display()));
                }
                _ => {}
            }
            fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", self.slug))?;
            written += bytes.len() as u64;
        }
        Ok(written)
    }

    /// The `.pak` this container goes in with under `base`: its banks when it
    /// has any, or the empty stub every container needs to be discovered.
    fn pak(&self, base: &str) -> Result<Vec<u8>, String> {
        let dir = self.cache.join(BANKS_DIR).join(&self.container);
        let mut banks = Vec::new();
        if dir.is_dir() {
            for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let path = entry.map_err(|e| e.to_string())?.path();
                let id = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok());
                let id = id.ok_or_else(|| format!("{} is not a bank", path.display()))?;
                banks.push((id, fs::read(&path).map_err(|e| e.to_string())?));
            }
        }
        Ok(if banks.is_empty() {
            ue_iostore::pak::stub_for(base)
        } else {
            ue_iostore::bank::bank_pak(base, &banks)
        })
    }
}

/// Every container the active profile mounts, in load order.
fn mounts(state: &HubState) -> Result<Vec<Mount>, String> {
    validate_profile_dependencies(state)?;
    mount_plan(state)
}

/// Whether the game shipped chunk `n` in `paks`. Steam names its containers
/// `pakchunk<n>-Windows`, the Xbox app `pakchunk<n>-WinGDK`.
pub(crate) fn has_game_chunk(paks: &Path, n: u32) -> bool {
    ["Windows", "WinGDK"].iter().any(|platform| paks.join(format!("pakchunk{n}-{platform}.ucas")).is_file())
}

/// True when `paks` belongs to Halo: Campaign Evolved CU5 or newer, which
/// shipped the Firefight chunk (`pakchunk600`) and redesigned `WBP_MainMenu`
/// (adding Firefight, Theater, Profile, and the shader-preloading progress
/// bar while removing `RemixButton`).
pub(crate) fn is_cu5_or_newer(paks: &Path) -> bool {
    has_game_chunk(paks, 600)
}

/// CU4's `pakchunk985-MJOLNIRMENU` (from `mjolnir-ce-runtime <= 1.32.x`)
/// replaces the entire `WBP_MainMenu` uasset. Mounting it on CU5 overwrites
/// the redesigned main menu with a broken white box and hides Firefight,
/// Theater, and the shader-compilation progress bar, whereas `MJOLNIRLobby`
/// (`>= 0.43.0`) injects `MULTIPLAYER` and `MJOLNIR THEATER` into CU5's
/// shipped menu via Lua with full shader-lock parity.
fn skip_stale_cu4_menu_container(slug: &str, container: &str, cu5: bool) -> bool {
    cu5 && slug == RUNTIME_SLUG && container.starts_with("pakchunk985-MJOLNIRMENU")
}

// Dependency installs may be midway through a graph update. Their shader
// preflight needs the current plan without prematurely validating the graph.
fn mount_plan(state: &HubState) -> Result<Vec<Mount>, String> {
    let cu5 = paks_dir().is_ok_and(|p| is_cu5_or_newer(&p));
    mount_plan_with_cu5(state, cu5)
}

fn mount_plan_with_cu5(state: &HubState, cu5: bool) -> Result<Vec<Mount>, String> {
    let profile = state
        .profiles
        .iter()
        .find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;

    // Every container's place in the profile, counting disabled entries too,
    // so enabling a mod or appending one renames nothing already mounted.
    let mut position = 0usize;
    let mut out = Vec::new();
    for entry in &profile.entries {
        let inst = state.installed.iter().find(|m| m.slug == entry.slug);
        if !entry.enabled {
            position += inst.map_or(0, |m| m.containers.len());
            continue;
        }
        let inst = inst.ok_or_else(|| format!("{} is in the profile but not installed", entry.slug))?;
        let release_cache = cache_dir().join(&inst.release_id);
        for (j, container) in inst.containers.iter().enumerate() {
            let local = crate::chunk_numbers::local_number(position);
            if skip_stale_cu4_menu_container(&inst.slug, container, cu5) {
                position += 1;
                continue;
            }
            let library = library_of(container, &release_cache.join(format!("{container}.utoc")), local);
            let number = library
                .map(|l| l.number)
                .or_else(|| crate::chunk_numbers::fixed_number(container))
                .unwrap_or(local);
            let v = crate::chunk_numbers::suffix(position);
            out.push(Mount {
                slug: inst.slug.clone(),
                cache: release_cache.clone(),
                container: container.clone(),
                base: format!("pakchunk{number}-{MARKER}-{}-{j}_{v}_P", sanitize(&inst.slug)),
                library,
            });
            position += 1;
        }
    }
    Ok(out)
}

fn check_forge_shader_mounts(paks: &Path, mounts: &[Mount], replacing_hub_files: bool) -> Result<(), String> {
    let planned: Vec<_> = mounts.iter().map(|m| crate::forge_shaders::Planned {
        slug: &m.slug, source: &m.container, target: &m.base, library: m.library.map(|l| l.number),
    }).collect();
    crate::forge_shaders::check(paks, &planned, replacing_hub_files)
}

fn preflight_forge_shaders(state: &HubState, replacing_hub_files: bool) -> Result<(), String> {
    if !state.installed.iter().any(|m| m.containers.iter().any(|c| crate::forge_shaders::is_surface_container(c))) {
        return Ok(());
    }
    let planned = mount_plan(state)?;
    if planned.iter().any(|m| crate::forge_shaders::is_surface_container(&m.container)) {
        check_forge_shader_mounts(&paks_dir()?, &planned, replacing_hub_files)?;
    }
    Ok(())
}

/// What names a container across a change of place: everything in `base`
/// but the two numbers that follow its position, so `<slug>-<j>`.
fn container_key(base: &str) -> Option<&str> {
    let (_, rest) = base.split_once(&format!("-{MARKER}-"))?;
    rest.strip_suffix("_P")?.rsplit_once('_').map(|(key, _)| key)
}

/// How each mount's `.ucas` gets to its place in Paks (`None`: copied from
/// the cache; `Some(name)`: the file there now, which may already be in
/// place), and the files of ours that no mount wants.
struct Plan {
    from: Vec<Option<String>>,
    remove: Vec<String>,
}

/// Decide what Paks needs, reading names, sizes and times only.
///
/// A copy counts as the cached file when both the container's key and its
/// size and time agree. The key matters: containers unpacked together can
/// share a size and a time and still differ. A reinstall writes the cache
/// again, so its files carry a new time and are copied again.
fn plan_paks(mounts: &[Mount], paks: &Path) -> Result<Plan, String> {
    let mut ours = BTreeSet::new();
    for entry in fs::read_dir(paks).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
        if name.contains(&format!("-{MARKER}-")) {
            ours.insert(name);
        }
    }
    let mut copies: std::collections::BTreeMap<&str, Vec<&String>> = Default::default();
    for name in &ours {
        if let Some(key) = name.strip_suffix(".ucas").and_then(container_key) {
            copies.entry(key).or_default().push(name);
        }
    }

    let mut from = Vec::new();
    let mut keep = BTreeSet::new();
    for m in mounts {
        let cached = stamp_of(&m.cached("ucas"));
        let good = |name: &str| cached.is_some() && stamp_of(&paks.join(name)) == cached;
        let there = format!("{}.ucas", m.base);
        let found = if ours.contains(&there) && !keep.contains(&there) && good(&there) {
            Some(there)
        } else {
            container_key(&m.base)
                .and_then(|key| copies.get(key))
                .and_then(|names| names.iter().find(|n| !keep.contains(**n) && good(n)))
                .map(|n| n.to_string())
        };
        if let Some(name) = &found {
            keep.insert(name.clone());
            // In place already: the files beside it stay too.
            if *name == format!("{}.ucas", m.base) {
                keep.extend(["utoc", "pak"].map(|ext| format!("{}.{ext}", m.base)));
            }
        }
        from.push(found);
    }
    let remove = ours.into_iter().filter(|n| !keep.contains(n)).collect();
    Ok(Plan { from, remove })
}

/// Make this module's files in Paks the ones `mounts` names, touching only
/// what differs: a container already there is left alone, one whose place in
/// the load order moved is renamed, and only the rest are copied.
///
/// What goes is removed first, which frees its space and is where a running
/// game refuses. Moved files pass through a temporary name because one can
/// be taking the place another is leaving. Stopped part way, this leaves
/// containers missing or strays behind, which the next launch puts right
/// (`paks_gaps`, `paks_strays`).
fn reconcile(mounts: &[Mount], paks: &Path) -> Result<(), String> {
    let plan = plan_paks(mounts, paks)?;
    for name in &plan.remove {
        fs::remove_file(paks.join(name))
            .map_err(|e| format!("Cannot remove {name}: {e}. Is the game running?"))?;
    }

    let mut moved = Vec::new();
    for (m, from) in mounts.iter().zip(&plan.from) {
        let target = m.in_paks(paks, "ucas");
        let Some(name) = from.as_ref().filter(|n| paks.join(n) != target) else { continue };
        let passing = m.in_paks(paks, "ucas.moving");
        fs::rename(paks.join(name), &passing)
            .map_err(|e| format!("Cannot rename {name}: {e}. Is the game running?"))?;
        moved.push((passing, target));
    }
    for (passing, target) in moved {
        fs::rename(&passing, &target).map_err(|e| format!("Cannot rename {}: {e}", passing.display()))?;
    }

    for (m, from) in mounts.iter().zip(&plan.from) {
        crate::transfer::wrote(match from {
            Some(_) => m.refresh_sidecars(paks)?,
            None => m.write(paks, &m.base)?,
        });
    }
    Ok(())
}

/// Make the Paks directory agree with the active profile: remove what it
/// does not mount and put the enabled containers in place, in order. Only
/// what differs is written (`reconcile`).
fn materialize(state: &HubState) -> Result<(), String> {
    forge_inventory(state)?;
    let paks = paks_dir()?;
    let mounts = mounts(state)?;
    for m in &mounts {
        if !m.cached("utoc").is_file() || !m.cached("ucas").is_file() {
            return Err(format!("{} is missing cached assets; reinstall before applying this profile", m.slug));
        }
    }

    check_forge_shader_mounts(&paks, &mounts, true)?;

    reconcile(&mounts, &paks)?;

    sync_maps(state, &paks)
}

/// Whether a release's cache still holds everything the install recorded,
/// and every file a map's level needs. The state file says what was
/// installed; this says whether it still is.
fn cache_complete(inst: &InstalledHubMod) -> bool {
    containers_cached(inst) && map_gaps(inst).is_empty()
}

/// Whether a release's cache holds its containers (and a map its `map/`
/// folder): what a launch can copy into Paks.
fn containers_cached(inst: &InstalledHubMod) -> bool {
    let dir = cache_dir().join(&inst.release_id);
    let containers = inst.containers.iter().all(|c| {
        dir.join(format!("{c}.utoc")).is_file() && dir.join(format!("{c}.ucas")).is_file()
    });
    // A missing bank would otherwise leave a silent stub, with nothing to say so.
    let banks = inst
        .container_hashes
        .keys()
        .filter(|f| f.starts_with(BANKS_DIR))
        .all(|f| dir.join(f).is_file());
    containers && banks && (inst.map_code.is_none() || dir.join("map").is_dir())
}

/// The files a map's level file names beside itself: its foliage
/// (`foliage.file`) and its decals' textures (`decals/…`, which the decor's
/// materials draw). The level loader reads them from the map's folder, so a
/// map without them plays with no grass and no decals.
fn level_named_files(level: &serde_json::Value) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    if let Some(file) = level.pointer("/foliage/file").and_then(|v| v.as_str()) {
        files.insert(file.to_string());
    }
    let mut stack = vec![level];
    while let Some(value) = stack.pop() {
        match value {
            serde_json::Value::String(s) if s.starts_with("decals/") => {
                files.insert(s.clone());
            }
            serde_json::Value::Array(items) => stack.extend(items),
            serde_json::Value::Object(fields) => stack.extend(fields.values()),
            _ => {}
        }
    }
    files.retain(|f| safe_map_path(f));
    files
}

/// The files a map's level names (`level_named_files`) that its release
/// cache lacks and downloading the release again would bring back. That is
/// a file the install recorded, or any file when the install may predate
/// `map_files_kept`: remastered maps installed by launcher 0.13 lost their
/// grass that way (2026-10-17). A file a current launcher's install never
/// had is missing from the pack itself, and fetching it again would loop.
fn map_gaps(inst: &InstalledHubMod) -> Vec<String> {
    if inst.map_code.is_none() {
        return Vec::new();
    }
    map_gaps_in(&cache_dir().join(&inst.release_id).join("map"), inst)
}

fn map_gaps_in(dir: &Path, inst: &InstalledHubMod) -> Vec<String> {
    let Some(level) = fs::read(dir.join("level.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    else {
        return Vec::new();
    };
    level_named_files(&level)
        .into_iter()
        .filter(|f| !dir.join(f).is_file())
        .filter(|f| !inst.map_files_kept || inst.container_hashes.contains_key(&format!("map/{f}")))
        .collect()
}

/// What the Updates list says about a map whose files are missing.
fn gaps_note(gaps: &[String], version: &str) -> String {
    let shown: Vec<&str> = gaps.iter().take(3).map(String::as_str).collect();
    let more = match gaps.len().saturating_sub(shown.len()) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!(
        "This install is missing {}{more}, so the map plays without its grass or decals. \
         Downloading v{version} again puts them back.",
        shown.join(", ")
    )
}

/// The mods with a container missing from Paks. Presence, not content: a
/// container replaced by hand (a test build of the same chunk) is the
/// player's to keep, and the cache's own hashes are `verify_installed`'s.
fn paks_gaps(mounts: &[Mount], paks: &Path) -> BTreeSet<String> {
    mounts
        .iter()
        .filter(|m| !["utoc", "ucas", "pak"].iter().all(|ext| m.in_paks(paks, ext).is_file()))
        .map(|m| m.slug.clone())
        .collect()
}

/// Files in Paks carrying this module's marker that `materialize` would not
/// write: left over from a profile change that did not finish.
fn paks_strays(mounts: &[Mount], paks: &Path) -> Result<Vec<String>, String> {
    let expected: BTreeSet<String> = mounts
        .iter()
        .flat_map(|m| ["utoc", "ucas", "pak"].map(|ext| format!("{}.{ext}", m.base)))
        .collect();
    let mut strays = Vec::new();
    for entry in fs::read_dir(paks).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
        if name.contains(&format!("-{MARKER}-")) && !expected.contains(&name) {
            strays.push(name);
        }
    }
    Ok(strays)
}

/// Installed mods whose files are not all there: the release cache lost
/// them, or Paks lost its copy of a mod the active profile mounts. The
/// Multiplayer page reads these as not installed, so deleting a map's
/// containers by hand offers the install again instead of claiming it is
/// current.
pub fn missing_files() -> Result<Vec<String>, String> {
    let state = load_state();
    let mut missing: BTreeSet<String> = state
        .installed
        .iter()
        .filter(|m| !cache_complete(m))
        .map(|m| m.slug.clone())
        .collect();
    if !state.installed.is_empty() && !crate::LaunchContext::detect().status.mods_set_aside() {
        missing.extend(paks_gaps(&mounts(&state)?, &paks_dir()?));
    }
    Ok(missing.into_iter().collect())
}

fn enabled_maps(state: &HubState) -> Result<Vec<crate::maps::Enabled>, String> {
    let profile = state
        .profiles
        .iter()
        .find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;
    let maps: Vec<crate::maps::Enabled> = profile
        .entries
        .iter()
        .filter(|e| e.enabled)
        .filter_map(|entry| state.installed.iter().find(|m| m.slug == entry.slug))
        .filter_map(|inst| {
            inst.map_code.as_ref().map(|code| crate::maps::Enabled {
                code: code.clone(),
                data: cache_dir().join(&inst.release_id).join("map"),
            })
        })
        .collect();
    Ok(maps)
}

/// The enabled maps' data in `MJOLNIRMaps`, and the registration that lists
/// them (`maps::sync`).
fn sync_maps(state: &HubState, paks: &Path) -> Result<(), String> {
    let maps = enabled_maps(state)?;
    crate::maps::sync(paks, &maps).map_err(|e| format!("Registering maps: {e}"))?;
    sync_forge_packs(state, paks)?;
    Ok(())
}

/// Installed is not enough: a disabled or incompatible pack must never let
/// a saved palette resolve to different models after a profile change.
fn validate_profile_dependencies(state: &HubState) -> Result<(), String> {
    let profile = state.profiles.iter().find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;
    let enabled: BTreeSet<&str> = profile.entries.iter().filter(|e| e.enabled)
        .map(|e| e.slug.as_str()).collect();
    for inst in state.installed.iter().filter(|m| enabled.contains(m.slug.as_str())) {
        for dep in &inst.deps {
            let have = state.installed.iter().find(|m| m.slug == dep.slug);
            if !enabled.contains(dep.slug.as_str())
                || !have.is_some_and(|m| forge_packs::matches(&dep.range, &m.version).unwrap_or(false))
            {
                return Err(format!("{} needs {} {} enabled in this profile. Install that version or disable {} first.",
                    inst.name, dep.slug, dep.range, inst.name));
            }
        }
    }
    Ok(())
}

fn forge_inventory(state: &HubState) -> Result<serde_json::Value, String> {
    validate_profile_dependencies(state)?;
    let profile = state.profiles.iter().find(|p| p.name == state.active).ok_or("Active profile missing")?;
    let mut packs = Vec::new();
    let mut tags = BTreeSet::new();
    for entry in profile.entries.iter().filter(|e| e.enabled) {
        let inst = state.installed.iter().find(|m| m.slug == entry.slug).ok_or("Installed pack missing")?;
        let Some(pack) = &inst.forge_pack else { continue };
        pack.validate(&inst.slug)?;
        for block in &pack.blocks {
            if !tags.insert(&block.tag) {
                return Err(format!("Two enabled Forge packs claim {}", block.tag));
            }
            if tags.len() > 4096 {
                return Err("Enabled Forge packs exceed the supported total of 4096 blocks. Disable unused packs in this profile.".into());
            }
        }
        packs.push(serde_json::json!({
            "slug": inst.slug, "name": inst.name, "version": inst.version,
            "release_id": inst.release_id, "sha256": inst.sha256, "forge_pack": pack,
        }));
    }
    Ok(serde_json::json!({"schema_version": 1, "packs": packs}))
}

/// Only this generated file belongs to the launcher. Local authoring files
/// and hand-installed packs beside it are left intact.
fn sync_forge_packs(state: &HubState, paks: &Path) -> Result<(), String> {
    let inventory = forge_inventory(state)?;
    let layout = blam_pack::maps::Layout::for_paks(paks);
    let root = layout.maps.parent().ok_or("UE4SS path missing")?;
    if !root.is_dir() { return Ok(()) }
    let dir = root.join("MJOLNIRForgePacks");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut text = String::new();
    let mut doors = String::from("forge-doors 1\n");
    let mut door_count = 0;
    for pack in inventory["packs"].as_array().into_iter().flatten() {
        for block in pack["forge_pack"]["blocks"].as_array().into_iter().flatten() {
            text.push_str(&format!("{}\t{}\t{}\t{}\n", pack["slug"].as_str().unwrap(),
                pack["version"].as_str().unwrap(), pack["sha256"].as_str().unwrap(), block["tag"].as_str().unwrap()));
            if let Some(door) = block.get("door").filter(|v| !v.is_null()) {
                door_count += 1;
                if door_count > 256 { return Err("Enabled Forge packs exceed 256 automatic-door definitions".into()) }
                doors.push_str(block["tag"].as_str().unwrap());
                for value in [&door["travel_m"], &door["speed_m_s"], &door["trigger_size_m"][0],
                    &door["trigger_size_m"][1], &door["trigger_size_m"][2], &door["hold_open_s"],
                    &block["dimensions_m"][0], &block["dimensions_m"][1], &block["dimensions_m"][2]] {
                    doors.push('\t'); doors.push_str(&value.as_f64().unwrap().to_string());
                }
                doors.push('\n');
            }
        }
    }
    // Prepare every file before publishing, then replace each atomically.
    // Even an empty inventory replaces doors.txt, removing stale utilities.
    let files = [("installed.json", serde_json::to_vec_pretty(&inventory).map_err(|e| e.to_string())?),
        ("doors.txt", doors.into_bytes()), ("installed.txt", text.into_bytes())];
    for (name, bytes) in &files {
        fs::write(dir.join(format!("{name}.tmp")), bytes).map_err(|e| e.to_string())?;
    }
    for (name, _) in files {
        fs::rename(dir.join(format!("{name}.tmp")), dir.join(name)).map_err(|e| format!("Writing Forge {name}: {e}"))?;
    }
    Ok(())
}

fn saved_layout_pins(paks: &Path) -> Result<Vec<forge_packs::LayoutPin>, String> {
    let layout = blam_pack::maps::Layout::for_paks(paks);
    let root = layout.maps.parent().ok_or("UE4SS path missing")?;
    let dir = root.join("Mods/MJOLNIRForge/layouts");
    if !dir.is_dir() { return Ok(Vec::new()) }
    let mut pins = std::collections::BTreeMap::new();
    let mut total = 0u64;
    let mut count = 0;
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_name().to_string_lossy().ends_with(".mvar.packs") { continue }
        // A deleted/moved layout leaves no dependency to resolve. In
        // particular, an orphan sidecar must not pin an old pack forever.
        if !entry.path().with_extension("").is_file() { continue }
        count += 1;
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        total += meta.len();
        if !meta.is_file() || meta.len() > 1024 * 1024 || total > 4 * 1024 * 1024 || count > 256 {
            return Err("Saved Forge layout pack sidecars exceed the supported limits".into());
        }
        let mut text = String::new();
        fs::File::open(entry.path()).map_err(|e| e.to_string())?.take(1024 * 1024 + 1)
            .read_to_string(&mut text).map_err(|e| e.to_string())?;
        for pin in forge_packs::layout_pins(&text).map_err(|e| format!("{}: {e}", entry.path().display()))? {
            forge_packs::merge_layout_pin(&mut pins, pin)?;
        }
    }
    Ok(pins.into_values().collect())
}

fn resolve_saved_layout_packs(paks: &Path) -> Result<(), String> {
    let pins = saved_layout_pins(paks)?;
    let before = load_state();
    let result = (|| {
        for pin in pins {
            // Any later release in the saved one's line keeps the layout's
            // pieces, so an installed update is never downgraded for it.
            let range = forge_packs::layout_range(&pin);
            let fits = |version: &str| forge_packs::matches(&range, version).unwrap_or(false);
            let state = load_state();
            let installed = state.installed.iter().find(|m| m.slug == pin.slug);
            let ready = installed.is_some_and(|m| fits(&m.version)
                && m.forge_pack.is_some() && cache_complete(m)
                && m.deps.iter().all(|d| dependency_tree_ready(&state, &d.slug)));
            if !ready {
                let releases = fetch_releases(&pin.slug)?;
                let release = releases.iter()
                    .filter(|r| fits(&r.version))
                    .max_by_key(|r| semver::Version::parse(&r.version).ok())
                    .ok_or_else(|| format!("Saved Forge layout needs {} {range}, which the Hub does not have", pin.slug))?;
                install_one(&pin.slug, Some(release.id.clone()), 0)?;
            }
            let mut state = load_state();
            let pack = state.installed.iter().find(|m| m.slug == pin.slug).ok_or("Forge dependency did not install")?;
            if pack.forge_pack.is_none() || !fits(&pack.version) {
                return Err(format!("{} is not the Forge pack required by the saved layout", pin.slug));
            }
            for slug in dependency_closure(&state, &pin.slug)? {
                enable_dependency(&mut state, &slug)?;
            }
            validate_profile_dependencies(&state)?;
            save_state(&state)?;
        }
        Ok(())
    })();
    if result.is_err() { save_state(&before)? }
    result
}

/// What a launch runs. Paks is put back the way the launcher's state says it
/// should be, so containers deleted or replaced by hand come back; when
/// nothing is out of place only the registration is rebuilt (a game update
/// replaces the tables it was built from), and no containers are copied.
pub fn prepare_launch() -> Result<(), String> {
    let paks = paks_dir()?;
    // A saved layout's pins come first so the packs they install are mounted
    // below, but one stale sidecar, or a pinned pack that cannot download
    // offline, must not cost every mod its containers and registration.
    let pinned = resolve_saved_layout_packs(&paks);
    let restored = restore_paks(&paks);
    match (pinned, restored) {
        (Ok(()), restored) => restored,
        (Err(pinned), Ok(())) => Err(pinned),
        (Err(pinned), Err(restored)) => Err(format!("{restored}; {pinned}")),
    }
}

fn restore_paks(paks: &Path) -> Result<(), String> {
    let state = load_state();
    if state.installed.is_empty() {
        return sync_forge_packs(&state, &paks);
    }
    let mounts = mounts(&state)?;
    check_forge_shader_mounts(&paks, &mounts, true)?;

    // `materialize` refuses when the cache cannot supply a container, since
    // it could only take that mod out of Paks. Leave Paks alone and say
    // which mod needs reinstalling.
    let uncached: BTreeSet<&str> = mounts
        .iter()
        .filter(|m| !m.cached("utoc").is_file() || !m.cached("ucas").is_file())
        .map(|m| m.slug.as_str())
        .collect();
    if !uncached.is_empty() {
        sync_maps(&state, &paks)?;
        return Err(format!(
            "The launcher's cache lost files for {}; reinstall to restore them",
            uncached.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }

    if paks_gaps(&mounts, &paks).is_empty() && paks_strays(&mounts, &paks)?.is_empty() {
        sync_maps(&state, &paks)
    } else {
        materialize(&state)
    }
}

// ─── Hub browsing & install ─────────────────────────────────────────────

/// Every hub call the webview makes goes through here.
///
/// Not because the webview could not `fetch` — because of what it would have
/// to hold to do it. A paired API key lives in the config directory and is
/// attached in this process; the page never sees it, so a compromised
/// webview cannot read the credential out and use it elsewhere. The webview
/// names a path below /api/v1 and gets status plus body back.
pub fn api(
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    // The webview picks the path, so the path may not pick the host.
    if !path.starts_with('/') || path.starts_with("//") || path.contains("://") {
        return Err(format!(
            "Refusing to call {path}: paths are relative to the hub API"
        ));
    }

    let url = format!("{}{}", hub_api(), path);
    let client = http()?;
    let mut req = match method.to_ascii_uppercase().as_str() {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "PATCH" => client.patch(&url),
        "DELETE" => client.delete(&url),
        other => return Err(format!("Unsupported method {other}")),
    };
    if let Some(auth) = load_auth() {
        req = req.bearer_auth(auth.key);
    }
    if let Some(json) = body {
        req = req.json(&json);
    }

    let resp = req
        .send()
        .map_err(|e| format!("Cannot reach the hub: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    Ok(serde_json::json!({ "status": status, "body": parsed }))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let resp = http()?.get(url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Hub returned {} for {url}", resp.status()));
    }
    resp.json().map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize, Clone)]
struct HubRelease {
    id: String,
    version: String,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    signature: Option<String>,
    #[serde(default)]
    requires: Vec<String>,
}

#[derive(Deserialize)]
struct HubReleaseStatus {
    sha256: Option<String>,
    #[serde(default)]
    signature: Option<String>,
    status: String,
    #[serde(default)]
    published_by: Option<String>,
    #[serde(default)]
    signer_fingerprint: Option<String>,
    #[serde(default)]
    signer_key_revoked: Option<bool>,
    #[serde(default)]
    requires: Vec<String>,
}

/// Sort key for a version: numeric components, then whether it is a final
/// release (1.0.0 outranks 1.0.0-beta.1), then the pre-release tag.
fn version_key(v: &str) -> (Vec<u64>, bool, String) {
    let (core, tag) = match v.split_once('-') {
        Some((c, t)) => (c, t.to_string()),
        None => (v, String::new()),
    };
    let parts = core
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect();
    (parts, tag.is_empty(), tag)
}

/// True when `candidate` is strictly newer than `installed`.
pub(crate) fn is_newer(candidate: &str, installed: &str) -> bool {
    version_key(candidate) > version_key(installed)
}

/// The release a plain "install" or "update" should take: the highest
/// stable version, or the highest of anything when a mod has only betas.
fn newest_release(releases: &[HubRelease]) -> Option<&HubRelease> {
    let stable: Vec<&HubRelease> = releases.iter().filter(|r| r.channel != "beta").collect();
    let pool = if stable.is_empty() {
        releases.iter().collect::<Vec<_>>()
    } else {
        stable
    };
    pool.into_iter()
        .max_by(|a, b| version_key(&a.version).cmp(&version_key(&b.version)))
}

fn dependency_release<'a>(releases: &'a [HubRelease], range: &str) -> Result<Option<&'a HubRelease>, String> {
    let req = forge_packs::requirement(range)?;
    Ok(releases.iter().filter_map(|release| {
        let version = semver::Version::parse(&release.version).ok()?;
        req.matches(&version).then_some((release, version))
    }).max_by(|a, b| a.1.cmp(&b.1)).map(|(release, _)| release))
}

fn enable_dependency(state: &mut HubState, slug: &str) -> Result<(), String> {
    let profile = state.profiles.iter_mut().find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;
    if let Some(entry) = profile.entries.iter_mut().find(|e| e.slug == slug) {
        entry.enabled = true;
    } else {
        profile.entries.push(ProfileEntry { slug: slug.to_string(), enabled: true });
    }
    Ok(())
}

/// Never update a shared pack out from under another enabled map's pin.
/// Ancestors are being replaced by this install, so their old constraints
/// do not apply; the verified manifests checked while descending do.
fn check_dependency_replacement(state: &HubState, slug: &str, version: &str, ancestors: &[String]) -> Result<(), String> {
    let profile = state.profiles.iter().find(|p| p.name == state.active).ok_or("Active profile missing")?;
    for inst in state.installed.iter().filter(|m| !ancestors.contains(&m.slug)
        && profile.entries.iter().any(|e| e.slug == m.slug && e.enabled)) {
        for dep in inst.deps.iter().filter(|d| d.slug == slug) {
            if !forge_packs::matches(&dep.range, version)? {
                return Err(format!("{} needs {} {}; installing {version} would break it. Use another profile or disable {} first.", inst.name, slug, dep.range, inst.name));
            }
        }
    }
    Ok(())
}

fn dependency_closure(state: &HubState, slug: &str) -> Result<BTreeSet<String>, String> {
    let mut pending = vec![slug.to_string()];
    let mut seen = BTreeSet::new();
    while let Some(slug) = pending.pop() {
        if !seen.insert(slug.clone()) { continue }
        if seen.len() > 256 { return Err("Too many dependencies".into()) }
        let inst = state.installed.iter().find(|m| m.slug == slug)
            .ok_or_else(|| format!("Missing dependency {slug}"))?;
        pending.extend(inst.deps.iter().map(|d| d.slug.clone()));
    }
    Ok(seen)
}

fn remove_superseded_caches(before: &HubState, after: &HubState) {
    for previous in &before.installed {
        if after.installed.iter().any(|m| m.slug == previous.slug && m.release_id != previous.release_id)
            && !after.installed.iter().any(|m| m.release_id == previous.release_id)
        {
            let _ = fs::remove_dir_all(cache_dir().join(&previous.release_id));
        }
    }
}

fn fetch_releases(slug: &str) -> Result<Vec<HubRelease>, String> {
    let value = get_json(&format!("{}/mods/{slug}/releases", hub_api()))?;
    serde_json::from_value(value["releases"].clone()).map_err(|e| e.to_string())
}

/// Check a release signature against the pinned platform key.
///
/// The signature covers the lowercase hex SHA-256 of the archive, so
/// verifying it plus the download hash pins the exact bytes. Community
/// content uploads carry no signature — they are hash-pinned by the hub's
/// scan record instead — but a signature that is *present and wrong* means
/// something is impersonating the platform, and that install is refused.
fn check_release_signature(sha256_hex: &str, signature_b64: &str) -> Result<(), String> {
    let raw = base64_decode(signature_b64.trim()).ok_or("Release signature is not valid base64")?;
    let sig: [u8; 64] = raw
        .as_slice()
        .try_into()
        .map_err(|_| "Release signature is not 64 bytes")?;
    signing_key()?
        .verify_strict(
            sha256_hex.as_bytes(),
            &ed25519_dalek::Signature::from_bytes(&sig),
        )
        .map_err(|_| {
            "Release signature does not verify against this launcher's key. Refusing to install."
                .to_string()
        })
}

/// Install a mod, or a specific release of it, and put it in the active
/// profile's load order.
///
/// Installing over an existing entry — which is what updating is — keeps
/// that entry's position and enabled flag: an update must not silently
/// reorder a profile the player tuned, and must not re-enable something
/// they turned off.
///
/// Nothing permanent happens until the bytes prove they are the bytes the
/// hub described: the archive is hashed against the release record, and any
/// signature the release carries is checked against the pinned key.
pub fn install(slug: String, release_id: Option<String>) -> Result<HubState, String> {
    let before = load_state();
    if let Err(error) = install_one(&slug, release_id, 0) {
        save_state(&before)?;
        return Err(error);
    }
    let state = load_state();
    if let Err(error) = validate_profile_dependencies(&state) {
        save_state(&before)?;
        return Err(error);
    }
    materialize(&state)?;
    remove_superseded_caches(&before, &state);
    Ok(state)
}

/// Bound untrusted dependency graphs as well as detecting cycles explicitly.
const MAX_DEP_DEPTH: usize = 16;

/// The code mods a map plays through: the loader that starts it, the lobby
/// that offers it, the HUD, and the library they all load. A map pack names
/// none of them; its type implies them (docs/map_distribution.md).
const MAP_CODE_MODS: &[&str] = &[
    "MJOLNIRCore",
    "MJOLNIRLevelLoader",
    "MJOLNIRLobby",
    "MJOLNIRHud",
];

/// A map pack's own part, read from the archive.
struct MapData {
    code: String,
    level: Vec<u8>,
    registration: Vec<u8>,
    /// Every other file under `map/` (a remastered map's `foliage.bin`, its
    /// `decals/*.png`), by its path under `map/`: the level file names them
    /// relative to itself, so they go beside it.
    extra: Vec<(String, Vec<u8>)>,
}

/// A path under `map/` that stays there: relative, no `..`, no drive or
/// root, plain file-name characters.
fn safe_map_path(rel: &str) -> bool {
    !rel.is_empty()
        && rel.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

fn read_map(
    manifest: &serde_json::Value,
    members: &[(String, Vec<u8>)],
) -> Result<MapData, String> {
    let code = manifest
        .pointer("/map/code")
        .and_then(|v| v.as_str())
        .ok_or("The map pack's mjolnir.json has no map.code")?
        .to_string();
    if !crate::maps::valid_code(&code) {
        return Err(format!("{code:?} is not a map code"));
    }
    let member = |path: &str| {
        members
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, b)| b.clone())
            .ok_or_else(|| format!("The map pack has no {path}"))
    };
    let level = member("map/level.json")?;
    let registration = member("map/registration.json")?;
    let record: blam_pack::scenario::Registration =
        serde_json::from_slice(&registration).map_err(|e| format!("map/registration.json: {e}"))?;
    if record.code != code {
        return Err(format!(
            "map/registration.json registers {}, but the pack is {code}",
            record.code
        ));
    }
    serde_json::from_slice::<serde_json::Value>(&level)
        .map_err(|e| format!("map/level.json: {e}"))?;
    let mut extra = Vec::new();
    for (path, data) in members {
        let Some(rel) = path.strip_prefix("map/") else {
            continue;
        };
        if rel == "level.json" || rel == "registration.json" || rel.is_empty() || rel.ends_with('/') {
            continue;
        }
        if !safe_map_path(rel) {
            return Err(format!("The map pack's {path} is not a plain file path"));
        }
        extra.push((rel.to_string(), data.clone()));
    }
    Ok(MapData {
        code,
        level,
        registration,
        extra,
    })
}

/// Install (or update) one mod into the cache and the state, with whatever
/// it depends on. Materializing is the caller's, once, after everything.
fn install_one(slug: &str, release_id: Option<String>, depth: usize) -> Result<(), String> {
    install_one_as(slug, release_id, depth, None, &[], &mut BTreeSet::new())
}

/// [`install_one`], or with `live` the install a running game asked for
/// ([`install_live`]): its download reports progress, and nothing it needs
/// may change under the game — no code mod is installed or updated (their
/// DLLs are loaded). A previously absent namespaced Forge pack can be added;
/// replacing an installed dependency still requires restarting the game.
fn install_one_as(
    slug: &str,
    release_id: Option<String>,
    depth: usize,
    live: Option<&Live>,
    ancestors: &[String],
    visited: &mut BTreeSet<String>,
) -> Result<(), String> {
    if !forge_packs::valid_slug(slug) {
        return Err(format!("Invalid mod slug: {slug:?}"));
    }
    if depth >= MAX_DEP_DEPTH || ancestors.iter().any(|s| s == slug) {
        return Err(format!("Dependency cycle or excessive depth: {} -> {slug}", ancestors.join(" -> ")));
    }
    visited.insert(slug.to_string());
    if visited.len() > 256 {
        return Err("An install may resolve at most 256 distinct dependencies".into());
    }
    let mut chain = ancestors.to_vec();
    chain.push(slug.to_string());
    let client = http()?;
    let api = hub_api();
    let slug = slug.to_string();

    let mod_page = get_json(&format!("{api}/mods/{slug}"))?;
    let name = mod_page["name"].as_str().unwrap_or(&slug).to_string();
    let mod_type = mod_page["type"].as_str().unwrap_or("content");
    if mod_type != "content" && mod_type != "map" {
        return Err(format!(
            "{name} is a {mod_type} mod — it executes code, so it installs from the \
             signed set under Code mods, not from a hub archive."
        ));
    }

    let releases = fetch_releases(&slug)?;
    let release = match &release_id {
        Some(id) => releases
            .iter()
            .find(|r| &r.id == id)
            .cloned()
            .ok_or("That release is not published")?,
        None => match newest_release(&usable(&releases)) {
            Some(r) => r.clone(),
            None => {
                let newest = newest_release(&releases).ok_or("This mod has no published releases")?;
                return Err(needs_newer_launcher(&name, &newest.version, &newest.requires)
                    .unwrap_or_else(|| "This mod has no published releases".into()));
            }
        },
    };
    if let Some(why) = needs_newer_launcher(&name, &release.version, &release.requires) {
        return Err(why);
    }

    let status: HubReleaseStatus =
        serde_json::from_value(get_json(&format!("{api}/releases/{}", release.id))?)
            .map_err(|e| e.to_string())?;
    if let Some(why) = needs_newer_launcher(&name, &release.version, &status.requires) {
        return Err(why);
    }
    if status.status != "published" {
        return Err(format!("Release is {}, not published", status.status));
    }
    let expected = status.sha256.ok_or("Hub has no hash for this release")?;

    // Download and verify before a single byte lands anywhere permanent.
    //
    // The paired key rides along when there is one. The endpoint is public
    // and works without it — this is what lets the hub attribute the install
    // to the account, which is what a profile's "mods downloaded" counts.
    // Unpaired, the download is still counted, just not to anybody.
    //
    // The client's 180 s limit covers a whole request, body included, which a
    // large map cannot meet on an ordinary connection (685 MB needs 30 Mbit/s
    // for three minutes). An archive gets an hour; a stalled one still ends.
    let mut request = client
        .get(format!("{api}/releases/{}/download", release.id))
        .timeout(std::time::Duration::from_secs(3600));
    if let Some(auth) = load_auth() {
        request = request.bearer_auth(auth.key);
    }
    let resp = request.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: {}", resp.status()));
    }
    let total = resp.content_length();
    let bytes = crate::transfer::read_body(resp, total, |got| {
        if let Some(live) = live {
            (live.progress)(got, total.or(live.size));
        }
    })
    .map_err(|e| e.to_string())?;
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(format!(
            "Hash mismatch: hub says {expected}, download is {actual}. Refusing to install."
        ));
    }
    let signature = status.signature.or(release.signature.clone());
    let signature_verified = match &signature {
        Some(sig) if !sig.is_empty() => {
            check_release_signature(&expected, sig)?;
            true
        }
        _ => false,
    };

    // One pass over the archive: every member is read so the author
    // signature can be checked against the complete contents, then the
    // containers are written from the same bytes.
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut members: Vec<(String, Vec<u8>)> = Vec::new();
    let mut envelope: Option<Vec<u8>> = None;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let path = file.name().to_string();
        if path.ends_with('/') || path.contains("..") {
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|e| e.to_string())?;
        check_mglo(&path, &data)?;
        check_bank(&path, &data)?;
        if path == mjolnir_sign::SIGNATURE_MEMBER {
            envelope = Some(data);
        } else {
            members.push((path, data));
        }
    }

    // An author signature present but wrong is impersonation evidence, the
    // same rule as the platform signature above: refuse, never shrug.
    let verified = match &envelope {
        Some(env) => {
            let refs: Vec<(String, &[u8])> = members
                .iter()
                .map(|(p, b)| (p.clone(), b.as_slice()))
                .collect();
            Some(
                mjolnir_sign::verify_members(env, &slug, &release.version, &refs).map_err(|e| {
                    format!("Author signature does not verify: {e}. Refusing to install.")
                })?,
            )
        }
        None => None,
    };

    // A map pack's own data, and everything it depends on, before any of it
    // is recorded: a map never mounts without the runtime pack and the code
    // mods that start it.
    let manifest: serde_json::Value = members
        .iter()
        .find(|(p, _)| p == "mjolnir.json")
        .and_then(|(_, b)| serde_json::from_slice(b).ok())
        .unwrap_or(serde_json::Value::Null);
    if manifest["schema_version"] != 1 || manifest["version"].as_str() != Some(&release.version) {
        return Err("Archive manifest schema or version does not match the release".into());
    }
    let deps = forge_packs::dependencies(&manifest, &slug)?;
    let forge_pack = forge_packs::read_pack(&manifest, &slug)?;
    // Loading a new namespaced asset pack is safe. Replacing an existing
    // pack cannot replace tags the simulation already loaded, even if UE
    // can mount another container above it.
    if live.is_some() && depth > 0 {
        if forge_pack.is_none() || load_state().installed.iter().any(|m| m.slug == slug) {
            return Err(format!("{name} must be installed or updated from the launcher, then restart the game."));
        }
    }
    check_dependency_replacement(&load_state(), &slug, &release.version, &chain)?;
    // The archive's own manifest decides too: the hub kept map packs at the
    // `content` trust tier, and launchers that went by the mod page's type
    // alone installed the official maps as plain content (no level data, no
    // registration), so they never started (2026-10-02).
    let is_map = mod_type == "map" || manifest["type"].as_str() == Some("map");
    let map = if is_map {
        let map = read_map(&manifest, &members)?;
        if let Some(other) = load_state()
            .installed
            .iter()
            .find(|m| m.slug != slug && m.map_code.as_deref() == Some(map.code.as_str()))
        {
            return Err(format!(
                "{} already uses the map code {}. Uninstall it first.",
                other.name, map.code
            ));
        }
        Some(map)
    } else {
        None
    };
    for dep in &deps {
        if chain.contains(&dep.slug) {
            return Err(format!("Dependency cycle: {} -> {}", chain.join(" -> "), dep.slug));
        }
        let state = load_state();
        let have = state.installed.iter().find(|m| m.slug == dep.slug);
        let version_available = have.is_some_and(|m| cache_complete(m)
            && forge_packs::matches(&dep.range, &m.version).unwrap_or(false));
        let satisfied = version_available && have.is_some_and(|m| m.deps.iter()
            .all(|d| dependency_tree_ready(&state, &d.slug)
                && state.installed.iter().any(|i| i.slug == d.slug
                    && forge_packs::matches(&d.range, &i.version).unwrap_or(false))));
        let enabled = state.profiles.iter().find(|p| p.name == state.active)
            .is_some_and(|p| p.entries.iter().any(|e| e.slug == dep.slug && e.enabled));
        if live.is_some() && have.is_some() && (!satisfied || !enabled) {
            return Err(format!("{name} needs {} {} enabled. Install that version in the launcher and restart the game.", dep.slug, dep.range));
        }
        if !satisfied {
            let all = fetch_releases(&dep.slug)?;
            let releases = if version_available { all } else { usable(&all) };
            let matching = if version_available {
                releases.iter().find(|r| have.is_some_and(|m| r.id == m.release_id))
            } else {
                dependency_release(&releases, &dep.range)?
            }
                .ok_or_else(|| format!("{name} needs {} {}, but no published release matches", dep.slug, dep.range))?;
            install_one_as(&dep.slug, Some(matching.id.clone()), depth + 1, live, &chain, visited)
                .map_err(|e| format!("{name} needs {}: {e}", dep.slug))?;
        }
        // A dependency already cached under a different profile still has
        // to be enabled for this install. This does not reorder other mods.
        let mut state = load_state();
        enable_dependency(&mut state, &dep.slug)?;
        save_state(&state)?;
    }
    if map.is_some() && live.is_none() {
        ensure_code_mods(MAP_CODE_MODS)
            .map_err(|e| format!("{name} needs the multiplayer mods: {e}"))?;
    }

    check_bank_containers(&members)?;

    // Unpack the containers into this release's cache.
    let release_cache = cache_dir().join(&release.id);
    let _ = fs::remove_dir_all(&release_cache);
    fs::create_dir_all(&release_cache).map_err(|e| e.to_string())?;

    let mut containers = Vec::new();
    let mut container_hashes = std::collections::BTreeMap::new();
    for (path, data) in &members {
        if !path.starts_with("content/") {
            continue;
        }
        if let Some((container, id)) = ue_iostore::bank::member(path) {
            let rel = format!("{BANKS_DIR}/{container}/{id}.bnk");
            let target = release_cache.join(&rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&target, data).map_err(|e| e.to_string())?;
            container_hashes.insert(rel, sha256_hex(data));
            crate::transfer::wrote(data.len() as u64);
            continue;
        }
        let base = path.rsplit('/').next().unwrap_or("").to_string();
        let (stem, ext) = match base.rsplit_once('.') {
            Some((s, e @ ("utoc" | "ucas"))) if !s.is_empty() => (s.to_string(), e),
            _ => continue,
        };
        container_hashes.insert(format!("{stem}.{ext}"), sha256_hex(data));
        fs::write(release_cache.join(format!("{stem}.{ext}")), data).map_err(|e| e.to_string())?;
        crate::transfer::wrote(data.len() as u64);
        if ext == "utoc" {
            containers.push(stem);
        }
    }
    if containers.is_empty() {
        return Err("Archive holds no containers under content/".into());
    }
    containers.sort();
    if let Some(map) = &map {
        let dir = release_cache.join("map");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (file, data) in [
            ("level.json", &map.level),
            ("registration.json", &map.registration),
        ] {
            fs::write(dir.join(file), data).map_err(|e| e.to_string())?;
            container_hashes.insert(format!("map/{file}"), sha256_hex(data));
        }
        for (rel, data) in &map.extra {
            let target = dir.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&target, data).map_err(|e| e.to_string())?;
            container_hashes.insert(format!("map/{rel}"), sha256_hex(data));
        }
    }

    // Trust observations. None block the install; all stay attached to the
    // entry so the library keeps them in front of the user.
    let signer_fingerprint = verified.as_ref().map(|v| v.fingerprint.clone());
    let mut notices: Vec<String> = Vec::new();
    if let (Some(local), Some(hub_fp)) = (&signer_fingerprint, &status.signer_fingerprint) {
        if local != hub_fp {
            notices.push(
                "The archive's signing key differs from the one the hub recorded at publish."
                    .into(),
            );
        }
    }
    if status.signer_key_revoked == Some(true) {
        notices.push("The author has revoked this signing key since publishing.".into());
    }

    let mut state = load_state();
    // Replacing an install keeps the previous cache until the whole graph
    // succeeds; the caller then removes superseded caches. The
    // previous entry is also the pin: a key that changed, or a signature
    // that quietly disappeared, is exactly what tampering looks like — and
    // also what an author with a second machine looks like, so it warns
    // rather than refuses (docs/mod_signing_design.md).
    if let Some(previous) = state.installed.iter().find(|m| m.slug == slug) {
        // Keep the previous cache until the entire dependency install has
        // succeeded, so a failed graph can restore the previous state.
        match (&previous.signer_fingerprint, &signer_fingerprint) {
            (Some(old), Some(new)) if old != new => notices.push(format!(
                "The signing key changed since the last install ({}… → {}…). A new device \
                 of the author's is normal; check the mod page if this surprises you.",
                &old[..16.min(old.len())],
                &new[..16.min(new.len())],
            )),
            (Some(_), None) => notices
                .push("Earlier releases of this mod were author-signed; this one is not.".into()),
            _ => {}
        }
    }
    state.installed.retain(|m| m.slug != slug);
    state.installed.push(InstalledHubMod {
        slug: slug.clone(),
        name,
        release_id: release.id,
        version: release.version,
        sha256: expected,
        containers,
        summary: mod_page["summary"].as_str().map(str::to_string),
        author: mod_page["author"].as_str().map(str::to_string),
        category: mod_page["category"].as_str().map(str::to_string),
        installed_at: Some(now_unix()),
        signature_verified,
        requires: status.requires.clone(),
        container_hashes,
        signer_fingerprint,
        published_by: status.published_by.clone().or_else(|| {
            verified
                .as_ref()
                .and_then(|v| v.statement.author.as_ref().map(|a| a.id.clone()))
        }),
        signature_notice: if notices.is_empty() {
            None
        } else {
            Some(notices.join(" "))
        },
        map_code: map.map(|m| m.code),
        map_files_kept: true,
        deps,
        forge_pack,
    });
    let active = state.active.clone();
    for profile in &mut state.profiles {
        if profile.name == active && !profile.entries.iter().any(|e| e.slug == slug) {
            profile.entries.push(ProfileEntry {
                slug: slug.clone(),
                enabled: true,
            });
        }
    }
    preflight_forge_shaders(&state, live.is_none())?;
    save_state(&state)?;
    // The files just written are the ones whose hashes were checked: the
    // launch check's quick pass starts from here.
    if let Some(inst) = state.installed.iter().find(|m| m.slug == slug) {
        let files: Vec<String> = inst.container_hashes.keys().cloned().collect();
        record_stamps(&inst.release_id, &files);
    }
    Ok(())
}

// ─── Live install: a map for the running game ──────────────────────────
//
// The game asks for a map it does not have (a server it is joining, the
// host's pick, a vote) by starting this executable with `--install-map
// <CODE> --progress <file>` (`run_live_install`, docs/live_map_install.md).
// The install is the ordinary one — the hub's hash, the platform and author
// signatures, the same cache, state and Paks names — so the next launch
// finds everything where it expects it and copies nothing. What cannot
// happen under a running game is left out: no container already in Paks is
// rewritten (the game holds them open), no code mod is touched, and the
// registration container is not rebuilt (it is mounted; the game registers
// the map in memory, and the next launch cooks it in).

/// How a live install reports its download.
pub struct Live<'a> {
    pub progress: &'a dyn Fn(u64, Option<u64>),
    /// The archive's size from the hub's listing: the download is streamed
    /// without a length.
    pub size: Option<u64>,
}

/// What the game hears when a live install is done.
#[derive(Debug, Serialize)]
pub struct LiveInstall {
    pub code: String,
    pub slug: String,
    pub version: String,
    pub release_id: String,
    /// The new `.pak` files for the game to mount, as the engine names them
    /// (relative to its executable). Empty when the map was already in Paks.
    pub mount: Vec<String>,
    /// The previous release's `.pak` files, for the game to unmount first:
    /// an update of a map whose containers the game holds open.
    pub unmount: Vec<String>,
}

/// The engine's name for a container in Paks, as the game mounts it.
fn engine_pak(base: &str) -> String {
    format!("../../../Meteorite/Content/Paks/{base}.pak")
}

/// `<stem>_<v>_P` as `<stem>_<v + n>_P`, for `n` from 1. The engine orders a
/// pak by the last `_<v>_P` in its name (FPakPlatformFile::Mount adds 100 per
/// step), so an update written beside a container the game holds open wins
/// over it even where a later launch mounts both; `chunk_numbers::STEP`
/// leaves room for three before the next container's suffix. The next launch
/// from the launcher removes it (`paks_strays`) and puts the release under
/// its usual name. A name with no suffix (`<stem>_P`, written by launchers
/// before suffixes) becomes `<stem>_<n>_P`, also above it.
fn patch_name(base: &str, n: u32) -> String {
    let stem = base.strip_suffix("_P").unwrap_or(base);
    match stem.rsplit_once('_') {
        Some((head, v)) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
            let v: u32 = v.parse().unwrap_or(u32::MAX);
            format!("{head}_{}_P", v.saturating_add(n))
        }
        _ => format!("{stem}_{n}_P"),
    }
}

/// What a live install that cannot finish under the running game tells the
/// player. The map stays installed and enabled, so the launch writes it into
/// Paks with everything else.
const RELAUNCH: &str = "Quit the game and start it again from the MJOLNIR launcher; the map will be ready.";

/// The Paks half of a live install: the containers of `inst`, and of any
/// pack it needs that this install added, written beside what the game has
/// mounted, and every other copy of `inst` taken away. Returns the `.pak`
/// files for the game to mount and to unmount.
///
/// Whatever can refuse is decided before the first byte is written, and a
/// write that fails takes back the containers this call created, so a
/// refusal leaves Paks as it was. Part of a map's containers would be
/// mounted by the next game started without the launcher.
fn write_live(
    paks: &Path,
    plan: &[Mount],
    before: &HubState,
    state: &HubState,
    inst: &InstalledHubMod,
    updated: bool,
) -> Result<(Vec<String>, Vec<String>), String> {
    let required = dependency_closure(state, &inst.slug)?;
    let exists = |base: &str| ["utoc", "ucas", "pak"].iter().any(|ext| paks.join(format!("{base}.{ext}")).exists());
    let mut order: Vec<&Mount> = plan.iter().filter(|m| required.contains(&m.slug)).collect();
    order.sort_by_key(|m| m.slug == inst.slug);
    let mut todo = Vec::new();
    for m in order {
        let present = ["utoc", "ucas", "pak"].iter().all(|ext| m.in_paks(paks, ext).is_file());
        if present && (m.slug != inst.slug || !updated) {
            continue;
        }
        if m.slug != inst.slug {
            // Only a pack first installed by this operation may be added
            // live. Existing data could already be loaded by the simulation.
            if before.installed.iter().any(|i| i.slug == m.slug)
                || !state.installed.iter().any(|i| i.slug == m.slug && i.forge_pack.is_some())
            {
                return Err(format!("{} is installed, but {} needs its assets restored first. {RELAUNCH}", inst.name, m.slug));
            }
            if exists(&m.base) {
                return Err(format!("{} is installed, but {} already has files in the game. {RELAUNCH}", inst.name, m.slug));
            }
        }
        // A library the engine will open under its number needs that number
        // free of any other library (`library_free`). Paks written for
        // another profile than this one can hold one there; a launch
        // rewrites it. A library not named for its number opens nowhere, so
        // it has nothing to collide with, here as on a launch.
        if let Some(lib) = m.library.filter(|l| l.opens) {
            if let Err(error) = crate::forge_shaders::library_free(paks, &m.slug, lib.number) {
                return Err(format!(
                    "{} is installed, but cannot load while the game is running: {error} {RELAUNCH}",
                    inst.name
                ));
            }
        }
        todo.push(m);
    }

    let mut mount = Vec::new();
    let mut unmount = Vec::new();
    // The containers this call brings into Paks. The game mounts nothing
    // before the install reports done, so they can be taken back.
    let mut created: Vec<String> = Vec::new();
    let written = (|| -> Result<(), String> {
        for m in &todo {
            // All of a container or none of it: the engine holds a mounted
            // `.ucas` open (its `.utoc` it reads once), so the `.ucas` is
            // tried for writing before anything is copied, and copied first.
            let write = |base: &str| -> Result<(), String> {
                let ucas = paks.join(format!("{base}.ucas"));
                if ucas.exists() {
                    fs::OpenOptions::new().write(true).open(&ucas).map_err(|e| format!("{}: {e}", m.slug))?;
                }
                m.write(paks, base).map(|_| ())
            };
            if !exists(&m.base) {
                created.push(m.base.clone());
                write(&m.base)?;
                mount.push(engine_pak(&m.base));
                continue;
            }
            // Its usual name, unless the game holds the old release there open.
            if write(&m.base).is_ok() {
                mount.push(engine_pak(&m.base));
                continue;
            }
            let mut n = 1;
            while paks.join(format!("{}.utoc", patch_name(&m.base, n))).exists() {
                n += 1;
            }
            let base = patch_name(&m.base, n);
            created.push(base.clone());
            write(&base)?;
            mount.push(engine_pak(&base));
            unmount.push(engine_pak(&m.base));
            for older in 1..n {
                unmount.push(engine_pak(&patch_name(&m.base, older)));
            }
        }
        Ok(())
    })();
    if let Err(error) = written {
        for base in &created {
            for ext in ["pak", "utoc", "ucas"] {
                let _ = fs::remove_file(paks.join(format!("{base}.{ext}")));
            }
        }
        return Err(error);
    }

    // Any other copy of this mod in Paks: under another load-order number (a
    // profile that changed since Paks was written) or an earlier update's
    // patch name. Both mounted would mix two releases' packages, so it goes:
    // deleted when the game does not hold it, unmounted by the game when it
    // does (and deleted by the next launch, `paks_strays`).
    let keep: BTreeSet<String> = mount
        .iter()
        .map(|p| p.trim_start_matches("../../../Meteorite/Content/Paks/").trim_end_matches(".pak").to_string())
        .chain(plan.iter().filter(|m| m.slug == inst.slug).map(|m| m.base.clone()))
        .collect();
    let prefix = format!("-{MARKER}-{}-", sanitize(&inst.slug));
    if let Ok(rd) = fs::read_dir(paks) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(base) = name.strip_suffix(".pak") else { continue };
            let Some(at) = base.find(&prefix) else { continue };
            let rest = &base[at + prefix.len()..];
            let ours = rest
                .strip_suffix("_P")
                .is_some_and(|r| r.split('_').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())));
            if !ours || keep.contains(base) || !base.starts_with("pakchunk") {
                continue;
            }
            let gone = ["ucas", "utoc", "pak"]
                .iter()
                .all(|ext| fs::remove_file(paks.join(format!("{base}.{ext}"))).is_ok());
            if !gone {
                unmount.push(engine_pak(base));
            }
        }
    }
    Ok((mount, unmount))
}

/// Install the hub's map `code` for a game that is running, and put its
/// containers and data where the game reads them. With `release`, that exact
/// release (the one a host runs, which may be older or newer than this PC's);
/// without, the map as it is installed, or the newest when it is not.
pub fn install_live(
    code: &str,
    release: Option<&str>,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<LiveInstall, String> {
    if !crate::maps::valid_code(code) {
        return Err(format!("{code:?} is not a map code"));
    }
    if let Some(id) = release {
        if id.len() > 64 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return Err(format!("{id:?} is not a release id"));
        }
    }
    let listing = get_json(&format!("{}/maps/{code}", hub_api()))
        .map_err(|e| format!("The hub has no map {code}: {e}"))?;
    let slug = listing["slug"]
        .as_str()
        .ok_or_else(|| format!("The hub has no map {code}"))?
        .to_string();

    let before_state = load_state();
    let before = before_state
        .installed
        .iter()
        .find(|m| m.map_code.as_deref() == Some(code) && containers_cached(m))
        .cloned();
    let have = before.as_ref().is_some_and(|m| {
        release.is_none_or(|id| m.release_id == id) && map_gaps(m).is_empty()
            && dependency_tree_ready(&before_state, &m.slug)
    });
    if !have {
        // A map missing files its level needs (`map_gaps`) is fetched again
        // at the release it has, unless the game asked for another.
        let wanted = release
            .map(str::to_string)
            .or_else(|| before.as_ref().map(|m| m.release_id.clone()));
        let size = match wanted.as_deref() {
            Some(id) => get_json(&format!("{}/releases/{id}", hub_api()))
                .ok()
                .and_then(|r| r["file_size"].as_u64()),
            None => listing.pointer("/release/file_size").and_then(|v| v.as_u64()),
        };
        if let Err(error) = install_one_as(&slug, wanted, 0, Some(&Live { progress, size }), &[], &mut BTreeSet::new()) {
            save_state(&before_state)?;
            return Err(error);
        }
    }

    let mut state = load_state();
    let inst = state
        .installed
        .iter()
        .find(|m| m.map_code.as_deref() == Some(code))
        .cloned()
        .ok_or_else(|| format!("{code} did not install"))?;
    // Another release of the map was in Paks before this install: the game
    // may hold its containers open. The same release fetched again for its
    // missing files leaves the containers in Paks as they are.
    let updated = before.is_some_and(|b| b.release_id != inst.release_id);
    let active = state.active.clone();
    if let Some(profile) = state.profiles.iter_mut().find(|p| p.name == active) {
        match profile.entries.iter_mut().find(|e| e.slug == inst.slug) {
            Some(entry) => entry.enabled = true,
            None => profile.entries.push(ProfileEntry {
                slug: inst.slug.clone(),
                enabled: true,
            }),
        }
    }
    save_state(&state)?;

    let paks = paks_dir()?;
    let live_mounts = mounts(&state)?;
    if let Err(error) = check_forge_shader_mounts(&paks, &live_mounts, false) {
        save_state(&before_state)?;
        return Err(error);
    }
    // A refusal from here leaves the map installed and enabled: what the
    // running game cannot take, the next launch from the launcher writes.
    let (mount, unmount) = match write_live(&paks, &live_mounts, &before_state, &state, &inst, updated) {
        Ok(lists) => lists,
        Err(error) => {
            remove_superseded_caches(&before_state, &state);
            return Err(error);
        }
    };
    crate::maps::add_live(
        &paks,
        &crate::maps::Enabled {
            code: code.to_string(),
            data: cache_dir().join(&inst.release_id).join("map"),
        },
    )?;
    sync_forge_packs(&state, &paks)?;
    remove_superseded_caches(&before_state, &state);
    Ok(LiveInstall {
        code: code.to_string(),
        slug: inst.slug,
        version: inst.version,
        release_id: inst.release_id,
        mount,
        unmount,
    })
}

fn dependency_tree_ready(state: &HubState, slug: &str) -> bool {
    let Ok(required) = dependency_closure(state, slug) else { return false };
    let Some(profile) = state.profiles.iter().find(|p| p.name == state.active) else { return false };
    required.iter().all(|slug| {
        state.installed.iter().find(|m| &m.slug == slug).is_some_and(|m| {
            cache_complete(m) && profile.entries.iter().any(|e| &e.slug == slug && e.enabled)
                && m.deps.iter().all(|d| state.installed.iter().any(|i| i.slug == d.slug
                    && forge_packs::matches(&d.range, &i.version).unwrap_or(false)))
        })
    })
}

/// Where the game finds this executable to ask for a live install.
pub fn record_exe_path() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::create_dir_all(config_dir());
        let _ = fs::write(config_dir().join("launcher_exe.txt"), exe.to_string_lossy().as_bytes());
        // What this launcher understands beyond `--install-map`, one word a
        // line, for the game to check before it asks: a launcher from before
        // a feature would otherwise just open its window. A separate file
        // because an older game reads launcher_exe.txt whole as the path.
        let _ = fs::write(config_dir().join("launcher_features.txt"), "check-updates\nupdate-link\nforge-packs\n");
    }
}

/// `--install-map <CODE> [--release <id>] --progress <file>`: the live install, reported to
/// the game through `file` as one JSON object, replaced as it goes —
/// `{"stage":"download","received":n,"total":n}`, then `{"stage":"done",...}`
/// with [`LiveInstall`]'s fields, or `{"stage":"error","message":...}`.
pub fn run_live_install(code: &str, release: Option<&str>, progress_file: &Path) -> i32 {
    record_exe_path();
    let write = |value: serde_json::Value| {
        let tmp = progress_file.with_extension("tmp");
        if fs::write(&tmp, value.to_string()).is_ok() {
            // The game may have the file open for a moment: try a few times.
            for _ in 0..20 {
                if fs::rename(&tmp, progress_file).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    };
    write(serde_json::json!({ "stage": "start", "code": code }));
    let last = std::cell::Cell::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
    let progress = |received: u64, total: Option<u64>| {
        if last.get().elapsed() < std::time::Duration::from_millis(100) && Some(received) != total {
            return;
        }
        last.set(std::time::Instant::now());
        write(serde_json::json!({ "stage": "download", "received": received, "total": total }));
    };
    match install_live(code, release, &progress) {
        Ok(done) => {
            let mut value = serde_json::to_value(&done).unwrap_or_default();
            value["stage"] = "done".into();
            write(value);
            0
        }
        Err(e) => {
            write(serde_json::json!({ "stage": "error", "message": e }));
            1
        }
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ─── Updates ────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct UpdateInfo {
    pub slug: String,
    pub name: String,
    pub installed_version: String,
    pub latest_version: String,
    pub latest_release_id: String,
    pub channel: String,
    pub changelog: Option<String>,
    /// Set when nothing newer is out but the installed release is missing
    /// files (`map_gaps`): the update is the same release downloaded again,
    /// and this says why.
    pub repair: Option<String>,
}

/// What the hub has that is newer than what is installed, and the installed
/// maps whose files are missing, offered as the same release again.
///
/// One request per installed mod keeps the answer honest — the hub decides
/// what "newest" means for a mod, not a cached listing — so they go out
/// [`HUB_CHECKS_AT_ONCE`] at a time rather than one after another.
pub fn check_updates() -> Result<Vec<UpdateInfo>, String> {
    // One unreachable or deleted mod must not hide every other update; it
    // is skipped and the rest reported.
    Ok(check_each(&load_state().installed, |inst| {
        check_update_one(inst).ok().flatten()
    }))
}

/// How many hub mods are asked about at once: a request or two each, so a
/// few in flight keep a long map list quick without hammering the hub.
pub(crate) const HUB_CHECKS_AT_ONCE: usize = 4;

/// `check` over every mod, [`HUB_CHECKS_AT_ONCE`] at a time. The answers come
/// back in the order of `mods`, whichever finished first.
fn check_each<T: Send>(
    mods: &[InstalledHubMod],
    check: impl Fn(&InstalledHubMod) -> Option<T> + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let mut found: Vec<(usize, T)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..HUB_CHECKS_AT_ONCE.min(mods.len()))
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(inst) = mods.get(i) else {
                            break;
                        };
                        if let Some(answer) = check(inst) {
                            out.push((i, answer));
                        }
                    }
                    out
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, answer)| answer).collect()
}

/// Every installed hub mod, as the state file records it.
pub fn installed_mods() -> Vec<InstalledHubMod> {
    load_state().installed
}

/// One installed mod against the hub: a newer release, the same release
/// again for a map missing files, or None when it is current.
pub fn check_update_one(inst: &InstalledHubMod) -> Result<Option<UpdateInfo>, String> {
    // A release this launcher cannot install is not offered as an update.
    let releases = usable(&fetch_releases(&inst.slug)?);
    let Some(latest) = newest_release(&releases) else {
        return Ok(None);
    };
    if is_newer(&latest.version, &inst.version) {
        let detail = get_json(&format!("{}/releases/{}", hub_api(), latest.id)).ok();
        return Ok(Some(UpdateInfo {
            slug: inst.slug.clone(),
            name: inst.name.clone(),
            installed_version: inst.version.clone(),
            latest_version: latest.version.clone(),
            latest_release_id: latest.id.clone(),
            channel: latest.channel.clone(),
            changelog: detail
                .as_ref()
                .and_then(|d| d["changelog_md"].as_str())
                .map(str::to_string),
            repair: None,
        }));
    }
    let gaps = map_gaps(inst);
    if gaps.is_empty() {
        return Ok(None);
    }
    // The release that is installed, or one of the same version the hub
    // lists in its place; never an older one.
    let Some(again) = releases
        .iter()
        .find(|r| r.id == inst.release_id)
        .or_else(|| (latest.version == inst.version).then_some(latest))
    else {
        return Ok(None);
    };
    Ok(Some(UpdateInfo {
        slug: inst.slug.clone(),
        name: inst.name.clone(),
        installed_version: inst.version.clone(),
        latest_version: again.version.clone(),
        latest_release_id: again.id.clone(),
        channel: again.channel.clone(),
        changelog: None,
        repair: Some(gaps_note(&gaps, &again.version)),
    }))
}

// ─── Integrity of what is on disk ───────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct VerifiedMod {
    pub slug: String,
    pub name: String,
    /// The installed release: what a repair downloads again.
    pub release_id: String,
    pub ok: bool,
    /// Cache files whose bytes no longer hash to what was installed.
    pub tampered: Vec<String>,
    pub missing: Vec<String>,
    pub signature_verified: bool,
}

/// Re-hash every cached container against what was recorded at install.
///
/// The download check proves the bytes were right when they arrived; this
/// proves they still are. Anything that edits the cache afterwards — a
/// half-finished write, a disk fault, another program — shows up here
/// rather than as a game that crashes for no visible reason.
pub fn verify_installed() -> Vec<VerifiedMod> {
    load_state().installed.iter().map(verify_one).collect()
}

/// One installed mod's cache against the hashes recorded at install: every
/// byte read. Files that pass get fresh stamps, so the launch check's quick
/// pass (`verify_quick`) starts from what this proved.
pub fn verify_one(inst: &InstalledHubMod) -> VerifiedMod {
    let dir = cache_dir().join(&inst.release_id);
    let mut tampered = Vec::new();
    let mut missing = Vec::new();
    let mut good = Vec::new();
    for (file, expected) in &inst.container_hashes {
        match fs::read(dir.join(file)) {
            Ok(bytes) if sha256_hex(&bytes) == *expected => good.push(file.clone()),
            Ok(_) => tampered.push(file.clone()),
            Err(_) => missing.push(file.clone()),
        }
    }
    record_stamps(&inst.release_id, &good);
    verified(inst, tampered, missing)
}

fn verified(inst: &InstalledHubMod, tampered: Vec<String>, missing: Vec<String>) -> VerifiedMod {
    VerifiedMod {
        slug: inst.slug.clone(),
        name: inst.name.clone(),
        release_id: inst.release_id.clone(),
        ok: tampered.is_empty() && missing.is_empty(),
        tampered,
        missing,
        signature_verified: inst.signature_verified,
    }
}

// ─── Quick integrity: stamps ────────────────────────────────────────────
//
// Hashing every map's containers on every launch reads gigabytes, which is
// minutes on a slow disk. A file's size and modification time change when
// anything writes it, so the launch check keeps both for every cache file
// whose hash was last known good, and reads a file only when they moved —
// the way git tells changed files from untouched ones. The Library's
// Re-check still reads every byte (`verify_one`).

/// What a cache file looked like when its hash was last known good.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    size: u64,
    /// Modification time, nanoseconds since the Unix epoch.
    modified: u128,
}

/// `<release id>/<file>` → its stamp.
type Stamps = std::collections::BTreeMap<String, Stamp>;

fn stamps_path() -> PathBuf {
    config_dir().join("verify_stamps.json")
}

fn load_stamps() -> Stamps {
    fs::read_to_string(stamps_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Saved with the stamps of releases no longer installed dropped.
fn save_stamps(stamps: &mut Stamps) {
    let releases: BTreeSet<String> = load_state().installed.into_iter().map(|m| m.release_id).collect();
    stamps.retain(|key, _| key.split('/').next().is_some_and(|id| releases.contains(id)));
    if let Ok(text) = serde_json::to_string(&*stamps) {
        let tmp = stamps_path().with_extension("json.tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, stamps_path());
        }
    }
}

fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(Stamp { size: meta.len(), modified })
}

/// Stamp files of a release whose hashes were just proved (written by an
/// install, or read whole by `verify_one`).
fn record_stamps(release_id: &str, files: &[String]) {
    let dir = cache_dir().join(release_id);
    let mut stamps = load_stamps();
    for file in files {
        if let Some(stamp) = stamp_of(&dir.join(file)) {
            stamps.insert(format!("{release_id}/{file}"), stamp);
        }
    }
    save_stamps(&mut stamps);
}

/// How the quick check judged one file.
#[derive(Debug, PartialEq, Eq)]
enum Quick {
    /// Size and time as stamped: not read.
    Unchanged,
    /// Never stamped: taken as it stands and stamped now. The download was
    /// hash-checked; this only starts watching it.
    Baseline,
    /// Read because its stamp moved: still the right bytes.
    Rehashed,
    Tampered,
    Missing,
}

fn judge(path: &Path, expected: &str, stamp: Option<&Stamp>) -> (Quick, Option<Stamp>) {
    let Some(now) = stamp_of(path) else {
        return (Quick::Missing, None);
    };
    match stamp {
        Some(s) if *s == now => (Quick::Unchanged, Some(now)),
        None => (Quick::Baseline, Some(now)),
        Some(_) => match fs::read(path) {
            Ok(bytes) if sha256_hex(&bytes) == expected => (Quick::Rehashed, Some(now)),
            Ok(_) => (Quick::Tampered, None),
            Err(_) => (Quick::Missing, None),
        },
    }
}

/// The launch check's integrity pass over one installed mod: each cache
/// file stat'ed, and read only when its size or time changed since it was
/// last known good. Also returns how many files it had to read.
pub fn verify_quick(inst: &InstalledHubMod) -> (VerifiedMod, usize) {
    let dir = cache_dir().join(&inst.release_id);
    let mut stamps = load_stamps();
    let mut tampered = Vec::new();
    let mut missing = Vec::new();
    let mut read = 0;
    for (file, expected) in &inst.container_hashes {
        let key = format!("{}/{file}", inst.release_id);
        let (judged, stamp) = judge(&dir.join(file), expected, stamps.get(&key));
        match judged {
            Quick::Tampered => tampered.push(file.clone()),
            Quick::Missing => missing.push(file.clone()),
            Quick::Rehashed => read += 1,
            Quick::Unchanged | Quick::Baseline => {}
        }
        match stamp {
            Some(s) => stamps.insert(key, s),
            None => stamps.remove(&key),
        };
    }
    save_stamps(&mut stamps);
    (verified(inst, tampered, missing), read)
}

pub fn uninstall(slug: String) -> Result<HubState, String> {
    let mut state = load_state();
    let removed = state.installed.iter().find(|m| m.slug == slug).cloned();
    state.installed.retain(|m| m.slug != slug);
    for profile in &mut state.profiles {
        profile.entries.retain(|e| e.slug != slug);
    }
    for profile in &state.profiles {
        let mut check = state.clone();
        check.active = profile.name.clone();
        validate_profile_dependencies(&check)?;
    }
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    if let Some(inst) = removed {
        let _ = fs::remove_dir_all(cache_dir().join(&inst.release_id));
    }
    Ok(state)
}

pub fn get_state() -> HubState {
    load_state()
}

/// Move a mod within the active profile's load order.
pub fn set_order(slug: String, new_index: usize) -> Result<HubState, String> {
    let mut state = load_state();
    let active = state.active.clone();
    let profile = state
        .profiles
        .iter_mut()
        .find(|p| p.name == active)
        .ok_or("Active profile missing")?;
    let from = profile
        .entries
        .iter()
        .position(|e| e.slug == slug)
        .ok_or("Not in this profile")?;
    let entry = profile.entries.remove(from);
    profile
        .entries
        .insert(new_index.min(profile.entries.len()), entry);
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    Ok(state)
}

pub fn set_enabled(slug: String, enabled: bool) -> Result<HubState, String> {
    let mut state = load_state();
    let active = state.active.clone();
    let profile = state
        .profiles
        .iter_mut()
        .find(|p| p.name == active)
        .ok_or("Active profile missing")?;
    let entry = profile
        .entries
        .iter_mut()
        .find(|e| e.slug == slug)
        .ok_or("Not in this profile")?;
    entry.enabled = enabled;
    if enabled {
        if let Some(inst) = state.installed.iter().find(|m| m.slug == slug) {
            if let Some(why) = needs_newer_launcher(&inst.name, &inst.version, &inst.requires) {
                return Err(why);
            }
        }
    }
    validate_profile_dependencies(&state)?;
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    Ok(state)
}

// ─── Profiles ───────────────────────────────────────────────────────────

fn profile_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err("Profile names are 1-40 characters".into());
    }
    Ok(name)
}

pub fn profile_create(name: String, copy_active: bool) -> Result<HubState, String> {
    let name = profile_name(&name)?.to_string();
    let mut state = load_state();
    if state.profiles.iter().any(|p| p.name == name) {
        return Err("A profile with that name exists".into());
    }
    let entries = if copy_active {
        state
            .profiles
            .iter()
            .find(|p| p.name == state.active)
            .map(|p| p.entries.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    state.profiles.push(Profile {
        name: name.clone(),
        entries,
    });
    state.active = name;
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    Ok(state)
}

pub fn profile_switch(name: String) -> Result<HubState, String> {
    let mut state = load_state();
    if !state.profiles.iter().any(|p| p.name == name) {
        return Err("No such profile".into());
    }
    state.active = name;
    validate_profile_dependencies(&state)?;
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    Ok(state)
}

pub fn profile_delete(name: String) -> Result<HubState, String> {
    let mut state = load_state();
    if state.profiles.len() == 1 {
        return Err("Cannot delete the last profile".into());
    }
    state.profiles.retain(|p| p.name != name);
    if state.active == name {
        state.active = state.profiles[0].name.clone();
    }
    preflight_forge_shaders(&state, true)?;
    save_state(&state)?;
    materialize(&state)?;
    Ok(state)
}

// ─── Conflicts ──────────────────────────────────────────────────────────

/// The conflict matrix for the active profile, straight from the hub's
/// chunk-ID index (POST /conflicts/check). Order in the profile decides the
/// winner of each pair, so conflicts are information, not errors.
pub fn check_conflicts() -> Result<serde_json::Value, String> {
    let state = load_state();
    let profile = state
        .profiles
        .iter()
        .find(|p| p.name == state.active)
        .ok_or("Active profile missing")?;
    let ids: Vec<&str> = profile
        .entries
        .iter()
        .filter(|e| e.enabled)
        .filter_map(|e| {
            state
                .installed
                .iter()
                .find(|m| m.slug == e.slug)
                .map(|m| m.release_id.as_str())
        })
        .collect();
    if ids.len() < 2 {
        return Ok(serde_json::json!({ "pairs": [] }));
    }
    let resp = http()?
        .post(format!("{}/conflicts/check", hub_api()))
        .json(&serde_json::json!({ "release_ids": ids }))
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Hub returned {}", resp.status()));
    }
    resp.json().map_err(|e| e.to_string())
}

// ─── Identity: pairing this launcher with a hub account ─────────────────
//
// The launcher has no browser session and will never ask for a Discord
// password. It pairs the way a TV app does: ask the hub for a handshake,
// show the short code, let the user approve it at mjolnircore.com/link in a
// real browser, then collect a scoped API key on the next poll.
//
// The key is stored in the launcher's config directory and only ever leaves
// this process as an Authorization header — see `api` above. It carries
// mods:read, ratings:write, comments:write and lobbies:write, and
// looks:write and profile:write where the hub has them; it cannot publish a mod.

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HubUser {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub role: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct StoredAuth {
    key: String,
    user: HubUser,
}

fn auth_path() -> PathBuf {
    config_dir().join("hub_auth.json")
}

fn load_auth() -> Option<StoredAuth> {
    fs::read_to_string(auth_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save_auth(auth: &StoredAuth) -> Result<(), String> {
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(
        auth_path(),
        serde_json::to_string_pretty(auth).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// The pairing in flight. Held in memory, not on disk: an interrupted
/// pairing should die with the process rather than linger as a credential
/// waiting to be collected.
fn pending_device() -> &'static Mutex<Option<String>> {
    static PENDING: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(None))
}

/// Who this launcher is signed in as, without ever handing out the key.
pub fn auth_status() -> Option<HubUser> {
    load_auth().map(|a| a.user)
}

/// The paired key, for the crash report upload (crash.rs), which makes its
/// own requests: `api` sends JSON, and a report is a zip. Still never handed
/// to the webview.
pub(crate) fn auth_key() -> Option<String> {
    load_auth().map(|a| a.key)
}

/// Only share a recording under the account shown in the review dialog.
pub(crate) fn replay_key(account: &str) -> Option<String> {
    load_auth().filter(|a| a.user.id == account).map(|a| a.key)
}

/// Begin pairing: returns the code to show and the page to open.
pub fn auth_start() -> Result<serde_json::Value, String> {
    let resp = http()?
        .post(format!("{}/auth/device/start", hub_api()))
        .json(&serde_json::json!({ "client_name": "MJOLNIR Launcher" }))
        .send()
        .map_err(|e| format!("Cannot reach the hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Hub returned {}", resp.status()));
    }
    let body: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    let device_code = body["device_code"]
        .as_str()
        .ok_or("Hub did not return a device code")?
        .to_string();
    *pending_device().lock().map_err(|e| e.to_string())? = Some(device_code);

    let user_code = body["user_code"].as_str().unwrap_or_default();
    Ok(serde_json::json!({
        "user_code": user_code,
        // Prefilled so approving is a click, not a transcription.
        "verification_url": format!(
            "{}?code={}",
            body["verification_url"].as_str().unwrap_or("https://mjolnircore.com/link"),
            urlencode(user_code),
        ),
        "interval": body["interval"].as_u64().unwrap_or(3),
        "expires_in": body["expires_in"].as_u64().unwrap_or(600),
    }))
}

/// Poll the pairing started by `auth_start`. On approval the key is stored
/// and the signed-in user returned; the webview never sees the key.
pub fn auth_poll() -> Result<serde_json::Value, String> {
    let device_code = pending_device()
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("No pairing in progress")?;

    let resp = http()?
        .post(format!("{}/auth/device/token", hub_api()))
        .json(&serde_json::json!({ "device_code": device_code }))
        .send()
        .map_err(|e| format!("Cannot reach the hub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Hub returned {}", resp.status()));
    }
    let body: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    let status = body["status"].as_str().unwrap_or("pending").to_string();

    if status == "approved" {
        let key = body["key"]
            .as_str()
            .ok_or("Approved, but the hub sent no key. Start pairing again.")?
            .to_string();
        let user: HubUser =
            serde_json::from_value(body["user"].clone()).map_err(|e| e.to_string())?;
        save_auth(&StoredAuth {
            key,
            user: user.clone(),
        })?;
        *pending_device().lock().map_err(|e| e.to_string())? = None;
        return Ok(serde_json::json!({ "status": status, "user": user }));
    }
    if status == "denied" || status == "expired" {
        *pending_device().lock().map_err(|e| e.to_string())? = None;
    }
    Ok(serde_json::json!({ "status": status }))
}

/// Re-read who the paired key belongs to (GET /auth/me) and rewrite the
/// cached user in hub_auth.json, so the name and avatar follow the hub after
/// a "Refresh from Discord" on the website. None when signed out, or when
/// the hub could not be asked (the cached user stays as it was).
pub fn refresh_user() -> Option<HubUser> {
    let mut auth = load_auth()?;
    let resp = http()
        .ok()?
        .get(format!("{}/auth/me", hub_api()))
        .bearer_auth(&auth.key)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let user: HubUser = resp.json().ok()?;
    if user.id != auth.user.id {
        // Not the account this key was paired for: leave the cache alone.
        return None;
    }
    let changed = user.display_name != auth.user.display_name
        || user.avatar_url != auth.user.avatar_url
        || user.username != auth.user.username
        || user.role != auth.user.role;
    if changed {
        auth.user = user.clone();
        let _ = save_auth(&auth);
    }
    Some(user)
}

/// Forget the paired key locally. The key itself stays valid until it is
/// revoked at mjolnircore.com/account/keys — this launcher cannot revoke it,
/// because a credential that can revoke credentials is a bigger credential.
pub fn sign_out() -> Result<(), String> {
    let _ = fs::remove_file(auth_path());
    *pending_device().lock().map_err(|e| e.to_string())? = None;
    Ok(())
}

/// What the game needs a paired key to carry: MJOLNIRLobby lists a public
/// game with it (docs/multiplayer_servers.md). A key without one of these
/// works for the launcher but fails in game, so it counts as needing a new
/// sign-in.
const REQUIRED_SCOPES: &[&str] = &["lobbies:write"];

/// Scopes only one feature needs: sharing a look from the Armory
/// (docs/armory.md). A key without one is still a good sign-in, so the state
/// stays "ok" and `missing_scopes` names it for the page to explain.
const FEATURE_SCOPES: &[&str] = &["looks:write"];

/// Which of `wanted` the key in an /account/me reply does not carry. A hub
/// from before that reply had scopes sends none: trust the key.
fn missing_scopes(me: &serde_json::Value, wanted: &[&str]) -> Vec<String> {
    let Some(scopes) = me["scopes"].as_array() else {
        return vec![];
    };
    wanted
        .iter()
        .filter(|s| !scopes.iter().any(|v| v.as_str() == Some(s)))
        .map(|s| s.to_string())
        .collect()
}

/// Whether the stored sign-in still works, asked at startup and after each
/// sign-in. The page decides whether `expires_at` is close enough to mention.
#[derive(Debug, Serialize, Clone)]
pub struct HubSession {
    /// "signed_out", "ok", "expired", "missing_scope", "offline".
    pub state: &'static str,
    pub user: Option<HubUser>,
    pub expires_at: Option<String>,
    /// Set with "missing_scope" (`REQUIRED_SCOPES`), and with "ok" for what
    /// only one feature needs (`FEATURE_SCOPES`).
    pub missing_scopes: Vec<String>,
}

/// Checks the stored key against the hub. "expired" covers revoked and
/// expired keys alike: the hub answers 401 to both. "offline" means the check
/// could not be made, which is no reason to ask anyone to sign in.
pub fn session_check() -> HubSession {
    let Some(auth) = load_auth() else {
        return HubSession { state: "signed_out", user: None, expires_at: None, missing_scopes: vec![] };
    };
    let session = |state, expires_at, missing_scopes| HubSession {
        state,
        user: Some(auth.user.clone()),
        expires_at,
        missing_scopes,
    };
    let client = match reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(_) => return session("offline", None, vec![]),
    };
    let resp = match client.get(format!("{}/account/me", hub_api())).bearer_auth(&auth.key).send() {
        Ok(r) => r,
        Err(_) => return session("offline", None, vec![]),
    };
    match resp.status().as_u16() {
        200 => {}
        401 => return session("expired", None, vec![]),
        _ => return session("offline", None, vec![]),
    }
    let me: serde_json::Value = resp.json().unwrap_or(serde_json::Value::Null);
    let expires_at = me["expires_at"].as_str().map(str::to_string);
    let missing = missing_scopes(&me, REQUIRED_SCOPES);
    if !missing.is_empty() {
        return session("missing_scope", expires_at, missing);
    }
    // The key works: bring the cached name and avatar up to date while here.
    let user = refresh_user().or_else(|| Some(auth.user.clone()));
    HubSession { state: "ok", user, expires_at, missing_scopes: missing_scopes(&me, FEATURE_SCOPES) }
}

// ─── Signed code mods ───────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CodeModEntry {
    pub id: String,
    pub file: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    /// Per-mod fields; defaulted so a launcher can read older manifests.
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub category: String,
    /// True when a working MJOLNIR install is expected to carry this mod, so
    /// setup installs it without asking. This is deliberately a flag the mod
    /// sets for itself rather than something derived from `category`: the
    /// category is a shelf label, and `tools` holds both the console enabler
    /// and the Bridge, which is an arbitrary-Lua eval channel that has no
    /// business being on a player's machine uninvited. Absent means false, so
    /// a manifest published before this field simply has no defaults.
    #[serde(default, rename = "default")]
    pub default_install: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CodeModsManifest {
    pub schema_version: u32,
    pub set_version: String,
    pub mods: Vec<CodeModEntry>,
}

/// What the bytes on disk are actually worth.
///
/// Membership in the signed set is a property of *content*, not of a folder
/// name — anyone can create `Mods/MJOLNIRFlyCam`. So the launcher records a
/// digest of the tree it extracted and re-computes it on every status call.
#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Integrity {
    /// No directory for this mod.
    NotInstalled,
    /// On disk and byte-identical to what this launcher installed.
    Verified,
    /// On disk, but the tree no longer hashes to the recorded digest.
    Modified,
    /// On disk with no digest on record — shipped by the modpack, or
    /// installed by a launcher too old to have recorded one. Not a claim of
    /// authenticity in either direction.
    Unverified,
}

#[derive(Debug, Serialize)]
pub struct CodeModRow {
    #[serde(flatten)]
    pub entry: CodeModEntry,
    /// What this launcher last installed, when it did.
    pub installed_version: Option<String>,
    pub update_available: bool,
    pub integrity: Integrity,
}

#[derive(Debug, Serialize)]
pub struct CodeModsStatus {
    pub set_version: String,
    /// True iff manifest.json.sig verifies against the compiled-in key.
    pub signature_verified: bool,
    pub mods: Vec<CodeModRow>,
}

/// id → what this launcher installed, kept in the config dir. A mod
/// directory that exists without a record (shipped by the old monolithic
/// modpack) counts as installed at an unknown version.
fn installed_versions_path() -> PathBuf {
    config_dir().join("code_mods_installed.json")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstallRecord {
    pub version: String,
    /// Digest of the mod's file tree as it stood immediately after install.
    /// Empty for records written before content verification existed.
    #[serde(default)]
    pub tree_sha256: String,
    /// Each file the release shipped (path below the mod folder) and its
    /// SHA-256, as installed. The tree digest also covers files a mod writes
    /// into its own folder while the game runs (MJOLNIRBlamConsole's
    /// `native/status.txt`), so it stops matching after one game; this
    /// tells an edited mod from a used one (`code_mods_verify`). Empty for
    /// records written before launcher 0.17.0.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shipped: std::collections::BTreeMap<String, String>,
}

/// Records used to be a bare version string. Read both shapes so upgrading
/// the launcher does not silently forget what is installed.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawRecord {
    Legacy(String),
    Full(InstallRecord),
}

impl From<RawRecord> for InstallRecord {
    fn from(raw: RawRecord) -> Self {
        match raw {
            RawRecord::Legacy(version) => InstallRecord {
                version,
                ..InstallRecord::default()
            },
            RawRecord::Full(rec) => rec,
        }
    }
}

pub(crate) fn load_installed_versions() -> std::collections::HashMap<String, InstallRecord> {
    fs::read_to_string(installed_versions_path())
        .ok()
        .and_then(|s| serde_json::from_str::<std::collections::HashMap<String, RawRecord>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(k, v)| (k, v.into()))
        .collect()
}

/// `shipped`: the release's files, when known; None keeps what the record
/// already holds for the same version.
fn save_installed_version(
    id: &str,
    version: &str,
    tree_sha256: &str,
    shipped: Option<std::collections::BTreeMap<String, String>>,
) -> Result<(), String> {
    let mut map = load_installed_versions();
    let shipped = shipped.unwrap_or_else(|| {
        map.get(id)
            .filter(|r| r.version == version)
            .map(|r| r.shipped.clone())
            .unwrap_or_default()
    });
    map.insert(
        id.to_string(),
        InstallRecord {
            version: version.to_string(),
            tree_sha256: tree_sha256.to_string(),
            shipped,
        },
    );
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(
        installed_versions_path(),
        serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// Fold a sorted (relative path, content hash) list into one digest.
///
/// Shared by the on-disk walk and the zip read so the two are guaranteed to
/// agree — if they drifted, every mod would read as modified.
fn fold_tree(mut files: Vec<(String, String)>) -> String {
    files.sort();
    let mut hasher = Sha256::new();
    for (rel, hash) in &files {
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        hasher.update(hash.as_bytes());
        hasher.update([b'\n']);
    }
    hex::encode(hasher.finalize())
}

/// The digest a mod's directory *should* have, read from the signed set's own
/// artifact rather than from anything this launcher wrote down.
///
/// This is what makes the badge a statement about content. A launcher that
/// only trusts its own install record cannot say anything about a mod it did
/// not install — including every mod installed by a version of itself that
/// predates digests — even when the bytes are provably the signed ones.
fn expected_tree_digest(entry: &CodeModEntry) -> Result<String, String> {
    let mut resp = http()?.get(&entry.url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: {}", resp.status()));
    }
    let mut bytes = Vec::new();
    resp.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    // The manifest is signed, so its hash is authoritative. A zip that does
    // not match it cannot be used to judge anything.
    let actual = sha256_hex(&bytes);
    if actual != entry.sha256 {
        return Err(format!(
            "Hash mismatch: manifest says {}, download is {actual}",
            entry.sha256
        ));
    }

    zip_tree_digest(&bytes, &entry.id)
}

/// The same digest as `tree_digest`, computed over a release zip instead of a
/// directory. It must select and name exactly the files `code_mods_install`
/// would extract, or the two would disagree and every mod would read as
/// modified.
fn zip_tree_digest(bytes: &[u8], id: &str) -> Result<String, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let prefix = format!("{id}/");
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().to_string();
        if name.contains("..") {
            continue;
        }
        // Mirror what install extracts: only the mod's own subtree, and the
        // path recorded relative to the mod root.
        let Some(rel) = name.strip_prefix(&prefix) else {
            continue;
        };
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|e| e.to_string())?;
        files.push((rel.to_string(), sha256_hex(&data)));
    }
    Ok(fold_tree(files))
}

/// A digest over a mod's whole directory: every file's path *and* content,
/// in a fixed order, so neither renaming, adding nor editing a file can slip
/// past. Paths are recorded relative to the mod root with `/` separators, so
/// the digest does not change with the install location.
fn tree_digest(dir: &std::path::Path) -> Result<String, String> {
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        out: &mut Vec<(String, String)>,
    ) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                out.push((rel, sha256_hex(&bytes)));
            }
            // Symlinks are neither followed nor hashed: a link is not content,
            // and following one would let a mod dir reach outside itself.
        }
        Ok(())
    }

    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    Ok(fold_tree(files))
}

fn signing_key() -> Result<ed25519_dalek::VerifyingKey, String> {
    let b64: String = MOD_SIGNING_PUB_PEM
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();
    let der = base64_decode(b64.trim()).ok_or("Bad compiled-in public key PEM")?;
    // SPKI for Ed25519 is a fixed 12-byte header followed by the raw key.
    let raw: [u8; 32] = der
        .get(der.len().saturating_sub(32)..)
        .and_then(|s| s.try_into().ok())
        .ok_or("Compiled-in public key is not 32 bytes")?;
    ed25519_dalek::VerifyingKey::from_bytes(&raw).map_err(|e| e.to_string())
}

/// Verify a detached base64 Ed25519 signature over `bytes` against the key
/// compiled into this binary.
///
/// Shared with the runtime installer: the runtime bundle carries a DLL that
/// gets injected into the game process, so it is signed by the same key and
/// checked by the same code as the Lua mods.
pub fn verify_signature(bytes: &[u8], sig_b64: &str) -> Result<bool, String> {
    let sig_bytes = base64_decode(sig_b64.trim()).ok_or("Signature is not valid base64")?;
    let sig: [u8; 64] = sig_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "Signature is not 64 bytes")?;
    Ok(signing_key()?
        .verify_strict(bytes, &ed25519_dalek::Signature::from_bytes(&sig))
        .is_ok())
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' || c == b'\n' || c == b'\r' {
            continue;
        }
        let v = TABLE.iter().position(|&t| t == c)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// The latest signed code-mod manifest, and whether its signature verifies
/// against the compiled-in key.
fn fetch_code_mods_manifest() -> Result<(CodeModsManifest, bool), String> {
    let client = http()?;
    let manifest_bytes = client
        .get(format!("{CODE_MODS_BASE}/latest/manifest.json"))
        .send()
        .map_err(|e| e.to_string())?
        .bytes()
        .map_err(|e| e.to_string())?;
    let sig_b64 = client
        .get(format!("{CODE_MODS_BASE}/latest/manifest.json.sig"))
        .send()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;

    let verified = verify_signature(&manifest_bytes, &sig_b64)?;

    let manifest: CodeModsManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|e| format!("Bad manifest: {e}"))?;

    Ok((manifest, verified))
}

/// Fetch the latest signed manifest, verify its signature, and report which
/// mods from it are present in the game's UE4SS Mods directory.
pub fn code_mods_status() -> Result<CodeModsStatus, String> {
    let (manifest, verified) = fetch_code_mods_manifest()?;
    let mods_dir = crate::find_game_install().map(|(p, _)| crate::mods_dir(&p));
    let versions = load_installed_versions();
    let mods = manifest
        .mods
        .into_iter()
        .map(|entry| {
            let dir = mods_dir.as_ref().map(|d| d.join(&entry.id));
            let present = dir.as_ref().is_some_and(|d| d.is_dir());
            let record = versions.get(&entry.id);
            let installed_version = if present {
                Some(record.map(|r| r.version.clone()).unwrap_or_default())
            } else {
                None
            };
            let update_available = matches!(
                &installed_version,
                Some(v) if *v != entry.version
            );
            // The badge is a claim about bytes, so it is decided by bytes. A
            // directory carrying the right name but the wrong contents reads
            // as modified, not as signed.
            //
            // What the bytes are compared *against* matters as much. A
            // recorded digest is only a cache of what the signed set said, so
            // when there is no usable record the answer comes from the set
            // itself rather than defaulting to "cannot say" — otherwise every
            // mod installed before digests existed stays unverifiable forever,
            // even though its contents are provably the signed ones.
            let integrity = match (present, record) {
                (false, _) => Integrity::NotInstalled,
                (true, Some(r)) if !r.tree_sha256.is_empty() && r.version == entry.version => {
                    let dir = dir.as_ref().expect("present implies a path");
                    match tree_digest(dir) {
                        Ok(actual) if actual == r.tree_sha256 => Integrity::Verified,
                        // An unreadable tree is not a passing tree.
                        _ => Integrity::Modified,
                    }
                }
                // Out of date is not the same as tampered with, and the set
                // only publishes the current release — there is nothing
                // truthful to compare an older install against.
                (true, _) if update_available => Integrity::Unverified,
                (true, _) => {
                    let dir = dir.as_ref().expect("present implies a path");
                    match (tree_digest(dir), expected_tree_digest(&entry)) {
                        (Ok(actual), Ok(expected)) if actual == expected => {
                            // Cache it, so this costs one download per mod
                            // ever rather than one per status call.
                            let _ = save_installed_version(&entry.id, &entry.version, &actual, None);
                            Integrity::Verified
                        }
                        (Ok(_), Ok(_)) => Integrity::Modified,
                        // Could not reach the set, or could not read the
                        // directory. Neither is evidence of anything.
                        _ => Integrity::Unverified,
                    }
                }
            };
            CodeModRow {
                entry,
                installed_version,
                update_available,
                integrity,
            }
        })
        .collect();

    Ok(CodeModsStatus {
        set_version: manifest.set_version,
        signature_verified: verified,
        mods,
    })
}

/// The version a code mod's own `mod.json` gives, which is what is on disk
/// whatever installed it (this launcher, a script, a hand copy).
fn disk_version(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("mod.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value["version"].as_str().map(str::to_string)
}

/// A code mod in the game that is in the signed set: what is on disk
/// against the set's release.
#[derive(Debug, Serialize, Clone)]
pub struct CodeModOutdated {
    pub id: String,
    /// Empty when the mod says no version: it cannot be shown current.
    pub installed: String,
    pub latest: String,
    /// The set's release is newer, or the mod says no version.
    pub outdated: bool,
}

/// Every installed code mod in the signed set, and whether the set has a
/// newer release of it (`outdated`). Judged
/// from each mod's `mod.json` rather than this launcher's install record, so
/// a mod copied in by other means is judged by what it is; a newer version
/// on disk (a development build) is not out of date. Only mods that are in
/// the game count: the set's others are the Updates screen's to offer.
pub fn code_mods_outdated() -> Result<Vec<CodeModOutdated>, String> {
    let (manifest, verified) = fetch_code_mods_manifest()?;
    if !verified {
        return Err("the signed code-mod set does not verify".into());
    }
    let (install, _) = crate::find_game_install().ok_or("Game not found")?;
    let mods_dir = crate::mods_dir(&install);
    let records = load_installed_versions();
    Ok(manifest
        .mods
        .into_iter()
        .filter(|e| mods_dir.join(&e.id).is_dir())
        .map(|e| {
            let installed = disk_version(&mods_dir.join(&e.id))
                .or_else(|| records.get(&e.id).map(|r| r.version.clone()))
                .unwrap_or_default();
            CodeModOutdated {
                outdated: installed.is_empty() || is_newer(&e.version, &installed),
                id: e.id,
                installed,
                latest: e.version,
            }
        })
        .collect())
}

/// The files of `shipped` (path below `dir` → SHA-256) that are missing
/// from `dir` or hold other bytes. Files the release did not ship (state a
/// mod writes while the game runs) are not looked at.
fn shipped_changes(dir: &Path, shipped: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    shipped
        .iter()
        .filter(|(rel, sha)| fs::read(dir.join(rel)).map(|b| sha256_hex(&b) != **sha).unwrap_or(true))
        .map(|(rel, _)| rel.clone())
        .collect()
}

/// Each installed code mod that can be checked without the network, with
/// its shipped files that changed (empty when intact): mods whose record
/// lists those files (installed by launcher 0.17.0 or later) and whose
/// `mod.json` still names the recorded version (a mod updated by other means
/// has nothing on record to compare with).
pub fn code_mods_verify() -> Vec<(String, Vec<String>)> {
    let Some((install, _)) = crate::find_game_install() else {
        return Vec::new();
    };
    let mods_dir = crate::mods_dir(&install);
    let mut out: Vec<(String, Vec<String>)> = load_installed_versions()
        .into_iter()
        .filter(|(_, r)| !r.shipped.is_empty())
        .filter(|(id, r)| {
            let dir = mods_dir.join(id);
            dir.is_dir() && disk_version(&dir).is_none_or(|v| v == r.version)
        })
        .map(|(id, r)| {
            let changes = shipped_changes(&mods_dir.join(&id), &r.shipped);
            (id, changes)
        })
        .collect();
    out.sort();
    out
}

/// An unsigned set does not get to name hashes, so nothing installs from one.
fn require_signed(status: &CodeModsStatus) -> Result<(), String> {
    if status.signature_verified {
        return Ok(());
    }
    Err(
        "The mods manifest signature does not verify against this launcher's key. \
         Refusing to install anything from it."
            .into(),
    )
}

/// Where UE4SS loads Lua mods from, or why it cannot.
fn code_mods_dir() -> Result<PathBuf, String> {
    let (install, _) = crate::find_game_install().ok_or("Game not found")?;
    let dir = crate::mods_dir(&install);
    if !dir.exists() {
        return Err("UE4SS is not installed. Install the modpack first.".into());
    }
    Ok(dir)
}

/// Download one already-verified entry, unpack it, register it with UE4SS and
/// record what was written.
///
/// Kept separate from `code_mods_install` so installing several mods costs one
/// manifest fetch rather than one per mod: `code_mods_status` re-downloads and
/// re-verifies the whole set, and can pull entire zips to judge integrity, so
/// looping over the single-mod entry point would multiply all of that by N.
/// Refuse to install a `.mglo` the simulation could not decode safely. The
/// file loader runs the simulation's unbounded variant decoder, so a crafted
/// variant in distributed content would overrun it; it is validated here
/// against the simulation's own grammar and store bounds before it ever reaches
/// disk (docs/re/variant_network_safety.md).
/// Refuse a `.bnk` that isn't one of ours: it must be where a bank goes, be a
/// bank, and not be a bank the game ships. The archive never carries a `.pak`:
/// the launcher builds that, so a bank can land nowhere but the game's bank folder.
fn check_bank(path: &str, data: &[u8]) -> Result<(), String> {
    let is = |ext: &str| std::path::Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if is("pak") {
        return Err(format!("Refusing to install: {path}; an archive never carries a .pak"));
    }
    if !is("bnk") {
        return Ok(());
    }
    let (_, id) = ue_iostore::bank::member(path)
        .ok_or_else(|| format!("Refusing to install: {path} is not where a bank goes"))?;
    ue_iostore::bank::check(id, data).map_err(|e| format!("Refusing to install {path}: {e}"))
}

/// Every bank has to belong to a container in the same archive, or it would be
/// left out of every `.pak` and its vehicle silent.
fn check_bank_containers(members: &[(String, Vec<u8>)]) -> Result<(), String> {
    let (mut banks, mut bytes) = (0, 0);
    for (path, data) in members {
        let Some((container, _)) = ue_iostore::bank::member(path) else {
            continue;
        };
        banks += 1;
        bytes += data.len();
        let utoc = format!("content/{container}.utoc");
        if !members.iter().any(|(p, _)| *p == utoc) {
            return Err(format!("Refusing to install: {path} has no container {container}"));
        }
    }
    if banks > ue_iostore::bank::MAX_BANKS {
        return Err(format!("Refusing to install: {banks} banks; the cap is {}", ue_iostore::bank::MAX_BANKS));
    }
    if bytes > ue_iostore::bank::MAX_ALL_BANKS_BYTES {
        return Err(format!("Refusing to install: {bytes} bytes of banks; the cap is {}", ue_iostore::bank::MAX_ALL_BANKS_BYTES));
    }
    Ok(())
}

fn check_mglo(path: &str, data: &[u8]) -> Result<(), String> {
    let is_mglo = std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mglo"));
    if is_mglo {
        blam_megalo::Variant::validate(data)
            .map_err(|e| format!("Refusing to install: {path} is not a safe variant: {e}"))?;
    }
    Ok(())
}

/// Write a mod's zip under `mods_dir`, returning each shipped file's hash. The
/// zip roots at "<ModName>/…" and only that subtree is taken. Every member is
/// read and checked before the first is written, so a refusal leaves the
/// installed mod as it was.
fn extract_mod(
    bytes: Vec<u8>,
    id: &str,
    mods_dir: &Path,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut members: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_string();
        if !name.starts_with(&format!("{id}/")) || name.contains("..") {
            continue;
        }
        if file.is_dir() {
            members.push((name, None));
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|e| e.to_string())?;
        check_mglo(&name, &data)?;
        members.push((name, Some(data)));
    }

    let mut shipped = std::collections::BTreeMap::new();
    for (name, data) in members {
        let dest = mods_dir.join(&name);
        let Some(data) = data else {
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            continue;
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&dest, &data).map_err(|e| e.to_string())?;
        shipped.insert(name[id.len() + 1..].to_string(), sha256_hex(&data));
        crate::transfer::wrote(data.len() as u64);
    }
    Ok(shipped)
}

fn install_entry(entry: &CodeModEntry, mods_dir: &Path) -> Result<(), String> {
    let id = &entry.id;
    let resp = http()?.get(&entry.url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: {}", resp.status()));
    }
    let total = resp.content_length();
    let bytes = crate::transfer::read_body(resp, total, |_| {}).map_err(|e| e.to_string())?;
    let actual = sha256_hex(&bytes);
    if actual != entry.sha256 {
        return Err(format!(
            "Hash mismatch: manifest says {}, download is {actual}. Refusing to install.",
            entry.sha256
        ));
    }

    let shipped = extract_mod(bytes, id, mods_dir)?;

    // Register with UE4SS if mods.txt does not know it yet.
    let mods_txt = mods_dir.join("mods.txt");
    let content = fs::read_to_string(&mods_txt).unwrap_or_default();
    let known = content
        .lines()
        .any(|l| l.split(':').next().is_some_and(|n| n.trim() == id.as_str()));
    if !known {
        let mut updated = content;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(&format!("{id} : 1\n"));
        fs::write(&mods_txt, updated).map_err(|e| e.to_string())?;
    }

    // Remember what shipped, so the next status can tell "installed" from
    // "installed but the set moved on" — and hash the tree as extracted, so
    // it can also tell "installed" from "installed, then edited". The digest
    // covers the directory rather than the zip, which means leftovers from
    // an earlier modpack are part of what gets verified.
    let tree = tree_digest(&mods_dir.join(id))?;
    save_installed_version(id, &entry.version, &tree, Some(shipped))?;
    Ok(())
}

/// Install one mod from the signed set.
pub fn code_mods_install(id: String) -> Result<(), String> {
    let status = code_mods_status()?;
    require_signed(&status)?;
    let entry = status
        .mods
        .iter()
        .map(|m| &m.entry)
        .find(|m| m.id == id)
        .ok_or_else(|| format!("{id} is not in the signed set"))?;
    install_entry(entry, &code_mods_dir()?)
}

/// Install every mod the set marks as a default, skipping any already on disk.
/// Returns the ids it installed, newly-installed only.
///
/// Setup used to leave a fresh install with no MJOLNIR mods at all, while the
/// setup panel listed five of them as though they had shipped — UE4SS arrived
/// as a loader with nothing to load. This closes that gap, and it installs
/// only what the set marks rather than everything CI publishes: the diagnostic
/// and experimental mods, and the Bridge in particular, stay opt-in.
///
/// Not idempotent by accident but by intent — an already-present mod is left
/// exactly as it is, including one the player has since disabled in mods.txt.
pub fn code_mods_install_defaults() -> Result<Vec<String>, String> {
    let status = code_mods_status()?;
    require_signed(&status)?;
    let mods_dir = code_mods_dir()?;

    let mut installed = Vec::new();
    for row in &status.mods {
        if !row.entry.default_install || row.integrity != Integrity::NotInstalled {
            continue;
        }
        install_entry(&row.entry, &mods_dir)?;
        installed.push(row.entry.id.clone());
    }
    Ok(installed)
}

/// Make sure these code mods are installed, current and switched on: what a
/// map needs before it can start. A mod missing from disk is installed; one
/// the launcher installed and nobody edited is brought up to date (a map
/// built today may need today's loader); one the player edited is left as
/// it is. Switching on adds the mod's `mods.txt` line if it has lost one.
/// Returns the ids it installed, updated or switched on.
fn ensure_code_mods(ids: &[&str]) -> Result<Vec<String>, String> {
    let status = code_mods_status()?;
    require_signed(&status)?;
    let mods_dir = code_mods_dir()?;
    let mut changed = Vec::new();
    for id in ids {
        let row = status
            .mods
            .iter()
            .find(|r| r.entry.id == *id)
            .ok_or_else(|| format!("{id} is not in the signed set yet"))?;
        let stale = row.update_available && row.integrity == Integrity::Verified;
        if row.integrity == Integrity::NotInstalled || stale {
            install_entry(&row.entry, &mods_dir)?;
            changed.push(id.to_string());
        }
        if crate::set_mod_enabled(&mods_dir, id, true)? && !changed.iter().any(|c| c == id) {
            changed.push(id.to_string());
        }
    }
    Ok(changed)
}

// ─── Multiplayer: everything in one go ──────────────────────────────────

#[derive(Debug, Serialize)]
pub struct MultiplayerInstall {
    /// Maps installed or updated by this run, by title.
    pub installed: Vec<String>,
    /// Maps already current.
    pub current: Vec<String>,
    /// Maps that failed, with why. The rest still install.
    pub failed: Vec<String>,
    pub state: HubState,
}

/// Which game an official map comes from: the hub's `game` field on a map
/// listing, and its `game=` filter on `GET /maps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapGame {
    Halo1,
    Halo2,
}

impl MapGame {
    fn param(self) -> &'static str {
        match self {
            MapGame::Halo1 => "halo1",
            MapGame::Halo2 => "halo2",
        }
    }

    /// Whether a listing is this game's. A listing without `game` predates
    /// the field and is a CE map. Checked here as well as asked of the hub,
    /// so a hub that ignores `game=` cannot put Halo 2 maps in the CE run.
    fn lists(self, map: &serde_json::Value) -> bool {
        match map["game"].as_str() {
            None => self == MapGame::Halo1,
            Some(game) => game == self.param(),
        }
    }
}

/// Install every official CE map (the classic set) with what they need: the
/// CE runtime pack, the multiplayer code mods, the registration. Maps already
/// at their newest release are skipped, so running it again is an update.
/// `progress` hears each step and how far along the run is (0 to 1).
pub fn install_multiplayer(progress: &dyn Fn(&str, f32)) -> Result<MultiplayerInstall, String> {
    install_official_maps(MapGame::Halo1, progress)
}

/// The optional Halo 2 pack: every official Halo 2 map, the same way
/// `install_multiplayer` installs the CE ones.
pub fn install_halo2_maps(progress: &dyn Fn(&str, f32)) -> Result<MultiplayerInstall, String> {
    install_official_maps(MapGame::Halo2, progress)
}

fn install_official_maps(
    game: MapGame,
    progress: &dyn Fn(&str, f32),
) -> Result<MultiplayerInstall, String> {
    progress("Checking the multiplayer mods", 0.0);
    ensure_code_mods(MAP_CODE_MODS)?;

    let url = format!("{}/maps?official=1&game={}", hub_api(), game.param());
    let listing = get_json(&url)?;
    let maps: Vec<serde_json::Value> = listing["maps"]
        .as_array()
        .map(|maps| maps.iter().filter(|m| game.lists(m)).cloned().collect())
        .unwrap_or_default();
    if maps.is_empty() {
        return Err(match game {
            MapGame::Halo1 => "The hub lists no official maps yet.".into(),
            MapGame::Halo2 => "The hub lists no official Halo 2 maps yet.".into(),
        });
    }

    let mut result = MultiplayerInstall {
        installed: Vec::new(),
        current: Vec::new(),
        failed: Vec::new(),
        state: HubState::default(),
    };
    // Maps whose Paks copy is gone but whose cache is whole: the
    // `materialize` below restores them, and they count as installed.
    let restored = match (mounts(&load_state()), paks_dir()) {
        (Ok(mounts), Ok(paks)) => paks_gaps(&mounts, &paks),
        _ => BTreeSet::new(),
    };
    let mut restoring = Vec::new();
    let total = maps.len() as f32;
    for (i, map) in maps.iter().enumerate() {
        let title = map["title"].as_str().unwrap_or("?").to_string();
        let (Some(slug), Some(release)) = (map["slug"].as_str(), map["release"]["id"].as_str())
        else {
            result.failed.push(format!("{title}: no published release"));
            continue;
        };
        // Current means "not older than the listing", the test the Updates tab
        // uses (`check_updates`), so a map it just updated is not fetched
        // again here under a different release id of the same version.
        let version = map["release"]["version"].as_str().unwrap_or("");
        let have = load_state().installed.iter().any(|m| {
            m.slug == slug
                && (m.release_id == release || !is_newer(version, &m.version))
                && cache_complete(m)
        });
        if have {
            if restored.contains(slug) {
                restoring.push(title);
            } else {
                result.current.push(title);
            }
            continue;
        }
        progress(&format!("Installing {title}"), i as f32 / (total + 1.0));
        match install_one(slug, Some(release.to_string()), 0) {
            Ok(()) => result.installed.push(title),
            Err(e) => result.failed.push(format!("{title}: {e}")),
        }
    }

    progress("Registering the maps with the game", total / (total + 1.0));
    let state = load_state();
    // A map that was installed before but switched off in this profile is
    // what the player chose; only maps not in the profile at all are added.
    materialize(&state)?;
    result.installed.extend(restoring);
    result.state = state;
    progress("Done", 1.0);
    Ok(result)
}

// ─── Joining a listed game from a link ──────────────────────────────────

/// The pack every converted map mounts its shared content from
/// (`RUNTIME_SLUG` in crates/blam-cli/src/map.rs).
const RUNTIME_SLUG: &str = "mjolnir-ce-runtime";

/// Whether this PC can join a multiplayer game, judged from what is on disk
/// (no network: a link's click should not wait on the signed set): the code
/// mods a map plays through present and switched on in `mods.txt`, and the
/// CE runtime pack installed, whole in the cache, and on in the active
/// profile. The map itself is not needed: the game downloads the host's
/// (DOWNLOAD AND JOIN). Returns MJOLNIRLobby's folder, or what is missing.
pub fn multiplayer_ready() -> Result<PathBuf, String> {
    let (install, _) = crate::find_game_install().ok_or("The game was not found.")?;
    let mods_dir = crate::mods_dir(&install);
    multiplayer::check(&mods_dir)?;
    Ok(mods_dir.join("MJOLNIRLobby"))
}

/// What MJOLNIRLobby reads from `native\pending_join.txt`: key=value lines,
/// the lobby's hub id and when the link was clicked (unix seconds). The game
/// drops one older than ten minutes.
fn pending_join_text(lobby: &str, at: u64) -> String {
    format!("lobby={lobby}\nat={at}\n")
}

/// Leave a request for the game to pick up, in MJOLNIRLobby's `native`
/// folder beside `auto_state.txt`. Written whole or not at all (a temporary
/// file renamed over it), since the game polls for it.
fn write_pending(lobby_dir: &Path, name: &str, text: &str) -> Result<(), String> {
    let native = lobby_dir.join("native");
    fs::create_dir_all(&native).map_err(|e| format!("{}: {e}", native.display()))?;
    let target = native.join(name);
    let tmp = native.join(format!("{name}.tmp"));
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, &target).map_err(|e| format!("{}: {e}", target.display()))
}

/// Leave a join for MJOLNIRLobby to pick up at the main menu.
pub fn write_pending_join(lobby_dir: &Path, lobby: &str) -> Result<(), String> {
    write_pending(lobby_dir, "pending_join.txt", &pending_join_text(lobby, now_unix()))
}

// ─── Opening a shared look from a link ──────────────────────────────────

/// The mod whose editor opens a shared look (docs/armory.md).
const ARMORY_MOD: &str = "MJOLNIRArmory";

/// Whether this PC can open a shared look: what multiplayer needs (the
/// editor's screen is in the CE runtime pack and its hub calls go through
/// MJOLNIRLobby), and the Armory. Judged from disk, as `multiplayer_ready`.
/// Returns MJOLNIRLobby's folder, or what is missing.
pub fn look_ready() -> Result<PathBuf, String> {
    let lobby_dir = multiplayer_ready()?;
    let (install, _) = crate::find_game_install().ok_or("The game was not found.")?;
    multiplayer::check_mod(&crate::mods_dir(&install), ARMORY_MOD)?;
    Ok(lobby_dir)
}

/// Install or switch on what `look_ready` found missing, from the signed set.
pub fn prepare_look() -> Result<(), String> {
    multiplayer::repair_with(ARMORY_MOD)
}

/// What the game reads from `native\pending_look.txt`: key=value lines as in
/// `pending_join.txt`, the look's share code and when the link was clicked
/// (unix seconds).
fn pending_look_text(code: &str, at: u64) -> String {
    format!("look={code}\nat={at}\n")
}

/// Leave a shared look for the game to preview, beside `pending_join.txt`.
pub fn write_pending_look(lobby_dir: &Path, code: &str) -> Result<(), String> {
    write_pending(lobby_dir, "pending_look.txt", &pending_look_text(code, now_unix()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_name_limit_counts_unicode_characters() {
        for character in ["a", "ñ", "🎮"] {
            let name = character.repeat(40);
            assert_eq!(profile_name(&format!("  {name}  ")).unwrap(), name);
            assert!(profile_name(&character.repeat(41)).is_err());
        }
        assert!(profile_name("  ").is_err());
    }

    fn mod_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut buf = Vec::new();
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        for (name, data) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
        buf
    }

    /// A variant refused late in the zip must not leave the files before it
    /// overwritten: the mod would be half updated and its version unsaved.
    #[test]
    fn a_refused_variant_writes_nothing_of_the_mod() {
        let root = std::env::temp_dir().join(format!("mjolnir-refused-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let main = root.join("MJOLNIRLevelLoader/Scripts/main.lua");
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        fs::write(&main, "old").unwrap();

        let bytes = mod_zip(&[
            ("MJOLNIRLevelLoader/Scripts/main.lua", b"new"),
            ("MJOLNIRLevelLoader/variants/bad.mglo", b"not a variant"),
        ]);
        let err = extract_mod(bytes, "MJOLNIRLevelLoader", &root).unwrap_err();
        assert!(err.contains("not a safe variant"), "{err}");
        assert_eq!(fs::read_to_string(&main).unwrap(), "old");
        assert!(!root.join("MJOLNIRLevelLoader/variants").exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// The validator built into this launcher takes script traits, the reason
    /// a launcher release must lead a mods release that ships them.
    #[test]
    fn a_variant_with_script_traits_installs() {
        let root = std::env::temp_dir().join(format!("mjolnir-traits-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let variant = blam_megalo::Variant::stalker(10).write().unwrap();
        let bytes = mod_zip(&[("MJOLNIRLevelLoader/variants/stalker.mglo", &variant)]);
        let shipped = extract_mod(bytes, "MJOLNIRLevelLoader", &root).unwrap();
        assert!(shipped.contains_key("variants/stalker.mglo"));
        assert_eq!(
            fs::read(root.join("MJOLNIRLevelLoader/variants/stalker.mglo")).unwrap(),
            variant
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_quick_check_reads_a_file_only_when_its_stamp_moved() {
        let dir = std::env::temp_dir().join("mjolnir-quick-verify");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.ucas");
        fs::write(&file, b"good").unwrap();
        let good = sha256_hex(b"good");

        // First sight: taken as it stands, and stamped.
        let (q, stamp) = judge(&file, &good, None);
        assert_eq!(q, Quick::Baseline);
        let stamp = stamp.unwrap();
        // Untouched: not read, even against a wrong hash (proof it is not read).
        assert_eq!(judge(&file, "not-the-hash", Some(&stamp)).0, Quick::Unchanged);

        // Written again with the same bytes: read, and still good.
        let moved = Stamp { modified: stamp.modified - 1, ..stamp.clone() };
        assert_eq!(judge(&file, &good, Some(&moved)).0, Quick::Rehashed);
        // Other bytes behind a moved stamp: caught.
        fs::write(&file, b"evil").unwrap();
        let (q, cleared) = judge(&file, &good, Some(&moved));
        assert_eq!(q, Quick::Tampered);
        assert!(cleared.is_none(), "a bad file keeps no stamp, so it is read again next time");
        // Gone.
        fs::remove_file(&file).unwrap();
        assert_eq!(judge(&file, &good, Some(&stamp)).0, Quick::Missing);
    }

    #[test]
    fn a_mods_own_state_files_are_not_changes_but_edits_are() {
        let dir = std::env::temp_dir().join("mjolnir-shipped-changes");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Scripts")).unwrap();
        fs::create_dir_all(dir.join("native")).unwrap();
        fs::write(dir.join("Scripts/main.lua"), b"print(1)").unwrap();
        let shipped: std::collections::BTreeMap<String, String> =
            [("Scripts/main.lua".to_string(), sha256_hex(b"print(1)"))].into();
        // What the game writes while it runs.
        fs::write(dir.join("native/status.txt"), b"ok").unwrap();
        assert!(shipped_changes(&dir, &shipped).is_empty());
        fs::write(dir.join("Scripts/main.lua"), b"print(2)").unwrap();
        assert_eq!(shipped_changes(&dir, &shipped), ["Scripts/main.lua"]);
        fs::remove_file(dir.join("Scripts/main.lua")).unwrap();
        assert_eq!(shipped_changes(&dir, &shipped), ["Scripts/main.lua"]);
    }

    #[test]
    fn a_pending_join_is_written_whole_where_the_lobby_reads_it() {
        let root = std::env::temp_dir().join(format!("mjolnir-join-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // A join from an earlier click is replaced, not appended to.
        fs::create_dir_all(root.join("native")).expect("scratch tree");
        fs::write(root.join("native/pending_join.txt"), "lobby=old\nat=1\n").expect("old join");

        write_pending_join(&root, "0b6f3c1e-9a2d").expect("write");
        let text = fs::read_to_string(root.join("native/pending_join.txt")).expect("read");
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("lobby=0b6f3c1e-9a2d"));
        let at: u64 = lines
            .next()
            .and_then(|l| l.strip_prefix("at="))
            .and_then(|v| v.parse().ok())
            .expect("an at= line of unix seconds");
        assert!(at.abs_diff(now_unix()) < 60);
        assert!(!root.join("native/pending_join.txt.tmp").exists());
        assert_eq!(pending_join_text("x", 5), "lobby=x\nat=5\n");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pending_look_is_written_whole_and_leaves_a_pending_join_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write_pending_join(root, "0b6f3c1e-9a2d").unwrap();
        let join = fs::read(root.join("native/pending_join.txt")).unwrap();
        // A look from an earlier click is replaced, not appended to.
        write_pending_look(root, "ABCDEFGH").unwrap();
        write_pending_look(root, "K7QF2M9X").unwrap();

        let text = fs::read_to_string(root.join("native/pending_look.txt")).unwrap();
        let at: u64 = text
            .strip_prefix("look=K7QF2M9X\nat=")
            .and_then(|v| v.strip_suffix('\n'))
            .and_then(|v| v.parse().ok())
            .expect("the code, then an at= line of unix seconds");
        assert!(at.abs_diff(now_unix()) < 60);
        assert!(!root.join("native/pending_look.txt.tmp").exists());
        assert_eq!(fs::read(root.join("native/pending_join.txt")).unwrap(), join);
        assert_eq!(pending_look_text("K7QF2M9X", 5), "look=K7QF2M9X\nat=5\n");
    }

    #[test]
    fn a_key_without_looks_write_is_still_a_good_sign_in() {
        let old = serde_json::json!({
            "scopes": ["mods:read", "ratings:write", "comments:write", "lobbies:write"]
        });
        assert!(missing_scopes(&old, REQUIRED_SCOPES).is_empty());
        assert_eq!(missing_scopes(&old, FEATURE_SCOPES), ["looks:write"]);
        let new = serde_json::json!({ "scopes": ["lobbies:write", "looks:write"] });
        assert!(missing_scopes(&new, REQUIRED_SCOPES).is_empty());
        assert!(missing_scopes(&new, FEATURE_SCOPES).is_empty());
        // A hub that reports no scopes, or a reply that is not JSON.
        for me in [serde_json::json!({}), serde_json::json!({ "scopes": null }), serde_json::Value::Null] {
            assert!(missing_scopes(&me, REQUIRED_SCOPES).is_empty());
            assert!(missing_scopes(&me, FEATURE_SCOPES).is_empty());
        }
    }

    #[test]
    fn each_install_takes_only_its_own_games_maps() {
        let ce = serde_json::json!({ "slug": "bloodgulch" });
        let ce_null = serde_json::json!({ "slug": "sidewinder", "game": null });
        let ce_tagged = serde_json::json!({ "slug": "hangemhigh", "game": "halo1" });
        let h2 = serde_json::json!({ "slug": "lockout", "game": "halo2" });
        let other = serde_json::json!({ "slug": "x", "game": "halo3" });
        for m in [&ce, &ce_null, &ce_tagged] {
            assert!(MapGame::Halo1.lists(m) && !MapGame::Halo2.lists(m));
        }
        assert!(MapGame::Halo2.lists(&h2) && !MapGame::Halo1.lists(&h2));
        assert!(!MapGame::Halo1.lists(&other) && !MapGame::Halo2.lists(&other));
    }

    #[test]
    fn the_compiled_in_signing_key_parses() {
        // A bad keys/mod-signing.pub should fail the build's tests, not the
        // first user who tries to install a mod.
        signing_key().expect("pinned public key must parse");
    }

    /// `default` decides what setup installs unasked, so the field has to
    /// survive the rename between JSON and Rust — and, just as importantly,
    /// has to read as false when a manifest predates it. A serde slip either
    /// way is silent: too eager and every player gets the Bridge, too shy and
    /// setup goes back to installing nothing.
    #[test]
    fn the_default_flag_survives_the_wire_and_is_opt_in() {
        let manifest: CodeModsManifest = serde_json::from_str(
            r#"{
                "schema_version": 1,
                "set_version": "1.2.3",
                "mods": [
                  {"id":"MJOLNIRCore","file":"c.zip","sha256":"a","size":1,
                   "url":"https://example.invalid/c.zip","version":"1.0.0",
                   "summary":"","category":"framework","default":true},
                  {"id":"MJOLNIRBridge","file":"b.zip","sha256":"b","size":1,
                   "url":"https://example.invalid/b.zip","version":"0.1.0",
                   "summary":"","category":"tools","default":false},
                  {"id":"MJOLNIRLegacy","file":"l.zip","sha256":"c","size":1,
                   "url":"https://example.invalid/l.zip"}
                ]
            }"#,
        )
        .expect("manifest must parse");

        let flags: Vec<bool> = manifest.mods.iter().map(|m| m.default_install).collect();
        assert_eq!(
            flags,
            vec![true, false, false],
            "only an explicit `default: true` opts a mod into setup"
        );

        // And back out again, under the name the manifest uses — a launcher
        // that renamed it on the way out would break the frontend filter.
        let json = serde_json::to_value(&manifest.mods[0]).unwrap();
        assert_eq!(json["default"], serde_json::json!(true));
    }

    /// A container deleted from Paks has to read as a gap, and a marker file
    /// nothing mounts as a stray; anything else and the launch skips the copy
    /// that would have put it back. One replaced by hand is left alone.
    #[test]
    fn paks_gaps_and_strays_follow_the_disk() {
        let root = std::env::temp_dir().join(format!("mjolnir-paks-{}", std::process::id()));
        let cache = root.join("cache");
        let paks = root.join("paks");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&paks).unwrap();
        let mount = |slug: &str| Mount {
            slug: slug.into(),
            cache: cache.clone(),
            container: format!("{slug}-c"),
            base: format!("pakchunk10000-{MARKER}-{slug}-0_1000_P"),
            library: None,
        };
        let mounts = [mount("bloodgulch"), mount("sidewinder")];
        for m in &mounts {
            for ext in ["utoc", "ucas"] {
                fs::write(m.cached(ext), b"container").unwrap();
                fs::write(m.in_paks(&paks, ext), b"container").unwrap();
            }
            fs::write(m.in_paks(&paks, "pak"), b"").unwrap();
        }
        assert!(paks_gaps(&mounts, &paks).is_empty());
        assert!(paks_strays(&mounts, &paks).unwrap().is_empty());

        fs::write(mounts[1].in_paks(&paks, "utoc"), b"a test build").unwrap();
        assert!(paks_gaps(&mounts, &paks).is_empty());

        fs::remove_file(mounts[0].in_paks(&paks, "ucas")).unwrap();
        fs::remove_file(mounts[1].in_paks(&paks, "pak")).unwrap();
        assert_eq!(
            paks_gaps(&mounts, &paks).into_iter().collect::<Vec<_>>(),
            ["bloodgulch", "sidewinder"]
        );

        let stray = format!("pakchunk901-{MARKER}-old-0_P.utoc");
        fs::write(paks.join(&stray), b"").unwrap();
        assert_eq!(paks_strays(&mounts, &paks).unwrap(), std::slice::from_ref(&stray));
        fs::remove_file(paks.join(&stray)).unwrap();
        // A live update's patch name is a stray too: the next launch puts
        // the release back under its usual name.
        let stray = format!("{}.utoc", patch_name(&mounts[0].base, 1));
        fs::write(paks.join(&stray), b"").unwrap();
        fs::write(paks.join("pakchunk0-Meteorite.utoc"), b"").unwrap();
        assert_eq!(paks_strays(&mounts, &paks).unwrap(), [stray]);

        let _ = fs::remove_dir_all(&root);
    }

    /// The whole point of the digest: a folder name is not evidence. Editing
    /// a file, adding one, or renaming one must all move the hash.
    #[test]
    fn the_tree_digest_covers_content_and_layout() {
        let root = std::env::temp_dir().join(format!("mjolnir-tree-{}", std::process::id()));
        let scripts = root.join("Scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::write(scripts.join("main.lua"), b"print('hi')").unwrap();
        let base = tree_digest(&root).unwrap();

        fs::write(scripts.join("main.lua"), b"print('pwned')").unwrap();
        assert_ne!(base, tree_digest(&root).unwrap(), "edited file must show");

        fs::write(scripts.join("main.lua"), b"print('hi')").unwrap();
        assert_eq!(
            base,
            tree_digest(&root).unwrap(),
            "restored file must match"
        );

        fs::write(scripts.join("extra.lua"), b"").unwrap();
        assert_ne!(base, tree_digest(&root).unwrap(), "added file must show");
        fs::remove_file(scripts.join("extra.lua")).unwrap();

        fs::rename(scripts.join("main.lua"), scripts.join("other.lua")).unwrap();
        assert_ne!(base, tree_digest(&root).unwrap(), "renamed file must show");

        fs::remove_dir_all(&root).unwrap();
    }

    /// The load-bearing invariant: a directory holding exactly what a release
    /// zip holds must produce the same digest by both routes. If these two
    /// ever disagree, every installed mod reads as `modified` and the badge
    /// becomes noise.
    #[test]
    fn the_zip_and_the_directory_agree_on_the_same_content() {
        let id = "MJOLNIRFlyCam";
        let root = std::env::temp_dir().join(format!("mjolnir-zip-{}", std::process::id()));
        let dir = root.join(id);
        fs::create_dir_all(dir.join("Scripts")).unwrap();
        fs::write(dir.join("Scripts/main.lua"), b"print('fly')").unwrap();
        fs::write(dir.join("mod.json"), b"{\"version\":\"1.0.0\"}").unwrap();

        // A zip shaped like the ones CI publishes: rooted at "<ModName>/".
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
            w.add_directory(format!("{id}/"), opts).unwrap();
            w.start_file(format!("{id}/Scripts/main.lua"), opts)
                .unwrap();
            std::io::Write::write_all(&mut w, b"print('fly')").unwrap();
            w.start_file(format!("{id}/mod.json"), opts).unwrap();
            std::io::Write::write_all(&mut w, b"{\"version\":\"1.0.0\"}").unwrap();
            w.finish().unwrap();
        }

        assert_eq!(
            tree_digest(&dir).unwrap(),
            zip_tree_digest(&buf, id).unwrap(),
            "the on-disk walk and the zip read must fold to the same digest"
        );

        // And an edit on disk must break that agreement.
        fs::write(dir.join("Scripts/main.lua"), b"print('pwned')").unwrap();
        assert_ne!(
            tree_digest(&dir).unwrap(),
            zip_tree_digest(&buf, id).unwrap()
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn install_records_read_both_the_old_and_new_shape() {
        let legacy: std::collections::HashMap<String, RawRecord> =
            serde_json::from_str(r#"{"MJOLNIRFlyCam":"1.0.0"}"#).unwrap();
        let rec: InstallRecord = legacy.into_iter().next().unwrap().1.into();
        assert_eq!(rec.version, "1.0.0");
        assert!(
            rec.tree_sha256.is_empty(),
            "a legacy record claims no digest, so it must verify as unverified rather than pass"
        );

        let modern: std::collections::HashMap<String, RawRecord> =
            serde_json::from_str(r#"{"MJOLNIRFlyCam":{"version":"1.0.0","tree_sha256":"ab"}}"#)
                .unwrap();
        let rec: InstallRecord = modern.into_iter().next().unwrap().1.into();
        assert_eq!(
            (rec.version.as_str(), rec.tree_sha256.as_str()),
            ("1.0.0", "ab")
        );
    }

    /// The runtime installer gates a DLL injection on this returning false,
    /// so it must reject rather than error-out-into-success on junk.
    #[test]
    fn signature_verification_rejects_what_it_should() {
        let manifest = br#"{"version":"1.0.0"}"#;
        // Right shape, wrong signature.
        let bogus = "A".repeat(86) + "==";
        assert_eq!(
            verify_signature(manifest, &bogus),
            Ok(false),
            "a well-formed but incorrect signature must verify as false"
        );
        // Wrong shape at all.
        assert!(verify_signature(manifest, "not base64!!").is_err());
        assert!(
            verify_signature(manifest, "YWJj").is_err(),
            "a signature that is not 64 bytes must be an error, not a pass"
        );
    }

    #[test]
    fn base64_decodes_the_rfc_vector() {
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode("Zm9vYg==").unwrap(), b"foob");
        assert!(base64_decode("!!!").is_none());
    }

    /// The engine's priority for a pak named `base`: the last `_<v>_P` in
    /// it, as FPakPlatformFile::Mount reads it (a plain `_P` counts as 0).
    fn engine_version(base: &str) -> u32 {
        let stem = base.strip_suffix("_P").expect("a patch name");
        stem.rsplit_once('_')
            .and_then(|(_, v)| v.parse::<u32>().ok())
            .unwrap_or(0)
    }

    fn plan_state(entries: &[(&str, bool, usize)]) -> HubState {
        let installed: Vec<_> = entries
            .iter()
            .map(|(slug, _, n)| {
                let containers: Vec<String> =
                    (0..*n).map(|j| format!("pakchunk98{j}-MJOLNIRTEST-{slug}_P")).collect();
                serde_json::json!({"slug": slug, "name": slug, "release_id": format!("plan-{slug}"),
                    "version": "1.0.0", "sha256": "", "containers": containers})
            })
            .collect();
        let profile: Vec<_> = entries
            .iter()
            .map(|(slug, enabled, _)| serde_json::json!({"slug": slug, "enabled": enabled}))
            .collect();
        serde_json::from_value(serde_json::json!({"active": "Default",
            "profiles": [{"name": "Default", "entries": profile}], "installed": installed}))
        .unwrap()
    }

    #[test]
    fn later_entries_and_later_containers_win() {
        let state = plan_state(&[("runtime", true, 2), ("off", false, 3), ("map", true, 2)]);
        let plan = mount_plan(&state).unwrap();
        let names: Vec<&str> = plan.iter().map(|m| m.base.as_str()).collect();
        assert_eq!(
            names,
            [
                "pakchunk10000-MJOLNIRHUB-runtime-0_1000_P",
                "pakchunk10001-MJOLNIRHUB-runtime-1_1004_P",
                "pakchunk10005-MJOLNIRHUB-map-0_1020_P",
                "pakchunk10006-MJOLNIRHUB-map-1_1024_P",
            ]
        );
        let versions: Vec<u32> = names.iter().map(|n| engine_version(n)).collect();
        assert!(versions.windows(2).all(|w| w[0] < w[1]), "{versions:?}");
        // Above a loose `_P` override and the registration, as today.
        assert!(versions[0] > engine_version(crate::maps::REG_CONTAINER));

        // Enabling the disabled entry renames nothing already mounted.
        let enabled = plan_state(&[("runtime", true, 2), ("off", true, 3), ("map", true, 2)]);
        let after = mount_plan(&enabled).unwrap();
        for m in &plan {
            assert!(after.iter().any(|a| a.base == m.base), "{} moved", m.base);
        }
        // Nor does installing one at the end.
        let appended = plan_state(&[("runtime", true, 2), ("off", false, 3), ("map", true, 2), ("new", true, 1)]);
        let after = mount_plan(&appended).unwrap();
        for m in &plan {
            assert!(after.iter().any(|a| a.base == m.base), "{} moved", m.base);
        }
    }

    #[test]
    fn a_live_update_beats_the_container_it_replaces_and_not_the_next() {
        let state = plan_state(&[("map", true, 2)]);
        let plan = mount_plan(&state).unwrap();
        let (first, next) = (&plan[0].base, &plan[1].base);
        for n in 1..crate::chunk_numbers::STEP {
            let patch = patch_name(first, n);
            assert!(engine_version(&patch) > engine_version(first), "{patch}");
            assert!(engine_version(&patch) < engine_version(next), "{patch}");
            assert_ne!(&patch, next);
        }
        assert_eq!(
            patch_name("pakchunk10000-MJOLNIRHUB-map-0_1000_P", 1),
            "pakchunk10000-MJOLNIRHUB-map-0_1001_P"
        );
        // A name from a launcher before suffixes still gets one above it.
        assert_eq!(patch_name("pakchunk902-MJOLNIRHUB-map-0_P", 1), "pakchunk902-MJOLNIRHUB-map-0_1_P");
        assert!(engine_version("pakchunk902-MJOLNIRHUB-map-0_1_P") > engine_version("pakchunk902-MJOLNIRHUB-map-0_P"));
    }

    #[test]
    fn cu5_skips_stale_cu4_main_menu_container_without_shifting_neighbors() {
        let state: HubState = serde_json::from_value(serde_json::json!({
            "active": "Default",
            "profiles": [{"name": "Default", "entries": [
                {"slug": RUNTIME_SLUG, "enabled": true},
                {"slug": "ce-blood-gulch", "enabled": true},
            ]}],
            "installed": [
                {
                    "slug": RUNTIME_SLUG,
                    "name": "MJOLNIR CE runtime",
                    "version": "1.32.2",
                    "release_id": "rel-runtime",
                    "sha256": "",
                    "containers": [
                        "pakchunk984-MJOLNIRUI-Windows",
                        "pakchunk985-MJOLNIRMENU_P",
                        "pakchunk988-MJOLNIRMAT-Windows",
                    ],
                },
                {
                    "slug": "ce-blood-gulch",
                    "name": "Blood Gulch",
                    "version": "2.0.0",
                    "release_id": "rel-bgl",
                    "sha256": "",
                    "containers": ["pakchunk900-BGL_P"],
                },
            ],
        }))
        .unwrap();

        let cu4 = mount_plan_with_cu5(&state, false).unwrap();
        let cu4_names: Vec<&str> = cu4.iter().map(|m| m.base.as_str()).collect();
        assert_eq!(
            cu4_names,
            [
                "pakchunk984-MJOLNIRHUB-mjolnir-ce-runtime-0_1000_P",
                "pakchunk985-MJOLNIRHUB-mjolnir-ce-runtime-1_1004_P",
                "pakchunk988-MJOLNIRHUB-mjolnir-ce-runtime-2_1008_P",
                "pakchunk10003-MJOLNIRHUB-ce-blood-gulch-0_1012_P",
            ]
        );

        let cu5 = mount_plan_with_cu5(&state, true).unwrap();
        let cu5_names: Vec<&str> = cu5.iter().map(|m| m.base.as_str()).collect();
        assert_eq!(
            cu5_names,
            [
                "pakchunk984-MJOLNIRHUB-mjolnir-ce-runtime-0_1000_P",
                "pakchunk988-MJOLNIRHUB-mjolnir-ce-runtime-2_1008_P",
                "pakchunk10003-MJOLNIRHUB-ce-blood-gulch-0_1012_P",
            ]
        );

        // An already-mounted CU4 menu container sitting in Paks is flagged as a
        // stray on CU5 so prepare_launch() -> materialize() deletes it.
        let scratch = std::env::temp_dir().join(format!("mjolnir-cu5-menu-stray-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(&scratch).unwrap();
        let stale = "pakchunk985-MJOLNIRHUB-mjolnir-ce-runtime-1_1004_P.utoc";
        fs::write(scratch.join(stale), b"cu4-menu").unwrap();
        assert_eq!(paks_strays(&cu5, &scratch).unwrap(), [stale]);
        let _ = fs::remove_dir_all(&scratch);
    }

    /// A container holding one package and a shader library named for
    /// `number`, as a cook writes it.
    fn library_container(dir: &Path, stem: &str, number: u32) {
        container(dir, stem, Some(number));
    }

    /// A container holding one package and, with `library`, a shader library
    /// named for that number.
    fn container(dir: &Path, stem: &str, library: Option<u32>) {
        use ue_iostore::pack::{build_indexed, Entry};
        let template = ue_iostore::toc::Toc {
            version: 8,
            reserved0: [0; 3],
            header_size: 144,
            block_entry_size: 12,
            method_name_length: 32,
            compression_block_size: 65536,
            partition_count: 1,
            container_id: 0,
            encryption_guid: [0; 16],
            flags: ue_iostore::FLAG_INDEXED,
            reserved1: [0; 3],
            perfect_hash_seed_count: 0,
            partition_size: u64::MAX,
            chunks_without_perfect_hash: 0,
            header_tail: vec![0; 44],
            chunk_ids: Vec::new(),
            chunk_offsets: Vec::new(),
            perfect_hash: Vec::new(),
            blocks: Vec::new(),
            methods: Vec::new(),
            signature: Vec::new(),
            directory_index: Vec::new(),
            chunk_meta: Vec::new(),
            trailing: Vec::new(),
        };
        let package = ue_iostore::toc::ChunkId { id: 0x1234_5678_9abc_def0, index: 0, pad: 0, kind: 1 };
        let mut entries = vec![Entry { id: package, data: vec![7; 300], meta: vec![0; 24] }];
        let mut names = vec![("M_Test.uasset".to_string(), 0usize)];
        if let Some(number) = library {
            let id = ue_iostore::shader_library::library_id(PROJECT, number, "PCD3D_SM6-PCD3D_SM6");
            entries.push(Entry { id, data: vec![9; 100], meta: vec![0; 24] });
            names.push(("ShaderArchive.ushaderbytecode".to_string(), 1));
        }
        let built = build_indexed(&template, 5, &entries, Some(("../../../Meteorite/Content/", &names)));
        fs::write(dir.join(format!("{stem}.utoc")), &built.utoc).unwrap();
        fs::write(dir.join(format!("{stem}.ucas")), &built.ucas).unwrap();
    }

    #[test]
    fn a_library_takes_the_local_number_and_the_cache_keeps_its_bytes() {
        use ue_iostore::shader_library::{library_id, LIBRARY};
        let root = std::env::temp_dir().join(format!("mjolnir-renumber-{}", std::process::id()));
        let (cache, paks) = (root.join("cache"), root.join("paks"));
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&paks).unwrap();
        let stem = "pakchunk968-MJOLNIRCOOK-TST_P";
        library_container(&cache, stem, 968);
        let cached = fs::read(cache.join(format!("{stem}.utoc"))).unwrap();

        let library = library_of(stem, &cache.join(format!("{stem}.utoc")), 10042);
        assert_eq!(library, Some(Library { cooked: 968, number: 10042, opens: true }));
        let m = Mount {
            slug: "tst".into(),
            cache: cache.clone(),
            container: stem.into(),
            base: format!("pakchunk10042-{MARKER}-tst-0_1168_P"),
            library,
        };
        m.write(&paks, &m.base).unwrap();
        let toc = ue_iostore::toc::Toc::read(m.in_paks(&paks, "utoc")).unwrap();
        let sm6 = |n| library_id(PROJECT, n, "PCD3D_SM6-PCD3D_SM6");
        assert!(toc.find_chunk_by_hash(&sm6(10042)).is_some(), "opens as Meteorite_Chunk10042");
        assert!(toc.find_chunk_by_hash(&sm6(968)).is_none());
        assert_eq!(toc.chunk_ids.iter().filter(|c| c.kind == LIBRARY).count(), 1);
        assert_eq!(
            fs::read(m.in_paks(&paks, "ucas")).unwrap(),
            fs::read(cache.join(format!("{stem}.ucas"))).unwrap(),
            "the data file is copied as it is"
        );
        assert_eq!(fs::read(cache.join(format!("{stem}.utoc"))).unwrap(), cached, "the cache is untouched");
        assert!(m.in_paks(&paks, "pak").is_file());

        // A fixed container keeps its cooked number, and its .utoc as cooked.
        let fixed = "pakchunk988-MJOLNIRMAT-Windows";
        library_container(&cache, fixed, 988);
        let library = library_of(fixed, &cache.join(format!("{fixed}.utoc")), 10043);
        assert_eq!(library, Some(Library { cooked: 988, number: 988, opens: true }));
        let m = Mount { container: fixed.into(), base: format!("pakchunk988-{MARKER}-rt-7_1028_P"), library, ..m };
        assert_eq!(m.utoc().unwrap(), fs::read(cache.join(format!("{fixed}.utoc"))).unwrap());

        // A library not named for the number in its own file name cannot be
        // renamed from it, so it keeps that number as before. The engine
        // looks for the library of that number, so this one never opens.
        let odd = "pakchunk970-MJOLNIRROCK-TST_P";
        library_container(&cache, odd, 969);
        let library = library_of(odd, &cache.join(format!("{odd}.utoc")), 10044);
        assert_eq!(library, Some(Library { cooked: 970, number: 970, opens: false }));

        // No library, nothing to rename; nothing readable, nothing at all.
        assert_eq!(library_of("MJOLNIRMAP-BGL_P", Path::new("does-not-exist.utoc"), 10045), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// The real thing, on a cooked container: what `materialize` writes for a
    /// library at a local number names the same chunks and opens under it.
    ///
    /// MJOLNIR_TEST_SHADER_UTOC=<hub-cache>/<release>/pakchunk968-MJOLNIRCOOK-TST_P.utoc
    ///   cargo test a_cooked_library_renumbers -- --ignored
    #[test]
    #[ignore = "needs a cooked container with a shader library (see doc comment)"]
    fn a_cooked_library_renumbers() {
        let utoc = PathBuf::from(std::env::var("MJOLNIR_TEST_SHADER_UTOC").expect("MJOLNIR_TEST_SHADER_UTOC"));
        let stem = utoc.file_stem().unwrap().to_string_lossy().into_owned();
        let library = library_of(&stem, &utoc, 20001).expect("a library");
        assert_eq!(library.number, 20001);
        let m = Mount {
            slug: "t".into(),
            cache: utoc.parent().unwrap().into(),
            container: stem.clone(),
            base: String::new(),
            library: Some(library),
        };
        let before = ue_iostore::toc::Toc::read(&utoc).unwrap();
        let after = ue_iostore::toc::Toc::parse(&m.utoc().unwrap()).unwrap();
        assert_eq!(after.blocks, before.blocks);
        assert_eq!(after.chunk_ids.len(), before.chunk_ids.len());
        for id in before.chunk_ids.iter().filter(|c| c.kind != ue_iostore::shader_library::LIBRARY) {
            assert!(after.find_chunk_by_hash(id).is_some());
        }
    }

    /// Every file in `dir`, by name.
    fn listing(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), fs::read(e.path()).unwrap()))
            .collect()
    }

    /// A cache and a Paks folder for `reconcile`.
    struct PaksFixture {
        root: PathBuf,
        paks: PathBuf,
    }

    impl PaksFixture {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("mjolnir-paks-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let paks = root.join("paks");
            fs::create_dir_all(&paks).unwrap();
            fs::write(paks.join("pakchunk0-Windows.ucas"), b"the game's").unwrap();
            PaksFixture { root, paks }
        }

        /// Unpack a release of `n` containers into the cache. Every `.ucas`
        /// gets the same size and time, as small containers unpacked in one
        /// go do; only the bytes tell them apart.
        fn release(&self, id: &str, n: usize, second: u64) {
            self.release_with(id, n, second, None);
        }

        /// The same, with a shader library in container `library`, whose
        /// `.utoc` then follows its place. Renaming one is slow in a debug
        /// build, so one test does it.
        fn release_with(&self, id: &str, n: usize, second: u64, library: Option<usize>) {
            let dir = self.root.join(id);
            fs::create_dir_all(&dir).unwrap();
            for j in 0..n {
                let stem = format!("pakchunk{}-MJOLNIRTEST-{j}_P", 960 + j);
                container(&dir, &stem, (library == Some(j)).then_some(960 + j as u32));
                let ucas = dir.join(format!("{stem}.ucas"));
                fs::write(&ucas, format!("{id:<12}{j:04}")).unwrap();
                let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + second);
                fs::File::options().write(true).open(&ucas).unwrap().set_modified(time).unwrap();
            }
        }

        /// The mounts of a load order: (slug, release, containers) each.
        fn mounts(&self, order: &[(&str, &str, usize)]) -> Vec<Mount> {
            let mut out = Vec::new();
            for (slug, id, n) in order {
                for j in 0..*n {
                    let position = out.len();
                    let stem = format!("pakchunk{}-MJOLNIRTEST-{j}_P", 960 + j);
                    let cache = self.root.join(id);
                    let local = crate::chunk_numbers::local_number(position);
                    let library = library_of(&stem, &cache.join(format!("{stem}.utoc")), local);
                    out.push(Mount {
                        slug: slug.to_string(),
                        cache,
                        container: stem,
                        base: format!("pakchunk{local}-{MARKER}-{slug}-{j}_{}_P", crate::chunk_numbers::suffix(position)),
                        library,
                    });
                }
            }
            out
        }

        /// Which mounts `reconcile` would copy, by `<slug>-<j>`.
        fn copies(&self, mounts: &[Mount]) -> Vec<String> {
            let plan = plan_paks(mounts, &self.paks).unwrap();
            mounts.iter().zip(plan.from).filter(|(_, from)| from.is_none())
                .map(|(m, _)| container_key(&m.base).unwrap().to_string()).collect()
        }

        /// Reconcile, then hold Paks to what clearing it and copying
        /// everything would have left.
        fn settle(&self, mounts: &[Mount]) {
            reconcile(mounts, &self.paks).unwrap();
            let mut want = std::collections::BTreeMap::new();
            want.insert("pakchunk0-Windows.ucas".to_string(), b"the game's".to_vec());
            for m in mounts {
                want.insert(format!("{}.ucas", m.base), fs::read(m.cached("ucas")).unwrap());
                want.insert(format!("{}.utoc", m.base), m.utoc().unwrap());
                want.insert(format!("{}.pak", m.base), m.pak(&m.base).unwrap());
            }
            let have = listing(&self.paks);
            assert_eq!(have.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
            for (name, bytes) in &want {
                assert!(have[name] == *bytes, "{name} differs");
            }
            assert!(self.copies(mounts).is_empty(), "settled, so nothing is left to copy");
        }
    }

    impl Drop for PaksFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// Updating one map used to copy every enabled mod into Paks again.
    #[test]
    fn an_update_copies_only_the_mod_that_changed() {
        let f = PaksFixture::new("update");
        f.release("a1", 3, 1);
        f.release("b1", 2, 2);
        f.release("c1", 3, 3);
        let before = f.mounts(&[("a", "a1", 3), ("b", "b1", 2), ("c", "c1", 3)]);
        assert_eq!(f.copies(&before).len(), 8);
        f.settle(&before);

        // The same number of containers: nobody else moves.
        f.release("b2", 2, 4);
        let same = f.mounts(&[("a", "a1", 3), ("b", "b2", 2), ("c", "c1", 3)]);
        assert_eq!(f.copies(&same), ["b-0", "b-1"]);
        f.settle(&same);

        // More of them, then fewer: `c` changes place each way, by exactly
        // one so its names overlap its old ones, and is renamed.
        f.release("b3", 3, 5);
        let more = f.mounts(&[("a", "a1", 3), ("b", "b3", 3), ("c", "c1", 3)]);
        assert_eq!(f.copies(&more), ["b-0", "b-1", "b-2"]);
        f.settle(&more);
        f.release("b4", 1, 6);
        let fewer = f.mounts(&[("a", "a1", 3), ("b", "b4", 1), ("c", "c1", 3)]);
        assert_eq!(f.copies(&fewer), ["b-0"]);
        f.settle(&fewer);
    }

    #[test]
    fn a_new_load_order_or_a_disabled_mod_copies_nothing() {
        let f = PaksFixture::new("order");
        f.release("a1", 2, 1);
        f.release_with("b1", 2, 1, Some(0));
        let first = f.mounts(&[("a", "a1", 2), ("b", "b1", 2)]);
        f.settle(&first);
        let swapped = f.mounts(&[("b", "b1", 2), ("a", "a1", 2)]);
        assert!(f.copies(&swapped).is_empty());
        // The library goes by the number of its new place.
        assert_ne!(first[2].library.unwrap().number, swapped[0].library.unwrap().number);
        f.settle(&swapped);
        let one = f.mounts(&[("a", "a1", 2)]);
        assert!(f.copies(&one).is_empty());
        f.settle(&one);
    }

    /// A copy that is not the cached file is replaced: cut short, swapped
    /// for another by hand, gone, or from before the mod was reinstalled.
    #[test]
    fn a_copy_that_does_not_match_the_cache_is_copied_again() {
        let f = PaksFixture::new("repair");
        f.release("a1", 3, 1);
        let mounts = f.mounts(&[("a", "a1", 3)]);
        f.settle(&mounts);
        fs::write(mounts[0].in_paks(&f.paks, "ucas"), b"cut").unwrap();
        fs::write(mounts[1].in_paks(&f.paks, "ucas"), format!("{:<12}{:04}", "other", 1)).unwrap();
        fs::remove_file(mounts[2].in_paks(&f.paks, "ucas")).unwrap();
        assert_eq!(f.copies(&mounts), ["a-0", "a-1", "a-2"]);
        f.settle(&mounts);

        // The small files alone, and what a stopped run leaves behind.
        fs::write(mounts[0].in_paks(&f.paks, "utoc"), b"").unwrap();
        fs::remove_file(mounts[1].in_paks(&f.paks, "pak")).unwrap();
        fs::write(mounts[2].in_paks(&f.paks, "ucas.moving"), b"half").unwrap();
        assert!(f.copies(&mounts).is_empty());
        f.settle(&mounts);

        f.release("a1", 3, 2);
        assert_eq!(f.copies(&mounts).len(), 3);
        f.settle(&mounts);
    }

    /// Test instances of the game hard-link the main install's containers.
    /// Whatever Paks needs, their copies stay as they are.
    #[test]
    fn files_shared_with_another_copy_of_the_game_are_never_written_over() {
        let f = PaksFixture::new("links");
        f.release("a1", 2, 1);
        f.release("b1", 2, 2);
        f.settle(&f.mounts(&[("a", "a1", 2), ("b", "b1", 2)]));
        let mounts = f.mounts(&[("a", "a1", 2), ("b", "b1", 2)]);
        fs::write(mounts[0].in_paks(&f.paks, "utoc"), b"edited").unwrap();
        fs::write(mounts[1].in_paks(&f.paks, "pak"), b"edited").unwrap();
        let other = f.root.join("other");
        fs::create_dir_all(&other).unwrap();
        for name in listing(&f.paks).keys() {
            fs::hard_link(f.paks.join(name), other.join(name)).unwrap();
        }
        let before = listing(&other);

        // Repaired in place, then updated, moved and taken out.
        f.settle(&mounts);
        assert_eq!(listing(&other), before);
        f.release("a2", 3, 3);
        f.settle(&f.mounts(&[("a", "a2", 3), ("b", "b1", 2)]));
        assert_eq!(listing(&other), before);
        f.settle(&f.mounts(&[("b", "b1", 2)]));
        assert_eq!(listing(&other), before);
    }

    /// Read-only: what this launcher would copy on the PC it runs on.
    #[test]
    #[ignore = "reads this PC's own launcher state and game folder"]
    fn plan_for_this_pc() {
        let paks = paks_dir().unwrap();
        let mounts = mounts(&load_state()).unwrap();
        let start = std::time::Instant::now();
        let plan = plan_paks(&mounts, &paks).unwrap();
        let took = start.elapsed();
        let copies = plan.from.iter().filter(|f| f.is_none()).count();
        let start = std::time::Instant::now();
        let stale = mounts.iter().filter(|m| {
            fs::read(m.in_paks(&paks, "utoc")).ok() != m.utoc().ok()
                || fs::read(m.in_paks(&paks, "pak")).ok() != m.pak(&m.base).ok()
        }).count();
        println!("{} mounts, {copies} to copy, {} to remove, planned in {took:?}; {stale} stale sidecars, compared in {:?}",
            mounts.len(), plan.remove.len(), start.elapsed());
    }

    /// A map as a live install finds it once it is downloaded: three cached
    /// containers, the plan that names them in Paks, and the state. One
    /// container has no library, one has a library a launcher can rename
    /// (cooked as 965, local number 10001), and one has a library that is
    /// not named for the number in its file name, so it keeps that number
    /// (985) and never opens.
    struct LiveMap {
        root: PathBuf,
        paks: PathBuf,
        cache: PathBuf,
        state: HubState,
        plan: Vec<Mount>,
    }

    impl LiveMap {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("mjolnir-live-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let (cache, paks) = (root.join("cache"), root.join("paks"));
            fs::create_dir_all(&cache).unwrap();
            fs::create_dir_all(&paks).unwrap();
            let stems = [
                ("pakchunk951-MJOLNIRSITE-NEW_P", None),
                ("pakchunk965-MJOLNIRLAND-NEW_P", Some(965)),
                ("pakchunk985-MJOLNIRCOOK-NEW_P", Some(43579)),
            ];
            let mut plan = Vec::new();
            for (j, (stem, library)) in stems.iter().enumerate() {
                container(&cache, stem, *library);
                let local = crate::chunk_numbers::local_number(j);
                let library = library_of(stem, &cache.join(format!("{stem}.utoc")), local);
                let number = library.map_or(local, |l| l.number);
                plan.push(Mount {
                    slug: "new-map".into(),
                    cache: cache.clone(),
                    container: stem.to_string(),
                    base: format!("pakchunk{number}-{MARKER}-new-map-{j}_{}_P", crate::chunk_numbers::suffix(j)),
                    library,
                });
            }
            assert_eq!(plan[1].library, Some(Library { cooked: 965, number: 10001, opens: true }));
            assert_eq!(plan[2].library, Some(Library { cooked: 985, number: 985, opens: false }));
            LiveMap { root, paks, cache, state: plan_state(&[("new-map", true, 3)]), plan }
        }

        /// Another mod's container already in Paks, as the game has it open.
        fn mounted(&self, stem: &str, library: Option<u32>) {
            container(&self.paks, stem, library);
            fs::write(self.paks.join(format!("{stem}.pak")), ue_iostore::pak::stub_for(stem)).unwrap();
        }

        fn write(&self) -> Result<(Vec<String>, Vec<String>), String> {
            let inst = &self.state.installed[0];
            write_live(&self.paks, &self.plan, &HubState::default(), &self.state, inst, false)
        }
    }

    impl Drop for LiveMap {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// The CE runtime's menu container and a map's cooked textures both go
    /// into Paks under 985. The menu container has no shader library, so the
    /// game has opened nothing under that number, and the map mounts live.
    #[test]
    fn a_live_install_mounts_beside_a_container_that_only_shares_its_number() {
        let map = LiveMap::new("beside");
        let runtime = format!("pakchunk985-{MARKER}-mjolnir-ce-runtime-11_1044_P");
        map.mounted(&runtime, None);
        let before = listing(&map.paks);

        crate::forge_shaders::library_free(&map.paks, "new-map", 985).unwrap();
        let (mount, unmount) = map.write().unwrap();
        assert_eq!(
            mount,
            [
                format!("../../../Meteorite/Content/Paks/pakchunk10000-{MARKER}-new-map-0_1000_P.pak"),
                format!("../../../Meteorite/Content/Paks/pakchunk10001-{MARKER}-new-map-1_1004_P.pak"),
                format!("../../../Meteorite/Content/Paks/pakchunk985-{MARKER}-new-map-2_1008_P.pak"),
            ]
        );
        assert!(unmount.is_empty(), "{unmount:?}");
        for m in &map.plan {
            for ext in ["utoc", "ucas", "pak"] {
                assert!(m.in_paks(&map.paks, ext).is_file(), "{}.{ext}", m.base);
            }
        }
        let after = listing(&map.paks);
        for (name, bytes) in &before {
            assert_eq!(after.get(name), Some(bytes), "{name} changed");
        }
        // Asked again, everything is there and nothing is mounted twice.
        assert_eq!(map.write().unwrap(), (Vec::new(), Vec::new()));

        // A container that does carry a library has the number open.
        map.mounted(&format!("pakchunk985-{MARKER}-other-map-0_1100_P"), Some(985));
        let error = crate::forge_shaders::library_free(&map.paks, "new-map", 985).unwrap_err();
        assert!(error.contains("other-map"), "{error}");
    }

    /// Paks written for another profile can hold another mod's library under
    /// the number this map's library takes. The map cannot load beside it,
    /// and the refusal comes before anything is written.
    #[test]
    fn a_refused_live_install_leaves_paks_as_it_was() {
        let map = LiveMap::new("refused");
        map.mounted(&format!("pakchunk10001-{MARKER}-stale-map-0_1004_P"), Some(10001));
        let before = listing(&map.paks);
        let error = map.write().unwrap_err();
        assert!(error.starts_with("new-map is installed, but cannot load while the game is running"), "{error}");
        assert!(error.contains("stale-map") && error.ends_with(RELAUNCH), "{error}");
        assert_eq!(listing(&map.paks), before);

        // The same number under a container with no library is free.
        let free = LiveMap::new("refused-free");
        free.mounted(&format!("pakchunk10001-{MARKER}-stale-map-0_1004_P"), None);
        assert_eq!(free.write().unwrap().0.len(), 3);
    }

    /// A write that fails part way (a full disk, a cache file gone) takes
    /// back the containers already written.
    #[test]
    fn a_failed_live_write_takes_back_what_it_wrote() {
        let map = LiveMap::new("failed");
        map.mounted(&format!("pakchunk985-{MARKER}-mjolnir-ce-runtime-11_1044_P"), None);
        let before = listing(&map.paks);
        fs::remove_file(map.cache.join("pakchunk985-MJOLNIRCOOK-NEW_P.ucas")).unwrap();
        let error = map.write().unwrap_err();
        assert!(error.starts_with("new-map: "), "{error}");
        assert_eq!(listing(&map.paks), before);
    }

    #[test]
    fn a_map_pack_reads_only_when_its_parts_agree() {
        let manifest = serde_json::json!({"type": "map", "map": {"code": "BGL"}});
        let reg = |code: &str| {
            serde_json::to_vec(&serde_json::json!({"code": code, "from": "B40"})).unwrap()
        };
        let members = |code: &str| {
            vec![
                (
                    "map/level.json".to_string(),
                    b"{\"title\":\"Blood Gulch\"}".to_vec(),
                ),
                ("map/registration.json".to_string(), reg(code)),
            ]
        };

        let map = read_map(&manifest, &members("BGL")).expect("a well-formed pack reads");
        assert_eq!(map.code, "BGL");

        let err = read_map(&manifest, &members("DCN"))
            .err()
            .expect("codes disagree");
        assert!(err.contains("registers DCN"), "{err}");
        let err = read_map(&manifest, &members("BGL")[..1])
            .err()
            .expect("no registration");
        assert!(err.contains("map/registration.json"), "{err}");
        let bad = serde_json::json!({"map": {"code": "../x"}});
        assert!(
            read_map(&bad, &members("BGL")).is_err(),
            "a code is never a path"
        );
        assert!(read_map(&serde_json::json!({}), &members("BGL")).is_err());

        // A remastered map's other files come along, by their path under map/.
        let mut more = members("BGL");
        more.push(("map/foliage.bin".to_string(), b"MJF3".to_vec()));
        more.push(("map/decals/sym_0.png".to_string(), vec![1, 2]));
        for file in ["state.json", "height.exr", "velocity.exr"] {
            more.push((format!("map/flux_state/{file}"), file.as_bytes().to_vec()));
        }
        let map = read_map(&manifest, &more).expect("extra files read");
        let names: Vec<&str> = map.extra.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            names,
            [
                "foliage.bin",
                "decals/sym_0.png",
                "flux_state/state.json",
                "flux_state/height.exr",
                "flux_state/velocity.exr"
            ]
        );
        for (path, bytes) in map
            .extra
            .iter()
            .filter(|(path, _)| path.starts_with("flux_state/"))
        {
            assert_eq!(bytes, path.strip_prefix("flux_state/").unwrap().as_bytes());
        }
        for bad in ["map/../evil.dll", "map/decals/../../x", "map/C:/x", "map/a\\b"] {
            let mut evil = members("BGL");
            evil.push((bad.to_string(), vec![0]));
            assert!(read_map(&manifest, &evil).is_err(), "{bad} must not install");
        }
    }

    /// Remastered maps installed by launcher 0.13 have a level file naming
    /// `foliage.bin` and decals that their cache never got. That reads as a
    /// gap, and fetching again settles it. A file the pack itself lacks
    /// reads as a gap only until a current launcher has installed it once,
    /// or every launch would download it again.
    #[test]
    fn a_map_missing_what_its_level_names_reads_as_a_gap() {
        let level = serde_json::json!({
            "foliage": {"file": "foliage.bin", "groups": []},
            "decor": [{"materials": [
                {"textures": {"Map0": "decals/symb_blue.png"}},
                {"textures": {"Map0": "/Game/MJOLNIR/Maps/BGL/Textures/T_ground.T_ground"}},
                {"textures": {"Map0": "bake\\bgl_ground.png", "Map1": "textures/bgl/ground.png"}},
                {"textures": {"Map0": "decals/../../evil.png"}}
            ]}]
        });
        let named: Vec<String> = level_named_files(&level).into_iter().collect();
        assert_eq!(named, ["decals/symb_blue.png", "foliage.bin"]);
        assert!(level_named_files(&serde_json::json!({"decor": []})).is_empty());

        let dir = std::env::temp_dir().join(format!("mjolnir-gaps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("decals")).unwrap();
        fs::write(dir.join("level.json"), level.to_string()).unwrap();

        // An entry written before the field existed reads as not kept.
        let mut inst: InstalledHubMod = serde_json::from_value(serde_json::json!({
            "slug": "ce-blood-gulch", "name": "Blood Gulch", "release_id": "r1",
            "version": "2.0.0", "sha256": "x", "containers": [], "map_code": "BGL"
        }))
        .unwrap();
        assert!(!inst.map_files_kept);
        assert_eq!(map_gaps_in(&dir, &inst), ["decals/symb_blue.png", "foliage.bin"]);

        fs::write(dir.join("foliage.bin"), b"MJF3").unwrap();
        assert_eq!(map_gaps_in(&dir, &inst), ["decals/symb_blue.png"]);

        // Installed by a launcher that keeps a pack's files: what it never
        // had is the pack's gap, and what it recorded is the cache's.
        inst.map_files_kept = true;
        assert!(map_gaps_in(&dir, &inst).is_empty());
        inst.container_hashes.insert("map/decals/symb_blue.png".into(), "h".into());
        assert_eq!(map_gaps_in(&dir, &inst), ["decals/symb_blue.png"]);
        fs::write(dir.join("decals/symb_blue.png"), [1u8, 2]).unwrap();
        assert!(map_gaps_in(&dir, &inst).is_empty());

        // No level file to read is not a gap of this kind.
        fs::remove_file(dir.join("level.json")).unwrap();
        inst.map_files_kept = false;
        assert!(map_gaps_in(&dir, &inst).is_empty());
        let _ = fs::remove_dir_all(&dir);

        let note = gaps_note(&["foliage.bin".into()], "2.0.0");
        assert!(note.contains("missing foliage.bin, so") && note.contains("v2.0.0 again"), "{note}");
        let many: Vec<String> = (0..5).map(|i| format!("decals/{i}.png")).collect();
        assert!(gaps_note(&many, "2.0.0").contains("decals/2.png and 2 more"));
    }

    #[test]
    fn dependencies_select_a_matching_release_not_the_latest_incompatible_one() {
        let releases = vec![release("old", "1.8.0", "stable"), release("new", "2.0.0", "stable"),
            release("patch", "1.8.1", "stable"), release("beta", "3.0.0-beta.2", "beta")];
        assert_eq!(dependency_release(&releases, "^1.8.0").unwrap().unwrap().id, "patch");
        assert_eq!(dependency_release(&releases, "1.8.0").unwrap().unwrap().id, "old");
        assert_eq!(dependency_release(&releases, "3.0.0-beta.2").unwrap().unwrap().id, "beta");
        assert!(dependency_release(&releases, "=9.0.0").unwrap().is_none());
        assert!(dependency_release(&releases, "nonsense").is_err());
    }

    fn forge_test_state() -> HubState {
        serde_json::from_value(serde_json::json!({
            "active":"Default", "profiles":[{"name":"Default","entries":[
                {"slug":"alloy","enabled":true},{"slug":"arena","enabled":true}]}],
            "installed":[
                {"slug":"alloy","name":"Alloy","version":"1.0.0","release_id":"pack-r1",
                 "sha256":"a".repeat(64),"containers":[],"forge_pack":{
                    "schema_version":1,"id":"alloy","blocks":[{"id":"block","name":"Block",
                    "tag":"objects\\mjolnir\\forge\\alloy\\block","category":"blocks","dimensions_m":[2,2,2]}]}},
                {"slug":"arena","name":"Arena","version":"1.0.0","release_id":"arena-r1",
                 "sha256":"b".repeat(64),"containers":[],"deps":[{"slug":"alloy","range":"1.0.0"}]}
            ]
        })).unwrap()
    }

    #[test]
    fn only_a_compatible_saved_layout_makes_a_standalone_kit_an_online_requirement() {
        let state = forge_test_state();
        let pin = |version: &str| forge_packs::LayoutPin {
            slug: "alloy".into(), version: version.into(), sha256: "a".repeat(64),
        };
        assert!(online::permitted_slugs(&state, &[]).unwrap().is_empty());
        assert!(online::permitted_slugs(&state, &[pin("2.0.0")]).unwrap().is_empty());
        assert_eq!(online::permitted_slugs(&state, &[pin("1.0.0")]).unwrap(), BTreeSet::from(["alloy".to_owned()]));
    }

    #[test]
    fn profiles_cannot_disable_or_replace_a_required_forge_pack() {
        let mut state = forge_test_state();
        validate_profile_dependencies(&state).unwrap();
        assert!(check_dependency_replacement(&state, "alloy", "2.0.0", &[]).is_err());
        check_dependency_replacement(&state, "alloy", "2.0.0", &["arena".into()]).unwrap();
        state.profiles[0].entries[0].enabled = false;
        assert!(validate_profile_dependencies(&state).is_err());
        enable_dependency(&mut state, "alloy").unwrap();
        assert_eq!(state.profiles[0].entries[0].slug, "alloy");
        validate_profile_dependencies(&state).unwrap();
        state.installed[0].version = "1.0.1".into();
        assert!(validate_profile_dependencies(&state).is_err());
        state.profiles[0].entries[1].enabled = false;
        validate_profile_dependencies(&state).unwrap();
    }

    #[test]
    fn forge_inventory_uses_enabled_verified_release_identity_and_preserves_local_files() {
        let mut state = forge_test_state();
        state.installed[0].forge_pack.as_mut().unwrap().blocks[0].door=Some(forge_packs::Door {
            travel_m:4.0,speed_m_s:4.0,trigger_size_m:[8.0,16.0,6.0],hold_open_s:2.0 });
        let inventory = forge_inventory(&state).unwrap();
        assert_eq!(inventory["packs"].as_array().unwrap().len(), 1);
        assert_eq!(inventory["packs"][0]["release_id"], "pack-r1");
        let root = std::env::temp_dir().join(format!("mjolnir-forge-inventory-{}", std::process::id()));
        let paks = root.join("Meteorite/Content/Paks");
        let dir = root.join("Meteorite/Binaries/Win64/ue4ss/MJOLNIRForgePacks");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("local-authoring.json"), b"keep me").unwrap();
        sync_forge_packs(&state, &paks).unwrap();
        let text = fs::read_to_string(dir.join("installed.txt")).unwrap();
        assert_eq!(text, format!("alloy\t1.0.0\t{}\tobjects\\mjolnir\\forge\\alloy\\block\n", "a".repeat(64)));
        assert_eq!(fs::read_to_string(dir.join("doors.txt")).unwrap(),
            "forge-doors 1\nobjects\\mjolnir\\forge\\alloy\\block\t4\t4\t8\t16\t6\t2\t2\t2\t2\n");
        sync_forge_packs(&HubState::default(), &paks).unwrap();
        assert_eq!(fs::read_to_string(dir.join("installed.txt")).unwrap(), "");
        assert_eq!(fs::read_to_string(dir.join("doors.txt")).unwrap(), "forge-doors 1\n");
        assert_eq!(fs::read(dir.join("local-authoring.json")).unwrap(), b"keep me");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn forge_inventory_cannot_exceed_the_native_reader_capacity() {
        let mut state = HubState::default();
        let template = forge_test_state().installed.remove(0);
        for p in 0..17 {
            let mut pack = template.clone();
            pack.slug = format!("pack-{p}");
            let catalog = pack.forge_pack.as_mut().unwrap();
            catalog.id = pack.slug.clone();
            let block = catalog.blocks[0].clone();
            catalog.blocks = (0..256).map(|b| {
                let mut block = block.clone();
                block.id = format!("block-{b}");
                block.tag = format!("objects\\mjolnir\\forge\\{}\\{}", pack.slug, block.id);
                block
            }).collect();
            state.profiles[0].entries.push(ProfileEntry { slug: pack.slug.clone(), enabled: true });
            state.installed.push(pack);
            if p == 15 { assert!(forge_inventory(&state).is_ok(), "4096 is supported") }
        }
        assert!(forge_inventory(&state).unwrap_err().contains("4096"));
    }

    #[test]
    fn saved_layout_pins_ignore_orphans_and_history() {
        let root = std::env::temp_dir().join(format!("mjolnir-forge-sidecars-{}", std::process::id()));
        let paks = root.join("Meteorite/Content/Paks");
        let dir = root.join("Meteorite/Binaries/Win64/ue4ss/Mods/MJOLNIRForge/layouts");
        fs::create_dir_all(dir.join("history")).unwrap();
        fs::write(dir.join("OLD.mvar.packs"), b"obsolete invalid sidecar").unwrap();
        fs::write(dir.join("history/OLD.mvar"), b"old layout").unwrap();
        fs::write(dir.join("history/OLD.mvar.packs"), b"obsolete invalid sidecar").unwrap();
        assert!(saved_layout_pins(&paks).unwrap().is_empty());
        fs::write(dir.join("NEW.mvar"), b"active layout").unwrap();
        fs::write(dir.join("NEW.mvar.packs"), format!("forge-packs 1\n0\tobjects\\mjolnir\\forge\\alloy\\block\talloy\t1.0.0\t{}\n", "a".repeat(64))).unwrap();
        let pins = saved_layout_pins(&paks).unwrap();
        assert_eq!(pins.len(), 1);
        assert_eq!(pins[0].slug, "alloy");
        fs::remove_dir_all(root).unwrap();
    }

    /// A hub on a local port that answers `routes`, and points this process at it.
    /// Set the flag and join the thread to stop it.
    fn local_hub(routes: std::collections::BTreeMap<String, Vec<u8>>)
        -> (std::sync::Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<()>) {
        use std::io::Write;
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        std::env::set_var("MJOLNIR_HUB_URL", format!("http://{}", listener.local_addr().unwrap()));
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let server = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let Ok((mut socket, _)) = listener.accept() else {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    continue;
                };
                // Windows inherits the listener's nonblocking mode; wait
                // for the complete request rather than treating WouldBlock
                // as an empty request and returning a spurious 404/reset.
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
                let mut request = Vec::new();
                let mut byte = [0u8];
                while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
                    if socket.read(&mut byte).unwrap_or(0) == 0 { break }
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request);
                let path = request.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("");
                let body = routes.get(path);
                let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                let body = body.map(Vec::as_slice).unwrap_or(b"missing");
                write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                socket.write_all(body).unwrap();
            }
        });
        (stop, server)
    }

    /// Run the real HTTP/archive/cache path in a subprocess so environment
    /// overrides cannot redirect another parallel test or touch user state.
    #[test]
    fn forge_dependencies_download_matching_releases_from_a_local_hub() {
        let root = std::env::temp_dir().join(format!("mjolnir-forge-download-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hub::tests::forge_dependency_install_child", "--ignored", "--nocapture"])
            .env("MJOLNIR_TEST_CONFIG_DIR", &root)
            .env("NO_PROXY", "127.0.0.1,localhost")
            .output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "subprocess fixture; run forge_dependencies_download_matching_releases_from_a_local_hub"]
    fn forge_dependency_install_child() {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        assert!(std::env::var_os("MJOLNIR_TEST_CONFIG_DIR").is_some(), "must run in isolated fixture");
        let make_archive = |manifest: serde_json::Value| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, bytes) in [("mjolnir.json", manifest.to_string().into_bytes()),
                ("content/test.utoc", b"fixture index".to_vec()), ("content/test.ucas", b"fixture data".to_vec())] {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let pack = forge_test_state().installed.remove(0).forge_pack.unwrap();
        let pack_archive = make_archive(serde_json::json!({"schema_version":1,"name":"Alloy","version":"1.0.0","type":"content","forge_pack":pack}));
        let arena_archive = make_archive(serde_json::json!({"schema_version":1,"name":"Arena","version":"1.0.0","type":"content","deps":[{"slug":"alloy","range":"1.0.0"}]}));
        let bad_archive = make_archive(serde_json::json!({"schema_version":1,"name":"Bad arena","version":"1.0.0","type":"content","deps":[{"slug":"alloy","range":"2.0.0"}]}));
        let mut routes = std::collections::BTreeMap::<String, Vec<u8>>::new();
        for (slug, archive) in [("alloy", pack_archive), ("arena", arena_archive), ("bad-arena", bad_archive)] {
            routes.insert(format!("/mods/{slug}"), serde_json::json!({"name":slug,"type":"content"}).to_string().into_bytes());
            let mut releases = vec![serde_json::json!({"id":format!("{slug}-1"),"version":"1.0.0","channel":"stable"})];
            if slug == "alloy" { releases.push(serde_json::json!({"id":"alloy-2","version":"2.0.0","channel":"stable"})) }
            routes.insert(format!("/mods/{slug}/releases"), serde_json::json!({"releases":releases}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1"), serde_json::json!({"status":"published","sha256":sha256_hex(&archive)}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1/download"), archive);
        }
        let (stop, server) = local_hub(routes);
        let live = Live { progress: &|_, _| {}, size: None };
        let result = install_one_as("arena", Some("arena-1".into()), 0, Some(&live), &[], &mut BTreeSet::new());
        let state = load_state();
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(state.installed.iter().find(|m| m.slug == "alloy").unwrap().version, "1.0.0");
        assert!(state.installed.iter().find(|m| m.slug == "alloy").unwrap().forge_pack.is_some());
        assert!(cache_complete(state.installed.iter().find(|m| m.slug == "alloy").unwrap()));
        validate_profile_dependencies(&state).unwrap();
        let err = install_one_as("bad-arena", Some("bad-arena-1".into()), 0, Some(&live), &[], &mut BTreeSet::new()).unwrap_err();
        assert!(err.contains("restart the game"), "{err}");
        assert!(!load_state().installed.iter().any(|m| m.slug == "bad-arena"));
        assert_eq!(load_state().installed.iter().find(|m| m.slug == "alloy").unwrap().version, "1.0.0");
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    /// The whole live install against a local hub and a fake game folder, in
    /// a subprocess as above: a map whose container shares a number with one
    /// already in Paks installs and is handed to the game, and a map that is
    /// refused stays installed, so the launch that follows writes it.
    #[test]
    fn a_map_installs_live_and_a_refused_one_stays_installed() {
        let root = std::env::temp_dir().join(format!("mjolnir-live-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("game");
        fs::create_dir_all(game.join("Meteorite/Content/Paks")).unwrap();
        fs::create_dir_all(game.join("Meteorite/Binaries/Win64/ue4ss")).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hub::tests::live_install_child", "--ignored", "--nocapture"])
            .env("MJOLNIR_TEST_CONFIG_DIR", root.join("config"))
            .env(crate::GAME_DIR_ENV, &game)
            .env("NO_PROXY", "127.0.0.1,localhost")
            .output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "subprocess fixture; run a_map_installs_live_and_a_refused_one_stays_installed"]
    fn live_install_child() {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        assert!(std::env::var_os("MJOLNIR_TEST_CONFIG_DIR").is_some(), "must run in isolated fixture");
        let game = PathBuf::from(std::env::var_os(crate::GAME_DIR_ENV).expect("must run in a fake game folder"));
        let paks = paks_dir().unwrap();
        assert!(paks.starts_with(&game), "{} is not the fake game folder", paks.display());
        let scratch = config_dir().join("built");
        fs::create_dir_all(&scratch).unwrap();
        // A map pack: its containers, each with the library it was cooked with.
        let pack = |code: &str, name: &str, containers: &[(&str, Option<u32>)]| {
            let manifest = serde_json::json!({"schema_version":1,"name":name,"version":"1.0.0","type":"map","map":{"code":code}});
            let mut members = vec![
                ("mjolnir.json".to_string(), manifest.to_string().into_bytes()),
                ("map/level.json".to_string(), b"{}".to_vec()),
                ("map/registration.json".to_string(), serde_json::json!({"code":code,"from":"B40"}).to_string().into_bytes()),
            ];
            for (stem, library) in containers {
                container(&scratch, stem, *library);
                for ext in ["utoc", "ucas"] {
                    members.push((format!("content/{stem}.{ext}"), fs::read(scratch.join(format!("{stem}.{ext}"))).unwrap()));
                }
            }
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, bytes) in members {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let mut routes = std::collections::BTreeMap::<String, Vec<u8>>::new();
        let mut serve = |code: &str, slug: &str, archive: Vec<u8>| {
            routes.insert(format!("/maps/{code}"), serde_json::json!({"slug":slug,"release":{"file_size":archive.len()}}).to_string().into_bytes());
            routes.insert(format!("/mods/{slug}"), serde_json::json!({"name":slug,"type":"map"}).to_string().into_bytes());
            routes.insert(format!("/mods/{slug}/releases"), serde_json::json!({"releases":[{"id":format!("{slug}-1"),"version":"1.0.0","channel":"stable"}]}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1"), serde_json::json!({"status":"published","sha256":sha256_hex(&archive)}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1/download"), archive);
        };
        // NEW's cooked textures keep 985 in Paks: their library is named for
        // the number they were cooked under, not the one in the file name.
        serve("NEW", "new-map", pack("NEW", "New map", &[
            ("pakchunk951-MJOLNIRSITE-NEW_P", None),
            ("pakchunk965-MJOLNIRLAND-NEW_P", Some(965)),
            ("pakchunk985-MJOLNIRCOOK-NEW_P", Some(43579)),
        ]));
        serve("OTH", "other-map", pack("OTH", "Other map", &[("pakchunk965-MJOLNIRLAND-OTH_P", Some(965))]));
        let (stop, server) = local_hub(routes);
        let mounted = |stem: &str, library: Option<u32>| {
            container(&paks, stem, library);
            fs::write(paks.join(format!("{stem}.pak")), ue_iostore::pak::stub_for(stem)).unwrap();
        };
        let ours = |slug: &str| listing(&paks).into_keys().filter(|n| n.contains(&format!("-{MARKER}-{slug}-"))).collect::<Vec<_>>();
        let enabled = |slug: &str| {
            let state = load_state();
            state.installed.iter().any(|m| m.slug == slug)
                && state.profiles.iter().find(|p| p.name == state.active).unwrap().entries.iter().any(|e| e.slug == slug && e.enabled)
        };

        // The runtime's menu container, which every player has, under 985
        // with no library.
        mounted(&format!("pakchunk985-{MARKER}-mjolnir-ce-runtime-11_1044_P"), None);
        let done = install_live("NEW", None, &|_, _| {}).unwrap();
        assert_eq!(done.slug, "new-map");
        assert_eq!(done.mount.len(), 3, "{:?}", done.mount);
        assert!(done.mount.contains(&format!("../../../Meteorite/Content/Paks/pakchunk985-{MARKER}-new-map-2_1008_P.pak")), "{:?}", done.mount);
        assert!(done.unmount.is_empty(), "{:?}", done.unmount);
        assert_eq!(ours("new-map").len(), 9);
        assert!(enabled("new-map"));
        assert!(game.join("Meteorite/Binaries/Win64/ue4ss/MJOLNIRMaps/NEW/level.json").is_file());

        // OTH's library takes local number 10003, which Paks (written for
        // another profile) holds under another mod's library.
        let stale = format!("pakchunk10003-{MARKER}-stale-map-0_1012_P");
        mounted(&stale, Some(10003));
        let before = listing(&paks);
        // The first try downloads the map; the second finds it installed.
        for downloads in [true, false] {
            let reads = std::cell::Cell::new(0);
            let error = install_live("OTH", None, &|_, _| reads.set(reads.get() + 1)).unwrap_err();
            assert!(error.starts_with("other-map is installed, but cannot load while the game is running"), "{error}");
            assert!(error.ends_with(RELAUNCH), "{error}");
            assert_eq!(listing(&paks), before, "a refusal changed Paks");
            assert!(enabled("other-map"), "the refused map was forgotten");
            assert_eq!(reads.get() > 0, downloads, "{} download reads", reads.get());
        }
        // The launch the message asks for writes Paks from the profile's
        // plan, which now holds the map, and clears every hub container
        // outside it, the stale one among them.
        let plan = mounts(&load_state()).unwrap();
        assert!(plan.iter().any(|m| m.base == format!("pakchunk10003-{MARKER}-other-map-0_1012_P")));
        assert!(paks_strays(&plan, &paks).unwrap().contains(&format!("{stale}.utoc")));
        assert_eq!(ours("other-map"), Vec::<String>::new());
        assert_eq!(ours("new-map").len(), 9);
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    /// A map pack's banks, through the real HTTP, archive and cache path: in a
    /// subprocess, as above.
    #[test]
    fn banks_install_from_a_local_hub() {
        let root = std::env::temp_dir().join(format!("mjolnir-bank-install-{}", std::process::id()));
        let game = root.join("game");
        fs::create_dir_all(game.join("Meteorite/Content/Paks")).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hub::tests::bank_install_child", "--ignored", "--nocapture"])
            .env("MJOLNIR_TEST_CONFIG_DIR", &root)
            .env(crate::GAME_DIR_ENV, &game)
            .env("NO_PROXY", "127.0.0.1,localhost")
            .output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "subprocess fixture; run banks_install_from_a_local_hub"]
    fn bank_install_child() {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        use ue_iostore::bank::sample;
        assert!(std::env::var_os("MJOLNIR_TEST_CONFIG_DIR").is_some(), "must run in isolated fixture");
        let game = PathBuf::from(std::env::var_os(crate::GAME_DIR_ENV).expect("must run in a fake game folder"));
        let paks = paks_dir().unwrap();
        assert!(paks.starts_with(&game), "{} is not the fake game folder", paks.display());
        let release = |slug: &str, version: &str, extra: &[(&str, Vec<u8>)]| {
            let manifest = serde_json::json!({"schema_version":1,"name":slug,"version":version,"type":"content"});
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let mut members = vec![("mjolnir.json", manifest.to_string().into_bytes()),
                ("content/test.utoc", b"fixture index".to_vec()), ("content/test.ucas", b"fixture data".to_vec())];
            members.extend(extra.iter().cloned());
            for (name, bytes) in members {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let archive = |slug: &str, extra: &[(&str, Vec<u8>)]| release(slug, "1.0.0", extra);
        let shipped = 833622567; // the Warthog's
        let cases = [
            ("banks", archive("banks", &[("content/test/99.bnk", sample(99)), ("content/test/100.bnk", sample(100))])),
            ("plain", archive("plain", &[])),
            ("shipped", archive("shipped", &[("content/test/833622567.bnk", sample(shipped))])),
            ("wrong-id", archive("wrong-id", &[("content/test/99.bnk", sample(98))])),
            ("not-a-bank", archive("not-a-bank", &[("content/test/99.bnk", b"BKHD lies".to_vec())])),
            ("nowhere", archive("nowhere", &[("content/5.bnk", sample(5))])),
            ("no-container", archive("no-container", &[("content/other/99.bnk", sample(99))])),
            ("a-pak", archive("a-pak", &[("content/test.pak", ue_iostore::pak::stub_for("test"))])),
        ];
        let mut routes = std::collections::BTreeMap::<String, Vec<u8>>::new();
        for (slug, archive) in cases {
            routes.insert(format!("/mods/{slug}"), serde_json::json!({"name":slug,"type":"content"}).to_string().into_bytes());
            routes.insert(format!("/mods/{slug}/releases"), serde_json::json!({"releases":[{"id":format!("{slug}-1"),"version":"1.0.0","channel":"stable"}]}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1"), serde_json::json!({"status":"published","sha256":sha256_hex(&archive)}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1/download"), archive);
        }
        let update = release("banks", "1.1.0", &[("content/test/101.bnk", sample(101))]);
        routes.insert("/releases/banks-2".into(), serde_json::json!({"status":"published","sha256":sha256_hex(&update)}).to_string().into_bytes());
        routes.insert("/releases/banks-2/download".into(), update);
        routes.insert("/mods/banks/releases".into(), serde_json::json!({"releases":[
            {"id":"banks-1","version":"1.0.0","channel":"stable"},
            {"id":"banks-2","version":"1.1.0","channel":"stable"}]}).to_string().into_bytes());
        let (stop, server) = local_hub(routes);
        let install = |slug: &str| super::install(slug.into(), Some(format!("{slug}-1")));

        let state = install("banks").unwrap();
        // The .pak in the game folder, under the launcher's own name, holding the banks.
        let in_game = |state: &HubState| {
            let plan = mounts(state).unwrap();
            let m = plan.iter().find(|m| m.slug == "banks").unwrap();
            assert!(m.base.starts_with("pakchunk1") && m.base.contains("-MJOLNIRHUB-banks-0_") && m.base.ends_with("_P"), "{}", m.base);
            let pak = ue_iostore::pak::load_pak(&m.in_paks(&paks, "pak")).unwrap();
            let mut ids: Vec<u32> = Vec::new();
            for (rel, entry) in &pak.files {
                let path = pak.full_path(rel);
                let name = path.strip_prefix("../../../Meteorite/Content/WwiseAudio/").unwrap_or_else(|| panic!("{path}"));
                ids.push(name.trim_end_matches(".bnk").parse().unwrap());
                assert_eq!(ue_iostore::pak::read_file(&pak, entry, None, &[]).unwrap(), sample(*ids.last().unwrap()));
            }
            ids.sort();
            ids
        };
        assert_eq!(in_game(&state), [99, 100]);

        // Repair: whatever became of the file, the next write brings the banks back.
        let plan = mounts(&state).unwrap();
        let file = plan.iter().find(|m| m.slug == "banks").unwrap().in_paks(&paks, "pak");
        fs::write(&file, b"").unwrap();
        materialize(&state).unwrap();
        assert_eq!(in_game(&state), [99, 100]);

        // Update: the new release's banks replace the old ones.
        let state = super::install("banks".into(), Some("banks-2".into())).unwrap();
        assert_eq!(in_game(&state), [101]);

        // Uninstall: nothing of it stays in the game folder.
        uninstall("banks".into()).unwrap();
        let left = |slug: &str| fs::read_dir(&paks).unwrap().filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(&format!("-{MARKER}-{slug}-"))).collect::<Vec<_>>();
        assert_eq!(left("banks"), Vec::<String>::new());

        install("banks").unwrap();
        install("plain").unwrap();
        let state = load_state();
        let inst = state.installed.iter().find(|m| m.slug == "banks").unwrap();
        assert!(inst.container_hashes.contains_key("banks/test/99.bnk"));
        assert!(cache_complete(inst));
        assert!(verify_one(inst).ok);

        // The .pak the game mounts, under a name of the launcher's own.
        let mount = |slug: &str| Mount {
            slug: slug.into(),
            cache: cache_dir().join(format!("{slug}-1")),
            container: "test".into(),
            base: format!("pakchunk10000-{MARKER}-{slug}-0_1000_P"),
            library: None,
        };
        let m = mount("banks");
        let dir = cache_dir().join("pak-check");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{}.pak", m.base));
        fs::write(&file, m.pak(&m.base).unwrap()).unwrap();
        let pak = ue_iostore::pak::load_pak(&file).unwrap();
        assert_eq!(pak.files.len(), 2);
        for (rel, entry) in &pak.files {
            let path = pak.full_path(rel);
            assert!(path.starts_with("../../../Meteorite/Content/WwiseAudio/"), "{path}");
            let id = path.rsplit('/').next().unwrap().trim_end_matches(".bnk").parse().unwrap();
            assert_eq!(ue_iostore::pak::read_file(&pak, entry, None, &[]).unwrap(), sample(id));
        }
        // A container with no banks keeps the stub it always had.
        let plain = mount("plain");
        assert_eq!(plain.pak(&plain.base).unwrap(), ue_iostore::pak::stub_for(&plain.base));

        // A bank gone from the cache shows up, and doesn't turn into a silent stub.
        fs::remove_file(cache_dir().join("banks-1/banks/test/99.bnk")).unwrap();
        assert!(!cache_complete(inst));
        assert!(!verify_one(inst).ok);

        for (slug, why) in [("shipped", "ships"), ("wrong-id", "header's id"), ("not-a-bank", "refusing"),
                ("nowhere", "where a bank goes"), ("no-container", "no container"),
                ("a-pak", "never carries a .pak")] {
            let err = install(slug).unwrap_err();
            assert!(err.to_lowercase().contains(why), "{slug}: {err}");
            assert!(!load_state().installed.iter().any(|m| m.slug == slug), "{slug} was recorded");
            assert!(!cache_dir().join(format!("{slug}-1")).exists(), "{slug} reached the cache");
            assert_eq!(left(slug), Vec::<String>::new(), "{slug} reached the game folder");
        }
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    /// A `mjolnir map pack` archive through the real install into a fake game
    /// folder, with its banks in the `.pak` that lands there, and any bad ones
    /// refused. Ignored because it needs a built pack.
    ///
    /// MJOLNIR_TEST_CONFIG_DIR=<empty folder> MJOLNIR_GAME_DIR=<folder with Meteorite/Content/Paks> \
    /// MJOLNIR_TEST_PACK=good.mjolnir MJOLNIR_TEST_SLUG=<its slug> MJOLNIR_TEST_BAD_PACKS="one.mjolnir;two.mjolnir" \
    ///   cargo test pack_installs_into_a_game_folder -- --ignored --nocapture
    #[test]
    #[ignore = "needs a built pack (see doc comment)"]
    fn pack_installs_into_a_game_folder() {
        use std::io::{Read, Write};
        use std::sync::atomic::Ordering;
        assert!(std::env::var_os("MJOLNIR_TEST_CONFIG_DIR").is_some(), "must run in isolated fixture");
        let game = PathBuf::from(std::env::var_os(crate::GAME_DIR_ENV).expect("must run in a fake game folder"));
        let paks = paks_dir().unwrap();
        assert!(paks.starts_with(&game), "{} is not the fake game folder", paks.display());
        let good = fs::read(std::env::var("MJOLNIR_TEST_PACK").expect("MJOLNIR_TEST_PACK")).unwrap();
        let slug = std::env::var("MJOLNIR_TEST_SLUG").expect("MJOLNIR_TEST_SLUG");
        let bad = std::env::var("MJOLNIR_TEST_BAD_PACKS").unwrap_or_default();
        let bad: Vec<_> = bad.split(';').filter(|p| !p.is_empty()).map(|p| fs::read(p).unwrap()).collect();

        let runtime = {
            let manifest = serde_json::json!({"schema_version":1,"name":"Runtime","version":"1.18.0","type":"content"});
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, bytes) in [("mjolnir.json", manifest.to_string().into_bytes()),
                    ("content/runtime.utoc", b"index".to_vec()), ("content/runtime.ucas", b"data".to_vec())] {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let mut routes = std::collections::BTreeMap::<String, Vec<u8>>::new();
        let mut serve = |slug: &str, kind: &str, version: &str, archive: Vec<u8>| {
            routes.insert(format!("/mods/{slug}"), serde_json::json!({"name":slug,"type":kind}).to_string().into_bytes());
            routes.insert(format!("/mods/{slug}/releases"), serde_json::json!({"releases":[{"id":format!("{slug}-1"),"version":version,"channel":"stable"}]}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1"), serde_json::json!({"status":"published","sha256":sha256_hex(&archive)}).to_string().into_bytes());
            routes.insert(format!("/releases/{slug}-1/download"), archive);
        };
        let version = {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&good)).unwrap();
            let mut text = String::new();
            zip.by_name("mjolnir.json").unwrap().read_to_string(&mut text).unwrap();
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["version"].as_str().unwrap().to_string()
        };
        serve("mjolnir-ce-runtime", "content", "1.18.0", runtime);
        serve(&slug, "map", &version, good.clone());
        for (i, archive) in bad.iter().enumerate() {
            serve(&format!("bad-{i}"), "map", &version, archive.clone());
        }
        let (stop, server) = local_hub(routes);

        let state = install(slug.clone(), None).unwrap();
        let plan = mounts(&state).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&good)).unwrap();
        let mut banks = 0;
        for m in plan.iter().filter(|m| m.slug == slug) {
            let file = m.in_paks(&paks, "pak");
            let pak = ue_iostore::pak::load_pak(&file).unwrap();
            for (rel, entry) in &pak.files {
                let path = pak.full_path(rel);
                let name = path.strip_prefix("../../../Meteorite/Content/WwiseAudio/").unwrap_or_else(|| panic!("{path}"));
                let mut member = Vec::new();
                zip.by_name(&format!("content/{}/{name}", m.container)).unwrap().read_to_end(&mut member).unwrap();
                assert_eq!(ue_iostore::pak::read_file(&pak, entry, None, &[]).unwrap(), member, "{path}");
                eprintln!("{}: {path}, {} bytes", file.display(), member.len());
                banks += 1;
            }
        }
        assert!(banks > 0, "the pack carried no banks");
        let inst = state.installed.iter().find(|m| m.slug == slug).unwrap();
        assert!(cache_complete(inst));
        assert!(verify_one(inst).ok);

        for i in 0..bad.len() {
            let slug = format!("bad-{i}");
            let err = install(slug.clone(), None).unwrap_err();
            eprintln!("{slug}: {err}");
            assert!(!load_state().installed.iter().any(|m| m.slug == slug), "{slug} was recorded");
            assert!(!cache_dir().join(format!("{slug}-1")).exists(), "{slug} reached the cache");
        }
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn only_a_pakchunk_name_with_a_library_has_one() {
        let nowhere = Path::new("does-not-exist.utoc");
        assert_eq!(library_of("MJOLNIRMAP-BGL_P", nowhere, 10000), None);
        assert_eq!(library_of("pakchunkX-MJOLNIR", nowhere, 10000), None);
        // A container that cannot be read has no library to rename.
        assert_eq!(library_of("pakchunk988-MJOLNIRMAT-Windows", nowhere, 10000), None);
    }

    #[test]
    fn sanitize_keeps_only_what_a_filename_wants() {
        assert_eq!(sanitize("my-pack"), "my-pack");
        assert_eq!(sanitize("../evil pack!"), "evilpack");
    }

    #[test]
    fn versions_compare_numerically_not_lexically() {
        assert!(is_newer("1.10.0", "1.9.0"), "10 > 9, not '10' < '9'");
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
        // A final release outranks its own pre-releases.
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer("1.0.0-beta.2", "1.0.0"));
    }

    fn release(id: &str, version: &str, channel: &str) -> HubRelease {
        HubRelease {
            id: id.into(),
            version: version.into(),
            channel: channel.into(),
            signature: None,
            requires: Vec::new(),
        }
    }

    /// What tells the hub apart a launcher of today from one that predates
    /// release requirements (no User-Agent, no headers) must be on the wire.
    #[test]
    fn every_hub_request_says_it_is_a_launcher() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8];
            while !request.ends_with(b"\r\n\r\n") && socket.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            String::from_utf8_lossy(&request).to_ascii_lowercase()
        });
        http().unwrap().get(format!("http://{addr}/mods/x/releases")).send().unwrap();
        let request = server.join().unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert!(request.contains(&format!("user-agent: mjolnir-launcher/{version}\r\n")), "{request}");
        assert!(request.contains(&format!("x-mjolnir-launcher: {version}\r\n")), "{request}");
        assert!(request.contains("x-mjolnir-features: local-chunk-numbers\r\n"), "{request}");
    }

    #[test]
    fn a_release_needing_what_this_launcher_lacks_is_never_chosen() {
        let mut gated = release("new", "2.0.0", "stable");
        gated.requires = vec!["teleport-anywhere".into()];
        let mine = release("ours", "1.9.0", "stable");
        let mut known = release("known", "1.9.5", "stable");
        known.requires = vec!["local-chunk-numbers".into()];
        let all = [gated.clone(), mine.clone(), known.clone()];
        let ids: Vec<String> = usable(&all).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["ours", "known"]);
        assert_eq!(newest_release(&usable(&all)).unwrap().id, "known");
        let why = needs_newer_launcher("Coldsnap", "2.0.0", &gated.requires).unwrap();
        assert!(why.contains("newer MJOLNIR launcher") && why.contains("teleport-anywhere"), "{why}");
        assert!(needs_newer_launcher("Coldsnap", "1.9.5", &known.requires).is_none());
        // The hub is told who is asking: a launcher, and what it supports.
        let headers = launcher_headers();
        assert_eq!(headers["X-MJOLNIR-Launcher"], env!("CARGO_PKG_VERSION"));
        assert_eq!(headers["X-MJOLNIR-Features"], "local-chunk-numbers");
        // The record of an installed release keeps what it needed; one
        // written before this field reads as needing nothing.
        let old: InstalledHubMod = serde_json::from_value(serde_json::json!({
            "slug": "a", "name": "A", "release_id": "r", "version": "1", "sha256": "", "containers": []
        })).unwrap();
        assert!(old.requires.is_empty());
    }

    fn installed(slug: &str) -> InstalledHubMod {
        serde_json::from_value(serde_json::json!({
            "slug": slug,
            "name": slug,
            "release_id": "r",
            "version": "1.0.0",
            "sha256": "",
            "containers": [],
        }))
        .unwrap()
    }

    #[test]
    fn check_each_keeps_the_mods_order_and_skips_the_ones_with_no_answer() {
        let mods: Vec<_> = (0..9).map(|i| installed(&i.to_string())).collect();
        // The first mods take the longest, so they finish last.
        let answers = check_each(&mods, |m| {
            let i: u64 = m.slug.parse().unwrap();
            std::thread::sleep(std::time::Duration::from_millis((9 - i) * 5));
            (i != 4).then_some(i)
        });
        assert_eq!(answers, vec![0, 1, 2, 3, 5, 6, 7, 8]);
    }

    #[test]
    fn check_each_keeps_to_the_limit() {
        let mods: Vec<_> = (0..12).map(|i| installed(&i.to_string())).collect();
        let running = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let answers = check_each(&mods, |_| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(5));
            running.fetch_sub(1, Ordering::SeqCst);
            Some(())
        });
        assert_eq!(answers.len(), 12);
        assert!(most.into_inner() <= HUB_CHECKS_AT_ONCE);
    }

    #[test]
    fn check_each_of_nothing_is_nothing() {
        assert!(check_each(&[], |_| Some(())).is_empty());
    }

    #[test]
    fn newest_release_prefers_stable_over_a_higher_beta() {
        let releases = vec![
            release("a", "1.0.0", "stable"),
            release("b", "1.1.0", "beta"),
            release("c", "0.9.0", "stable"),
        ];
        assert_eq!(newest_release(&releases).unwrap().id, "a");
    }

    #[test]
    fn newest_release_falls_back_to_beta_only_mods() {
        let releases = vec![release("a", "0.1.0", "beta"), release("b", "0.2.0", "beta")];
        assert_eq!(newest_release(&releases).unwrap().id, "b");
        assert!(newest_release(&[]).is_none());
    }

    #[test]
    fn the_api_proxy_refuses_to_be_pointed_at_another_host() {
        // The webview chooses the path; it must not get to choose the host,
        // because this is the call that attaches the paired API key.
        for path in [
            "https://evil.example/steal",
            "//evil.example/steal",
            "mods",
            "http://localhost:9/x",
        ] {
            let err = api("GET".into(), path.into(), None).unwrap_err();
            assert!(
                err.contains("relative to the hub API"),
                "{path} must be rejected before any request, got: {err}"
            );
        }
    }

    /// The whole content-mod loop against a live hub and the real game
    /// install: install → containers in Paks → conflicts → reorder →
    /// disable → uninstall leaves Paks clean. Ignored because it needs the
    /// game on disk, a reachable hub (MJOLNIR_HUB_URL for a dev one), and a
    /// mod published under the given slug.
    ///
    /// MJOLNIR_HUB_URL=http://localhost:3000/api/v1 \
    ///   cargo test hub_install_round_trip -- --ignored --nocapture
    #[test]
    #[ignore = "needs the game, a hub, and a published mod (see doc comment)"]
    fn hub_install_round_trip() {
        let slug = std::env::var("MJOLNIR_TEST_SLUG").unwrap_or_else(|_| "pack-a".into());
        let paks = paks_dir().expect("game installed");

        let managed = |paks: &std::path::Path| -> Vec<String> {
            fs::read_dir(paks)
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains(&format!("-{MARKER}-")))
                .collect()
        };

        let state = install(slug.clone(), None).expect("install succeeds");
        assert!(state.installed.iter().any(|m| m.slug == slug));
        let files = managed(&paks);
        assert!(!files.is_empty(), "containers materialized into Paks");
        for f in &files {
            // Every container is the full verified triple.
            let stem = f.rsplit_once('.').unwrap().0;
            for ext in ["pak", "utoc", "ucas"] {
                assert!(
                    paks.join(format!("{stem}.{ext}")).exists(),
                    "{stem}.{ext} must exist"
                );
            }
            assert!(f.contains("_P."), "{f} must carry the patch suffix");
        }
        eprintln!("materialized: {files:?}");

        let conflicts = check_conflicts().expect("conflict check reaches the hub");
        eprintln!("conflicts: {conflicts}");

        let state = set_enabled(slug.clone(), false).expect("disable");
        assert!(managed(&paks).is_empty(), "disabled mod leaves Paks");
        let _ = set_enabled(slug.clone(), true).expect("enable");
        assert!(!managed(&paks).is_empty());

        let _ = uninstall(slug.clone()).expect("uninstall");
        assert!(managed(&paks).is_empty(), "uninstall leaves Paks clean");
        let state_after = load_state();
        assert!(!state_after.installed.iter().any(|m| m.slug == slug));
        drop(state);
    }
}
