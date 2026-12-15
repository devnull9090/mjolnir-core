//! `mjolnir tagdiff` — what changed in the tag data between two builds.
//!
//! The game updates in place, so "what did this patch change" is only
//! answerable while both builds exist somewhere — the previous one as a
//! snapshot (`tools/game_snapshot.py materialize`), the current one as the
//! install. Given the two `Paks` directories this walks every shipped tag
//! (skipping mod override containers unless `--include-overrides`), sorts each
//! into added, removed, changed or identical by payload bytes, and for the
//! changed ones decodes both payloads and reports the differences field by field.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use blam_tag::diff::{diff_maps, flatten_with_meta, FieldDiff};
use clap::Args;
use serde::Serialize;

use crate::index;

#[derive(Args)]
pub struct TagDiffArgs {
    /// The older build's `Meteorite/Content/Paks` directory.
    #[arg(long)]
    paks_a: PathBuf,
    /// The newer build's `Meteorite/Content/Paks` directory.
    #[arg(long)]
    paks_b: PathBuf,
    /// Path to `oo2core_*_win64.dll`, or a directory containing one. Optional:
    /// without it the built-in decoder is used.
    #[arg(long, env = "OODLE")]
    oodle: Option<PathBuf>,
    /// Version label for the older build, recorded in the report.
    #[arg(long, default_value = "")]
    label_a: String,
    /// Version label for the newer build, recorded in the report.
    #[arg(long, default_value = "")]
    label_b: String,
    /// Write the full report as JSON here.
    #[arg(long)]
    json: Option<PathBuf>,
    /// Field differences shown per changed tag; the JSON always carries all of
    /// them.
    #[arg(long, default_value_t = 12)]
    show: usize,
    /// Block elements decoded per block. Elements past this compare by count
    /// only, which keeps a scenario_structure_bsp from costing gigabytes.
    #[arg(long, default_value_t = 256)]
    elements: usize,
    /// Total node budget per tag when building value trees.
    #[arg(long, default_value_t = 500_000)]
    max_nodes: usize,
    /// Restrict comparison to a single group directory name, e.g. `weapon`.
    #[arg(long)]
    group: Option<String>,
    /// Include mod override containers (`*_P`, `*mjolnir*`) alongside shipped containers.
    #[arg(long)]
    include_overrides: bool,
}

#[derive(Default, Serialize)]
struct GroupCounts {
    added: usize,
    removed: usize,
    changed: usize,
    substantive: usize,
    cook_noise: usize,
    decode_errors: usize,
}

struct ChangedTag {
    group: String,
    path: String,
    size_a: u64,
    size_b: u64,
    first_diff: Option<usize>,
    truncated: bool,
    decode_error: Option<String>,
    classification: &'static str,
    fields: Option<Vec<FieldDiff>>,
}

pub fn run(a: TagDiffArgs) -> Result<()> {
    let oodle: Vec<PathBuf> = a.oodle.clone().into_iter().collect();
    let idx_a = if a.include_overrides {
        index::build(&a.paks_a).context("older build")?
    } else {
        index::build_shipped(&a.paks_a).context("older build")?
    };
    let idx_b = if a.include_overrides {
        index::build(&a.paks_b).context("newer build")?
    } else {
        index::build_shipped(&a.paks_b).context("newer build")?
    };

    let group_filter = a.group.as_deref();
    let by_path_a: BTreeMap<String, &index::TagEntry> = idx_a
        .tags
        .iter()
        .filter(|t| group_filter.is_none_or(|g| t.group.eq_ignore_ascii_case(g)))
        .map(|t| (t.path.to_ascii_lowercase(), t))
        .collect();
    let by_path_b: BTreeMap<String, &index::TagEntry> = idx_b
        .tags
        .iter()
        .filter(|t| group_filter.is_none_or(|g| t.group.eq_ignore_ascii_case(g)))
        .map(|t| (t.path.to_ascii_lowercase(), t))
        .collect();

    let added: Vec<&index::TagEntry> = by_path_b
        .iter()
        .filter(|(p, _)| !by_path_a.contains_key(*p))
        .map(|(_, e)| *e)
        .collect();
    let removed: Vec<&index::TagEntry> = by_path_a
        .iter()
        .filter(|(p, _)| !by_path_b.contains_key(*p))
        .map(|(_, e)| *e)
        .collect();

    let mut by_group: BTreeMap<String, GroupCounts> = BTreeMap::new();
    for e in &added {
        by_group.entry(e.group.clone()).or_default().added += 1;
    }
    for e in &removed {
        by_group.entry(e.group.clone()).or_default().removed += 1;
    }

    let mut identical = 0usize;
    let mut unreadable = 0usize;
    let mut changed: Vec<ChangedTag> = Vec::new();
    let common: Vec<(&index::TagEntry, &index::TagEntry)> = by_path_a
        .iter()
        .filter_map(|(p, ea)| by_path_b.get(p).map(|eb| (*ea, *eb)))
        .collect();

    for (i, (ea, eb)) in common.iter().enumerate() {
        if i % 1000 == 0 {
            eprintln!("  {i}/{} compared", common.len());
        }
        let (Ok(buf_a), Ok(buf_b)) = (
            idx_a.read(ea, None, &oodle),
            idx_b.read(eb, None, &oodle),
        ) else {
            unreadable += 1;
            continue;
        };
        if buf_a == buf_b {
            identical += 1;
            continue;
        }
        let first_diff = buf_a
            .iter()
            .zip(buf_b.iter())
            .position(|(x, y)| x != y)
            .or(Some(buf_a.len().min(buf_b.len())));
        let flat_a = flatten_with_meta(&buf_a, ea.chunk.length as usize, a.elements, a.max_nodes);
        let flat_b = flatten_with_meta(&buf_b, eb.chunk.length as usize, a.elements, a.max_nodes);

        let (fields, truncated, decode_error) = match (flat_a, flat_b) {
            (Ok(fa), Ok(fb)) => (Some(diff_maps(&fa.map, &fb.map)), fa.truncated || fb.truncated, None),
            (Err(ea_err), Err(eb_err)) => (None, false, Some(format!("a: {ea_err}; b: {eb_err}"))),
            (Err(ea_err), Ok(_)) => (None, false, Some(format!("a: {ea_err}"))),
            (Ok(_), Err(eb_err)) => (None, false, Some(format!("b: {eb_err}"))),
        };
        let classification = if fields.as_ref().is_some_and(|f| f.is_empty()) && !truncated {
            "cook_noise"
        } else {
            "substantive"
        };

        let gc = by_group.entry(ea.group.clone()).or_default();
        gc.changed += 1;
        if decode_error.is_some() {
            gc.decode_errors += 1;
        }
        if classification == "cook_noise" {
            gc.cook_noise += 1;
        } else {
            gc.substantive += 1;
        }

        changed.push(ChangedTag {
            group: ea.group.clone(),
            path: ea.path.clone(),
            size_a: buf_a.len() as u64,
            size_b: buf_b.len() as u64,
            first_diff,
            truncated,
            decode_error,
            classification,
            fields,
        });
    }

    for e in &added {
        println!("ADDED    {:<24} {}", e.group, e.path);
    }
    for e in &removed {
        println!("REMOVED  {:<24} {}", e.group, e.path);
    }
    for c in &changed {
        println!(
            "CHANGED  {:<24} {}  ({} -> {} bytes, {})",
            c.group, c.path, c.size_a, c.size_b, c.classification
        );
        match &c.fields {
            Some(fields) => {
                for d in fields.iter().take(a.show) {
                    match (&d.before, &d.after) {
                        (Some(x), Some(y)) => println!("    {}: {} -> {}", d.path, x, y),
                        (None, Some(y)) => println!("    {} added: {}", d.path, y),
                        (Some(x), None) => println!("    {} removed: was {}", d.path, x),
                        (None, None) => {}
                    }
                }
                if fields.len() > a.show {
                    println!("    ... {} more field differences", fields.len() - a.show);
                }
                if fields.is_empty() {
                    println!(
                        "    (no field difference; truncated={}, elements={})",
                        c.truncated, a.elements
                    );
                }
            }
            None => println!(
                "    (decode error: {})",
                c.decode_error.as_deref().unwrap_or("unknown")
            ),
        }
    }
    let substantive_count = changed.iter().filter(|c| c.classification == "substantive").count();
    let cook_noise_count = changed.len() - substantive_count;
    println!(
        "# {} tags: {} added, {} removed, {} changed ({} substantive, {} cook_noise), {} identical, {} unreadable",
        common.len() + added.len() + removed.len(),
        added.len(),
        removed.len(),
        changed.len(),
        substantive_count,
        cook_noise_count,
        identical,
        unreadable
    );

    if let Some(out) = &a.json {
        let report = serde_json::json!({
            "generator": "mjolnir tagdiff",
            "from": a.label_a,
            "to": a.label_b,
            "tags": common.len() + added.len() + removed.len(),
            "identical": identical,
            "unreadable": unreadable,
            "substantive_changed": substantive_count,
            "cook_noise_changed": cook_noise_count,
            "by_group": by_group,
            "added": added.iter().map(|e| serde_json::json!({
                "group": e.group, "path": e.path, "bytes": e.chunk.length,
            })).collect::<Vec<_>>(),
            "removed": removed.iter().map(|e| serde_json::json!({
                "group": e.group, "path": e.path,
            })).collect::<Vec<_>>(),
            "changed": changed.iter().map(|c| serde_json::json!({
                "group": c.group,
                "path": c.path,
                "bytes_before": c.size_a,
                "bytes_after": c.size_b,
                "first_diff_offset": c.first_diff,
                "classification": c.classification,
                "truncated": c.truncated,
                "decode_error": c.decode_error,
                "decoded": c.fields.is_some(),
                "fields": c.fields.as_ref().map(|fields| fields.iter().map(|d| serde_json::json!({
                    "path": d.path, "before": d.before, "after": d.after,
                })).collect::<Vec<_>>()),
            })).collect::<Vec<_>>(),
        });
        std::fs::write(out, serde_json::to_string_pretty(&report)? + "\n")
            .with_context(|| format!("writing {}", out.display()))?;
        eprintln!("# wrote {}", out.display());
    }
    Ok(())
}
