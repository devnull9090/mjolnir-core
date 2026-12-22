//! Export every texture a search matches into a folder.
//!
//! The run takes minutes on a whole install, so the catalog lock is held only
//! while a texture's bytes are read: the rest of the editor keeps working, and
//! decoding happens on several threads at once.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{Emitter, Manager, State};

use crate::catalog::Catalog;
use crate::textures::export::{decode_threads, encode, for_each_parallel, relative_output, Format};
use crate::{textures, with_catalog, AppState};

/// The one run that may be under way.
#[derive(Default)]
pub struct BulkExport {
    running: AtomicBool,
    cancel: AtomicBool,
}

#[derive(Clone, Serialize)]
struct Progress {
    done: usize,
    total: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    written: usize,
    bytes: u64,
    /// Assets that sit among the textures but are something else.
    other: usize,
    /// Textures that could not be decoded, each with the reason.
    skipped: Vec<(String, String)>,
    cancelled: bool,
}

/// How many assets a search matches; the list itself stops at `MAX_ROWS`.
#[tauri::command]
pub fn count_textures(query: String, state: State<'_, AppState>) -> Result<usize, String> {
    with_catalog(&state, |c| Ok(c.search_textures(&query, usize::MAX).len()))
}

/// Export every texture matching `query` under `dest`. Progress goes out as
/// `texture-export` events.
#[tauri::command]
pub async fn export_textures(
    query: String,
    dest: String,
    format: String,
    mip: u32,
    app: tauri::AppHandle,
) -> Result<Summary, String> {
    let format = Format::from_extension(&format).ok_or("unknown texture format")?;
    let bulk = app.state::<BulkExport>();
    if bulk.running.swap(true, Ordering::SeqCst) {
        return Err("a texture export is already running".to_string());
    }
    bulk.cancel.store(false, Ordering::SeqCst);
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = worker.state::<AppState>();
        let bulk = worker.state::<BulkExport>();
        run(&state.catalog, &query, Path::new(&dest), format, mip, &bulk.cancel, &|done, total| {
            let _ = worker.emit("texture-export", Progress { done, total });
        })
    })
    .await;
    bulk.running.store(false, Ordering::SeqCst);
    result.map_err(|e| e.to_string())?
}

/// Ask the running export to stop. Files already written stay.
#[tauri::command]
pub fn cancel_texture_export(bulk: State<'_, BulkExport>) {
    bulk.cancel.store(true, Ordering::SeqCst);
}

/// A texture's package and bulk payload. `None` for an asset that is not a
/// `Texture2D`: the catalog lists textures by name, which lets others in.
fn read(c: &Catalog, index: usize, class: u64) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
    let uasset = c.read_texture_uasset(index)?;
    let package = ue_asset::zen::Package::parse(&uasset).map_err(|e| e.to_string())?;
    if !package.exports.iter().any(|e| e.class.0 == class) {
        return Ok(None);
    }
    let ubulk = match c.textures[index].ubulk {
        Some(_) => c.read_texture_ubulk(index)?,
        None => Vec::new(),
    };
    Ok(Some((uasset, ubulk)))
}

fn run(
    catalog: &Mutex<Option<Catalog>>,
    query: &str,
    dest: &Path,
    format: Format,
    mip: u32,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<Summary, String> {
    let class = ue_asset::package::script_import_index("/Script/Engine.Texture2D");
    // An absolute path lets Windows take asset paths past 260 characters.
    let dest = std::path::absolute(dest).map_err(|e| e.to_string())?;
    let locked = || catalog.lock().map_err(|e| e.to_string());
    let items: Vec<(usize, String)> = locked()?
        .as_ref()
        .ok_or("no installation is open")?
        .search_textures(query, usize::MAX)
        .into_iter()
        .map(|(index, t)| (index, t.short.clone()))
        .collect();

    let (done, written, other) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let bytes_written = AtomicU64::new(0);
    let skipped: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    progress(0, items.len());

    // A texture that will not decode is passed over. A file that cannot be
    // written ends the run: a full disk would fail every one after it too.
    for_each_parallel(&items, decode_threads(), |(index, short)| -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let loaded = {
            let guard = locked()?;
            // Another install may have been opened since, with other indices.
            let c = guard
                .as_ref()
                .filter(|c| c.textures.get(*index).is_some_and(|t| t.short == *short))
                .ok_or("the installation changed while exporting")?;
            read(c, *index, class)
        };
        let encoded = loaded.and_then(|loaded| {
            let Some((uasset, ubulk)) = loaded else {
                return Ok(None);
            };
            let header = textures::zen_header_size(&uasset).ok_or("not a zen package")?;
            let tex = textures::parse_texture(&uasset[header..])?;
            encode(&tex, &ubulk, format, mip).map(|(bytes, _)| Some(bytes))
        });
        match encoded {
            Ok(Some(bytes)) => {
                let out = dest.join(relative_output(short, format));
                let write = || {
                    if let Some(parent) = out.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&out, &bytes)
                };
                write().map_err(|e| format!("{}: {e}", out.display()))?;
                written.fetch_add(1, Ordering::Relaxed);
                bytes_written.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            }
            Ok(None) => {
                other.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => skipped.lock().unwrap().push((short.clone(), e)),
        }
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 10 == 0 || n == items.len() {
            progress(n, items.len());
        }
        Ok(())
    })?;

    let mut skipped = skipped.into_inner().unwrap();
    skipped.sort();
    Ok(Summary {
        written: written.into_inner(),
        bytes: bytes_written.into_inner(),
        other: other.into_inner(),
        skipped,
        // Cancelling after the last texture changed nothing.
        cancelled: done.into_inner() < items.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against an install, when `HCE_PAKS` names one: a bulk file matches the
    /// one the viewer's Export button writes, and a cancelled run writes none.
    #[test]
    fn bulk_files_match_a_single_export_and_cancel_stops() {
        let Ok(paks) = std::env::var("HCE_PAKS") else {
            return;
        };
        let catalog = Mutex::new(Some(Catalog::open(&paks, "").unwrap()));
        let dest = std::env::temp_dir().join(format!("mjolnir-bulk-{}", std::process::id()));
        let query = "AssaultRifle/Default/Textures";
        let last = Mutex::new((0, 0));
        let go = |cancel: bool| {
            run(&catalog, query, &dest, Format::Png, 0, &AtomicBool::new(cancel), &|d, t| {
                let mut last = last.lock().unwrap();
                *last = (d.max(last.0), t);
            })
            .unwrap()
        };

        let stopped = go(true);
        assert!(stopped.cancelled && stopped.written == 0 && !dest.exists());

        let all = go(false);
        assert!(!all.cancelled && all.written > 0, "{all:?}");
        let (done, total) = *last.lock().unwrap();
        assert_eq!(done, total);
        assert_eq!(total, all.written + all.other + all.skipped.len());

        let guard = catalog.lock().unwrap();
        let c = guard.as_ref().unwrap();
        let (index, t) = c.search_textures("T_rifle_assaultrifle_default_Masks", 1)[0];
        let out = dest.join(relative_output(&t.short, Format::Png));
        let single = crate::export_texture_bytes(c, index, "x.png").unwrap();
        assert!(std::fs::read(&out).unwrap() == single, "{}", out.display());
        std::fs::remove_dir_all(&dest).unwrap();
    }
}
