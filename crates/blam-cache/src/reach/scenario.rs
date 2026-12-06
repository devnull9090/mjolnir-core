//! MCC Halo: Reach scenario (`scnr`), multi-BSP (`sbsp`), atmosphere (`atgf`/`fogg`),
//! and object palette/placement extraction.
//!
//! Verified on live MCC Halo: Reach maps (`20_sword_slayer.map`, `forge_halo.map`):
//! - `scnr + 0x050`: `structure_bsps` (stride `0xAC`, `sbsp` TagRef at `+0x00`)
//! - `scnr + 0x088`: `skies` (`scen` TagRef at `+0x00`)
//! - `scnr + 0x0FC` / `+0x108`: `scenery` (stride `0xDC`: `palette: i16 @ 0x00`, `pos: [f32;3] @ 0x08`, `rot: [f32;3] @ 0x14`) / `scenery_palette` (stride `0x20`)
//! - `scnr + 0x12C` / `+0x138`: `vehicles` / `vehicle_palette`
//! - `scnr + 0x144` / `+0x150`: `equipment` / `equipment_palette`
//! - `scnr + 0x15C` / `+0x168`: `weapons` / `weapon_palette`
//! - `scnr + 0x180` / `+0x18C`: `machines` / `machine_palette`
//! - `scnr + 0x1B0` / `+0x1BC`: `controls` / `control_palette`
//! - `scnr + 0x600` / `+0x60C`: `crates` / `crate_palette`
//! - `sbsp + 0x058`: `collision_materials`, `sbsp + 0x0F0`: `world_bounds` (`[f32; 6]`), `sbsp + 0x144`: `materials`.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::h2::cache::Group;
use crate::ir::WorldBounds;
use crate::reach::cache::{f32_at, i16_at};
use crate::reach::shader::RENDER_METHOD_GROUPS;
use crate::reach::CacheFile;

#[derive(Debug, Clone, Serialize)]
pub struct ReachBspSummary {
    pub index: usize,
    pub datum: u32,
    pub tag_path: String,
    pub world_bounds: Option<WorldBounds>,
    pub collision_material_count: usize,
    pub render_material_count: usize,
    pub resource_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachSceneryPlacement {
    pub palette_index: usize,
    pub asset: String,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachScenarioSummary {
    pub map_name: String,
    pub scenario: String,
    pub build: String,
    pub tag_count: usize,
    pub loaded_tag_count: usize,
    pub group_count: usize,
    pub page_count: usize,
    pub segment_count: usize,
    pub resource_count: usize,
    pub shared_files: Vec<String>,
    pub bsps: Vec<ReachBspSummary>,
    pub atmosphere_globals: Vec<String>,
    pub fog_tags: Vec<String>,
    pub sky_atmosphere_tags: Vec<String>,
    pub shader_counts_by_group: BTreeMap<String, usize>,
    pub palette_counts: BTreeMap<String, usize>,
    pub scenery_placements: Vec<ReachSceneryPlacement>,
    pub animation_graph_count: usize,
    pub decorator_set_count: usize,
}

fn read_bounds(map: &CacheFile, sbsp_off: usize) -> Option<WorldBounds> {
    let o = sbsp_off.checked_add(0xF0)?;
    let x0 = f32_at(&map.data, o)? as f64;
    let x1 = f32_at(&map.data, o + 4)? as f64;
    let y0 = f32_at(&map.data, o + 8)? as f64;
    let y1 = f32_at(&map.data, o + 12)? as f64;
    let z0 = f32_at(&map.data, o + 16)? as f64;
    let z1 = f32_at(&map.data, o + 20)? as f64;
    let vals = [x0, x1, y0, y1, z0, z1];
    if vals.iter().all(|v| v.is_finite() && v.abs() < 100_000.0) && x0 <= x1 && y0 <= y1 && z0 <= z1 {
        Some(WorldBounds { min: [x0, y0, z0], max: [x1, y1, z1] })
    } else {
        None
    }
}

/// Extract a structured summary of an MCC Halo: Reach map's BSPs, atmosphere/fog,
/// shader families, palettes, scenery placements, and `play`/`zone` resources.
pub fn inspect_scenario(map: &CacheFile) -> ReachScenarioSummary {
    let mut bsps = Vec::new();
    let mut palette_counts = BTreeMap::new();
    let mut scenery_placements = Vec::new();

    if let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) {
        // Structure BSPs (`scnr + 0x050`, stride `0xAC`).
        let (bn, bat) = map.block(scnr.saturating_add(0x50), 0xAC);
        for i in 0..bn {
            let Some((_, b_datum)) = map.tagref(bat + i * 0xAC) else {
                continue;
            };
            let Some(be) = map.entry(b_datum) else {
                continue;
            };
            let (world_bounds, col_mats, ren_mats) = match be.offset {
                Some(bo) => (
                    read_bounds(map, bo),
                    map.block(bo.saturating_add(0x58), 16).0,
                    map.block(bo.saturating_add(0x144), 16).0,
                ),
                None => (None, 0, 0),
            };
            bsps.push(ReachBspSummary {
                index: i,
                datum: b_datum,
                tag_path: be.name.clone(),
                world_bounds,
                collision_material_count: col_mats,
                render_material_count: ren_mats,
                resource_count: map.resources_of(b_datum).len(),
            });
        }

        // Object palettes.
        for &(label, off, stride) in &[
            ("skies", 0x088usize, 0x10usize),
            ("scenery", 0x108, 0x20),
            ("vehicles", 0x138, 0x20),
            ("equipment", 0x150, 0x20),
            ("weapons", 0x168, 0x20),
            ("machines", 0x18C, 0x20),
            ("controls", 0x1BC, 0x20),
            ("crates", 0x60C, 0x20),
        ] {
            let (cnt, _) = map.block(scnr.saturating_add(off), stride);
            if cnt > 0 {
                palette_counts.insert(label.to_string(), cnt);
            }
        }

        // Scenery palette names + placements (`scnr + 0x0FC`, stride `0xDC`).
        let (pn, pat) = map.block(scnr.saturating_add(0x108), 0x20);
        let scen_pal: Vec<String> = (0..pn)
            .map(|i| {
                map.tagref(pat + i * 0x20)
                    .and_then(|(_, d)| map.entry(d))
                    .map(|e| e.name.clone())
                    .unwrap_or_default()
            })
            .collect();
        let (sn, sat) = map.block(scnr.saturating_add(0xFC), 0xDC);
        for i in 0..sn {
            let e = sat + i * 0xDC;
            let Ok(pi) = usize::try_from(i16_at(&map.data, e).unwrap_or(-1)) else {
                continue;
            };
            let Some(asset) = scen_pal.get(pi).filter(|s| !s.is_empty()) else {
                continue;
            };
            let pos = [
                f32_at(&map.data, e + 8).unwrap_or(0.0),
                f32_at(&map.data, e + 12).unwrap_or(0.0),
                f32_at(&map.data, e + 16).unwrap_or(0.0),
            ];
            let rot = [
                f32_at(&map.data, e + 20).unwrap_or(0.0),
                f32_at(&map.data, e + 24).unwrap_or(0.0),
                f32_at(&map.data, e + 28).unwrap_or(0.0),
            ];
            if pos.iter().all(|v| v.is_finite()) && rot.iter().all(|v| v.is_finite()) {
                scenery_placements.push(ReachSceneryPlacement {
                    palette_index: pi,
                    asset: asset.clone(),
                    pos,
                    rot,
                });
            }
        }
    }

    let mut shader_counts_by_group = BTreeMap::new();
    for g in RENDER_METHOD_GROUPS {
        let grp = Group::new(g);
        let n = map.tags.iter().filter(|t| t.group == grp && t.offset.is_some()).count();
        if n > 0 {
            shader_counts_by_group.insert(grp.name(), n);
        }
    }

    let names_of = |code: &[u8; 4]| -> Vec<String> {
        let grp = Group::new(code);
        map.tags
            .iter()
            .filter(|t| t.group == grp && t.offset.is_some() && !t.name.is_empty())
            .map(|t| t.name.clone())
            .collect()
    };

    ReachScenarioSummary {
        map_name: map.name.clone(),
        scenario: map.scenario.clone(),
        build: map.build.clone(),
        tag_count: map.tags.len(),
        loaded_tag_count: map.tags.iter().filter(|t| t.offset.is_some()).count(),
        group_count: map.groups.len(),
        page_count: map.pages.len(),
        segment_count: map.segments.len(),
        resource_count: map.resources.len(),
        shared_files: map.shared_files.clone(),
        bsps,
        atmosphere_globals: names_of(b"atgf"),
        fog_tags: names_of(b"fogg"),
        sky_atmosphere_tags: names_of(b"skya"),
        shader_counts_by_group,
        palette_counts,
        scenery_placements,
        animation_graph_count: map
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"jmad") && t.offset.is_some())
            .count(),
        decorator_set_count: map
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"dctr") && t.offset.is_some())
            .count(),
    }
}
