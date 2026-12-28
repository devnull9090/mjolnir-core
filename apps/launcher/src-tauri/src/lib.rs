use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

mod changelog;
mod chunk_numbers;
mod crash;
mod devlogs;
mod discord_launch;
mod eac;
mod forge_packs;
mod forge_shaders;
mod game_settings;
mod hub;
mod links;
mod local_builds;
mod maps;
mod minidump;
mod mod_settings;
mod preflight;
mod replays;
mod steam;
mod tools;
mod transfer;
mod unsupported;

// ─── Runtime bundle ─────────────────────────────────────────────────────
//
// UE4SS, the config and AOB signatures tuned for this game, and the UE4SS
// infrastructure mods. It used to be `modpack`, which also carried the
// MJOLNIR mods; those now install from the signed code-mod set, which records
// what it put down and can verify it afterwards (see hub::code_mods_status).
//
// The bundle's manifest is Ed25519-signed by the same key as the mods
// manifest, and this launcher refuses to install from it unsigned — it drops
// a DLL that gets injected into the game process, so it is the last thing
// that should be taken on trust.
const RUNTIME_BASE: &str = "https://releases.mjolnircore.com/runtime/latest";
const MANIFEST_URL: &str = "https://releases.mjolnircore.com/runtime/latest/manifest.json";
const RUNTIME_ZIP_URL: &str = "https://releases.mjolnircore.com/runtime/latest/runtime.zip";

// ─── Types ──────────────────────────────────────────────────────────────

/// Represents a mod entry from mods.txt
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModEntry {
    pub name: String,
    pub enabled: bool,
    pub description: String,
    pub version: String,
    pub has_settings: bool,
}

/// Game installation info
#[derive(Debug, Serialize, Deserialize)]
pub struct GameInfo {
    pub found: bool,
    pub install_path: Option<String>,
    pub ue4ss_installed: bool,
    pub mods_path: Option<String>,
}

/// Launcher settings that persist between sessions
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LauncherSettings {
    /// Which copy of the game to start: "steam", "gamepass", or "exe" with
    /// `custom_exe_path`. Older launchers also wrote "steam_protected" and
    /// "exe" without a path; both read as "steam". A store that is not on
    /// this PC gives way to the one that is (`find_game_install`).
    pub launch_method: String,
    pub custom_exe_path: Option<String>,
    /// Where the game is, when the player says so rather than the probes.
    ///
    /// Detection only knows the conventional layouts, so a Steam library on a
    /// drive it does not guess, a moved install, or a copy kept outside a
    /// store leaves the launcher with nothing to work on. This overrides the
    /// search entirely — see `find_game_install`.
    ///
    /// Defaulted, so a settings file written before this field existed still
    /// reads.
    #[serde(default)]
    pub install_path: Option<String>,
    /// Open UE4SS's console window beside the game. Off unless the player
    /// asks: a terminal full of log lines alarms players who did not expect
    /// one, and the same lines go to `UE4SS.log` either way.
    ///
    /// Defaulted, so a settings file written before this field existed reads
    /// as hidden.
    #[serde(default)]
    pub show_ue4ss_console: bool,
    /// Skip the studio logos at start-up: straight to the main menu, about
    /// 20 seconds sooner (`apply_intro`). On unless the player turns it off;
    /// a settings file written before this field existed reads as on.
    #[serde(default = "default_true")]
    pub skip_intro: bool,
    /// Stop the game throwing away its shader cache at every start
    /// (`apply_shader_cache_fix`). On unless the player turns it off; a
    /// settings file written before this field existed reads as on.
    #[serde(default = "default_true")]
    pub keep_shader_cache: bool,
}

fn default_true() -> bool {
    true
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            launch_method: "steam".to_string(),
            custom_exe_path: None,
            install_path: None,
            show_ue4ss_console: false,
            skip_intro: true,
            keep_shader_cache: true,
        }
    }
}

/// Build/environment info shown on the settings page
#[derive(Debug, Serialize, Deserialize)]
pub struct BuildInfo {
    pub launcher_version: String,
    pub game_found: bool,
    pub install_path: Option<String>,
    /// How the install path was arrived at — see `install_source`.
    pub install_source: String,
    pub ue4ss_installed: bool,
    pub mods_path: Option<String>,
    pub mods_count: usize,
}

/// Manifest for the modpack (downloaded from R2)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModpackManifest {
    pub version: String,
    pub ue4ss_version: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ManifestFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    /// Seed state rather than shipped content — `UE4SS-settings.ini` and
    /// `mods.txt`. Written once when absent, then never touched again: they
    /// hold the player's mod list and machine-specific tuning, and the
    /// installer used to overwrite them on every reinstall.
    ///
    /// Defaulted, so a manifest published before this field existed reads as
    /// "all content", which is how the old modpack behaved.
    #[serde(default)]
    pub config: bool,
}

/// Detailed install status
#[derive(Debug, Serialize, Deserialize)]
pub struct InstallStatus {
    pub game_found: bool,
    pub install_path: Option<String>,
    /// Where UE4SS goes: the `Win64` folder on Steam, `WinGDK` on the Xbox app.
    pub binaries_path: Option<String>,
    pub platform: String, // "steam" | "gamepass" | "manual" | "unknown"
    pub ue4ss_installed: bool,
    pub modpack_enabled: bool,
    pub manifest_version: Option<String>,
    pub ue4ss_version: Option<String>,
    /// How the install path was arrived at — see `install_source`.
    pub source: String,
    /// The manual location as it was configured, whether or not it resolved.
    ///
    /// Present alongside `game_found: false` when a set location has gone
    /// missing, which is the one case the UI has to explain rather than
    /// offering to search again.
    pub manual_path: Option<String>,
}

/// Where the install path came from. A location set in Settings wins over the
/// environment, which wins over detection.
mod install_source {
    /// Nothing set here, but `MJOLNIR_GAME_DIR` says where the game is.
    pub const ENV: &str = "env";
    /// The player chose it in Settings.
    pub const MANUAL: &str = "manual";
    /// Found by probing the conventional store locations.
    pub const AUTO: &str = "auto";
    /// Nothing configured and nothing found.
    pub const NONE: &str = "none";
}

/// Result of verifying installed files against manifest
#[derive(Debug, Serialize, Deserialize)]
pub struct VerifyResult {
    pub checked: usize,
    pub passed: usize,
    pub failed: Vec<String>,
    pub missing: Vec<String>,
}

/// Progress event emitted during install
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstallProgress {
    pub stage: String,
    pub message: String,
    pub percent: f32,
}

// ─── Paths & helpers ────────────────────────────────────────────────────

/// Get the path to the settings JSON file
fn settings_path() -> PathBuf {
    hub::config_dir().join("launcher_settings.json")
}

/// Get the path to the cached manifest
fn cached_manifest_path() -> PathBuf {
    let mut dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("com.devnull9090.mjolnir-launcher");
    dir.push("manifest.json");
    dir
}

/// Overrides detection for a single run, and is handed to every tool the
/// launcher starts. A directory: the install root, or anything inside it that
/// names the root — see `resolve_install_root`.
///
/// It sits *below* the saved setting on purpose. The setting is something the
/// player typed into this window; an environment variable that quietly beat it
/// would leave a control in Settings that does nothing.
pub(crate) const GAME_DIR_ENV: &str = "MJOLNIR_GAME_DIR";

/// Where the game binaries sit under the install root, per store. Steam ships
/// a `Win64` build; the Xbox app ships a `WinGDK` build of the same game, and
/// that is the folder UE4SS has to go into there. First match wins.
const BINARIES_DIRS: &[&str] = &["Meteorite/Binaries/Win64", "Meteorite/Binaries/WinGDK"];

/// Directories that only exist inside a Halo Campaign Evolved install. One is
/// enough: a Game Pass copy that has never been launched has the content but
/// not always the binaries beside it.
const INSTALL_MARKERS: &[&str] = &[
    "Meteorite/Binaries/Win64",
    "Meteorite/Binaries/WinGDK",
    "Meteorite/Content/Paks",
];

/// What the install folder is called under a library folder, on every store.
/// Steam drops the colon from the title; the Xbox app turns it into a dash.
const GAME_DIRS: &[&str] = &["Halo Campaign Evolved", "Halo- Campaign Evolved"];
#[cfg(test)]
const GAME_DIR: &str = GAME_DIRS[0];

/// The Xbox app keeps the game one level down, under `Content`, so the root
/// holding `Meteorite` is `<library>\Halo- Campaign Evolved\Content`.
const XBOX_CONTENT_DIR: &str = "Content";

/// The game executable, the same name in both builds.
const GAME_EXE: &str = "HaloCampaignEvolved.exe";

/// Steam App ID for Halo: Campaign Evolved (`steam_api64.dll` requires it on
/// direct `.exe` launches so platform sign-in does not fail with Error code: Alpha).
const STEAM_APP_ID: &str = "2806050";

/// The binaries folder inside an install root: whichever store layout is
/// present, or the Steam one when neither exists yet so that an error names a
/// real path rather than none.
///
/// The folder that holds the game wins over one that merely exists, so an
/// empty `Win64` left in an Xbox app install does not hide its `WinGDK`.
pub(crate) fn binaries_dir(root: &Path) -> PathBuf {
    let dirs = || BINARIES_DIRS.iter().map(|d| root.join(d));
    dirs()
        .find(|d| find_game_exe_in_bin(d).is_some())
        .or_else(|| dirs().find(|d| d.is_dir()))
        .unwrap_or_else(|| root.join(BINARIES_DIRS[0]))
}

/// Where UE4SS loads Lua mods from, under an install root.
pub(crate) fn mods_dir(root: &Path) -> PathBuf {
    binaries_dir(root).join("ue4ss/Mods")
}

/// How far above a chosen folder the install root may be. Deepest accepted
/// pick is `Meteorite\Content\Paks`, three levels down.
const ROOT_SEARCH_DEPTH: usize = 4;

fn is_install_root(path: &Path) -> bool {
    INSTALL_MARKERS.iter().any(|m| path.join(m).is_dir())
}

/// Resolve whatever the player pointed at to the install root.
///
/// A folder picker invites the wrong depth — the game folder, the `Meteorite`
/// folder inside it, the `Win64` folder someone was just looking at, or the
/// executable itself are all reasonable answers to "where is the game". Each
/// of them names the root, so each is accepted and walked up from rather than
/// rejected with a note about which one was meant.
///
/// `None` means nothing in that chain looks like an install, which is the only
/// answer worth refusing: a path that is not the game would otherwise be
/// reported as found and fail later, during an install, with a confusing error.
fn resolve_install_root(input: &str) -> Option<PathBuf> {
    let raw = PathBuf::from(input.trim().trim_matches('"').trim());
    // An executable, or any other file, identifies the folder holding it.
    let start = if raw.is_file() {
        raw.parent()?.to_path_buf()
    } else {
        raw
    };
    if !start.is_dir() {
        return None;
    }

    // A folder holding the game by name — a Steam library, or wherever a
    // moved copy was put — names it just as well as the install itself. So
    // does the Xbox app's game folder, whose install root is `Content` inside.
    for name in GAME_DIRS {
        if let Some(root) = xbox_install_root(&start.join(name)) {
            return Some(root);
        }
    }
    if let Some(root) = xbox_install_root(&start) {
        return Some(root);
    }

    let mut current = start.as_path();
    for _ in 0..=ROOT_SEARCH_DEPTH {
        if is_install_root(current) {
            return Some(current.to_path_buf());
        }
        current = current.parent()?;
    }
    None
}

/// Guess the storefront from where the install sits. A manual copy can
/// still be identified by its Win64 or WinGDK binaries at launch.
fn platform_for(path: &Path) -> String {
    let text = path.to_string_lossy().to_ascii_lowercase();
    if text.contains("steamapps") {
        "steam".to_string()
    } else if text.contains("xboxgames")
        || text.contains("xbox games")
        || text.contains("windowsapps")
    {
        "gamepass".to_string()
    } else {
        "manual".to_string()
    }
}

/// Whether the copy at `root` is the Xbox app's build, whatever its folder is
/// called: only that store ships `WinGDK` binaries.
fn is_xbox_build(root: &Path) -> bool {
    let bin = binaries_dir(root);
    bin.is_dir() && bin.ends_with("WinGDK")
}

/// The storefront of an install, from what is in it before what it is called.
fn platform_of(root: &Path) -> String {
    if is_xbox_build(root) {
        "gamepass".to_string()
    } else {
        platform_for(root)
    }
}

/// The manual location and where it was configured, if there is one.
fn manual_install() -> Option<(String, &'static str)> {
    let saved = load_settings()
        .install_path
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if let Some(path) = saved {
        return Some((path, install_source::MANUAL));
    }
    let from_env = std::env::var(GAME_DIR_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())?;
    Some((from_env, install_source::ENV))
}

impl LauncherSettings {
    /// The hand-picked EXE, when that is what the player launches.
    fn custom_exe(&self) -> Option<&str> {
        self.custom_exe_path
            .as_deref()
            .map(|path| path.trim().trim_matches('"'))
            .filter(|path| self.launch_method == "exe" && !path.is_empty())
    }
}

/// Find HCE install and return (path, platform)
pub(crate) fn find_game_install() -> Option<(PathBuf, String)> {
    // A manual location wins outright, and deliberately does not fall back to
    // the probes when it does not resolve: installing UE4SS into some other
    // copy of the game than the one the player named is worse than reporting
    // the location as missing and letting them fix it.
    if let Some((path, _)) = manual_install() {
        let root = resolve_install_root(&path)?;
        let platform = platform_of(&root);
        return Some((root, platform));
    }

    // A hand-picked EXE names the copy that will start, so that is the copy
    // to put mods in and to check.
    let settings = load_settings();
    if let Some(root) = settings.custom_exe().and_then(resolve_install_root) {
        let platform = platform_of(&root);
        return Some((root, platform));
    }

    choose_install(settings.launch_method == "gamepass", find_steam_install, find_xbox_install)
}

/// The chosen store's copy. The other store's is used when the chosen one is
/// not here, or is only the folder an uninstall left behind.
fn choose_install(
    prefer_xbox: bool,
    steam: impl Fn() -> Option<PathBuf>,
    xbox: impl Fn() -> Option<PathBuf>,
) -> Option<(PathBuf, String)> {
    let find = |is_xbox: bool| {
        if is_xbox {
            xbox().map(|root| (root, "gamepass".to_string()))
        } else {
            steam().map(|root| (root, "steam".to_string()))
        }
    };
    let first = find(prefer_xbox);
    if first.as_ref().is_some_and(|(root, _)| has_game_exe(root)) {
        return first;
    }
    let second = find(!prefer_xbox);
    if second.as_ref().is_some_and(|(root, _)| has_game_exe(root)) {
        return second;
    }
    first.or(second)
}

fn has_game_exe(root: &Path) -> bool {
    find_game_exe_in_bin(&binaries_dir(root)).is_some()
}

/// The first folder that holds the game, else the first that looks like an
/// install. Uninstalling the game leaves modded folders behind, so a folder
/// with the right name is not proof that the game is in it.
fn pick_install(candidates: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let mut leftover = None;
    for root in candidates {
        if has_game_exe(&root) {
            return Some(root);
        }
        if leftover.is_none() && is_install_root(&root) {
            leftover = Some(root);
        }
    }
    leftover
}

fn find_steam_install() -> Option<PathBuf> {
    let usual = [
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo Campaign Evolved",
        r"C:\Program Files\Steam\steamapps\common\Halo Campaign Evolved",
        r"D:\SteamLibrary\steamapps\common\Halo Campaign Evolved",
        r"E:\SteamLibrary\steamapps\common\Halo Campaign Evolved",
    ]
    .into_iter()
    .map(PathBuf::from);

    // Every Steam library, from libraryfolders.vdf in Steam's own folder (the
    // registry knows where Steam is, which need not be Program Files). Only
    // read when the usual places do not have the game.
    let libraries = std::iter::once_with(|| {
        steam_install_dir()
            .into_iter()
            .chain([PathBuf::from(r"C:\Program Files (x86)\Steam")])
            .filter_map(|steam| fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).ok())
            .flat_map(|vdf| steam_libraries(&vdf))
            .map(|library| library.join("steamapps/common/Halo Campaign Evolved"))
            .collect::<Vec<_>>()
    })
    .flatten();

    pick_install(usual.chain(libraries))
}

/// The library folders named in a `libraryfolders.vdf`.
fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("\"path\""))
        .filter_map(|line| line.split('"').nth(3))
        .map(|path| PathBuf::from(path.replace("\\\\", "\\")))
        .collect()
}

fn find_xbox_install() -> Option<PathBuf> {
    // Older Xbox app versions install under `XboxGames`, newer ones under
    // `Xbox Games`; the game sits inside `Content` in either, which is the
    // root everything else hangs off.
    let usual = ["C", "D", "E", "F", "G"].into_iter().flat_map(|drive| {
        ["XboxGames", "Xbox Games"].into_iter().flat_map(move |library| {
            GAME_DIRS
                .iter()
                .filter_map(move |name| xbox_install_root(Path::new(&format!("{drive}:\\{library}\\{name}"))))
        })
    });
    // The Xbox app lets the player name the library and use any drive.
    // Windows knows where the package is wherever that was.
    pick_install(usual.chain(std::iter::once_with(registered_xbox_install).flatten()))
}

/// The Xbox app install as Windows has it registered for this user.
fn registered_xbox_install() -> Option<PathBuf> {
    const PACKAGES: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let name = XBOX_APP_ID.split('_').next()?;
    let keys = reg_query(&[PACKAGES, "/k", "/f", name])?;
    keys.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("HKEY_") && line.contains(name))
        .filter_map(|key| path_from_reg(&reg_query(&[key, "/v", "PackageRootFolder"])?))
        // The registered folder is a link under WindowsApps, where nothing
        // can be written beside it. Use the real folder it points at.
        .filter_map(|link| fs::canonicalize(link).ok())
        .map(|real| {
            let text = real.to_string_lossy().into_owned();
            text.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or(real)
        })
        .find(|root| is_install_root(root))
}

/// `reg query`'s output, without a console window.
fn reg_query(args: &[&str]) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("reg")
            .arg("query")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        None
    }
}

/// Where Steam is installed, from the registry (`HKCU\Software\Valve\Steam`,
/// `SteamPath`). Read through `reg.exe` rather than a registry crate.
fn steam_install_dir() -> Option<PathBuf> {
    path_from_reg(&reg_query(&[r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])?)
}

/// `SteamPath    REG_SZ    c:/program files (x86)/steam` → that folder.
fn path_from_reg(output: &str) -> Option<PathBuf> {
    output.lines().find_map(|line| {
        let (_, value) = line.split_once("REG_SZ")?;
        let value = value.trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    })
}

/// The install root at or just inside a game folder. The Xbox app keeps the
/// binaries and content under `Content`; Steam, and a copy someone moved, has
/// them directly inside. The `Content` level is checked first because the Xbox
/// game folder itself never passes `is_install_root`.
fn xbox_install_root(game_dir: &Path) -> Option<PathBuf> {
    let content = game_dir.join(XBOX_CONTENT_DIR);
    if is_install_root(&content) {
        return Some(content);
    }
    is_install_root(game_dir).then(|| game_dir.to_path_buf())
}

/// The Xbox app's copy as Windows names it to start it: package family name
/// and application id. Used when the install's manifest cannot be read.
const XBOX_APP_ID: &str = "Microsoft.198377053870B_8wekyb3d8bbwe!AppHaloCampaignEvolvedShipping";

/// The app user model id (`<package family name>!<app id>`) of the Xbox app
/// install at `install_root`, from its `appxmanifest.xml`. A packaged game is
/// started through `shell:AppsFolder\<id>`: its exe cannot be run directly,
/// and this title registers no `ms-xbl-<product id>://` link.
fn xbox_app_id(install_root: &Path) -> Option<String> {
    let manifest = fs::read_to_string(install_root.join("appxmanifest.xml")).ok()?;
    let name = xml_attribute(&manifest, "<Identity ", "Name")?;
    let publisher = xml_attribute(&manifest, "<Identity ", "Publisher")?;
    let app = xml_attribute(&manifest, "<Application ", "Id")?;
    Some(format!("{name}_{}!{app}", publisher_id(&publisher)))
}

/// `attribute`'s value on the first element that starts with `element`.
fn xml_attribute(xml: &str, element: &str, attribute: &str) -> Option<String> {
    let start = xml.find(element)?;
    let tag = &xml[start..start + xml[start..].find('>')?];
    let key = format!(" {attribute}=\"");
    let at = tag.find(&key)? + key.len();
    let value = &tag[at..at + tag[at..].find('"')?];
    Some(value.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// The publisher id in a package family name: the first 8 bytes of the
/// SHA-256 of the publisher (UTF-16LE), as 13 characters of Crockford-style
/// base32 (the 64 bits padded with a zero bit).
fn publisher_id(publisher: &str) -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let utf16: Vec<u8> = publisher.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let digest = Sha256::digest(&utf16);
    let bits = (u64::from_be_bytes(digest[..8].try_into().unwrap()) as u128) << 1;
    (0..13).map(|i| ALPHABET[((bits >> (60 - 5 * i)) & 31) as usize] as char).collect()
}

/// Get the game binaries directory (`Win64` on Steam, `WinGDK` on the Xbox app)
fn get_bin_dir() -> Option<PathBuf> {
    find_game_install().map(|(p, _)| binaries_dir(&p))
}

/// Compute SHA-256 hash of a file
fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Load cached manifest from disk
pub(crate) fn load_cached_manifest() -> Option<ModpackManifest> {
    let path = cached_manifest_path();
    if let Ok(content) = fs::read_to_string(&path) {
        serde_json::from_str(&content).ok()
    } else {
        None
    }
}

/// Save manifest to disk cache
fn save_cached_manifest(manifest: &ModpackManifest) -> Result<(), String> {
    let path = cached_manifest_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}

/// Check if UE4SS proxy DLL is present (enabled or disabled)
fn check_ue4ss_dll(bin_dir: &Path) -> (bool, bool) {
    let active = bin_dir.join("dwmapi.dll");
    let disabled = bin_dir.join("dwmapi.dll.disabled");
    let installed = active.exists() || disabled.exists();
    let enabled = active.exists();
    (installed, enabled)
}

fn ue4ss_paused(bin: &Path) -> bool {
    check_ue4ss_dll(bin) == (true, false)
}

// Pausing UE4SS renames its proxy. Verify and update the bytes under that
// name, so a deliberate pause neither looks damaged nor gets silently undone.
fn runtime_file(bin: &Path, path: &str, paused: bool) -> PathBuf {
    if paused && path.eq_ignore_ascii_case("dwmapi.dll") {
        bin.join("dwmapi.dll.disabled")
    } else {
        bin.join(path)
    }
}

/// The UE4SS settings file the game will read: beside the chosen executable
/// when the player launches one directly, else in the detected install.
fn ue4ss_settings_file(settings: &LauncherSettings) -> Option<PathBuf> {
    let custom_bin = (settings.launch_method == "exe")
        .then(|| settings.custom_exe_path.as_deref())
        .flatten()
        .and_then(|exe| Path::new(exe).parent().map(Path::to_path_buf));
    custom_bin
        .into_iter()
        .chain(get_bin_dir())
        .map(|bin| bin.join("ue4ss").join("UE4SS-settings.ini"))
        .find(|ini| ini.exists())
}

/// `ini` with `[Debug] ConsoleEnabled` set to `show`, everything else left as
/// it was.
fn with_console_enabled(ini: &str, show: bool) -> String {
    with_ini_value(ini, "Debug", "ConsoleEnabled", if show { "1" } else { "0" })
}

/// The fewest seconds UE4SS may scan before giving up. Its FName::FName
/// check passes only once the engine ticks, ~20 s into a launch on a fast
/// PC; with UE4SS's stock 30 a slower one gives up first, and no Lua mod
/// runs at all (playtest, 2026-10-03: the lobby showed, its buttons were
/// dead). A failed scan costs this long only when UE4SS is broken anyway.
const MIN_SECONDS_TO_SCAN: u32 = 120;

/// `ini` with `[General] SecondsToScanBeforeGivingUp` at least
/// [`MIN_SECONDS_TO_SCAN`]. A longer timeout the player chose is kept.
fn with_scan_time_floor(ini: &str) -> String {
    let current = ini_value(ini, "General", "SecondsToScanBeforeGivingUp")
        .and_then(|v| v.parse::<u32>().ok());
    match current {
        Some(seconds) if seconds >= MIN_SECONDS_TO_SCAN => ini.to_string(),
        _ => with_ini_value(ini, "General", "SecondsToScanBeforeGivingUp", &MIN_SECONDS_TO_SCAN.to_string()),
    }
}

/// Whether `line` is `key = ...`, ignoring case and spacing.
fn is_ini_key(line: &str, key: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
}

/// The value of `[section] key`, trimmed; `None` when it is not set there.
fn ini_value(ini: &str, section: &str, key: &str) -> Option<String> {
    let header = format!("[{section}]");
    let mut in_section = false;
    for line in ini.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed.eq_ignore_ascii_case(&header);
        } else if in_section && is_ini_key(trimmed, key) {
            return trimmed.split_once('=').map(|(_, v)| v.trim().to_string());
        }
    }
    None
}

/// `ini` with `[section] key` set to `value`, everything else left as it
/// was. The file is seed state the player may have tuned, so this edits the
/// one key rather than writing a fresh file. A missing key goes at the end
/// of its section, and a missing section at the end of the file.
fn with_ini_value(ini: &str, section: &str, key: &str, value: &str) -> String {
    let entry = format!("{key} = {value}");
    let header = format!("[{section}]");
    let newline = if ini.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(ini.len() + entry.len() + 16);
    let mut in_section = false;
    let mut section_seen = false;
    let mut written = false;

    for line in ini.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let trimmed = body.trim();
        if trimmed.starts_with('[') {
            // Leaving the section without having met the key: add it there.
            if in_section && !written {
                out.push_str(&entry);
                out.push_str(newline);
                written = true;
            }
            in_section = trimmed.eq_ignore_ascii_case(&header);
            section_seen |= in_section;
        } else if in_section && !written && is_ini_key(trimmed, key) {
            out.push_str(&entry);
            out.push_str(&line[body.len()..]);
            written = true;
            continue;
        }
        out.push_str(line);
    }

    if !written {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        if !section_seen {
            out.push_str(&header);
            out.push_str(newline);
        }
        out.push_str(&entry);
        out.push_str(newline);
    }
    out
}

/// `ini` with `[General] EnableHotReloadSystem` off. Ctrl+R reloads every
/// Lua mod, and the native halves they load had hooks in the game: a reload
/// mid-match crashed the host (two PCs, 2026-10-03). The DLLs now pin
/// themselves, but a player has no use for a reload, and a stray Ctrl+R
/// still restarts every mod in the middle of a game.
fn with_hot_reload_off(ini: &str) -> String {
    with_ini_value(ini, "General", "EnableHotReloadSystem", "0")
}

/// Everything the launcher keeps in the player's UE4SS settings.
fn with_launcher_settings(ini: &str, show_console: bool) -> String {
    with_hot_reload_off(&with_scan_time_floor(&with_console_enabled(ini, show_console)))
}

/// Bring the installed UE4SS settings in line with what the launcher needs:
/// the player's console choice, the scan-time floor and no hot reload. UE4SS
/// reads the file once at startup, so this has to land before the game
/// starts; with no UE4SS installed there is nothing to do.
fn apply_ue4ss_settings(settings: &LauncherSettings) -> Result<(), String> {
    let Some(path) = ue4ss_settings_file(settings) else {
        return Ok(());
    };
    let ini = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    let updated = with_launcher_settings(&ini, settings.show_ue4ss_console);
    if updated != ini {
        fs::write(&path, updated)
            .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;
    }
    Ok(())
}

/// The start-up logos: `Content/Movies/LogoParade.mp4`, a loose file the
/// game plays before the main menu. Moved aside (`.mjolnir-skip`) the game
/// goes straight on; the main menu, its background video and the mission
/// pre-renders are other files (PC 1, 2026-10-25: 49 s to the main menu, 28 s
/// without it). A game update or a file check puts the movie back, so this
/// runs on every launch as well as on toggle.
const INTRO_MOVIE: &str = "Meteorite/Content/Movies/LogoParade.mp4";
const INTRO_ASIDE: &str = "Meteorite/Content/Movies/LogoParade.mp4.mjolnir-skip";

fn set_intro_skipped(install: &Path, skip: bool) -> Result<(), String> {
    let movie = install.join(INTRO_MOVIE);
    let aside = install.join(INTRO_ASIDE);
    if skip {
        if movie.exists() {
            // An update brought it back beside our copy: the new one wins.
            if aside.exists() {
                fs::remove_file(&aside).map_err(|e| format!("Failed to remove {}: {}", aside.display(), e))?;
            }
            fs::rename(&movie, &aside).map_err(|e| format!("Failed to move {} aside: {}", movie.display(), e))?;
        }
    } else if aside.exists() && !movie.exists() {
        fs::rename(&aside, &movie).map_err(|e| format!("Failed to restore {}: {}", movie.display(), e))?;
    }
    Ok(())
}

fn apply_intro(settings: &LauncherSettings) -> Result<(), String> {
    match find_game_install() {
        Some((install, _)) => set_intro_skipped(&install, settings.skip_intro),
        None => Ok(()),
    }
}

/// Save the intro choice on its own and apply it at once, so it holds when
/// the game is started from Steam.
#[tauri::command]
fn set_skip_intro(skip: bool) -> Result<(), String> {
    let mut settings = load_settings();
    settings.skip_intro = skip;
    save_settings(settings.clone())?;
    apply_intro(&settings)
}

/// Unreal's per-user engine settings, below `%LOCALAPPDATA%`. Both the
/// Steam and the Xbox app's build read it at start-up and never write it. It deletes an override put in
/// its own `Saved/Config/Windows/Engine.ini`.
const USER_ENGINE_INI: &str = "Unreal Engine/Engine/Config/UserEngine.ini";
const SHADER_ID_SECTION: &str = "AdvancedShaderDelivery";
const SHADER_ID_KEY: &str = "ApplicationGuid";
/// Not a GUID on purpose: the game then leaves its Direct3D identity unset.
const SHADER_ID_OFF: &str = "Disabled";

/// `ini` without our override, and without its section if nothing else is in
/// it. A value somebody else set is left alone.
fn without_shader_override(ini: &str) -> String {
    if ini_value(ini, SHADER_ID_SECTION, SHADER_ID_KEY).as_deref() != Some(SHADER_ID_OFF) {
        return ini.to_string();
    }
    let header = format!("[{SHADER_ID_SECTION}]");
    let (mut out, mut section) = (String::new(), String::new());
    let mut in_section = false;
    let close = |out: &mut String, section: &mut String| {
        if section.lines().skip(1).any(|l| !l.trim().is_empty()) {
            out.push_str(section);
        }
        section.clear();
    };
    for line in ini.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            close(&mut out, &mut section);
            in_section = trimmed.eq_ignore_ascii_case(&header);
        }
        if !in_section {
            out.push_str(line);
        } else if !is_ini_key(trimmed, SHADER_ID_KEY) {
            section.push_str(line);
        }
    }
    close(&mut out, &mut section);
    out
}

/// Keep the Direct3D shader cache from one start of the game to the next.
///
/// Windows stores an application version with each game's shader cache and
/// empties the cache when a device is created with a different one. At
/// start-up the DLSS plugin creates test devices before the game has set its
/// identity (version 0), then the real device has the build's version, so
/// the cache is emptied every time. CU4 did the same, but its Direct3D
/// runtime (1.619.1) kept version 0 throughout; CU5's (1.619.5) does not.
/// With no valid GUID the game never sets an identity and the version stays
/// 0, as on CU4. See docs/shader_cache.md.
fn set_shader_cache_kept(local: &Path, keep: bool) -> Result<(), String> {
    let path = local.join(USER_ENGINE_INI);
    let ini = match fs::read_to_string(&path) {
        Ok(ini) => ini,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Failed to read {}: {}", path.display(), e)),
    };
    let updated = if keep {
        with_ini_value(&ini, SHADER_ID_SECTION, SHADER_ID_KEY, SHADER_ID_OFF)
    } else {
        without_shader_override(&ini)
    };
    if updated == ini {
        return Ok(());
    }
    if updated.trim().is_empty() {
        fs::remove_file(&path)
            .map_err(|e| format!("Failed to remove {}: {}", path.display(), e))?;
        // Config, Engine, Unreal Engine: `remove_dir` only takes empty ones.
        for dir in path.ancestors().skip(1).take(3) {
            if fs::remove_dir(dir).is_err() {
                break;
            }
        }
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Failed to create {}: {}", dir.display(), e))?;
    }
    fs::write(&path, updated).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

/// Windows only: under Proton the game has no Direct3D runtime cache.
fn apply_shader_cache_fix(keep: bool) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let local = dirs::data_local_dir().ok_or("Cannot locate local application data.")?;
    set_shader_cache_kept(&local, keep)
}

/// Save the shader cache choice on its own and apply it at once, so it holds
/// when the game is started from Steam.
#[tauri::command]
fn set_keep_shader_cache(keep: bool) -> Result<(), String> {
    let mut settings = load_settings();
    settings.keep_shader_cache = keep;
    save_settings(settings)?;
    apply_shader_cache_fix(keep)
}

// ─── Existing commands ──────────────────────────────────────────────────

#[tauri::command]
fn detect_game() -> GameInfo {
    match find_game_install() {
        Some((install_path, _platform)) => {
            let bin_dir = binaries_dir(&install_path);
            let ue4ss_dir = bin_dir.join("ue4ss");
            let mods_dir = ue4ss_dir.join("Mods");

            GameInfo {
                found: true,
                install_path: Some(install_path.to_string_lossy().to_string()),
                ue4ss_installed: ue4ss_dir.exists()
                    && ue4ss_dir.join("UE4SS-settings.ini").exists(),
                mods_path: if mods_dir.exists() {
                    Some(mods_dir.to_string_lossy().to_string())
                } else {
                    None
                },
            }
        }
        None => GameInfo {
            found: false,
            install_path: None,
            ue4ss_installed: false,
            mods_path: None,
        },
    }
}

/// Parse mods.txt into a list of ModEntry
fn parse_mods_txt(mods_dir: &Path) -> Vec<ModEntry> {
    let mods_txt = mods_dir.join("mods.txt");
    let mut entries = Vec::new();

    if let Ok(content) = fs::read_to_string(&mods_txt) {
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
                continue;
            }

            // Format: ModName : 1  (or 0 for disabled)
            let parts: Vec<&str> = trimmed.splitn(2, ':').collect();
            if parts.len() == 2 {
                let name = parts[0].trim().to_string();
                let enabled = parts[1].trim() == "1";

                // Try to read description from the mod's main.lua
                let description = read_mod_description(mods_dir, &name);
                let version = read_mod_version(mods_dir, &name);
                let has_settings = mod_settings::has_settings(mods_dir, &name);

                entries.push(ModEntry {
                    name,
                    enabled,
                    description,
                    version,
                    has_settings,
                });
            }
        }
    }

    entries
}

/// Check if a comment line contains meaningful description text.
fn is_meaningful_description(text: &str) -> bool {
    let cleaned = text.trim();

    if cleaned.is_empty() {
        return false;
    }

    // Lines that are just brackets like [[ or ]]
    if cleaned.chars().all(|c| c == '[' || c == ']') {
        return false;
    }

    // Lines that are just separator characters like ####, ====, ----
    if cleaned.len() >= 3 && cleaned.chars().all(|c| c == '#' || c == '=' || c == '-' || c == '*') {
        return false;
    }

    // Must contain at least one alphabetic character to be a real description
    cleaned.chars().any(|c| c.is_alphabetic())
}

fn read_mod_description(mods_dir: &Path, mod_name: &str) -> String {
    let main_lua = mods_dir.join(mod_name).join("Scripts/main.lua");
    if let Ok(content) = fs::read_to_string(&main_lua) {
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("--") && !trimmed.starts_with("---") {
                let comment_text = trimmed.trim_start_matches('-').trim();
                if is_meaningful_description(comment_text) {
                    return comment_text.to_string();
                }
            }
        }
    }
    format!("{} mod", mod_name)
}

fn read_mod_version(mods_dir: &Path, mod_name: &str) -> String {
    let main_lua = mods_dir.join(mod_name).join("Scripts/main.lua");
    if let Ok(content) = fs::read_to_string(&main_lua) {
        for line in content.lines() {
            if line.contains("VERSION") && line.contains("=") {
                if let Some(ver) = line.split('"').nth(1) {
                    return ver.to_string();
                }
            }
        }
    }
    "1.0.0".to_string()
}

/// Every Lua mod UE4SS can see: the `mods.txt` entries in their order, then
/// the mod folders `mods.txt` does not name, by name. UE4SS starts one of
/// those only when it carries an `enabled.txt`, so that is what `enabled`
/// says for them. Without these rows a mod that lost its `mods.txt` line was
/// on disk, off, and nowhere in the launcher to switch back on.
pub(crate) fn list_script_mods(mods_dir: &Path) -> Vec<ModEntry> {
    let mut entries = parse_mods_txt(mods_dir);
    let Ok(dirs) = fs::read_dir(mods_dir) else {
        return entries;
    };
    let mut unlisted: Vec<ModEntry> = dirs
        .flatten()
        .filter(|d| d.path().join("Scripts").is_dir())
        .filter_map(|d| d.file_name().into_string().ok())
        .filter(|name| !entries.iter().any(|e| e.name == *name))
        .map(|name| ModEntry {
            enabled: mods_dir.join(&name).join("enabled.txt").is_file(),
            description: read_mod_description(mods_dir, &name),
            version: read_mod_version(mods_dir, &name),
            has_settings: mod_settings::has_settings(mods_dir, &name),
            name,
        })
        .collect();
    unlisted.sort_by(|a, b| a.name.cmp(&b.name));
    entries.extend(unlisted);
    entries
}

#[tauri::command]
fn get_mods() -> Vec<ModEntry> {
    if let Some((install_path, _)) = find_game_install() {
        let mods_dir = mods_dir(&install_path);
        if mods_dir.exists() {
            return list_script_mods(&mods_dir);
        }
    }
    Vec::new()
}

#[tauri::command]
fn toggle_mod(name: String, enabled: bool) -> Result<(), String> {
    let (install_path, _) = find_game_install().ok_or("Game not found")?;
    set_mod_enabled(&mods_dir(&install_path), &name, enabled)?;
    Ok(())
}

/// Switch a mod on or off in `mods.txt`, adding its line when there is none.
/// Returns whether a line was added.
///
/// UE4SS starts only the mods `mods.txt` names (or that carry an
/// `enabled.txt`), so rewriting existing lines alone left a mod whose line
/// had gone missing off for good: a player's lobby never started, the
/// launcher listed nothing to switch on, and "Install multiplayer" saw the
/// folder and called it installed. A missing file is created only to switch
/// a mod on: the runtime install seeds `mods.txt` only when it is absent.
pub(crate) fn set_mod_enabled(mods_dir: &Path, name: &str, enabled: bool) -> Result<bool, String> {
    let mods_txt = mods_dir.join("mods.txt");
    let content = match fs::read_to_string(&mods_txt) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && enabled => String::new(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    };
    let line_for = || format!("{} : {}", name, if enabled { "1" } else { "0" });

    let mut found = false;
    let mut lines: Vec<String> = content
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if let Some(mod_name) = trimmed.split(':').next() {
                if mod_name.trim() == name {
                    found = true;
                    return line_for();
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.push(line_for());
    }

    let newline = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let mut new_content = lines.join(newline);
    if content.ends_with('\n') || !found {
        new_content.push_str(newline);
    }
    // A failed helper installation or mod toggle must leave the rest of the
    // player's mod list intact, even when a write runs out of space.
    if new_content != content {
        use std::io::Write;
        let mut staged = tempfile::NamedTempFile::new_in(mods_dir).map_err(|e| e.to_string())?;
        staged.write_all(new_content.as_bytes()).map_err(|e| e.to_string())?;
        staged.persist(&mods_txt).map_err(|e| e.to_string())?;
    }
    Ok(!found)
}

/// Read only the saved preferences. Install discovery needs this path
/// before it can resolve the launch method for the current build.
fn load_settings() -> LauncherSettings {
    let path = settings_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(settings) = serde_json::from_str::<LauncherSettings>(&content) {
            return settings;
        }
    }
    LauncherSettings::default()
}

/// Windows display language, independent of the user's region, number
/// format, keyboard and Halo language. The webview supplies the fallback.
#[tauri::command]
fn system_ui_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut name = [0_u16; 85]; // LOCALE_NAME_MAX_LENGTH, including the terminator
        // SAFETY: A LANGID with the default sort order has the same numeric
        // value as its LCID. The buffer is writable for the supplied length.
        let size = unsafe {
            LCIDToLocaleName(
                u32::from(GetUserDefaultUILanguage()),
                name.as_mut_ptr(),
                name.len() as i32,
                0,
            )
        };
        if size > 1 {
            return String::from_utf16(&name[..size as usize - 1]).ok();
        }
    }
    None
}

#[tauri::command]
async fn get_settings() -> Result<LauncherSettings, String> {
    tauri::async_runtime::spawn_blocking(load_settings)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

fn save_settings(settings: LauncherSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}

/// What the Launch settings page shows: the copies on this PC and the one the
/// next launch starts.
#[derive(Debug, Serialize)]
struct LaunchOptions {
    steam: Option<String>,
    gamepass: Option<String>,
    /// "steam" | "gamepass" | "exe", or none when no copy was found.
    active: Option<&'static str>,
    custom_exe: Option<String>,
    /// The folder was set by hand in Installation, so only that copy counts.
    folder_set: bool,
    /// Starts with `-noeac` because mods are in the folder.
    modded: bool,
    /// Why the next launch would fail, when that is already known.
    problem: Option<String>,
}

fn launch_options() -> LaunchOptions {
    let launch = LaunchContext::detect();
    let folder_set = manual_install().is_some();
    let found = launch.install.as_ref();
    let is_xbox = found.is_some_and(|(_, platform)| platform == "gamepass");
    let show = |root: PathBuf| root.to_string_lossy().into_owned();
    let (steam, gamepass) = if folder_set {
        let root = found.map(|(root, _)| show(root.clone()));
        if is_xbox { (None, root) } else { (root, None) }
    } else {
        // A folder an uninstall left behind is not a copy to offer.
        let game = |root: Option<PathBuf>| root.filter(|r| has_game_exe(r)).map(show);
        (game(find_steam_install()), game(find_xbox_install()))
    };
    let custom_exe = launch.settings.custom_exe().map(str::to_string);
    let active = if custom_exe.is_some() {
        Some("exe")
    } else {
        found.map(|_| if is_xbox { "gamepass" } else { "steam" })
    };
    LaunchOptions {
        steam,
        gamepass,
        active,
        folder_set,
        modded: launch.prepare_mods(),
        problem: direct_exe(custom_exe.as_deref(), found.map(|(root, _)| root.as_path())).err(),
        custom_exe,
    }
}

#[tauri::command]
async fn get_launch_options() -> Result<LaunchOptions, String> {
    tauri::async_runtime::spawn_blocking(launch_options)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

/// Choose the store to launch, or a specific EXE. Saves only that choice.
#[tauri::command]
async fn set_launch_method(method: String, exe: Option<String>) -> Result<LaunchOptions, String> {
    tauri::async_runtime::spawn_blocking(move || {
        match method.as_str() {
            "steam" | "gamepass" => {}
            "exe" => {
                direct_exe(Some(exe.as_deref().unwrap_or_default()), None)?;
            }
            _ => return Err(format!("Unknown launch method: {method}")),
        }
        let mut settings = load_settings();
        settings.custom_exe_path = exe.filter(|_| method == "exe");
        settings.launch_method = method;
        save_settings(settings)?;
        Ok(launch_options())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

/// Save the console choice on its own and write it to UE4SS straight away, so
/// it holds when the game is started from Steam rather than the launcher.
/// Only this field changes, so an unsaved edit elsewhere on the Settings page
/// is not saved behind the player's back.
#[tauri::command]
fn set_ue4ss_console(show: bool) -> Result<(), String> {
    let mut settings = load_settings();
    settings.show_ue4ss_console = show;
    save_settings(settings.clone())?;
    apply_ue4ss_settings(&settings)
}

#[tauri::command]
fn get_build_info() -> BuildInfo {
    let game_info = detect_game();
    let mods = get_mods();

    BuildInfo {
        launcher_version: env!("CARGO_PKG_VERSION").to_string(),
        game_found: game_info.found,
        install_path: game_info.install_path,
        install_source: match (manual_install(), game_info.found) {
            (Some((_, source)), _) => source.to_string(),
            (None, true) => install_source::AUTO.to_string(),
            (None, false) => install_source::NONE.to_string(),
        },
        ue4ss_installed: game_info.ue4ss_installed,
        mods_path: game_info.mods_path,
        mods_count: mods.len(),
    }
}

// ─── Manual install location ────────────────────────────────────────────

/// What a candidate folder turns out to be, so the player can see what they
/// picked before it becomes the location everything else writes into.
#[derive(Debug, Serialize)]
pub struct InstallPathCheck {
    pub valid: bool,
    /// The install root the pick resolved to, which may be a parent of it.
    pub resolved: Option<String>,
    pub ue4ss_installed: bool,
    /// Why it was refused, or what was found when it was accepted.
    pub message: String,
}

#[tauri::command]
fn check_install_path(path: String) -> InstallPathCheck {
    match resolve_install_root(&path) {
        Some(root) => {
            let bin_dir = binaries_dir(&root);
            let (dll_installed, _) = check_ue4ss_dll(&bin_dir);
            let ue4ss_installed = dll_installed && bin_dir.join("ue4ss").exists();
            let resolved = root.to_string_lossy().to_string();
            let asked = path.trim().trim_matches('"').trim_end_matches(['\\', '/']);
            let message = if resolved.eq_ignore_ascii_case(asked) {
                "Halo Campaign Evolved found here.".to_string()
            } else {
                // Say so plainly: the folder that gets saved is not the one
                // they clicked, and that difference is worth seeing now.
                format!("Halo Campaign Evolved found. Using the install root: {resolved}")
            };
            InstallPathCheck {
                valid: true,
                resolved: Some(resolved),
                ue4ss_installed,
                message,
            }
        }
        None => InstallPathCheck {
            valid: false,
            resolved: None,
            ue4ss_installed: false,
            message: format!(
                "No Halo Campaign Evolved install at {}. Pick the folder holding \
                 Meteorite\\Binaries — usually the one named \"Halo Campaign \
                 Evolved\", or its Content folder for the Xbox app version.",
                path.trim()
            ),
        },
    }
}

/// Set (or, with `None`, clear) the manual install location.
///
/// Clearing hands the job back to detection rather than leaving the launcher
/// with nothing, so there is always a way out of a bad path.
#[tauri::command]
fn set_install_path(path: Option<String>) -> Result<InstallStatus, String> {
    let resolved = match path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            let root = resolve_install_root(p).ok_or_else(|| check_install_path(p.to_string()).message)?;
            Some(root.to_string_lossy().to_string())
        }
        None => None,
    };

    let mut settings = load_settings();
    settings.install_path = resolved;
    save_settings(settings)?;
    Ok(get_install_status())
}

/// The stamp file kept inside `ue4ss/cache` to detect when the game
/// executable changed on disk (UE4SS's `InvalidateCacheIfDLLDiffers` watches
/// `UE4SS.dll`, not `HaloCampaignEvolved.exe`).
const UE4SS_CACHE_EXE_STAMP: &str = ".mjolnir-exe-stamp";

/// Best-effort PE `TimeDateStamp` from the first 4 KiB of an executable on disk.
fn read_pe_timestamp_prefix(path: &Path) -> Option<u32> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n = file.read(&mut buf).ok()?;
    let head = &buf[..n];
    if head.get(0..2) != Some(b"MZ") {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(head.get(0x3c..0x40)?.try_into().ok()?) as usize;
    if head.get(e_lfanew..e_lfanew + 4) != Some(b"PE\0\0") {
        return None;
    }
    let ts_off = e_lfanew + 8;
    Some(u32::from_le_bytes(head.get(ts_off..ts_off + 4)?.try_into().ok()?))
}

fn find_game_exe_in_bin(bin_dir: &Path) -> Option<PathBuf> {
    [
        GAME_EXE,
        "Meteorite-Win64-Shipping.exe",
        "Meteorite-WinGDK-Shipping.exe",
    ]
    .iter()
    .map(|name| bin_dir.join(name))
    .find(|p| p.is_file())
}

fn exe_cache_fingerprint(exe: &Path) -> Result<String, String> {
    let meta = fs::metadata(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(GAME_EXE);
    let stamp = read_pe_timestamp_prefix(exe)
        .map(|ts| format!("{ts:08x}"))
        .unwrap_or_else(|| "none".to_string());
    Ok(format!("{name}:{}:{mtime}:{stamp}", meta.len()))
}

/// Clear `ue4ss/cache` whenever the game executable changes so UE4SS never
/// reuses stale AOB scan results across game updates.
pub(crate) fn invalidate_ue4ss_cache_if_exe_changed(install_root: &Path) -> Result<bool, String> {
    let bin_dir = binaries_dir(install_root);
    let cache_dir = bin_dir.join("ue4ss").join("cache");
    if !cache_dir.is_dir() {
        return Ok(false);
    }
    let Some(exe) = find_game_exe_in_bin(&bin_dir) else {
        return Ok(false);
    };
    let fingerprint = exe_cache_fingerprint(&exe)?;
    let stamp_path = cache_dir.join(UE4SS_CACHE_EXE_STAMP);
    if fs::read_to_string(&stamp_path).ok().as_deref() == Some(fingerprint.as_str()) {
        return Ok(false);
    }
    for entry in fs::read_dir(&cache_dir).map_err(|e| format!("{}: {e}", cache_dir.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", cache_dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        } else {
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    fs::write(&stamp_path, &fingerprint).map_err(|e| format!("{}: {e}", stamp_path.display()))?;
    Ok(true)
}

fn is_protected_launcher_exe(exe: &Path) -> bool {
    exe.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("start_protected_game.exe"))
}

/// How the next launch goes. The saved store picks the copy of the game; what
/// is in that copy's folder picks how it starts:
///
/// * **Mods in the folder:** the game's own exe with `-noeac`, on either
///   store. Easy Anti-Cheat never runs over mod files.
/// * **No mods, or mods set aside:** the store's protected start.
///
/// A hand-picked EXE always starts with `-noeac`, and so does a copy outside
/// any store until its mods are set aside: the store would start its own copy
/// instead. `launch_method` here is the
/// resolved one ("exe" for any `-noeac` start of the exe), and is not saved.
struct LaunchContext {
    settings: LauncherSettings,
    install: Option<(PathBuf, String)>,
    status: eac::EacStatus,
    /// The Xbox app's build, started inside its package with `-noeac`
    /// (docs/game_pass.md): the Xbox app's own start runs
    /// `start_protected_game.exe` and so Easy Anti-Cheat, and the exe does not
    /// run outside its package.
    in_package: Option<PathBuf>,
}

impl LaunchContext {
    fn detect() -> Self {
        Self::new(load_settings(), find_game_install())
    }

    fn new(mut settings: LauncherSettings, install: Option<(PathBuf, String)>) -> Self {
        let status = match &install {
            Some((root, _)) => eac::detect_eac_status(root),
            None => eac::EacStatus {
                safe_for_online: true,
                ..Default::default()
            },
        };
        let xbox_root = install.as_ref().filter(|(_, platform)| platform == "gamepass").map(|(root, _)| root.clone());
        let in_package = if let Some(exe) = settings.custom_exe() {
            resolve_install_root(exe).filter(|root| is_xbox_build(root))
        } else {
            settings.custom_exe_path = None;
            if install.is_some() {
                let modded = status.eac_present && !status.safe_for_online;
                // Before CU5 a store start also takes mods; an old "launch the
                // EXE" choice is kept there, except for the Xbox app's exe.
                let old_exe = !status.eac_present && settings.launch_method == "exe" && xbox_root.is_none();
                let loose = status.eac_present
                    && !status.mods_set_aside()
                    && install.as_ref().is_some_and(|(_, platform)| platform == "manual");
                settings.launch_method = if modded || old_exe || loose {
                    "exe"
                } else if xbox_root.is_some() {
                    "gamepass"
                } else {
                    "steam"
                }
                .into();
            }
            xbox_root.filter(|_| settings.launch_method == "exe")
        };
        Self { settings, install, status, in_package }
    }

    fn direct(&self) -> bool {
        self.settings.launch_method == "exe"
    }

    fn prepare_mods(&self) -> bool {
        !self.status.eac_present || (self.direct() && !self.status.mods_set_aside())
    }

    /// Protected play, a clean game and an explicitly disabled UE4SS must
    /// never cause a multiplayer install. Only target the active game copy.
    fn multiplayer_mods(&self) -> Option<PathBuf> {
        let (root, _) = self.install.as_ref()?;
        let bin = binaries_dir(root);
        (self.prepare_mods() && !self.status.mods_set_aside()
            && check_ue4ss_dll(&bin).1 && bin.join("ue4ss").is_dir())
            .then(|| mods_dir(root))
    }

    fn command(
        &self,
        ensure_steam: impl FnOnce() -> Result<(), String>,
    ) -> Result<std::process::Command, String> {
        use std::process::Command;
        let root = self.install.as_ref().map(|(root, _)| root.as_path());
        if self.direct() {
            let exe = direct_exe(self.settings.custom_exe(), root)?;
            if let Some(root) = &self.in_package {
                return package_command(root);
            }
            let platform = self.install.as_ref().map_or("unknown", |(_, p)| p.as_str());
            let mut cmd = Command::new(&exe);
            cmd.current_dir(exe.parent().unwrap_or(&exe)).arg("-noeac");
            if direct_exe_needs_steam_env(&exe, platform) {
                ensure_steam()?;
                cmd.env("SteamAppId", STEAM_APP_ID)
                    .env("SteamGameId", STEAM_APP_ID);
            }
            return Ok(cmd);
        }

        let method = self.settings.launch_method.as_str();
        if root.is_none() && matches!(method, "steam_protected" | "gamepass") {
            return Err("Halo: Campaign Evolved was not found on this PC. Choose its folder in Launcher settings → Installation.".into());
        }
        eac::check_launch_safety(&self.status, method)?;
        if method == "gamepass" {
            // Windows starts the packaged Xbox app by its app user model id.
            let app_id = root.and_then(xbox_app_id).unwrap_or_else(|| XBOX_APP_ID.to_string());
            let mut cmd = Command::new("explorer.exe");
            cmd.arg(format!("shell:AppsFolder\\{app_id}"));
            return Ok(cmd);
        }

        // CU4 and undetected installs still start through Steam. Its run URL
        // forwards arguments. Reserve rungameid for a clean protected launch.
        let uri = if self.prepare_mods() {
            format!("steam://run/{STEAM_APP_ID}//-noeac/")
        } else {
            format!("steam://rungameid/{STEAM_APP_ID}")
        };
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", &uri]);
        Ok(cmd)
    }
}

/// PowerShell's `Invoke-CommandInDesktopPackage`, starting the Xbox app's exe
/// with `-noeac` inside its package: there it signs in to Xbox as usual, and
/// no Easy Anti-Cheat bootstrapper runs. (Started outside its package, the
/// exe does not run; started by its app id, it runs under the bootstrapper.)
fn package_command(root: &Path) -> Result<std::process::Command, String> {
    let app_id = xbox_app_id(root).unwrap_or_else(|| XBOX_APP_ID.to_string());
    let (family, app) = app_id.split_once('!').ok_or("The Xbox app's id could not be read.")?;
    let exe = find_game_exe_in_bin(&binaries_dir(root)).ok_or("The Xbox app's game exe was not found.")?;
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let script = format!(
        "try {{ Invoke-CommandInDesktopPackage -PackageFamilyName {} -AppId {} -Command {} -Args '-noeac' -ErrorAction Stop }} \
         catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}",
        quote(family),
        quote(app),
        quote(&exe.to_string_lossy()),
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd)
}

/// Run [`package_command`] and say why if Windows refuses it. PowerShell exits
/// as soon as the game is started, not when it closes. Its errors go to a file
/// rather than a pipe, which the game could inherit and hold open.
fn run_package_command(mut command: std::process::Command) -> Result<(), String> {
    let log = std::env::temp_dir().join(format!("mjolnir-package-start-{}.txt", std::process::id()));
    let file = fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut child = command
        .stderr(file)
        .spawn()
        .map_err(|e| format!("Failed to start the Xbox app's copy of the game: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) => {
                let bytes = fs::read(&log).unwrap_or_default();
                let why = String::from_utf8_lossy(&bytes).trim().to_string();
                break Err(format!("Windows could not start the Xbox app's copy of the game. {why}"));
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            // Normally done in a second. Stuck means Windows is showing an
            // error of its own, so do not leave it to pile up on a retry.
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break if game_running() {
                    Ok(())
                } else {
                    Err("Windows did not start the Xbox app's copy of the game in time. Open the Xbox app, check the game there, then try again.".into())
                };
            }
        }
    };
    let _ = fs::remove_file(&log);
    result
}

/// The Xbox app's sign-in helper. When it is needed the game's exe shows for a
/// few seconds, starts this and closes.
const XBOX_IDENTITY_HELPER: &str = "gamelaunchhelper.exe";

/// The first in-package start on a PC can stop after the Xbox app's own
/// identity repair, with no game started. One more start then runs the game.
/// Waits off the launcher's threads.
fn retry_package_start(root: PathBuf) {
    std::thread::spawn(move || {
        const EVERY: u64 = 2;
        let looks = std::iter::repeat_with(|| {
            std::thread::sleep(std::time::Duration::from_secs(EVERY));
            (game_running(), images_running(&[XBOX_IDENTITY_HELPER.to_string()]))
        });
        // The helper can wait on the player, so allow ten minutes.
        if !package_start_needs_retry(looks.take(300)) {
            return;
        }
        eprintln!("xbox app: the game did not start; starting it again");
        if let Err(e) = package_command(&root).and_then(run_package_command) {
            eprintln!("xbox app: {e}");
        }
    });
}

/// Whether to start the game again, from what is running every two seconds as
/// (game, identity helper). Again once the helper has closed and left no game,
/// or when neither showed up in 90 seconds. Never while the helper is open, and
/// never for a game that ran without it: the player closed that one.
fn package_start_needs_retry(looks: impl Iterator<Item = (bool, bool)>) -> bool {
    let (mut helped, mut game_for, mut idle_for) = (false, 0, 0);
    for (game, helper) in looks {
        helped |= helper;
        if helper {
            (game_for, idle_for) = (0, 0);
        } else if game {
            game_for += 1;
            idle_for = 0;
            // Before the helper, the exe can live 20 seconds and still close
            // for it. After it, the game that stays up is the real one.
            if game_for >= if helped { 10 } else { 45 } {
                return false;
            }
        } else {
            idle_for += 1;
            if helped && idle_for >= 3 {
                return true;
            }
            if !helped && game_for > 0 && idle_for >= 5 {
                return false;
            }
            if idle_for >= 45 {
                return true;
            }
        }
    }
    false
}

fn direct_exe(custom: Option<&str>, root: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = custom {
        let exe = PathBuf::from(path.trim().trim_matches('"'));
        if is_protected_launcher_exe(&exe) {
            return Err("Choose HaloCampaignEvolved.exe instead. For protected play, stop using a specific EXE and set aside your mods.".into());
        }
        if !exe.is_file() {
            return Err(format!("Executable not found: {}", exe.display()));
        }
        return Ok(exe);
    }
    if let Some(root) = root {
        let bin = binaries_dir(root);
        if let Some(exe) = find_game_exe_in_bin(&bin).or_else(|| {
            [bin.join("Meteorite.exe"), root.join("Meteorite.exe"), root.join("HaloCE.exe")]
                .into_iter()
                .find(|exe| exe.is_file())
        }) {
            return Ok(exe);
        }
    }
    Err(match root {
        Some(root) => format!(
            "HaloCampaignEvolved.exe is not in {}. Repair the game in Steam or the Xbox app, or choose another \
             folder in Launcher settings → Installation.",
            root.display()
        ),
        None => "Halo: Campaign Evolved was not found on this PC. Choose its folder in Launcher settings → Installation.".into(),
    })
}

fn direct_exe_needs_steam_env(exe: &Path, platform: &str) -> bool {
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    // A custom EXE can belong to a different install. Never ask a WinGDK
    // or standalone build to start Steam just because it was picked by hand.
    !lower.contains("wingdk")
        && (platform == "steam"
            || lower.contains("win64")
            || lower.contains("steamapps")
            || exe.with_file_name("steam_api64.dll").is_file())
}

#[tauri::command]
async fn launch_game(set_aside: Option<bool>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || start_game(set_aside.unwrap_or(false), || Ok(())))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

fn start_game(set_aside: bool, ready: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let launch = LaunchContext::detect();
    let mut command = launch.command(steam::ensure_ready)?;
    // A direct spawn would start a second copy if the game was already
    // open or started while Steam was signing in.
    if launch.direct() && game_running() {
        return ready();
    }
    let settings = &launch.settings;

    // The game about to start overwrites UE4SS.log, which is the only log a
    // crash report has. Kept first for a crash the watcher has not reached.
    crash::capture_logs();

    // For every launch, with or without mods: the unmodded game empties its
    // shader cache too. A failure costs a long shader load, not the launch.
    if let Err(e) = apply_shader_cache_fix(settings.keep_shader_cache) {
        eprintln!("shader cache: {e}");
    }

    if launch.prepare_mods() {
        // Recheck after the dialog, including launches resumed by the updater.
        // A failed check or a manual deletion must never silently start Halo.
        if let Some(mods) = launch.multiplayer_mods() {
            hub::multiplayer::check(&mods)?;
        }
        // Put back any hub container deleted from Paks by hand, and rebuild the
        // map registration (a game update replaces the tables it was built
        // from). A failure costs those mods, not the launch, so it is reported
        // and the game starts anyway.
        if let Err(e) = hub::prepare_launch() {
            if launch.multiplayer_mods().is_some() {
                hub::multiplayer::verify_runtime_mounts()
                    .map_err(|why| format!("{why} {e}"))?;
            }
            eprintln!("hub mods: {e}");
        }

        // Applied on every launch as well as on toggle: a reinstall, or a hand
        // edit, can leave the file saying otherwise. A failure costs the console
        // choice or the scan-time floor, not the launch, so the game starts anyway.
        if let Err(e) = apply_ue4ss_settings(settings) {
            eprintln!("ue4ss settings: {e}");
        }
        if let Some((install_path, _)) = &launch.install {
            match invalidate_ue4ss_cache_if_exe_changed(install_path) {
                Ok(true) => eprintln!("ue4ss cache: cleared stale AOB cache after game executable change"),
                Ok(false) => {}
                Err(e) => eprintln!("ue4ss cache: {e}"),
            }
        }
        // The same for the intro: a failure costs the skip, not the launch.
        if let Err(e) = apply_intro(settings) {
            eprintln!("skip intro: {e}");
        }
    }

    let spawn = || {
        ready()?;
        if let Some(root) = launch.in_package.clone() {
            run_package_command(command)?;
            retry_package_start(root);
            return Ok(());
        }
        command.spawn().map_err(|e| {
            format!("Failed to launch {}: {e}", command.get_program().to_string_lossy())
        })?;
        Ok(())
    };
    if set_aside && launch.prepare_mods() {
        let (root, _) = launch.install.as_ref().ok_or("The game was not found.")?;
        unsupported::start_without_extras(root, spawn)?;
    } else {
        spawn()?;
    }
    if !unsupported::status().is_empty() {
        unsupported::restore_after_game();
    }
    Ok(())
}

// ─── Joining a listed game (mjolnir://join links) ───────────────────────

/// The image names a running game shows under: the store launcher's exe and
/// the shipping builds `launch_game` falls back to, plus the player's own
/// EXE when selected. Not `HaloCE.exe`, which `launch_game` also tries: a
/// classic Halo CE running is not this game.
fn game_image_names(settings: &LauncherSettings) -> Vec<String> {
    let mut names: Vec<String> = [
        GAME_EXE,
        "Meteorite-Win64-Shipping.exe",
        "Meteorite-WinGDK-Shipping.exe",
        "Meteorite.exe",
    ]
    .iter()
    .map(|n| n.to_string())
    .collect();
    if let Some(name) = settings
        .custom_exe_path
        .as_deref()
        .filter(|_| settings.launch_method == "exe")
        .and_then(|p| Path::new(p.trim().trim_matches('"')).file_name())
    {
        names.push(name.to_string_lossy().into_owned());
    }
    names
}

/// Whether `tasklist /FO CSV /NH` output lists any of these image names.
/// Its first column is the quoted image name; the rest is ignored.
fn tasklist_lists(output: &str, names: &[String]) -> bool {
    output.lines().any(|line| {
        let image = line.trim().trim_start_matches('"');
        let image = image.split('"').next().unwrap_or_default();
        names.iter().any(|n| n.eq_ignore_ascii_case(image))
    })
}

/// Whether the game is running, from one `tasklist` (hidden: no console
/// flashes up over the launcher). False when it cannot tell.
pub(crate) fn game_running() -> bool {
    images_running(&game_image_names(&load_settings()))
}

fn images_running(names: &[String]) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return false;
        };
        tasklist_lists(&String::from_utf8_lossy(&out.stdout), names)
    }
    #[cfg(not(windows))]
    {
        let _ = names;
        false
    }
}

/// What `hub_join_lobby` did: started the game (`launched`), or left the
/// join for the game already running, which picks it up at its main menu.
#[derive(Debug, Serialize)]
pub struct JoinStart {
    pub launched: bool,
}

/// Join a listed game: leave the lobby id for MJOLNIRLobby
/// (`native\pending_join.txt`, docs/live_map_install.md "Joining from a
/// link"), and start the game if it is not running. The game does the rest
/// once the player is signed in at the main menu: it finds the lobby in
/// FIND GAMES and joins it, downloading the map first when it has to.
///
/// An error starting `not_ready:` means multiplayer is not installed
/// (`hub::multiplayer_ready`); the webview offers Install multiplayer.
#[tauri::command]
async fn hub_join_lobby(lobby: String, set_aside: Option<bool>) -> Result<JoinStart, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !links::valid_lobby(&lobby) {
            return Err(format!("{lobby:?} is not a lobby id"));
        }
        let lobby_dir = hub::multiplayer_ready().map_err(|e| format!("not_ready:{e}"))?;
        let queue = || {
            unsupported::require_clean()?;
            hub::write_pending_join(&lobby_dir, &lobby)
        };
        if game_running() {
            queue()?;
            return Ok(JoinStart { launched: false });
        }
        start_game(set_aside.unwrap_or(false), queue)?;
        Ok(JoinStart { launched: true })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

/// Discord only asks us to start the game. The running game's IPC callback
/// receives and validates the join secret, then uses the usual lobby queue.
/// Check again after preflight: a second invite or a Steam launch may have
/// started the game while the launcher was checking the installation.
#[tauri::command]
async fn discord_launch_game(set_aside: Option<bool>) -> Result<JoinStart, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let launched = start_game_once(set_aside.unwrap_or(false), || {
            unsupported::require_clean()?;
            hub::multiplayer_ready()
                .map(|_| ())
                .map_err(|e| format!("Multiplayer is not ready: {e}"))
        })?;
        Ok(JoinStart { launched })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

/// Start the game unless it runs or was started moments ago. `ready` is
/// asked only when it is about to start. Whether it started.
fn start_game_once(set_aside: bool, ready: impl FnOnce() -> Result<(), String>) -> Result<bool, String> {
    static START: std::sync::Mutex<discord_launch::LaunchGuard> =
        std::sync::Mutex::new(discord_launch::LaunchGuard::new());
    let mut guard = START.lock().unwrap_or_else(|e| e.into_inner());
    guard.start(std::time::Instant::now, game_running, || start_game(set_aside, ready))
}

/// Open a shared look (`mjolnir://look/<code>`): leave its code for the game
/// (`native\pending_look.txt`, docs/armory.md) and start the game if it is not
/// running. The game fetches the look, checks it and previews it; nothing is
/// equipped until the player presses Equip.
///
/// An error starting `not_ready:` names what is missing (`hub::look_ready`);
/// the webview offers `hub_prepare_look`. Play without mods, or with UE4SS
/// off, is the player's own choice and is refused without that offer.
#[tauri::command]
async fn hub_open_look(code: String, set_aside: Option<bool>) -> Result<JoinStart, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let code = links::look_code(&code).ok_or_else(|| format!("{code:?} is not a look code"))?;
        let launch = LaunchContext::detect();
        if launch.install.is_some() && launch.multiplayer_mods().is_none() {
            return Err("The Armory requires modded play with UE4SS enabled.".into());
        }
        let lobby_dir = hub::look_ready().map_err(|e| format!("not_ready:{e}"))?;
        hub::write_pending_look(&lobby_dir, &code)?;
        let launched = start_game_once(set_aside.unwrap_or(false), || Ok(()))?;
        Ok(JoinStart { launched })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

/// Install or switch on what opening a look needs (`hub::prepare_look`).
#[tauri::command]
async fn hub_prepare_look() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(hub::prepare_look)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

// ─── Before a launch (preflight.rs, unsupported.rs) ──────────────────────

/// Everything out of date, unreachable sources, and unsupported mods.
/// Each item is announced as `preflight-progress` as it is checked.
#[tauri::command]
async fn preflight_check(app: AppHandle) -> Result<preflight::UpdateCheck, String> {
    tauri::async_runtime::spawn_blocking(move || {
        preflight::check(&|s| {
            let _ = app.emit("preflight-progress", s);
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

/// Installed files that no longer match what was installed, each item
/// announced as `preflight-progress`.
#[tauri::command]
async fn preflight_verify(app: AppHandle) -> Result<Vec<preflight::Problem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        preflight::verify(&|s| {
            let _ = app.emit("preflight-progress", s);
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))
}

/// Written just before a launcher update installs, read once by the
/// launcher it restarts into: the run the update interrupted, which the new
/// launcher checks for again and finishes (docs/update_check.md).
fn resume_path() -> PathBuf {
    hub::config_dir().join("resume_after_update.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ResumeAfterUpdate {
    /// Start the game once the rest is installed (a launch, or the game's
    /// update link); otherwise only update (the Updates screen).
    launch: bool,
    /// The Updates screen's selection, by item key, when `launch` is false.
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replay: Option<replays::playback::Selection>,
}

#[tauri::command]
fn resume_after_update_set(launch: bool, keys: Vec<String>, replay: Option<replays::playback::Selection>) -> Result<(), String> {
    let path = resume_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = serde_json::to_string(&ResumeAfterUpdate { launch, keys, replay }).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The marker, removed as it is read so a run resumes once. A marker older
/// than an hour is from an update that never restarted, and is dropped.
#[tauri::command]
fn resume_after_update_take() -> Option<ResumeAfterUpdate> {
    let path = resume_path();
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < std::time::Duration::from_secs(3600));
    let marker = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok());
    let _ = std::fs::remove_file(&path);
    if fresh { marker } else { None }
}

#[tauri::command]
async fn unsupported_mods() -> Result<Vec<unsupported::UnsupportedMod>, String> {
    tauri::async_runtime::spawn_blocking(unsupported::scan)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn unsupported_restore() -> Result<unsupported::RestoreResult, String> {
    tauri::async_runtime::spawn_blocking(unsupported::restore)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
fn set_aside_status() -> Vec<unsupported::Moved> {
    unsupported::status()
}

#[derive(Serialize)]
struct LaunchStatus {
    #[serde(flatten)]
    eac: eac::EacStatus,
    direct_launch: bool,
    prepare_mods: bool,
    ue4ss_paused: bool,
}

#[tauri::command]
async fn get_eac_status() -> Result<LaunchStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let launch = LaunchContext::detect();
        Ok(LaunchStatus {
            direct_launch: launch.direct(),
            prepare_mods: launch.prepare_mods(),
            ue4ss_paused: launch.install.as_ref().is_some_and(|(root, _)| ue4ss_paused(&binaries_dir(root))),
            eac: launch.status,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn eac_set_aside_all_mods() -> Result<eac::EacSetAsideResult, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let (root, _) = find_game_install().ok_or("The game was not found.")?;
        eac::set_aside_all_for_online(&root)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn eac_restore_mods() -> Result<eac::EacRestoreResult, String> {
    tauri::async_runtime::spawn_blocking(|| {
        if game_running() {
            return Err("Close Halo before restoring mods.".into());
        }
        let (root, _) = find_game_install().ok_or("The game was not found.")?;
        eac::restore_all_from_online(&root)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn game_is_running() -> bool {
    tauri::async_runtime::spawn_blocking(game_running)
        .await
        .unwrap_or(false)
}

// ─── New commands: Install lifecycle ────────────────────────────────────

#[tauri::command]
fn get_install_status() -> InstallStatus {
    let manifest = load_cached_manifest();
    let manual = manual_install();
    let manual_path = manual.as_ref().map(|(p, _)| p.clone());

    match find_game_install() {
        Some((install_path, platform)) => {
            let bin_dir = binaries_dir(&install_path);
            let ue4ss_dir = bin_dir.join("ue4ss");
            let (dll_installed, dll_enabled) = check_ue4ss_dll(&bin_dir);

            let ue4ss_installed = dll_installed
                && ue4ss_dir.join("UE4SS.dll").is_file()
                && ue4ss_dir.join("UE4SS-settings.ini").is_file();

            InstallStatus {
                game_found: true,
                install_path: Some(install_path.to_string_lossy().to_string()),
                binaries_path: Some(bin_dir.to_string_lossy().to_string()),
                platform,
                ue4ss_installed,
                modpack_enabled: dll_enabled,
                manifest_version: manifest.as_ref().map(|m| m.version.clone()),
                ue4ss_version: manifest.as_ref().map(|m| m.ue4ss_version.clone()),
                source: manual
                    .map(|(_, src)| src.to_string())
                    .unwrap_or_else(|| install_source::AUTO.to_string()),
                manual_path,
            }
        }
        None => InstallStatus {
            game_found: false,
            install_path: None,
            binaries_path: None,
            platform: "unknown".to_string(),
            ue4ss_installed: false,
            modpack_enabled: false,
            manifest_version: None,
            ue4ss_version: None,
            // A set-but-unresolvable location is still the reason nothing was
            // found, so it is reported as the source rather than as "none".
            source: manual
                .map(|(_, src)| src.to_string())
                .unwrap_or_else(|| install_source::NONE.to_string()),
            manual_path,
        },
    }
}

/// What the modpack row of the update manager needs: the version installed
/// here against the version the release bucket is publishing.
#[derive(Debug, Serialize)]
pub struct ModpackUpdate {
    pub installed_version: Option<String>,
    pub latest_version: String,
    pub latest_ue4ss_version: String,
    pub update_available: bool,
    pub file_count: usize,
}

/// Ask the release bucket what the current modpack is.
///
/// `get_install_status` only ever reports the cached manifest, which answers
/// "what is installed" and cannot answer "is it current" — so this is the
/// one call that reaches the network, and the update manager owns it.
#[tauri::command]
async fn check_modpack_update() -> Result<ModpackUpdate, String> {
    tauri::async_runtime::spawn_blocking(modpack_update)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// `check_modpack_update`'s work, for the pre-launch check too.
pub(crate) fn modpack_update() -> Result<ModpackUpdate, String> {
    {
        let installed = load_cached_manifest();
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        let resp = client
            .get(MANIFEST_URL)
            .send()
            .map_err(|e| format!("Cannot reach the release server: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Manifest request returned {}", resp.status()));
        }
        let latest: ModpackManifest = resp
            .json()
            .map_err(|e| format!("Cannot read the manifest: {e}"))?;

        let installed_version = installed.as_ref().map(|m| m.version.clone());
        // Any difference counts, not just "newer": the modpack is published
        // as a whole and a mismatch means the install is not what ships.
        let update_available = installed_version
            .as_deref()
            .is_none_or(|v| v != latest.version);

        Ok(ModpackUpdate {
            installed_version,
            latest_version: latest.version,
            latest_ue4ss_version: latest.ue4ss_version,
            update_available,
            file_count: latest.files.len(),
        })
    }
}

#[tauri::command]
fn verify_install() -> Result<VerifyResult, String> {
    let bin_dir = get_bin_dir().ok_or("Game not found")?;
    let manifest = load_cached_manifest().ok_or(
        "No manifest found. Install the modpack first, or reinstall to generate a manifest.",
    )?;

    Ok(verify_runtime(&bin_dir, &manifest))
}

fn verify_runtime(bin_dir: &Path, manifest: &ModpackManifest) -> VerifyResult {
    let paused = ue4ss_paused(bin_dir);
    let mut checked = 0usize;
    let mut passed = 0usize;
    let mut failed = Vec::new();
    let mut missing = Vec::new();

    for entry in &manifest.files {
        // Config files are the player's, not ours. They are expected to
        // diverge from the manifest, so counting them as failures would
        // report a broken install to anyone who changed a setting.
        if entry.config {
            continue;
        }

        let file_path = runtime_file(bin_dir, &entry.path, paused);
        checked += 1;

        if !file_path.exists() {
            missing.push(entry.path.clone());
            continue;
        }

        match sha256_file(&file_path) {
            Ok(hash) => {
                if hash == entry.sha256 {
                    passed += 1;
                } else {
                    failed.push(entry.path.clone());
                }
            }
            Err(_) => {
                failed.push(format!("{} (read error)", entry.path));
            }
        }
    }

    VerifyResult {
        checked,
        passed,
        failed,
        missing,
    }
}

// The installers below take an optional `task`: the Updates screen names
// each run so the bytes it moves land on the right row (see transfer.rs).

#[tauri::command]
async fn install_modpack(app: AppHandle, task: Option<String>) -> Result<(), String> {
    // Run the blocking download/extract/verify on a background thread
    let result = tauri::async_runtime::spawn_blocking(move || {
        transfer::scoped(&app, task, || install_modpack_blocking(&app))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?;

    result
}

// ─── Companion tools ────────────────────────────────────────────────────

/// Every tool the launcher can install, with installed and available versions.
///
/// This reaches the network, so it runs off the UI thread like the modpack
/// installer does.
#[tauri::command]
async fn get_tools() -> Result<Vec<tools::ToolStatus>, String> {
    tauri::async_runtime::spawn_blocking(tools::list)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn install_tool(app: AppHandle, id: String, task: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        transfer::scoped(&app, task, || tools::install(&app, &id))
    })
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
fn launch_tool(id: String) -> Result<(), String> {
    tools::launch(&id)
}

#[tauri::command]
fn uninstall_tool(id: String) -> Result<(), String> {
    tools::uninstall(&id)
}

// ─── Hub: content mods, profiles, signed code mods ─────────────────────
// All of these reach the network or walk the Paks directory, so they run
// off the UI thread like the other installers.

/// The one door the webview has onto the hub API.
///
/// Everything the Browse view reads — listings, mod pages, ratings,
/// comments, conflicts — comes through here, so the paired API key stays in
/// this process and the page never holds a credential.
#[tauri::command]
async fn hub_api(
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || hub::api(method, path, body))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_install(
    app: AppHandle,
    slug: String,
    release_id: Option<String>,
    task: Option<String>,
) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        hub::multiplayer::require_not_set_aside()?;
        transfer::scoped(&app, task, || hub::install(slug, release_id))
    })
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn multiplayer_status() -> Result<hub::multiplayer::Status, String> {
    tauri::async_runtime::spawn_blocking(hub::multiplayer::status)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

fn prepare_pack(app: &AppHandle, stage: &str) -> Result<(), String> {
    emit_progress(app, stage, "Checking multiplayer requirements…", 0.0);
    hub::multiplayer::prepare(|| {
        emit_progress(app, stage, "Installing UE4SS and MJOLNIR Core…", 1.0);
        install_modpack_blocking(app)?;
        emit_progress(app, stage, "Installing the multiplayer mods and CE runtime…", 3.0);
        Ok(())
    })
}

/// Every official CE map, the CE runtime pack and the multiplayer mods, with
/// progress on the same `install-progress` event the runtime install uses
/// (stage `multiplayer`).
#[tauri::command]
async fn hub_install_multiplayer(app: AppHandle) -> Result<hub::MultiplayerInstall, String> {
    tauri::async_runtime::spawn_blocking(move || {
        prepare_pack(&app, "multiplayer")?;
        hub::install_multiplayer(&|message, fraction| {
            emit_progress(&app, "multiplayer", message, 5.0 + fraction * 95.0)
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

/// The optional Halo 2 map pack, as `hub_install_multiplayer` but stage
/// `halo2-maps`.
#[tauri::command]
async fn hub_install_halo2_maps(app: AppHandle) -> Result<hub::MultiplayerInstall, String> {
    tauri::async_runtime::spawn_blocking(move || {
        prepare_pack(&app, "halo2-maps")?;
        hub::install_halo2_maps(&|message, fraction| {
            emit_progress(&app, "halo2-maps", message, 5.0 + fraction * 95.0)
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_check_updates() -> Result<Vec<hub::UpdateInfo>, String> {
    tauri::async_runtime::spawn_blocking(hub::check_updates)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_verify_installed() -> Result<Vec<hub::VerifiedMod>, String> {
    tauri::async_runtime::spawn_blocking(hub::verify_installed)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
fn hub_auth_status() -> Option<hub::HubUser> {
    hub::auth_status()
}

#[tauri::command]
async fn hub_session_check() -> Result<hub::HubSession, String> {
    tauri::async_runtime::spawn_blocking(hub::session_check)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn hub_auth_start() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(hub::auth_start)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_auth_poll() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(hub::auth_poll)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// Re-read the signed-in user from the hub and update the cached copy.
#[tauri::command]
async fn hub_refresh_user() -> Result<Option<hub::HubUser>, String> {
    tauri::async_runtime::spawn_blocking(hub::refresh_user)
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
fn hub_sign_out() -> Result<(), String> {
    hub::sign_out()
}

#[tauri::command]
async fn hub_uninstall(slug: String) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::uninstall(slug))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// Installed hub mods whose files are gone from the cache or from Paks.
#[tauri::command]
async fn hub_missing_files() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(hub::missing_files)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// Local builds installed with `mjolnir dev install`, and loose containers
/// that lose to a hub copy.
#[tauri::command]
async fn hub_local_builds() -> Result<local_builds::LocalBuilds, String> {
    tauri::async_runtime::spawn_blocking(local_builds::list)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_remove_local_build(name: String) -> Result<local_builds::LocalBuilds, String> {
    tauri::async_runtime::spawn_blocking(move || local_builds::remove(name))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
fn hub_state() -> hub::HubState {
    hub::get_state()
}

#[tauri::command]
async fn hub_set_order(slug: String, index: usize) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::set_order(slug, index))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_set_enabled(slug: String, enabled: bool) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::set_enabled(slug, enabled))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_profile_create(name: String, copy_active: bool) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::profile_create(name, copy_active))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_profile_switch(name: String) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::profile_switch(name))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_profile_delete(name: String) -> Result<hub::HubState, String> {
    tauri::async_runtime::spawn_blocking(move || hub::profile_delete(name))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn hub_check_conflicts() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(hub::check_conflicts)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn code_mods_status() -> Result<hub::CodeModsStatus, String> {
    tauri::async_runtime::spawn_blocking(hub::code_mods_status)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn repair_multiplayer(app: AppHandle, task: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        transfer::scoped(&app, task, || {
            hub::multiplayer::prepare(|| install_modpack_blocking(&app))?;
            hub::multiplayer::restore_maps()
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn code_mods_install(
    app: AppHandle,
    id: String,
    task: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        transfer::scoped(&app, task, || hub::code_mods_install(id))
    })
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// Install the set's default mods. Exposed on its own as well as being part of
/// setup, so a player who cleared them out can get back to a working baseline
/// without hunting down which mods that meant.
#[tauri::command]
async fn code_mods_install_defaults() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(hub::code_mods_install_defaults)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

fn emit_progress(app: &AppHandle, stage: &str, message: &str, percent: f32) {
    let _ = app.emit(
        "install-progress",
        InstallProgress {
            stage: stage.to_string(),
            message: message.to_string(),
            percent,
        },
    );
}

fn install_modpack_blocking(app: &AppHandle) -> Result<(), String> {
    if game_running() {
        return Err("Close Halo before installing MJOLNIR.".into());
    }
    hub::multiplayer::require_not_set_aside()?;
    let bin_dir = get_bin_dir().ok_or(
        "Game not found. Install Halo Campaign Evolved (Steam or the Xbox app) first, or set \
         its folder in Settings.",
    )?;

    let paused = ue4ss_paused(&bin_dir);
    // Ensure bin dir exists
    if !bin_dir.exists() {
        return Err(format!(
            "Game binaries directory not found: {}. Expected a Win64 (Steam) or WinGDK \
             (Xbox app) folder under Meteorite\\Binaries. Launch the game once so the \
             store finishes installing it, then try again.",
            bin_dir.display()
        ));
    }

    // 1. Download manifest and check its signature before trusting a byte of
    //    it. The manifest names the hashes everything else is checked against,
    //    so an unsigned one can authorise whatever it likes.
    emit_progress(app, "downloading", "Fetching runtime manifest...", 0.0);

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let manifest_resp = client
        .get(MANIFEST_URL)
        .send()
        .map_err(|e| format!("Failed to fetch manifest: {}", e))?;

    if !manifest_resp.status().is_success() {
        return Err(format!(
            "Manifest download failed with status: {}",
            manifest_resp.status()
        ));
    }

    let manifest_bytes = manifest_resp
        .bytes()
        .map_err(|e| format!("Failed to read manifest: {}", e))?;

    emit_progress(app, "downloading", "Verifying manifest signature...", 3.0);
    let sig_resp = client
        .get(format!("{RUNTIME_BASE}/manifest.json.sig"))
        .send()
        .map_err(|e| format!("Failed to fetch manifest signature: {}", e))?;
    if !sig_resp.status().is_success() {
        return Err(format!(
            "The runtime manifest has no signature ({}). Refusing to install: \
             this bundle injects a DLL into the game process.",
            sig_resp.status()
        ));
    }
    let sig_b64 = sig_resp
        .text()
        .map_err(|e| format!("Failed to read manifest signature: {}", e))?;

    if !hub::verify_signature(&manifest_bytes, &sig_b64)? {
        return Err(
            "The runtime manifest signature does not verify against this launcher's key. \
             Refusing to install anything from it."
                .into(),
        );
    }

    let manifest: ModpackManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("Failed to parse manifest: {}", e))?;

    // 2. Download the runtime bundle
    emit_progress(app, "downloading", "Downloading runtime...", 5.0);

    let zip_resp = client
        .get(RUNTIME_ZIP_URL)
        .send()
        .map_err(|e| format!("Failed to download runtime: {}", e))?;

    if !zip_resp.status().is_success() {
        return Err(format!(
            "Runtime download failed with status: {}",
            zip_resp.status()
        ));
    }

    let total_size = zip_resp.content_length().unwrap_or(0);
    let zip_bytes = transfer::read_body(zip_resp, (total_size > 0).then_some(total_size), |downloaded| {
        if total_size > 0 {
            let pct = 5.0 + (downloaded as f32 / total_size as f32) * 55.0;
            emit_progress(
                app,
                "downloading",
                &format!(
                    "Downloading... {:.1} MB / {:.1} MB",
                    downloaded as f64 / 1_048_576.0,
                    total_size as f64 / 1_048_576.0
                ),
                pct,
            );
        }
    })
    .map_err(|e| format!("Download read error: {}", e))?;

    emit_progress(app, "downloading", "Download complete.", 60.0);

    // 3. Extract zip
    emit_progress(app, "extracting", "Extracting runtime...", 62.0);

    // Files the manifest marks as config are seed state: write them when they
    // are absent, never over the top of what is already there. Reinstalling
    // used to replace UE4SS-settings.ini and mods.txt unconditionally, which
    // discarded engine-version overrides, crash workarounds and the player's
    // entire mod list.
    let config_paths: std::collections::HashSet<&str> = manifest
        .files
        .iter()
        .filter(|f| f.config)
        .map(|f| f.path.as_str())
        .collect();
    let mut preserved: Vec<String> = Vec::new();

    let cursor = io::Cursor::new(&zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Failed to open zip: {}", e))?;

    let total_entries = archive.len();
    for i in 0..total_entries {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Zip entry error: {}", e))?;

        let name = file.name().to_string();

        // Skip directories and __MACOSX etc.
        if name.ends_with('/') || name.starts_with("__MACOSX") {
            continue;
        }

        // A zip entry decides where it lands, so refuse any that climbs out
        // of the install directory.
        if name.contains("..") {
            return Err(format!("Refusing to extract a path with '..': {name}"));
        }

        let out_path = runtime_file(&bin_dir, &name, paused);

        if config_paths.contains(name.as_str()) && out_path.exists() {
            preserved.push(name.clone());
            continue;
        }

        // Create parent dirs
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory {}: {}", parent.display(), e))?;
        }

        let mut out_file = fs::File::create(&out_path)
            .map_err(|e| format!("Failed to create {}: {}", out_path.display(), e))?;

        let copied = io::copy(&mut file, &mut out_file)
            .map_err(|e| format!("Failed to write {}: {}", out_path.display(), e))?;
        transfer::wrote(copied);

        let pct = 62.0 + (i as f32 / total_entries as f32) * 25.0;
        emit_progress(
            app,
            "extracting",
            &format!("Extracting: {}", name),
            pct,
        );
    }

    emit_progress(app, "extracting", "Extraction complete.", 87.0);

    // 4. Verify checksums
    emit_progress(app, "verifying", "Verifying file integrity...", 88.0);

    let total_files = manifest.files.len();
    let mut verify_failed = Vec::new();

    for (i, entry) in manifest.files.iter().enumerate() {
        let file_path = runtime_file(&bin_dir, &entry.path, paused);

        // A preserved config file is *expected* not to match the manifest —
        // that is the point of preserving it. Checking it would report a
        // corrupt install every time someone edited their settings.
        if entry.config && preserved.iter().any(|p| p == &entry.path) {
            continue;
        }

        if file_path.exists() {
            if let Ok(hash) = sha256_file(&file_path) {
                if hash != entry.sha256 {
                    verify_failed.push(entry.path.clone());
                }
            } else {
                verify_failed.push(format!("{} (read error)", entry.path));
            }
        } else {
            verify_failed.push(format!("{} (missing)", entry.path));
        }

        let pct = 88.0 + (i as f32 / total_files as f32) * 10.0;
        emit_progress(
            app,
            "verifying",
            &format!("Checking: {}", entry.path),
            pct,
        );
    }

    if !verify_failed.is_empty() {
        return Err(format!("Runtime verification failed for {}. Try installing again.", verify_failed.join(", ")));
    }

    // 5. Save manifest
    save_cached_manifest(&manifest)?;

    // 6. The default mods from the signed set.
    //
    //    The runtime bundle ships no MJOLNIR mods on purpose — CI asserts it —
    //    so up to here setup produces a loader with nothing to load, while the
    //    setup panel lists mods as part of what it installs. Installing the
    //    set's defaults is what makes that list true.
    //
    //    A failure here does not fail the install. UE4SS is down and every one
    //    of these is a click away in My Mods, so an unreachable release server
    //    is worth a sentence, not a rolled-back setup.
    emit_progress(app, "extracting", "Installing default mods...", 98.0);
    let mods_note = match hub::code_mods_install_defaults() {
        Ok(ids) if ids.is_empty() => String::new(),
        Ok(ids) => format!(" Installed {}.", ids.join(", ")),
        Err(e) => {
            eprintln!("Default mods were not installed: {e}");
            " Default mods could not be installed — add them from My Mods.".to_string()
        }
    };

    let note = match preserved.len() {
        0 => "Installation complete! All files verified.".to_string(),
        1 => format!("Installation complete. Kept your {}.", preserved[0]),
        n => format!("Installation complete. Kept your {n} existing config files."),
    };
    emit_progress(app, "done", &format!("{note}{mods_note}"), 100.0);
    Ok(())
}

#[tauri::command]
fn set_modpack_enabled(enabled: bool) -> Result<bool, String> {
    if game_running() {
        return Err("Close Halo before changing the UE4SS setting.".into());
    }
    let bin_dir = get_bin_dir().ok_or("Game not found")?;
    let active = bin_dir.join("dwmapi.dll");
    let disabled = bin_dir.join("dwmapi.dll.disabled");

    if enabled {
        // Rename .disabled -> active
        if disabled.exists() {
            fs::rename(&disabled, &active)
                .map_err(|e| format!("Failed to enable modpack: {}", e))?;
        } else if !active.exists() {
            return Err("dwmapi.dll not found. Try reinstalling the modpack.".to_string());
        }
    } else {
        // Rename active -> .disabled
        if active.exists() {
            fs::rename(&active, &disabled)
                .map_err(|e| format!("Failed to disable modpack: {}", e))?;
        } else if !disabled.exists() {
            return Err("dwmapi.dll not found. Try reinstalling the modpack.".to_string());
        }
    }

    Ok(enabled)
}

#[tauri::command]
fn uninstall_modpack() -> Result<(), String> {
    let bin_dir = get_bin_dir().ok_or("Game not found")?;

    // Remove dwmapi.dll (or .disabled variant)
    let active = bin_dir.join("dwmapi.dll");
    let disabled = bin_dir.join("dwmapi.dll.disabled");

    if active.exists() {
        fs::remove_file(&active).map_err(|e| format!("Failed to remove dwmapi.dll: {}", e))?;
    }
    if disabled.exists() {
        fs::remove_file(&disabled)
            .map_err(|e| format!("Failed to remove dwmapi.dll.disabled: {}", e))?;
    }

    // The map registration this launcher built lists maps whose data lives
    // in ue4ss; take it with them.
    if let Some((install, _)) = find_game_install() {
        maps::forget(&install.join("Meteorite/Content/Paks"));
    }

    // Remove ue4ss directory
    let ue4ss_dir = bin_dir.join("ue4ss");
    if ue4ss_dir.exists() {
        fs::remove_dir_all(&ue4ss_dir)
            .map_err(|e| format!("Failed to remove ue4ss directory: {}", e))?;
    }

    // Remove cached manifest
    let manifest_path = cached_manifest_path();
    if manifest_path.exists() {
        let _ = fs::remove_file(&manifest_path);
    }

    apply_shader_cache_fix(false)
}

// ─── Tauri entrypoint ───────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // A running game asking for a map (hub::run_live_install): no window.
    //
    // Handled here, before the builder, on purpose: the single-instance
    // plugin below hands a second launcher's arguments to the open one and
    // exits it, and the game spawns this while a launcher window may well be
    // open. Kept ahead of every plugin, it never reaches that check.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--install-map") {
        let code = args.get(i + 1).cloned().unwrap_or_default();
        let progress = args
            .iter()
            .position(|a| a == "--progress")
            .and_then(|j| args.get(j + 1))
            .map(PathBuf::from);
        let Some(progress) = progress else {
            std::process::exit(2);
        };
        let release = args
            .iter()
            .position(|a| a == "--release")
            .and_then(|j| args.get(j + 1))
            .cloned();
        std::process::exit(hub::run_live_install(&code, release.as_deref(), &progress));
    }
    // The game asking what is out of date (preflight::run_check): no window,
    // for the same reason as above.
    if args.iter().any(|a| a == "--check-updates") {
        let out = args
            .iter()
            .position(|a| a == "--out")
            .and_then(|j| args.get(j + 1))
            .map(PathBuf::from);
        let Some(out) = out else {
            std::process::exit(2);
        };
        std::process::exit(preflight::run_check(&out));
    }
    hub::record_exe_path();
    tauri::Builder::default()
        // First, as the deep-link plugin requires: a second launcher (a
        // mjolnir:// link clicked while this one is open, or a second click
        // on the shortcut) gives its arguments to this one and exits. With
        // the `deep-link` feature the plugin passes a link on to the
        // deep-link plugin, whose listener (setup, below) delivers it.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            links::focus_main(app)
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(links::Pending::default())
        .manage(replays::upload::Pending::default())
        .setup(|app| {
            // Also on every launch (launch_game), but many players start the
            // game from Steam: opening the launcher is enough to fix their
            // file.
            if let Err(e) = apply_ue4ss_settings(&load_settings()) {
                eprintln!("ue4ss settings: {e}");
            }
            // The same for the shader cache, which also fixes a game with no mods.
            if let Err(e) = apply_shader_cache_fix(load_settings().keep_shader_cache) {
                eprintln!("shader cache: {e}");
            }

            // Website links and Discord's cold-start protocol. Register for
            // dev builds and older installs too (HKCU, no elevation), and
            // update the quoted executable command if the launcher moved.
            // The deep-link plugin owns the same discord-<app-id> Windows
            // protocol registration used by Discord_Register.
            use tauri_plugin_deep_link::DeepLinkExt;
            let deep_link = app.deep_link();
            #[cfg(windows)]
            for scheme in [links::SCHEME, links::DISCORD_SCHEME] {
                if !deep_link.is_registered(scheme).unwrap_or(false) {
                    if let Err(e) = deep_link.register(scheme) {
                        eprintln!("links: registering {scheme}://: {e}");
                    }
                }
            }
            let handle = app.handle().clone();
            deep_link.on_open_url(move |event| {
                for url in event.urls() {
                    links::deliver(&handle, url.as_str());
                }
            });
            // The link this launcher was started with: read by the plugin
            // before anything listened.
            if let Ok(Some(urls)) = deep_link.get_current() {
                for url in urls {
                    links::deliver(app.handle(), url.as_str());
                }
            }

            // Mods a launch moved aside whose game has ended, by an exit
            // this launcher did not see (it was closed, or crashed).
            std::thread::spawn(|| {
                if !unsupported::status().is_empty() && !game_running() {
                    unsupported::restore();
                }
            });

            // Game crashes, however the game was started (crash.rs).
            crash::watch(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            detect_game,
            get_mods,
            toggle_mod,
            launch_game,
            get_settings,
            system_ui_language,
            get_launch_options,
            set_launch_method,
            game_settings::get_game_settings,
            game_settings::save_game_settings,
            game_settings::restore_game_settings,
            set_ue4ss_console,
            set_skip_intro,
            set_keep_shader_cache,
            get_build_info,
            get_install_status,
            check_install_path,
            set_install_path,
            check_modpack_update,
            preflight_check,
            preflight_verify,
            repair_multiplayer,
            resume_after_update_set,
            resume_after_update_take,
            unsupported_mods,
            unsupported_restore,
            set_aside_status,
            get_eac_status,
            eac_set_aside_all_mods,
            eac_restore_mods,
            game_is_running,
            verify_install,
            install_modpack,
            set_modpack_enabled,
            uninstall_modpack,
            get_tools,
            install_tool,
            launch_tool,
            uninstall_tool,
            hub_api,
            hub_install,
            hub_install_multiplayer,
            multiplayer_status,
            hub_install_halo2_maps,
            hub_join_lobby,
            discord_launch_game,
            hub_open_look,
            hub_prepare_look,
            links::take_pending_link,
            replays::fetch_hub_replay,
            replays::install_hub_replay,
            replays::list_local_replays,
            replays::playback::check_replay_playback,
            replays::playback::play_local_replay,
            replays::playback::replay_playback_status,
            replays::playback::cancel_replay_playback,
            replays::local_replay_bookmarks,
            replays::upload::prepare_replay_upload,
            replays::upload::upload_local_replay,
            replays::upload::discard_replay_upload,
            hub_uninstall,
            hub_state,
            hub_local_builds,
            hub_remove_local_build,
            hub_set_order,
            hub_set_enabled,
            hub_profile_create,
            hub_profile_switch,
            hub_profile_delete,
            hub_check_conflicts,
            hub_check_updates,
            hub_verify_installed,
            hub_missing_files,
            hub_auth_status,
            hub_auth_start,
            hub_auth_poll,
            hub_refresh_user,
            hub_session_check,
            hub_sign_out,
            code_mods_status,
            code_mods_install,
            code_mods_install_defaults,
            mod_settings::get_mod_settings,
            mod_settings::save_mod_settings,
            mod_settings::reset_mod_settings,
            changelog::fetch_changelog,
            crash::crash_list,
            crash::crash_send,
            crash::crash_send_dump,
            crash::crash_decline_dump,
            crash::crash_dismiss,
            devlogs::dev_logs_preview,
            devlogs::dev_logs_send,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn display_language_is_a_language_tag() {
        let tag = system_ui_language().expect("Windows UI language");
        assert!(tag.split('-').all(|part| !part.is_empty()
            && part.chars().all(|c| c.is_ascii_alphanumeric())));
    }

    #[test]
    fn the_intro_goes_aside_and_comes_back() {
        let root = std::env::temp_dir().join(format!("mjolnir-intro-{}", std::process::id()));
        let movie = root.join(INTRO_MOVIE);
        let aside = root.join(INTRO_ASIDE);
        fs::create_dir_all(movie.parent().unwrap()).unwrap();
        fs::write(&movie, b"logos").unwrap();
        set_intro_skipped(&root, true).unwrap();
        assert!(!movie.exists() && aside.exists(), "moved aside");
        set_intro_skipped(&root, true).unwrap();
        assert!(aside.exists(), "skipping twice leaves it aside");
        // A game update puts a new movie back: it replaces the old copy aside.
        fs::write(&movie, b"new logos").unwrap();
        set_intro_skipped(&root, true).unwrap();
        assert!(!movie.exists());
        assert_eq!(fs::read(&aside).unwrap(), b"new logos");
        set_intro_skipped(&root, false).unwrap();
        assert!(movie.exists() && !aside.exists(), "restored");
        assert_eq!(fs::read(&movie).unwrap(), b"new logos");
        // No movie at all (another layout): nothing to do, no error.
        fs::remove_file(&movie).unwrap();
        set_intro_skipped(&root, true).unwrap();
        set_intro_skipped(&root, false).unwrap();
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_shader_cache_override_goes_in_and_comes_out_cleanly() {
        let root = std::env::temp_dir().join(format!("mjolnir-shaders-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join(USER_ENGINE_INI);
        set_shader_cache_kept(&root, false).unwrap();
        assert!(!path.exists(), "nothing to undo");
        set_shader_cache_kept(&root, true).unwrap();
        let ours = fs::read_to_string(&path).unwrap();
        assert_eq!(ours, "[AdvancedShaderDelivery]\nApplicationGuid = Disabled\n");
        set_shader_cache_kept(&root, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ours, "applying twice changes nothing");
        set_shader_cache_kept(&root, false).unwrap();
        assert!(!path.exists(), "a file with only our override goes away");
        assert!(root.is_dir() && !root.join("Unreal Engine").exists(), "and so do its empty folders");

        // An Unreal developer's own settings survive both directions.
        let own = "[Core.Log]\r\nLogTemp=Verbose\r\n\r\n[SystemSettings]\r\nr.VSync=0\r\n";
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, own).unwrap();
        set_shader_cache_kept(&root, true).unwrap();
        let both = fs::read_to_string(&path).unwrap();
        assert!(both.starts_with(own));
        assert_eq!(ini_value(&both, SHADER_ID_SECTION, SHADER_ID_KEY).as_deref(), Some(SHADER_ID_OFF));
        set_shader_cache_kept(&root, false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), own);

        // Someone else's value, and other keys in the section, are kept.
        let theirs = "[AdvancedShaderDelivery]\nApplicationGuid={1}\n";
        assert_eq!(without_shader_override(theirs), theirs);
        assert_eq!(
            without_shader_override("[AdvancedShaderDelivery]\nApplicationName=x\nApplicationGuid = Disabled\n[B]\nc=1\n"),
            "[AdvancedShaderDelivery]\nApplicationName=x\n[B]\nc=1\n"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn settings_from_before_the_shader_cache_fix_read_as_on() {
        let old: LauncherSettings = serde_json::from_str(r#"{"launch_method":"steam","custom_exe_path":null}"#).unwrap();
        assert!(old.keep_shader_cache);
        assert!(LauncherSettings::default().keep_shader_cache);
    }

    #[test]
    fn settings_from_before_the_intro_skip_read_as_skipping() {
        let old: LauncherSettings = serde_json::from_str(r#"{"launch_method":"steam","custom_exe_path":null}"#).unwrap();
        assert!(old.skip_intro);
        assert!(LauncherSettings::default().skip_intro);
    }

    #[test]
    fn the_xbox_app_id_comes_from_the_manifest() {
        // Microsoft's publisher hashes to the 8wekyb3d8bbwe every Microsoft
        // package family name carries.
        assert_eq!(
            publisher_id("CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"),
            "8wekyb3d8bbwe"
        );
        let root = std::env::temp_dir().join(format!("mjolnir-xbox-id-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("appxmanifest.xml"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<Package><Identity Name="Microsoft.198377053870B" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1.112.1610.0" ProcessorArchitecture="x64" />
<Applications><Application Id="AppHaloCampaignEvolvedShipping" Executable="GameLaunchHelper.exe" EntryPoint="Windows.FullTrustApplication"></Application></Applications></Package>"#,
        )
        .unwrap();
        assert_eq!(xbox_app_id(&root).as_deref(), Some(XBOX_APP_ID));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_running_game_is_found_in_tasklist_output() {
        let settings = LauncherSettings {
            launch_method: "exe".into(),
            custom_exe_path: Some(r"D:\Games\HCE\MyBuild.exe".into()),
            ..LauncherSettings::default()
        };
        let names = game_image_names(&settings);
        let listing = "\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\
                       \"steam.exe\",\"4120\",\"Console\",\"1\",\"212,404 K\"\r\n";
        assert!(!tasklist_lists(listing, &names));
        let old = LauncherSettings {
            custom_exe_path: Some("steam.exe".into()),
            ..Default::default()
        };
        assert!(!tasklist_lists(listing, &game_image_names(&old)));
        let running = format!("{listing}\"HaloCampaignEvolved.exe\",\"9000\",\"Console\",\"1\",\"8,123,456 K\"\r\n");
        assert!(tasklist_lists(&running, &names));
        assert!(tasklist_lists("\"meteorite-win64-shipping.EXE\",\"1\"", &names));
        assert!(tasklist_lists("\"MyBuild.exe\",\"1\"", &names));
        // Classic Halo CE is not this game.
        assert!(!tasklist_lists("\"HaloCE.exe\",\"1\"", &names));
    }

    /// The old modpack manifest has no `config` key. Reading one must not
    /// start preserving arbitrary files — every entry is content, which is
    /// exactly how that manifest behaved when it was published.
    #[test]
    fn a_manifest_without_config_flags_reads_as_all_content() {
        let json = r#"{
            "version": "1.0.0",
            "ue4ss_version": "3.0.1",
            "files": [
                {"path": "dwmapi.dll", "sha256": "ab", "size": 71680},
                {"path": "ue4ss/UE4SS-settings.ini", "sha256": "cd", "size": 275}
            ]
        }"#;
        let m: ModpackManifest = serde_json::from_str(json).expect("legacy manifest must parse");
        assert_eq!(m.files.len(), 2);
        assert!(
            m.files.iter().all(|f| !f.config),
            "an absent flag must default to content, not to preserved"
        );
    }

    #[test]
    fn the_runtime_manifest_marks_seed_state_and_nothing_else() {
        let json = r#"{
            "schema_version": 1,
            "version": "1.0.0",
            "ue4ss_version": "3.0.1-1018-g662df915",
            "files": [
                {"path": "ue4ss/UE4SS.dll", "sha256": "ab", "size": 16519168, "config": false},
                {"path": "ue4ss/UE4SS-settings.ini", "sha256": "cd", "size": 7640, "config": true},
                {"path": "ue4ss/Mods/mods.txt", "sha256": "ef", "size": 96, "config": true}
            ]
        }"#;
        let m: ModpackManifest = serde_json::from_str(json).expect("runtime manifest must parse");
        let preserved: Vec<&str> = m
            .files
            .iter()
            .filter(|f| f.config)
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(
            preserved,
            ["ue4ss/UE4SS-settings.ini", "ue4ss/Mods/mods.txt"],
            "only the player's settings and mod list are preserved"
        );
        // schema_version is additive; an older launcher must ignore it rather
        // than fail to read the manifest at all.
        assert_eq!(m.ue4ss_version, "3.0.1-1018-g662df915");
    }

    /// A settings file written before the manual location existed must still
    /// read, and must read as "detect it".
    #[test]
    fn settings_without_an_install_path_still_read() {
        let json = r#"{"launch_method":"steam","custom_exe_path":null}"#;
        let s: LauncherSettings = serde_json::from_str(json).expect("old settings must parse");
        assert_eq!(s.install_path, None);
        assert!(!s.show_ue4ss_console, "an old settings file must read as console hidden");
    }

    #[test]
    fn the_console_toggle_edits_only_its_own_key() {
        let ini = "[Overrides]\nModsFolderPath =\n\n[Debug]\n; Whether to enable the external UE4SS debug console.\nConsoleEnabled = 1\nGuiConsoleEnabled = 1\n\n[Threads]\nSigScannerNumThreads = 8\n";
        let hidden = with_console_enabled(ini, false);
        assert_eq!(hidden, ini.replace("ConsoleEnabled = 1\nGui", "ConsoleEnabled = 0\nGui"));
        assert_eq!(with_console_enabled(&hidden, true), ini);
        // A key of the same name in another section is not the console.
        let elsewhere = "[Other]\nConsoleEnabled = 1\n[Debug]\nConsoleEnabled = 1\n";
        assert_eq!(
            with_console_enabled(elsewhere, false),
            "[Other]\nConsoleEnabled = 1\n[Debug]\nConsoleEnabled = 0\n"
        );
    }

    #[test]
    fn the_console_toggle_keeps_crlf_line_endings() {
        let ini = "[Debug]\r\nConsoleEnabled = 1\r\nGuiConsoleVisible = 0\r\n";
        assert_eq!(
            with_console_enabled(ini, false),
            "[Debug]\r\nConsoleEnabled = 0\r\nGuiConsoleVisible = 0\r\n"
        );
    }

    /// A settings file trimmed by hand may have lost the key, or the whole
    /// section; UE4SS's own default then decides, so the key is added.
    #[test]
    fn the_console_toggle_adds_a_missing_key() {
        assert_eq!(
            with_console_enabled("[Debug]\nGuiConsoleVisible = 0\n\n[Threads]\n", false),
            "[Debug]\nGuiConsoleVisible = 0\n\nConsoleEnabled = 0\n[Threads]\n"
        );
        assert_eq!(
            with_console_enabled("[Debug]\nGuiConsoleVisible = 0", false),
            "[Debug]\nGuiConsoleVisible = 0\nConsoleEnabled = 0\n"
        );
        assert_eq!(
            with_console_enabled("[Threads]\nSigScannerNumThreads = 8\n", true),
            "[Threads]\nSigScannerNumThreads = 8\n[Debug]\nConsoleEnabled = 1\n"
        );
    }

    /// UE4SS's stock 30 s lost the startup race on a playtester's PC, and
    /// the launcher keeps an existing settings file as it is, so the floor
    /// is raised in place.
    #[test]
    fn a_short_scan_timeout_is_raised_to_the_floor() {
        let stock = "[General]\r\n; Default: 30\r\nSecondsToScanBeforeGivingUp = 30\r\nUseCache = 1\r\n\r\n[Debug]\r\nConsoleEnabled = 0\r\n";
        assert_eq!(
            with_scan_time_floor(stock),
            stock.replace("GivingUp = 30", "GivingUp = 120")
        );
        // Our own bundled 60 is short too.
        assert_eq!(
            with_scan_time_floor("[General]\nSecondsToScanBeforeGivingUp = 60\n"),
            "[General]\nSecondsToScanBeforeGivingUp = 120\n"
        );
    }

    #[test]
    fn a_longer_scan_timeout_is_kept() {
        let ini = "[General]\nSecondsToScanBeforeGivingUp=300\n";
        assert_eq!(with_scan_time_floor(ini), ini);
        assert_eq!(with_scan_time_floor(&with_scan_time_floor("[General]\n")), "[General]\nSecondsToScanBeforeGivingUp = 120\n");
    }

    #[test]
    fn a_missing_or_unreadable_scan_timeout_gets_the_floor() {
        assert_eq!(
            with_scan_time_floor("[General]\nUseCache = 1\n\n[Debug]\nConsoleEnabled = 0\n"),
            "[General]\nUseCache = 1\n\nSecondsToScanBeforeGivingUp = 120\n[Debug]\nConsoleEnabled = 0\n"
        );
        assert_eq!(
            with_scan_time_floor("[Debug]\nConsoleEnabled = 0\n"),
            "[Debug]\nConsoleEnabled = 0\n[General]\nSecondsToScanBeforeGivingUp = 120\n"
        );
        assert_eq!(
            with_scan_time_floor("[General]\nSecondsToScanBeforeGivingUp = soon\n"),
            "[General]\nSecondsToScanBeforeGivingUp = 120\n"
        );
        // The same key in another section is not the one UE4SS reads.
        assert_eq!(
            with_scan_time_floor("[Other]\nSecondsToScanBeforeGivingUp = 500\n[General]\n"),
            "[Other]\nSecondsToScanBeforeGivingUp = 500\n[General]\nSecondsToScanBeforeGivingUp = 120\n"
        );
    }

    /// The shipped settings file, run through every edit: only the scan
    /// timeout and hot reload change (the bundle already hides the console).
    #[test]
    fn the_bundled_settings_change_only_their_own_keys() {
        let bundled = include_str!("../../../../config/UE4SS-settings.ini");
        let updated = with_launcher_settings(bundled, false);
        let changed: Vec<(&str, &str)> = bundled
            .lines()
            .zip(updated.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(
            changed,
            vec![
                ("EnableHotReloadSystem = 1", "EnableHotReloadSystem = 0"),
                ("SecondsToScanBeforeGivingUp = 60", "SecondsToScanBeforeGivingUp = 120"),
            ]
        );
        assert_eq!(bundled.lines().count(), updated.lines().count());
        // A second pass changes nothing.
        assert_eq!(with_launcher_settings(&updated, false), updated);
    }

    #[test]
    fn hot_reload_is_turned_off_and_added_when_missing() {
        assert_eq!(
            with_hot_reload_off("[General]\nEnableHotReloadSystem = 1\nHotReloadKey = R\n"),
            "[General]\nEnableHotReloadSystem = 0\nHotReloadKey = R\n"
        );
        assert_eq!(
            with_hot_reload_off("[General]\nUseCache = 1\n[Debug]\n"),
            "[General]\nUseCache = 1\nEnableHotReloadSystem = 0\n[Debug]\n"
        );
    }

    /// A stand-in install tree under the temp directory, inside a library
    /// folder as every store lays it out. Returns the install root.
    fn fake_install(name: &str) -> PathBuf {
        let library = std::env::temp_dir().join(format!("mjolnir-launcher-{name}"));
        let _ = fs::remove_dir_all(&library);
        let root = library.join(GAME_DIR);
        fs::create_dir_all(root.join("Meteorite/Binaries/Win64")).expect("scratch tree");
        fs::create_dir_all(root.join("Meteorite/Content/Paks")).expect("scratch tree");
        fs::write(
            root.join("Meteorite/Binaries/Win64/Meteorite-Win64-Shipping.exe"),
            b"",
        )
        .expect("scratch exe");
        root
    }

    /// The picker invites the wrong depth, so every folder in the chain — and
    /// the executable itself — has to name the same root.
    #[test]
    fn a_manual_location_resolves_from_any_depth() {
        let root = fake_install("depth");
        let picks = [
            // The library holding it, one level above.
            root.parent().expect("library").to_path_buf(),
            root.clone(),
            root.join("Meteorite"),
            root.join("Meteorite/Binaries"),
            root.join("Meteorite/Binaries/Win64"),
            root.join("Meteorite/Content/Paks"),
            root.join("Meteorite/Binaries/Win64/Meteorite-Win64-Shipping.exe"),
        ];
        for pick in picks {
            assert_eq!(
                resolve_install_root(&pick.to_string_lossy()),
                Some(root.clone()),
                "{} should name the install root",
                pick.display()
            );
        }
        // Quoted, padded and trailing-slashed, as a path pasted from Explorer
        // arrives.
        let pasted = format!("  \"{}\\\"  ", root.display());
        assert_eq!(resolve_install_root(&pasted), Some(root.clone()));

        let _ = fs::remove_dir_all(root.parent().expect("library"));
    }

    /// Anything that is not the game has to be refused here rather than
    /// accepted and failed later, mid-install, from inside it.
    #[test]
    fn a_folder_without_the_game_is_refused() {
        let empty = std::env::temp_dir().join("mjolnir-launcher-empty");
        let _ = fs::remove_dir_all(&empty);
        fs::create_dir_all(empty.join("Some/Other/Game")).expect("scratch tree");

        assert_eq!(resolve_install_root(&empty.to_string_lossy()), None);
        assert_eq!(
            resolve_install_root(&empty.join("Some/Other/Game").to_string_lossy()),
            None
        );
        assert_eq!(resolve_install_root(""), None);
        assert_eq!(resolve_install_root(r"Z:\nothing\here"), None);

        let _ = fs::remove_dir_all(&empty);
    }

    #[test]
    fn steams_folder_reads_off_reg_query_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    d:/games/steam\r\n";
        assert_eq!(path_from_reg(out), Some(PathBuf::from("d:/games/steam")));
        assert_eq!(path_from_reg("ERROR: The system was unable to find"), None);
    }

    #[test]
    fn the_storefront_is_read_off_the_path() {
        assert_eq!(
            platform_for(Path::new(
                r"D:\SteamLibrary\steamapps\common\Halo Campaign Evolved"
            )),
            "steam"
        );
        assert_eq!(
            platform_for(Path::new(r"E:\XboxGames\Halo Campaign Evolved")),
            "gamepass"
        );
        // The newer Xbox app puts a space in the library name and a dash in
        // the game's, and installs one level down.
        assert_eq!(
            platform_for(Path::new(r"D:\Xbox Games\Halo- Campaign Evolved\Content")),
            "gamepass"
        );
        // A copy somewhere of the player's own choosing is neither.
        assert_eq!(platform_for(Path::new(r"G:\Games\HCE")), "manual");
    }

    /// The Xbox app lays the game out as `<library>\Halo- Campaign Evolved\
    /// Content\Meteorite\Binaries\WinGDK`. Returns the install root, which is
    /// the `Content` folder.
    fn fake_xbox_install(name: &str) -> PathBuf {
        let library = std::env::temp_dir().join(format!("mjolnir-launcher-{name}"));
        let _ = fs::remove_dir_all(&library);
        let root = library.join(GAME_DIRS[1]).join(XBOX_CONTENT_DIR);
        fs::create_dir_all(root.join("Meteorite/Binaries/WinGDK")).expect("scratch tree");
        fs::create_dir_all(root.join("Meteorite/Content/Paks")).expect("scratch tree");
        fs::write(root.join("Meteorite/Binaries/WinGDK").join(GAME_EXE), b"").expect("scratch exe");
        root
    }

    /// The bug behind the "Game binaries directory not found: ...\Win64"
    /// report from an Xbox app install: UE4SS goes into the folder the store
    /// actually shipped, and the Xbox game folder itself names the root.
    #[test]
    fn an_xbox_app_install_uses_its_wingdk_folder() {
        let root = fake_xbox_install("xbox");
        assert_eq!(binaries_dir(&root), root.join("Meteorite/Binaries/WinGDK"));
        assert_eq!(mods_dir(&root), root.join("Meteorite/Binaries/WinGDK/ue4ss/Mods"));

        let library = root.parent().expect("game dir").parent().expect("library");
        let picks = [
            library.to_path_buf(),
            root.parent().expect("game dir").to_path_buf(),
            root.clone(),
            root.join("Meteorite"),
            root.join("Meteorite/Binaries/WinGDK"),
            root.join("Meteorite/Binaries/WinGDK").join(GAME_EXE),
        ];
        for pick in picks {
            assert_eq!(
                resolve_install_root(&pick.to_string_lossy()),
                Some(root.clone()),
                "{} should name the Xbox install root",
                pick.display()
            );
        }

        let _ = fs::remove_dir_all(library);
    }

    /// Steam's layout still resolves to `Win64`, and an install with neither
    /// folder yet reports the Steam path so the error names somewhere real.
    #[test]
    fn a_steam_install_uses_its_win64_folder() {
        let root = fake_install("win64");
        assert_eq!(binaries_dir(&root), root.join("Meteorite/Binaries/Win64"));

        fs::remove_dir_all(root.join("Meteorite/Binaries")).expect("drop binaries");
        assert!(is_install_root(&root), "the Paks folder alone still marks an install");
        assert_eq!(binaries_dir(&root), root.join("Meteorite/Binaries/Win64"));

        let _ = fs::remove_dir_all(root.parent().expect("library"));
    }

    /// An empty `ue4ss/Mods` stand-in for one test.
    fn fake_mods_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mjolnir-mods-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mods dir");
        dir
    }

    #[test]
    fn switching_a_listed_mod_rewrites_only_its_line() {
        let dir = fake_mods_dir("rewrite");
        let txt = dir.join("mods.txt");
        fs::write(
            &txt,
            "BPModLoaderMod : 1\n\n; Built-in keybinds, do not move up!\nKeybinds : 1\nMJOLNIRLobby : 0\n",
        )
        .unwrap();

        assert!(!set_mod_enabled(&dir, "MJOLNIRLobby", true).unwrap(), "the line was there");
        assert_eq!(
            fs::read_to_string(&txt).unwrap(),
            "BPModLoaderMod : 1\n\n; Built-in keybinds, do not move up!\nKeybinds : 1\nMJOLNIRLobby : 1\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    /// The 2026-10-17 report: the lobby's folder was installed but its line
    /// was gone, so switching it on changed nothing and it never started.
    #[test]
    fn switching_on_a_mod_without_a_line_adds_one() {
        let dir = fake_mods_dir("append");
        let txt = dir.join("mods.txt");
        fs::write(&txt, "MJOLNIRHud : 1\nMJOLNIRMultiplayer : 1").unwrap();

        assert!(set_mod_enabled(&dir, "MJOLNIRLobby", true).unwrap(), "a line was added");
        assert_eq!(
            fs::read_to_string(&txt).unwrap(),
            "MJOLNIRHud : 1\nMJOLNIRMultiplayer : 1\nMJOLNIRLobby : 1\n"
        );
        assert!(!set_mod_enabled(&dir, "MJOLNIRLobby", true).unwrap(), "added once");
        assert_eq!(
            fs::read_to_string(&txt).unwrap(),
            "MJOLNIRHud : 1\nMJOLNIRMultiplayer : 1\nMJOLNIRLobby : 1\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_mods_txt_is_created_only_to_switch_a_mod_on() {
        let dir = fake_mods_dir("absent");
        let txt = dir.join("mods.txt");

        assert!(!set_mod_enabled(&dir, "MJOLNIRLobby", false).unwrap());
        assert!(!txt.exists(), "switching off leaves the runtime's seed to the runtime");
        assert!(set_mod_enabled(&dir, "MJOLNIRLobby", true).unwrap());
        assert_eq!(fs::read_to_string(&txt).unwrap(), "MJOLNIRLobby : 1\n");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn script_mods_include_folders_mods_txt_does_not_name() {
        let dir = fake_mods_dir("list");
        fs::write(dir.join("mods.txt"), "MJOLNIRHud : 1\nMJOLNIRMultiplayer : 1\n").unwrap();
        for name in ["MJOLNIRHud", "MJOLNIRMultiplayer", "MJOLNIRLobby", "MJOLNIRCore"] {
            fs::create_dir_all(dir.join(name).join("Scripts")).unwrap();
        }
        fs::write(dir.join("MJOLNIRCore").join("enabled.txt"), "").unwrap();
        fs::create_dir_all(dir.join("shared").join("UEHelpers")).unwrap();

        let mods = list_script_mods(&dir);
        let seen: Vec<(&str, bool)> = mods.iter().map(|m| (m.name.as_str(), m.enabled)).collect();
        assert_eq!(
            seen,
            [
                ("MJOLNIRHud", true),
                ("MJOLNIRMultiplayer", true),
                // UE4SS starts an unlisted mod only for its enabled.txt.
                ("MJOLNIRCore", true),
                ("MJOLNIRLobby", false),
            ],
            "mods.txt order first, then the unlisted folders by name; no Scripts, no mod"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ue4ss_cache_is_cleared_only_when_exe_changes() {
        let root = fake_install("cache-invalidation");
        let exe = root.join("Meteorite/Binaries/Win64").join(GAME_EXE);
        let cache = root.join("Meteorite/Binaries/Win64/ue4ss/cache");
        fs::create_dir_all(&cache).unwrap();
        let stale_bin = cache.join("HaloCampaignEvolved.exe.cache");
        fs::write(&exe, b"exe-v1").unwrap();
        fs::write(&stale_bin, b"stale-aob").unwrap();

        assert!(
            invalidate_ue4ss_cache_if_exe_changed(&root).unwrap(),
            "missing stamp should clear stale cache"
        );
        assert!(!stale_bin.exists(), "stale cache file must be removed");
        assert!(cache.join(UE4SS_CACHE_EXE_STAMP).is_file());

        // Subsequent launch with unchanged exe leaves newly generated cache intact.
        let fresh_bin = cache.join("HaloCampaignEvolved.exe.cache");
        fs::write(&fresh_bin, b"fresh-aob").unwrap();
        assert!(
            !invalidate_ue4ss_cache_if_exe_changed(&root).unwrap(),
            "unchanged exe should keep valid cache"
        );
        assert!(fresh_bin.exists(), "valid cache must be preserved");

        // Simulating a game update (different exe bytes/size) clears cache again.
        fs::write(&exe, b"exe-v2-updated").unwrap();
        assert!(
            invalidate_ue4ss_cache_if_exe_changed(&root).unwrap(),
            "updated exe should invalidate cache"
        );
        assert!(!fresh_bin.exists(), "old cache file must be cleared after update");

        let _ = fs::remove_dir_all(root.parent().expect("library"));
    }

    fn assert_steam_exe(cmd: &std::process::Command, exe: &Path) {
        use std::ffi::OsStr;
        assert_eq!(cmd.get_program(), exe);
        assert_eq!(cmd.get_current_dir(), exe.parent());
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [OsStr::new("-noeac")]);
        let envs: Vec<_> = cmd.get_envs().collect();
        for key in ["SteamAppId", "SteamGameId"] {
            assert!(envs.contains(&(OsStr::new(key), Some(OsStr::new(STEAM_APP_ID)))));
        }
    }

    #[test]
    fn cu5_defaults_to_the_detected_game_for_new_and_existing_steam_players() {
        let root = fake_install("cu5-default");
        let bin = binaries_dir(&root);
        let exe = bin.join(GAME_EXE);
        fs::write(&exe, b"game").unwrap();
        fs::write(bin.join("dwmapi.dll"), b"mods").unwrap();
        fs::write(root.join("start_protected_game.exe"), b"protected").unwrap();
        let old: LauncherSettings = serde_json::from_str(
            r#"{"launch_method":"steam","custom_exe_path":"stale.exe","skip_intro":false}"#,
        ).unwrap();
        let install = Some((root.clone(), "steam".into()));
        for settings in [LauncherSettings::default(), old] {
            let skip = settings.skip_intro;
            let launch = LaunchContext::new(settings, install.clone());
            assert!(launch.direct() && launch.prepare_mods());
            assert_eq!(launch.settings.skip_intro, skip);
            assert!(launch.settings.custom_exe_path.is_none());
            assert!(!launch.status.safe_for_online);
            assert_eq!(launch.command(|| Err("sign in".into())).unwrap_err(), "sign in");
            assert_steam_exe(&launch.command(|| Ok(())).unwrap(), &exe);
        }
        // A missing binary never turns into a protected store launch.
        fs::remove_file(&exe).unwrap();
        fs::remove_file(bin.join("Meteorite-Win64-Shipping.exe")).unwrap();
        let missing = LaunchContext::new(Default::default(), install);
        assert!(missing.command(|| panic!()).is_err());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn unknown_install_keeps_the_flag_and_never_assumes_protected_play_is_safe() {
        let default = LaunchContext::new(Default::default(), None);
        let cmd = default.command(|| panic!()).unwrap();
        assert_eq!(cmd.get_args().last().unwrap(), "steam://run/2806050//-noeac/");
        let settings = LauncherSettings { launch_method: "steam_protected".into(), ..Default::default() };
        assert!(LaunchContext::new(settings, None).command(|| panic!()).is_err());
        assert!(!direct_exe_needs_steam_env(Path::new("standalone/MyBuild.exe"), "unknown"));
    }

    #[test]
    fn manual_win64_and_custom_launches_are_not_dependent_on_eac_files() {
        let root = fake_install("cu5-manual");
        let bin = binaries_dir(&root);
        let custom = bin.join("Custom Game.exe");
        fs::write(&custom, b"custom").unwrap();
        let settings = LauncherSettings {
            launch_method: "exe".into(),
            custom_exe_path: Some(custom.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let launch = LaunchContext::new(settings.clone(), None);
        assert_steam_exe(&launch.command(|| Ok(())).unwrap(), &custom);

        let install = Some((root.clone(), "manual".into()));
        let cu4 = LaunchContext::new(Default::default(), install.clone());
        assert!(!cu4.direct());
        let cmd = cu4.command(|| panic!()).unwrap();
        assert_eq!(cmd.get_args().last().unwrap(), "steam://run/2806050//-noeac/");

        fs::write(root.join("Meteorite/Content/Paks/pakchunk600-Windows.ucas"), b"").unwrap();
        // Clean, but Steam would start its own copy rather than this one.
        let cu5 = LaunchContext::new(Default::default(), install.clone());
        assert!(cu5.direct() && cu5.prepare_mods());
        assert_steam_exe(&cu5.command(|| Ok(())).unwrap(), &bin.join("Meteorite-Win64-Shipping.exe"));
        let explicit = LaunchContext::new(settings, install);
        assert_steam_exe(&explicit.command(|| Ok(())).unwrap(), &custom);
        assert!(direct_exe(Some("START_PROTECTED_GAME.EXE"), None).unwrap_err().contains("protected play"));
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn protected_launches_keep_the_safety_check_and_skip_mod_setup() {
        let root = fake_install("cu5-store");
        fs::write(root.join("start_protected_game.exe"), b"protected").unwrap();
        let install = Some((root.clone(), "steam".into()));
        let settings = LauncherSettings { launch_method: "steam_protected".into(), ..Default::default() };
        let clean = LaunchContext::new(settings.clone(), install.clone());
        assert!(!clean.direct() && !clean.prepare_mods());
        let cmd = clean.command(|| panic!()).unwrap();
        assert_eq!(cmd.get_args().last().unwrap(), "steam://rungameid/2806050");
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    /// Whatever was saved, the copy that was checked is the copy that starts,
    /// and Easy Anti-Cheat starts exactly when that copy has no mods.
    #[test]
    fn mods_decide_the_anti_cheat_and_the_install_decides_the_store() {
        let steam = fake_install("matrix-steam");
        let xbox = fake_xbox_install("matrix-xbox");
        for root in [&steam, &xbox] {
            fs::write(root.join("start_protected_game.exe"), b"protected").unwrap();
        }
        let line = |cmd: std::process::Command| {
            let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
            format!("{} {}", cmd.get_program().to_string_lossy(), args.join(" "))
        };
        for modded in [false, true] {
            if modded {
                for root in [&steam, &xbox] {
                    fs::write(binaries_dir(root).join("dwmapi.dll"), b"mod").unwrap();
                }
            }
            for method in ["steam", "steam_protected", "gamepass", "exe"] {
                for (root, platform) in [(&steam, "steam"), (&xbox, "gamepass")] {
                    let settings = LauncherSettings { launch_method: method.into(), ..Default::default() };
                    let launch = LaunchContext::new(settings, Some((root.clone(), platform.into())));
                    assert_eq!((launch.direct(), launch.prepare_mods()), (modded, modded));
                    let cmd = line(launch.command(|| Ok(())).unwrap());
                    let expected = match (platform, modded) {
                        ("steam", false) => "steam://rungameid/2806050",
                        ("steam", true) => "Meteorite-Win64-Shipping.exe -noeac",
                        (_, false) => "shell:AppsFolder",
                        (_, true) => "Invoke-CommandInDesktopPackage",
                    };
                    assert!(cmd.contains(expected), "{method} {platform} modded={modded}: {cmd}");
                    assert_eq!(cmd.contains("-noeac"), modded, "{cmd}");
                }
            }
        }
        fs::remove_dir_all(steam.parent().unwrap()).unwrap();
        fs::remove_dir_all(xbox.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn the_chosen_store_is_used_unless_only_the_other_has_the_game() {
        let steam = fake_install("choose-steam");
        let xbox = fake_xbox_install("choose-xbox");
        let pick = |prefer_xbox, s: Option<&PathBuf>, x: Option<&PathBuf>| {
            choose_install(prefer_xbox, || s.cloned(), || x.cloned()).map(|(_, platform)| platform)
        };
        assert_eq!(pick(false, Some(&steam), Some(&xbox)).as_deref(), Some("steam"));
        assert_eq!(pick(true, Some(&steam), Some(&xbox)).as_deref(), Some("gamepass"));
        assert_eq!(pick(false, None, Some(&xbox)).as_deref(), Some("gamepass"));
        assert_eq!(pick(true, Some(&steam), None).as_deref(), Some("steam"));
        assert_eq!(pick(true, None, None), None);

        // Uninstalled from Steam, with the mod folders left behind.
        fs::remove_file(steam.join("Meteorite/Binaries/Win64/Meteorite-Win64-Shipping.exe")).unwrap();
        assert_eq!(pick(false, Some(&steam), Some(&xbox)).as_deref(), Some("gamepass"));
        assert_eq!(pick(false, Some(&steam), None).as_deref(), Some("steam"));
        assert_eq!(pick_install([steam.clone(), xbox.clone()].into_iter()), Some(xbox.clone()));
        fs::remove_dir_all(steam.parent().unwrap()).unwrap();
        fs::remove_dir_all(xbox.parent().unwrap().parent().unwrap()).unwrap();
    }

    /// A library folder with a name of its own says nothing about the store,
    /// and the packaged exe does not run when it is started directly.
    #[test]
    fn an_xbox_copy_is_known_by_its_files_and_never_started_bare() {
        let root = fake_xbox_install("own-library");
        assert_eq!(platform_for(&root), "manual");
        assert_eq!(platform_of(&root), "gamepass");
        // An empty Win64 folder does not hide the real one.
        fs::create_dir_all(root.join("Meteorite/Binaries/Win64")).unwrap();
        assert_eq!(platform_of(&root), "gamepass");

        let exe = binaries_dir(&root).join(GAME_EXE);
        let settings = LauncherSettings {
            launch_method: "exe".into(),
            custom_exe_path: Some(format!("\"{}\"", exe.display())),
            ..Default::default()
        };
        let launch = LaunchContext::new(settings, None);
        assert_eq!(launch.command(|| panic!()).unwrap().get_program(), "powershell.exe");
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn steam_libraries_are_read_from_the_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"F:\\\\Games\\\\Steam\"\n\t}\n}";
        assert_eq!(steam_libraries(vdf), [PathBuf::from(r"F:\Games\Steam")]);
    }

    #[cfg(windows)]
    #[test]
    fn a_refused_package_start_says_why() {
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", "[Console]::Error.WriteLine('Access is denied.'); exit 1"]);
        assert!(run_package_command(cmd).unwrap_err().contains("Access is denied."));
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", "exit 0"]);
        assert_eq!(run_package_command(cmd), Ok(()));
    }

    #[test]
    fn the_xbox_start_is_retried_only_after_its_sign_in_helper() {
        let retry = |parts: &[((bool, bool), usize)]| {
            package_start_needs_retry(parts.iter().flat_map(|(look, n)| std::iter::repeat_n(*look, *n)))
        };
        let (none, game, helper, both) = ((false, false), (true, false), (false, true), (true, true));
        // The game shows, fetches the helper and closes (seen 2026-12-22).
        assert!(retry(&[(none, 1), (both, 2), (helper, 15), (none, 5)]));
        assert!(retry(&[(game, 1), (helper, 15), (none, 5)]));
        // It lived 20 seconds first (seen 2026-12-25).
        assert!(retry(&[(game, 12), (helper, 5), (none, 5)]));
        assert!(retry(&[(none, 45)]));
        // Still waiting on the player.
        assert!(!retry(&[(both, 2), (helper, 298)]));
        // Running, with or without the helper first; or closed by the player.
        assert!(!retry(&[(none, 3), (game, 60)]));
        assert!(!retry(&[(both, 2), (helper, 10), (none, 1), (game, 20)]));
        assert!(!retry(&[(none, 2), (game, 4), (none, 60)]));
    }

    /// Starts the real game the way Launch Game does. Close it afterwards.
    #[cfg(windows)]
    #[test]
    #[ignore = "starts the Xbox app's copy of the game"]
    fn starts_the_real_xbox_copy_without_eac() {
        assert!(!game_running(), "the game is already running");
        let root = find_xbox_install().expect("Xbox app install");
        run_package_command(package_command(&root).unwrap()).unwrap();
        let started = (0..45).any(|_| {
            std::thread::sleep(std::time::Duration::from_secs(1));
            game_running()
        });
        assert!(started, "the game did not appear");
    }

    /// Read-only smoke test against the real installs. Nothing is started.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Xbox app's copy of the game"]
    fn installed_xbox_copy_is_found_through_windows() {
        let registered = registered_xbox_install().expect("registered package");
        assert!(has_game_exe(&registered) && is_xbox_build(&registered), "{}", registered.display());
        assert!(!registered.to_string_lossy().contains("WindowsApps"), "{}", registered.display());
        assert_eq!(find_xbox_install(), Some(registered));
        println!("{:#?}", launch_options());
    }

    #[test]
    fn wingdk_never_auto_switches_or_requires_steam() {
        let root = fake_xbox_install("cu5-gdk");
        fs::write(root.join("start_protected_game.exe"), b"protected").unwrap();
        let install = Some((root.clone(), "gamepass".into()));
        let settings = LauncherSettings { launch_method: "gamepass".into(), ..Default::default() };
        let store = LaunchContext::new(settings.clone(), install.clone());
        assert!(!store.direct() && !store.prepare_mods());
        assert_eq!(store.command(|| panic!()).unwrap().get_program(), "explorer.exe");
        // With mods in the folder, every choice but a hand-picked EXE starts
        // the exe inside its package with -noeac, never through Steam.
        fs::write(binaries_dir(&root).join("dwmapi.dll"), b"mod").unwrap();
        for method in ["gamepass", "steam", "exe"] {
            let settings = LauncherSettings { launch_method: method.into(), ..Default::default() };
            let modded = LaunchContext::new(settings, install.clone());
            assert!(modded.direct() && modded.prepare_mods(), "{method}");
            let cmd = modded.command(|| panic!()).unwrap();
            assert_eq!(cmd.get_program(), "powershell.exe");
            let script = cmd.get_args().last().unwrap().to_string_lossy().into_owned();
            assert!(script.contains("Invoke-CommandInDesktopPackage -PackageFamilyName "), "{script}");
            assert!(script.contains("WinGDK") && script.contains("-Args '-noeac'"), "{script}");
            assert_eq!(cmd.get_envs().count(), 0);
        }
        fs::remove_file(binaries_dir(&root).join("dwmapi.dll")).unwrap();
        fs::remove_dir_all(root.parent().unwrap().parent().unwrap()).unwrap();
    }
}
