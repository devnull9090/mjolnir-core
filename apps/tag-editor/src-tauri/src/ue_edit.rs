//! Cooked Unreal package inspection and property editing via `ue-asset::edit`.

use crate::catalog::Catalog;
use crate::project::SavedUeEdit;
use crate::{usmap, with_catalog, AppState};
use serde::Serialize;
use tauri::State;
use ue_asset::edit;
use ue_asset::package::ZenPackage;

#[derive(Serialize, Clone)]
pub struct UeExportSummary {
    pub index: usize,
    pub name: String,
    pub class: String,
}

#[derive(Serialize, Clone)]
pub struct UePropertyRow {
    pub path: String,
    pub kind: String,
    pub value: String,
    pub editable: bool,
    pub edited: bool,
}

#[derive(Serialize)]
pub struct UeAssetView {
    pub package: String,
    pub exports: Vec<UeExportSummary>,
    pub selected_export: usize,
    pub class_name: String,
    pub properties: Vec<UePropertyRow>,
}

/// Apply saved UE property edits onto a cooked package's bytes and return the re-laid package.
pub fn apply_ue_edits_to_package(
    raw_uasset: &[u8],
    scripts: &ue_asset::zen::ScriptObjects,
    usmap: &ue_asset::Usmap,
    edits: &[SavedUeEdit],
) -> Result<Vec<u8>, String> {
    let mut pkg = ZenPackage::parse(raw_uasset).map_err(|e| e.to_string())?;
    let mut by_export: std::collections::BTreeMap<usize, Vec<&SavedUeEdit>> =
        std::collections::BTreeMap::new();
    for e in edits {
        by_export.entry(e.export).or_default().push(e);
    }
    for (export_idx, list) in by_export {
        let mut exp = edit::open_export(&pkg, usmap, scripts, export_idx)?;
        for e in list {
            edit::set(
                usmap,
                &exp.class,
                &mut pkg.names,
                &mut exp.block,
                &e.path,
                &e.value,
            )?;
        }
        edit::write_export(&mut pkg, usmap, &exp)?;
    }
    Ok(pkg.write())
}

pub fn read_ue_asset_view(
    c: &Catalog,
    package_name: &str,
    export_idx: Option<usize>,
    pending: &[SavedUeEdit],
) -> Result<UeAssetView, String> {
    let usmap = usmap()?;
    let scripts = c.script_objects().ok_or("no script-object table")?;
    let raw = c
        .read_package(package_name)
        .ok_or_else(|| format!("package not found: {package_name}"))?;

    let patched = if pending.is_empty() {
        raw
    } else {
        apply_ue_edits_to_package(&raw, scripts, usmap, pending)?
    };

    let pkg = ZenPackage::parse(&patched).map_err(|e| e.to_string())?;
    let exports: Vec<UeExportSummary> = (0..pkg.export_map.len())
        .map(|i| {
            let class = edit::export_class(&pkg, scripts, i).unwrap_or_else(|| "Object".into());
            let e = &pkg.export_map[i];
            let name = pkg.mapped_name(e.name_index, e.name_number);
            UeExportSummary { index: i, name, class }
        })
        .collect();

    if exports.is_empty() {
        return Err(format!("{package_name} has no exports"));
    }

    let selected_export = match export_idx {
        Some(i) if i < exports.len() => i,
        _ => exports
            .iter()
            .position(|e| {
                matches!(
                    e.class.as_str(),
                    "MaterialInstanceConstant" | "DataAsset" | "PrimaryDataAsset"
                ) || (!e.class.contains("BlueprintGeneratedClass")
                    && usmap.structs.contains_key(&e.class))
            })
            .unwrap_or(0),
    };

    let exp = edit::open_export(&pkg, usmap, scripts, selected_export)?;
    let rows = edit::describe(usmap, &exp.class, &pkg.names.names, &exp.block);
    let edited_paths: std::collections::HashSet<&str> = pending
        .iter()
        .filter(|e| e.export == selected_export)
        .map(|e| e.path.as_str())
        .collect();

    let properties = rows
        .into_iter()
        .map(|r| UePropertyRow {
            edited: edited_paths.contains(r.path.as_str()),
            editable: !r.ty.starts_with("ObjectProperty") && r.ty != "Unsupported",
            path: r.path,
            kind: r.ty,
            value: r.value,
        })
        .collect();

    Ok(UeAssetView {
        package: package_name.to_string(),
        exports,
        selected_export,
        class_name: exp.class,
        properties,
    })
}

#[tauri::command]
pub fn ue_list_packages(query: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    with_catalog(&state, |c| Ok(c.search_packages(&query, 300)))
}

#[tauri::command]
pub fn ue_read_asset(
    package: String,
    export: Option<usize>,
    state: State<'_, AppState>,
) -> Result<UeAssetView, String> {
    let pending = {
        let work = state.work.lock().map_err(|e| e.to_string())?;
        work.ue_edits.get(&package).cloned().unwrap_or_default()
    };
    with_catalog(&state, |c| read_ue_asset_view(c, &package, export, &pending))
}

#[tauri::command]
pub fn ue_set_property(
    package: String,
    export: usize,
    path: String,
    value: String,
    state: State<'_, AppState>,
) -> Result<UeAssetView, String> {
    let mut candidate = {
        let work = state.work.lock().map_err(|e| e.to_string())?;
        work.ue_edits.get(&package).cloned().unwrap_or_default()
    };
    if let Some(existing) = candidate
        .iter_mut()
        .find(|e| e.export == export && e.path == path)
    {
        existing.value = value.clone();
    } else {
        candidate.push(SavedUeEdit {
            package: package.clone(),
            export,
            path: path.clone(),
            value: value.clone(),
        });
    }

    // Validate full round-trip against the real cooked package before committing.
    let view = with_catalog(&state, |c| {
        read_ue_asset_view(c, &package, Some(export), &candidate)
    })?;

    let mut work = state.work.lock().map_err(|e| e.to_string())?;
    work.ue_edits.insert(package, candidate);
    work.autosave()?;
    Ok(view)
}

#[tauri::command]
pub fn ue_revert_property(
    package: String,
    export: usize,
    path: String,
    state: State<'_, AppState>,
) -> Result<UeAssetView, String> {
    let pending = {
        let mut work = state.work.lock().map_err(|e| e.to_string())?;
        if let Some(list) = work.ue_edits.get_mut(&package) {
            list.retain(|e| !(e.export == export && e.path == path));
            if list.is_empty() {
                work.ue_edits.remove(&package);
            }
        }
        work.autosave()?;
        work.ue_edits.get(&package).cloned().unwrap_or_default()
    };
    with_catalog(&state, |c| read_ue_asset_view(c, &package, Some(export), &pending))
}

#[tauri::command]
pub fn ue_revert_asset(package: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut work = state.work.lock().map_err(|e| e.to_string())?;
    work.ue_edits.remove(&package);
    work.autosave()
}
