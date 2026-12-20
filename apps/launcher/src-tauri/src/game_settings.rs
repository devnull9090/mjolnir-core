//! A narrow editor for an existing Meteorite GameUserSettings.ini. The
//! webview supplies an edition and changed fields, never a path or INI text.
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const METEORITE: &str = "/Script/Meteorite.MeteoriteGameUserSettings";
const SCALABILITY: &str = "ScalabilityGroups";
const BACKUP: &str = "GameUserSettings.ini.mjolnir-launcher.bak";
const LIMIT: u64 = 1024 * 1024;
static ACCESS: Mutex<()> = Mutex::new(());
type Fields = BTreeMap<String, String>;

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Edition {
    Windows,
    WinGDK,
    XboxPackage,
}

impl Edition {
    fn path(self, local: &Path) -> PathBuf {
        let base = match self {
            Self::XboxPackage => local
                .join("Packages")
                .join(crate::crash::XBOX_PACKAGE)
                .join("LocalCache/Local"),
            _ => local.to_owned(),
        };
        let platform = if self == Self::Windows {
            "Windows"
        } else {
            "WinGDK"
        };
        base.join("Meteorite/Saved/Config")
            .join(platform)
            .join("GameUserSettings.ini")
    }
}

fn preferred_edition(local: &Path, binaries: Option<&Path>) -> Edition {
    let platform = binaries
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str());
    let packaged = Edition::XboxPackage.path(local).is_file();
    let game_pass = Edition::WinGDK.path(local).is_file();
    let prefer_xbox = match platform {
        Some("Win64") => false,
        Some("WinGDK") => true,
        _ => !Edition::Windows.path(local).is_file() && (game_pass || packaged),
    };
    if !prefer_xbox {
        Edition::Windows
    } else if packaged && !game_pass {
        Edition::XboxPackage
    } else {
        Edition::WinGDK
    }
}

#[derive(Serialize)]
pub struct GameSettings {
    edition: Edition,
    editions: Vec<Edition>,
    path: Option<String>,
    revision: String,
    fields: Fields,
    has_backup: bool,
    running: bool,
}

#[derive(Clone, Copy)]
enum Kind {
    Switch,
    Whole(u32, u32),
    Volume,
    Fps,
}

impl Kind {
    /// Parse on read AND write. Return normalized display values, without
    /// leaking paths, monitor identifiers or other settings to the webview.
    fn normalized(self, raw: &str) -> Option<String> {
        match self {
            Self::Switch => match raw.to_ascii_lowercase().as_str() {
                "true" | "1" => Some("True".into()),
                "false" | "0" => Some("False".into()),
                _ => None,
            },
            Self::Whole(min, max) => {
                let n = raw.parse::<u32>().ok()?;
                (min..=max).contains(&n).then(|| n.to_string())
            }
            Self::Volume | Self::Fps => {
                let n = raw.parse::<f64>().ok()?;
                let valid = match self {
                    Self::Volume => (0.0..=1.0).contains(&n),
                    _ => n == -1.0 || n == 0.0 || (1.0..=1000.0).contains(&n),
                };
                valid.then(|| n.to_string())
            }
        }
    }
}

const VIDEO: &[(&str, Kind)] = &[
    ("FullscreenMode", Kind::Whole(0, 2)),
    ("ResolutionSizeX", Kind::Whole(640, 16384)),
    ("ResolutionSizeY", Kind::Whole(360, 16384)),
    ("FrameRateLimit", Kind::Fps),
    ("bUseVSync", Kind::Switch),
    ("bUseDynamicResolution", Kind::Switch),
    ("VolumeMaster", Kind::Volume),
    ("VolumeMusicMenu", Kind::Volume),
    ("VolumeSFXMenu", Kind::Volume),
    ("ScreenReaderEnabled", Kind::Switch),
    ("ScreenReaderVolume", Kind::Volume),
];

const QUALITY: &[&str] = &[
    "sg.ViewDistanceQuality",
    "sg.AntiAliasingQuality",
    "sg.ShadowQuality",
    "sg.GlobalIlluminationQuality",
    "sg.ReflectionQuality",
    "sg.PostProcessQuality",
    "sg.TextureQuality",
    "sg.EffectsQuality",
    "sg.FoliageQuality",
    "sg.ShadingQuality",
    "sg.LandscapeQuality",
];

// Keep Unreal's last-confirmed values in step with an explicit display
// change only. PreferredFullscreenMode may otherwise intentionally differ.
const MIRRORS: &[(&str, &str)] = &[
    ("LastConfirmedFullscreenMode", "FullscreenMode"),
    ("PreferredFullscreenMode", "FullscreenMode"),
    ("LastUserConfirmedResolutionSizeX", "ResolutionSizeX"),
    ("LastUserConfirmedResolutionSizeY", "ResolutionSizeY"),
];

fn kind(key: &str) -> Option<Kind> {
    if QUALITY.contains(&key) {
        return Some(Kind::Whole(0, 4));
    }
    VIDEO
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, ty)| *ty)
}

/// Locate just the value bytes, retaining BOM, comments, line endings, key
/// spelling, whitespace, and everything not owned by the editor.
fn ranges(text: &str) -> Vec<(&'static str, Range<usize>)> {
    let mut section = "";
    let mut result = Vec::new();
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let line = line.split([';', '#']).next().unwrap_or("");
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let known = if section.eq_ignore_ascii_case(METEORITE) {
            VIDEO
                .iter()
                .map(|(name, _)| *name)
                .chain(MIRRORS.iter().map(|(name, _)| *name))
                .find(|name| key.eq_ignore_ascii_case(name))
        } else if section.eq_ignore_ascii_case(SCALABILITY) {
            QUALITY
                .iter()
                .copied()
                .find(|name| key.eq_ignore_ascii_case(name))
        } else {
            None
        };
        if let Some(name) = known {
            let offset = start + line.len() - value.trim_start().len();
            result.push((name, offset..offset + value.trim().len()));
        }
    }
    result
}

fn parse(text: &str) -> Result<Fields, String> {
    let mut fields = Fields::new();
    for (key, range) in ranges(text) {
        let Some(ty) = kind(key) else { continue };
        if let Some(value) = ty.normalized(&text[range]) {
            fields.insert(key.to_owned(), value);
        } else {
            fields.remove(key);
        }
    }
    if fields.is_empty() {
        return Err(
            "No supported values found in GameUserSettings.ini. Save your settings in Halo first."
                .into(),
        );
    }
    Ok(fields)
}

fn patch(text: &str, changes: Fields) -> Result<String, String> {
    let current = parse(text)?;
    let mut edits = Fields::new();
    for (key, value) in changes {
        let ty = kind(&key)
            .filter(|_| current.contains_key(&key))
            .ok_or_else(|| format!("Unsupported or missing setting {key}"))?;
        let value = ty
            .normalized(&value)
            .ok_or_else(|| format!("Invalid value for {key}"))?;
        if current.get(&key) == Some(&value) {
            continue;
        }
        let rendered = match ty {
            Kind::Fps | Kind::Volume => format!("{:.6}", value.parse::<f64>().unwrap()),
            _ => value,
        };
        for &(alias, source) in MIRRORS {
            // Windowed mode remembers which fullscreen mode to return to.
            if source == key && !(alias == "PreferredFullscreenMode" && rendered == "2") {
                edits.insert(alias.to_string(), rendered.clone());
            }
        }
        edits.insert(key, rendered);
    }
    let mut output = text.to_string();
    // Work backwards so replacing a value never invalidates a later range.
    for (key, range) in ranges(text).into_iter().rev() {
        if let Some(value) = edits.get(key) {
            output.replace_range(range, value);
        }
    }
    Ok(output)
}

fn read_ini(path: &Path) -> Result<String, String> {
    let info =
        fs::symlink_metadata(path).map_err(|e| format!("Could not find the settings file. {e}"))?;
    if !info.is_file() || info.len() > LIMIT {
        return Err("Expected a regular game settings file under 1 MiB.".into());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("Could not read settings. {e}"))?;
    if text.contains('\0') {
        return Err("Unsupported settings file encoding.".into());
    }
    Ok(text)
}

fn revision(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn snapshot(local: &Path, edition: Edition, running: bool) -> Result<GameSettings, String> {
    let path = edition.path(local);
    let editions = [Edition::Windows, Edition::WinGDK, Edition::XboxPackage]
        .into_iter()
        .filter(|item| *item == edition || item.path(local).is_file())
        .collect();
    let mut result = GameSettings {
        edition,
        editions,
        path: None,
        fields: Fields::new(),
        revision: String::new(),
        has_backup: false,
        running,
    };
    if path.try_exists().map_err(|e| e.to_string())? {
        let text = read_ini(&path)?;
        result.fields = parse(&text)?;
        result.path = Some(path.display().to_string());
        result.revision = revision(&text);
        result.has_backup = path.with_file_name(BACKUP).is_file();
    }
    Ok(result)
}

fn stage(path: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing config folder")?)
        .map_err(|e| format!("Could not stage settings. {e}"))?;
    tmp.write_all(text.as_bytes())
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| format!("Could not write settings. {e}"))?;
    Ok(tmp)
}

fn replace(path: &Path, tmp: tempfile::NamedTempFile) -> Result<(), String> {
    tmp.persist(path)
        .map_err(|e| format!("Could not replace {}. {e}", path.display()))?;
    Ok(())
}

enum Action {
    Read,
    Save(Fields),
    Restore,
}

fn update(path: &Path, expected: &str, action: Action, running: bool) -> Result<(), String> {
    if running {
        return Err("Close Halo before saving or restoring settings.".into());
    }
    let current = read_ini(path)?;
    if revision(&current) != expected {
        return Err(
            "Halo’s settings changed on disk. Reload the file before editing again.".into(),
        );
    }
    let backup = path.with_file_name(BACKUP);
    let previous = if backup.try_exists().map_err(|e| e.to_string())? {
        Some(read_ini(&backup)?)
    } else {
        None
    };
    let next = match action {
        Action::Read => return Ok(()),
        Action::Save(changes) => patch(&current, changes)?,
        Action::Restore => {
            let text = previous.as_ref().ok_or("No launcher backup available.")?;
            parse(text)?;
            text.clone()
        }
    };
    if next == current {
        return Ok(());
    }
    if fs::metadata(path)
        .map_err(|e| e.to_string())?
        .permissions()
        .readonly()
    {
        return Err("GameUserSettings.ini is read-only.".into());
    }
    // Stage both writes before replacing anything. Keep the immediately
    // preceding file, including on restore. Never use the game tooling's
    // separate .mjolnir-backup.
    let new_file = stage(path, &next)?;
    let new_backup = stage(&backup, &current)?;
    if read_ini(path)? != current {
        return Err("Settings changed while saving. Reload the file.".into());
    }
    replace(&backup, new_backup)?;
    if let Err(error) = replace(path, new_file) {
        // For example, a game that reopened the file with an exclusive lock.
        // Preserve the previous restore point if the change couldn't apply.
        if let Some(text) = previous {
            stage(&backup, &text)
                .and_then(|tmp| replace(&backup, tmp))
                .map_err(|e| format!("{error} Could not reinstate the old backup. {e}"))?;
        }
        return Err(error);
    }
    Ok(())
}

async fn access(
    edition: Option<Edition>,
    expected: String,
    action: Action,
) -> Result<GameSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = ACCESS.lock().map_err(|_| "Settings editor unavailable")?;
        let local = dirs::data_local_dir().ok_or("Cannot locate local game data.")?;
        let edition =
            edition.unwrap_or_else(|| preferred_edition(&local, crate::get_bin_dir().as_deref()));
        let running = crate::game_running();
        if !matches!(action, Action::Read) {
            update(&edition.path(&local), &expected, action, running)?;
        }
        snapshot(&local, edition, running)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_game_settings(edition: Option<Edition>) -> Result<GameSettings, String> {
    access(edition, String::new(), Action::Read).await
}

#[tauri::command]
pub async fn save_game_settings(
    edition: Edition,
    revision: String,
    changes: Fields,
) -> Result<GameSettings, String> {
    access(Some(edition), revision, Action::Save(changes)).await
}

#[tauri::command]
pub async fn restore_game_settings(
    edition: Edition,
    revision: String,
) -> Result<GameSettings, String> {
    access(Some(edition), revision, Action::Restore).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ini() -> String {
        format!(
            "\u{feff};réglages\r\n[ScalabilityGroups]\r\nsg.TextureQuality=3\r\n\
            [{METEORITE}]\r\n FullscreenMode = 2 ; window\r\nPreferredFullscreenMode=1\r\n\
            LastConfirmedFullscreenMode=2\r\nResolutionSizeX=1920\r\nResolutionSizeY=1080\r\n\
            LastUserConfirmedResolutionSizeX=1920\r\nLastUserConfirmedResolutionSizeY=1080\r\n\
            bUseVsync=False\r\nFrameRateLimit=-1.000000\r\nVolumeMaster=0.123456\r\n\
            ;unknown\r\nMonitor=Primary\r\n[Other]\r\nResolutionSizeX=1024"
        )
    }
    fn edit(key: &str, value: &str) -> Fields {
        Fields::from([(key.into(), value.into())])
    }

    #[test]
    fn roundtrip_preserves_unknown_data_and_matches_only_correct_sections() {
        let text = ini();
        let fields = parse(&text).unwrap();
        assert_eq!(fields["FullscreenMode"], "2");
        assert_eq!(fields["FrameRateLimit"], "-1");
        assert_eq!(fields["ResolutionSizeX"], "1920");
        assert_eq!(fields["bUseVSync"], "False");
        assert!(!fields.contains_key("Monitor"));
        assert_eq!(patch(&text, fields).unwrap(), text);
        let changed = patch(&text, edit("ResolutionSizeX", "2560")).unwrap();
        assert_eq!(changed, text.replace("1920", "2560"));
        let changed = patch(&text, edit("FullscreenMode", "0")).unwrap();
        assert_eq!(
            changed,
            text.replace(" = 2 ;", " = 0 ;")
                .replace("Mode=1", "Mode=0")
                .replace("Mode=2", "Mode=0")
        );
        let windowed = patch(&changed, edit("FullscreenMode", "2")).unwrap();
        assert_eq!(
            windowed,
            text.replace("PreferredFullscreenMode=1", "PreferredFullscreenMode=0")
        );
        assert_eq!(
            patch(&text, edit("VolumeMaster", "0.9")).unwrap(),
            text.replace("0.123456", "0.900000")
        );
        assert_eq!(
            patch(&text, edit("sg.TextureQuality", "0")).unwrap(),
            text.replace("Quality=3", "Quality=0")
        );
    }

    #[test]
    fn no_arbitrary_keys_injection_or_invalid_numbers() {
        let text = ini();
        for (key, value) in [
            ("Monitor", "Other"),
            ("PreferredFullscreenMode", "1"),
            ("ResolutionSizeX", "320"),
            ("ResolutionSizeY", "16385"),
            ("FullscreenMode", "3"),
            ("VolumeMaster", "NaN"),
            ("VolumeMaster", "1.1"),
            ("bUseVSync", "true\nOther=1"),
            ("FrameRateLimit", "inf"),
            ("FrameRateLimit", "-2"),
            ("sg.TextureQuality", "5"),
            ("bUseDynamicResolution", "False"),
        ] {
            assert!(patch(&text, edit(key, value)).is_err(), "{key}={value}");
        }
    }

    #[test]
    fn refuses_stale_and_running_edits_and_can_undo_a_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let path = Edition::Windows.path(tmp.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = ini();
        fs::write(&path, &original).unwrap();
        let rev = revision(&original);
        let change = || Action::Save(edit("bUseVSync", "True"));
        assert!(update(&path, &rev, change(), true).is_err());
        assert!(update(&path, "stale", change(), false).is_err());
        assert!(!path.with_file_name(BACKUP).exists());
        update(&path, &rev, change(), false).unwrap();
        let saved = read_ini(&path).unwrap();
        assert_eq!(saved, original.replace("Vsync=False", "Vsync=True"));
        assert_eq!(read_ini(&path.with_file_name(BACKUP)).unwrap(), original);
        assert!(update(&path, &rev, Action::Restore, false).is_err());
        assert!(update(&path, &revision(&saved), Action::Restore, true).is_err());
        update(&path, &revision(&saved), Action::Restore, false).unwrap();
        assert_eq!(read_ini(&path).unwrap(), original);
        assert_eq!(read_ini(&path.with_file_name(BACKUP)).unwrap(), saved);
        fs::write(path.with_file_name(BACKUP), "corrupt").unwrap();
        assert!(update(&path, &rev, Action::Restore, false).is_err());
        assert_eq!(read_ini(&path).unwrap(), original);
    }

    #[cfg(windows)]
    #[test]
    fn locked_settings_preserve_the_previous_backup() {
        use std::os::windows::fs::OpenOptionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("GameUserSettings.ini");
        let original = ini();
        let previous = format!("; earlier settings\r\n{original}");
        fs::write(&path, &original).unwrap();
        fs::write(path.with_file_name(BACKUP), &previous).unwrap();
        // Allow reads during staging, then deny replacement of the live file.
        let _lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ
            .open(&path)
            .unwrap();
        let change = Action::Save(edit("bUseVSync", "True"));
        assert!(update(&path, &revision(&original), change, false).is_err());
        assert_eq!(read_ini(&path).unwrap(), original);
        assert_eq!(read_ini(&path.with_file_name(BACKUP)).unwrap(), previous);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    }

    #[test]
    fn uses_the_selected_install_even_if_other_editions_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path();
        let win = Some(Path::new("Binaries/Win64"));
        let gdk = Some(Path::new("Binaries/WinGDK"));
        assert!(snapshot(local, Edition::Windows, false)
            .unwrap()
            .path
            .is_none());
        for edition in [Edition::XboxPackage, Edition::Windows, Edition::WinGDK] {
            let path = edition.path(local);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, ini()).unwrap();
            if edition == Edition::XboxPackage {
                assert_eq!(preferred_edition(local, gdk), edition);
                assert_eq!(preferred_edition(local, win), Edition::Windows);
            }
        }
        assert_eq!(preferred_edition(local, win), Edition::Windows);
        assert_eq!(preferred_edition(local, gdk), Edition::WinGDK);
        assert_eq!(
            snapshot(local, Edition::WinGDK, false)
                .unwrap()
                .editions
                .len(),
            3
        );
    }
}
