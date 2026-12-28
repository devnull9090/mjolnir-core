//! Generic per-mod settings schema, validation, and on-disk storage.
//!
//! Any code mod may declare a `"settings"` array in its `mod.json`. The
//! launcher reads that schema, renders controls dynamically, and saves the
//! player's values to `<game_binaries>/ue4ss/mjolnir-settings/<ModId>.json`.
//!
//! Keeping user values outside `ue4ss/Mods/<ModId>/` serves two invariants:
//!
//!   1. A signed mod's directory tree stays byte-identical to the signed
//!      release, so `hub::code_mods_status` never flags a configured mod as
//!      `modified`.
//!   2. Updating or reinstalling a mod never wipes the player's choices.
//!
//! The on-disk JSON is deliberately flat (`{ "schema_version": 1, "values": { ... } }`)
//! with primitive values only, so both UE4SS Lua (`ModSettings.lua`) and native
//! C DLLs (`native/include/mjolnir_mod_settings.h`) can read it without heavy
//! dependencies.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: u32 = 1;
const SETTINGS_DIR_NAME: &str = "mjolnir-settings";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettingType {
    Color,
    Select,
    Boolean,
    Number,
    String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VisibleWhen {
    pub key: String,
    pub equals: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SettingField {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: SettingType,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<SettingOption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<VisibleWhen>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModSettingsPayload {
    pub mod_id: String,
    pub schema: Vec<SettingField>,
    pub values: BTreeMap<String, Value>,
    pub defaults: BTreeMap<String, Value>,
    pub file_path: String,
}

#[derive(Debug, Deserialize)]
struct ModManifestSettings {
    #[serde(default)]
    settings: Vec<SettingField>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredSettingsFile {
    schema_version: u32,
    values: BTreeMap<String, Value>,
}

/// Restrict mod ids to safe single-segment folder/file names.
pub fn validate_mod_id(mod_id: &str) -> Result<(), String> {
    if mod_id.is_empty() || mod_id.len() > 64 {
        return Err("Mod id must be 1..=64 characters".into());
    }
    if !mod_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("Invalid mod id: {mod_id}"));
    }
    Ok(())
}

fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 64 {
        return Err("Setting key must be 1..=64 characters".into());
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return Err(format!("Invalid setting key: {key}"));
    }
    Ok(())
}

/// Normalize `#RGB`, `RGB`, `#RRGGBB`, or `RRGGBB` to uppercase `#RRGGBB`.
pub fn normalize_hex_color(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Invalid hex color '{raw}' (expected #RRGGBB)"));
    }
    match hex.len() {
        6 => Ok(format!("#{}", hex.to_ascii_uppercase())),
        3 => {
            let mut out = String::with_capacity(7);
            out.push('#');
            for ch in hex.chars() {
                let up = ch.to_ascii_uppercase();
                out.push(up);
                out.push(up);
            }
            Ok(out)
        }
        _ => Err(format!("Invalid hex color '{raw}' (expected #RRGGBB)")),
    }
}

fn validate_and_normalize_value(field: &SettingField, raw: &Value) -> Result<Value, String> {
    match field.kind {
        SettingType::Color => {
            let s = raw
                .as_str()
                .ok_or_else(|| format!("Setting '{}' must be a hex color string", field.key))?;
            Ok(Value::String(normalize_hex_color(s)?))
        }
        SettingType::Select => {
            let s = raw
                .as_str()
                .ok_or_else(|| format!("Setting '{}' must be a string", field.key))?;
            let opts = field
                .options
                .as_ref()
                .ok_or_else(|| format!("Select setting '{}' declares no options", field.key))?;
            if opts.iter().any(|o| o.value == s) {
                Ok(Value::String(s.to_string()))
            } else {
                Err(format!(
                    "Value '{s}' is not a valid option for setting '{}'",
                    field.key
                ))
            }
        }
        SettingType::Boolean => raw
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| format!("Setting '{}' must be true or false", field.key)),
        SettingType::Number => {
            let n = raw
                .as_f64()
                .ok_or_else(|| format!("Setting '{}' must be a number", field.key))?;
            if !n.is_finite() {
                return Err(format!("Setting '{}' must be a finite number", field.key));
            }
            if let Some(min) = field.min {
                if n < min {
                    return Err(format!("Setting '{}' must be at least {min}", field.key));
                }
            }
            if let Some(max) = field.max {
                if n > max {
                    return Err(format!("Setting '{}' must be at most {max}", field.key));
                }
            }
            // Keep integer JSON numbers tidy when the value has no fractional part.
            if n.fract() == 0.0 && n >= (i64::MIN as f64) && n <= (i64::MAX as f64) {
                Ok(Value::from(n as i64))
            } else {
                serde_json::Number::from_f64(n)
                    .map(Value::Number)
                    .ok_or_else(|| format!("Setting '{}' is not representable", field.key))
            }
        }
        SettingType::String => {
            let s = raw
                .as_str()
                .ok_or_else(|| format!("Setting '{}' must be a string", field.key))?;
            if let Some(max_len) = field.max_length {
                if s.chars().count() > max_len {
                    return Err(format!(
                        "Setting '{}' must be at most {max_len} characters",
                        field.key
                    ));
                }
            }
            Ok(Value::String(s.to_string()))
        }
    }
}

/// Directory holding all per-mod user config files (`<binaries>/ue4ss/mjolnir-settings`).
pub fn settings_dir(install_root: &Path) -> PathBuf {
    crate::binaries_dir(install_root)
        .join("ue4ss")
        .join(SETTINGS_DIR_NAME)
}

/// Path to one mod's user config JSON file.
pub fn settings_file_path(install_root: &Path, mod_id: &str) -> Result<PathBuf, String> {
    validate_mod_id(mod_id)?;
    Ok(settings_dir(install_root).join(format!("{mod_id}.json")))
}

/// Read and validate the `"settings"` array from `<mods_dir>/<mod_id>/mod.json`.
pub fn read_schema(mods_dir: &Path, mod_id: &str) -> Result<Vec<SettingField>, String> {
    validate_mod_id(mod_id)?;
    let manifest_path = mods_dir.join(mod_id).join("mod.json");
    let text = match fs::read_to_string(&manifest_path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Could not read {}: {e}", manifest_path.display())),
    };
    let parsed: ModManifestSettings = serde_json::from_str(&text)
        .map_err(|e| format!("Invalid settings schema in {}: {e}", manifest_path.display()))?;

    let mut seen = HashSet::new();
    for field in &parsed.settings {
        validate_key(&field.key)?;
        if !seen.insert(field.key.clone()) {
            return Err(format!(
                "Duplicate setting key '{}' in {mod_id}/mod.json",
                field.key
            ));
        }
        if field.kind == SettingType::Select {
            let count = field.options.as_ref().map_or(0, Vec::len);
            if count == 0 {
                return Err(format!(
                    "Select setting '{}' in {mod_id}/mod.json must declare at least one option",
                    field.key
                ));
            }
        }
        // Validate the schema's own default so broken manifests surface early.
        validate_and_normalize_value(field, &field.default)?;
    }

    Ok(parsed.settings)
}

/// Cheap check used by `list_script_mods` so My Mods shows a Settings button
/// only on mods that actually declare settings.
pub fn has_settings(mods_dir: &Path, mod_id: &str) -> bool {
    read_schema(mods_dir, mod_id)
        .map(|fields| !fields.is_empty())
        .unwrap_or(false)
}

fn defaults_map(schema: &[SettingField]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for field in schema {
        let normalized =
            validate_and_normalize_value(field, &field.default).unwrap_or_else(|_| field.default.clone());
        out.insert(field.key.clone(), normalized);
    }
    out
}

fn read_stored_values(path: &Path) -> BTreeMap<String, Value> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    if let Ok(stored) = serde_json::from_str::<StoredSettingsFile>(&text) {
        return stored.values;
    }
    // Tolerate a hand-written flat object `{ "key": value }` as well.
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) {
        return map.into_iter().collect();
    }
    BTreeMap::new()
}

fn write_stored_values(path: &Path, values: &BTreeMap<String, Value>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let payload = StoredSettingsFile {
        schema_version: SCHEMA_VERSION,
        values: values.clone(),
    };
    let mut json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed to serialize mod settings: {e}"))?;
    json.push('\n');

    // Atomic write: temp file in the same directory then rename so a running
    // game never observes a partially written JSON file.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes())
        .map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not replace {}: {e}", path.display()));
    }
    Ok(())
}

pub fn load_for_install(install_root: &Path, mod_id: &str) -> Result<ModSettingsPayload, String> {
    let mods_dir = crate::mods_dir(install_root);
    let schema = read_schema(&mods_dir, mod_id)?;
    let defaults = defaults_map(&schema);
    let file_path = settings_file_path(install_root, mod_id)?;
    let stored = read_stored_values(&file_path);

    let mut values = defaults.clone();
    for field in &schema {
        if let Some(raw) = stored.get(&field.key) {
            if let Ok(clean) = validate_and_normalize_value(field, raw) {
                values.insert(field.key.clone(), clean);
            }
        }
    }

    Ok(ModSettingsPayload {
        mod_id: mod_id.to_string(),
        schema,
        values,
        defaults,
        file_path: file_path.to_string_lossy().to_string(),
    })
}

pub fn save_for_install(
    install_root: &Path,
    mod_id: &str,
    incoming: Map<String, Value>,
) -> Result<ModSettingsPayload, String> {
    let mods_dir = crate::mods_dir(install_root);
    let schema = read_schema(&mods_dir, mod_id)?;
    if schema.is_empty() {
        return Err(format!("Mod '{mod_id}' does not declare any settings"));
    }
    let defaults = defaults_map(&schema);
    let mut clean_values = defaults.clone();

    for field in &schema {
        if let Some(raw) = incoming.get(&field.key) {
            let normalized = validate_and_normalize_value(field, raw)?;
            clean_values.insert(field.key.clone(), normalized);
        }
    }

    let file_path = settings_file_path(install_root, mod_id)?;
    write_stored_values(&file_path, &clean_values)?;

    Ok(ModSettingsPayload {
        mod_id: mod_id.to_string(),
        schema,
        values: clean_values,
        defaults,
        file_path: file_path.to_string_lossy().to_string(),
    })
}

pub fn reset_for_install(install_root: &Path, mod_id: &str) -> Result<ModSettingsPayload, String> {
    let file_path = settings_file_path(install_root, mod_id)?;
    if file_path.exists() {
        fs::remove_file(&file_path)
            .map_err(|e| format!("Could not remove {}: {e}", file_path.display()))?;
    }
    load_for_install(install_root, mod_id)
}

#[tauri::command]
pub fn get_mod_settings(mod_id: String) -> Result<ModSettingsPayload, String> {
    let (install_root, _) = crate::find_game_install().ok_or("Game not found")?;
    load_for_install(&install_root, &mod_id)
}

#[tauri::command]
pub fn save_mod_settings(
    mod_id: String,
    values: Map<String, Value>,
) -> Result<ModSettingsPayload, String> {
    let (install_root, _) = crate::find_game_install().ok_or("Game not found")?;
    save_for_install(&install_root, &mod_id, values)
}

#[tauri::command]
pub fn reset_mod_settings(mod_id: String) -> Result<ModSettingsPayload, String> {
    let (install_root, _) = crate::find_game_install().ok_or("Game not found")?;
    reset_for_install(&install_root, &mod_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_install(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("mjolnir-mod-settings-{tag}-{nanos}"));
        let mods = root.join("Meteorite/Binaries/Win64/ue4ss/Mods");
        fs::create_dir_all(&mods).unwrap();
        root
    }

    fn write_manifest(root: &Path, mod_id: &str, json: &Value) {
        let dir = root
            .join("Meteorite/Binaries/Win64/ue4ss/Mods")
            .join(mod_id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("mod.json"),
            serde_json::to_string_pretty(json).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn core_language_roundtrips_the_shipped_options_outside_the_mod() {
        let install = tempfile::tempdir().unwrap();
        let root = install.path();
        let id = "MJOLNIRCore";
        let manifest: Value =
            serde_json::from_str(include_str!("../../../../mods/MJOLNIRCore/mod.json")).unwrap();
        write_manifest(root, id, &manifest);
        let config = settings_file_path(root, id).unwrap();
        let initial = load_for_install(root, id).unwrap();
        assert_eq!(initial.values["language"], "auto");
        assert!(!config.exists());

        let save = |tag: &str| {
            let mut values = Map::new();
            values.insert("language".into(), json!(tag));
            save_for_install(root, id, values)
        };
        for tag in ["en", "es-419", "auto"] {
            save(tag).unwrap();
            let stored: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
            assert_eq!(stored["values"]["language"], tag);
            assert_eq!(load_for_install(root, id).unwrap().values["language"], tag);
        }
        assert!(config.ends_with("mjolnir-settings/MJOLNIRCore.json"));
        assert!(!config.starts_with(crate::mods_dir(root)));
        assert!(save("../es-419").is_err());
        assert_eq!(
            load_for_install(root, id).unwrap().values["language"],
            "auto"
        );
    }

    #[test]
    fn rejects_path_traversal_mod_ids() {
        assert!(validate_mod_id("MJOLNIRHudColor").is_ok());
        assert!(validate_mod_id("my-mod_1").is_ok());
        assert!(validate_mod_id("").is_err());
        assert!(validate_mod_id("../escape").is_err());
        assert!(validate_mod_id("a\\b").is_err());
        assert!(validate_mod_id("a/b").is_err());
        assert!(validate_mod_id("a.b").is_err());
    }

    #[test]
    fn normalizes_and_validates_hex_colors() {
        assert_eq!(normalize_hex_color("#f80").unwrap(), "#FF8800");
        assert_eq!(normalize_hex_color("57abbb").unwrap(), "#57ABBB");
        assert_eq!(normalize_hex_color("  #a3f0ff ").unwrap(), "#A3F0FF");
        assert!(normalize_hex_color("#12345").is_err());
        assert!(normalize_hex_color("#ZZZZZZ").is_err());
        assert!(normalize_hex_color("").is_err());
    }

    #[test]
    fn roundtrips_save_reload_overwrite_and_reset_outside_mod_dir() {
        let root = temp_install("roundtrip");
        write_manifest(
            &root,
            "MJOLNIRHudColor",
            &json!({
                "version": "0.1.0",
                "summary": "HUD colors",
                "category": "tools",
                "settings": [
                    {
                        "key": "preset",
                        "type": "select",
                        "label": "Theme preset",
                        "default": "amber",
                        "options": [
                            { "value": "amber", "label": "Amber" },
                            { "value": "custom", "label": "Custom" }
                        ]
                    },
                    {
                        "key": "custom_color",
                        "type": "color",
                        "label": "Custom color",
                        "default": "#f5a623",
                        "visible_when": { "key": "preset", "equals": "custom" }
                    },
                    {
                        "key": "recolor_menus",
                        "type": "boolean",
                        "label": "Recolor menus",
                        "default": true
                    },
                    {
                        "key": "opacity",
                        "type": "number",
                        "label": "Opacity",
                        "default": 1.0,
                        "min": 0.1,
                        "max": 1.0,
                        "step": 0.1
                    },
                    {
                        "key": "label",
                        "type": "string",
                        "label": "Tag",
                        "default": "hud",
                        "max_length": 16
                    }
                ]
            }),
        );

        let mods_dir = crate::mods_dir(&root);
        assert!(has_settings(&mods_dir, "MJOLNIRHudColor"));
        assert!(!has_settings(&mods_dir, "NoSuchMod"));

        // Initial load returns normalized defaults even before any file exists.
        let initial = load_for_install(&root, "MJOLNIRHudColor").unwrap();
        assert_eq!(initial.values["preset"], json!("amber"));
        assert_eq!(initial.values["custom_color"], json!("#F5A623"));
        assert_eq!(initial.values["recolor_menus"], json!(true));

        // Save custom values and verify atomic write lands outside ue4ss/Mods/<id>/.
        let mut patch = Map::new();
        patch.insert("preset".into(), json!("custom"));
        patch.insert("custom_color".into(), json!("#0f8"));
        patch.insert("recolor_menus".into(), json!(false));
        patch.insert("opacity".into(), json!(0.5));
        patch.insert("label".into(), json!("visor"));
        patch.insert("unknown_ignored".into(), json!("drop me"));

        let saved = save_for_install(&root, "MJOLNIRHudColor", patch).unwrap();
        assert_eq!(saved.values["preset"], json!("custom"));
        assert_eq!(saved.values["custom_color"], json!("#00FF88"));
        assert_eq!(saved.values["recolor_menus"], json!(false));
        assert!(!saved.values.contains_key("unknown_ignored"));

        let config_file = settings_file_path(&root, "MJOLNIRHudColor").unwrap();
        assert!(config_file.is_file());
        // Mod folder itself must still hold only mod.json (preserves signed tree digest!).
        let mod_entries: Vec<_> = fs::read_dir(mods_dir.join("MJOLNIRHudColor"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(mod_entries.len(), 1);

        // Overwrite existing file cleanly.
        let mut patch2 = Map::new();
        patch2.insert("preset".into(), json!("amber"));
        let saved2 = save_for_install(&root, "MJOLNIRHudColor", patch2).unwrap();
        assert_eq!(saved2.values["preset"], json!("amber"));
        assert_eq!(saved2.values["custom_color"], json!("#F5A623"));

        // Validation catches out-of-range numbers, bad select options, bad colors, and long strings.
        let mut bad_num = Map::new();
        bad_num.insert("opacity".into(), json!(2.5));
        assert!(save_for_install(&root, "MJOLNIRHudColor", bad_num).is_err());

        let mut bad_sel = Map::new();
        bad_sel.insert("preset".into(), json!("nope"));
        assert!(save_for_install(&root, "MJOLNIRHudColor", bad_sel).is_err());

        let mut bad_col = Map::new();
        bad_col.insert("custom_color".into(), json!("not-a-hex"));
        assert!(save_for_install(&root, "MJOLNIRHudColor", bad_col).is_err());

        let mut bad_str = Map::new();
        bad_str.insert("label".into(), json!("01234567890123456789"));
        assert!(save_for_install(&root, "MJOLNIRHudColor", bad_str).is_err());

        // Reset removes the user file and restores defaults.
        let reset = reset_for_install(&root, "MJOLNIRHudColor").unwrap();
        assert!(!config_file.exists());
        assert_eq!(reset.values, reset.defaults);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ignores_corrupt_stored_values_gracefully() {
        let root = temp_install("corrupt");
        write_manifest(
            &root,
            "SampleMod",
            &json!({
                "version": "0.1.0",
                "summary": "Sample",
                "category": "tools",
                "settings": [
                    { "key": "color", "type": "color", "label": "Color", "default": "#112233" },
                    { "key": "flag", "type": "boolean", "label": "Flag", "default": true }
                ]
            }),
        );
        let path = settings_file_path(&root, "SampleMod").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{ "schema_version": 1, "values": { "color": "invalid", "flag": false } }"#,
        )
        .unwrap();

        let loaded = load_for_install(&root, "SampleMod").unwrap();
        // Corrupt color falls back to default, valid flag is preserved.
        assert_eq!(loaded.values["color"], json!("#112233"));
        assert_eq!(loaded.values["flag"], json!(false));

        let _ = fs::remove_dir_all(&root);
    }
}
