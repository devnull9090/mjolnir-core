//! Gen 4 (`scnr`, `sbsp`, `sbnk`, `hsdt`/`hscn`, `atgf`, `fogg`) scenario
//! inspection shared across Halo 4 MCC and H2A MP (`groundhog`).
//!
//! Verified deltas handled explicitly here:
//! - `scnr + 0xA4`: structure BSP block (stride `0x150`, `sbsp` tagref @ `+0x00`;
//!   `sbsp + 0x10C`: `[x0, x1, y0, y1, z0, z1]` world bounds).
//! - `scnr + 0x150`: scenery placements (stride `0x17C` in Halo 4, `0x180` in H2A MP).
//! - `scnr + 0x15C..+0x240`: 16-byte bare-tagref object palettes.
//! - `sbnk`: Wwise soundbank inventory; `hsdt`/`hscn`: split script container inventory.

use crate::detect::Game;
use crate::h2::Group;

use super::cache::{f32_at, i16_at, CacheFile};
use super::material::{self, MaterialInventory};

/// One BSP referenced by a Gen 4 `scnr`.
#[derive(Debug, Clone)]
pub struct BspSummary {
    pub index: usize,
    pub datum: u32,
    pub path: String,
    pub world_bounds: Option<[f32; 6]>,
}

/// One placed scenery instance from `scnr + 0x150`.
#[derive(Debug, Clone)]
pub struct SceneryPlacement {
    pub palette_index: usize,
    pub asset: String,
    pub position: [f32; 3],
    pub rotation_rad: [f32; 3],
}

/// Split Gen 4 HaloScript (`hsdt` / `hscn`) inventory.
#[derive(Debug, Clone, Default)]
pub struct SplitScriptInventory {
    pub hsdt_tag_count: usize,
    pub hscn_tag_count: usize,
    pub total_globals: usize,
    pub total_scripts: usize,
    pub total_expressions: usize,
}

/// Wwise soundbank (`sbnk`) inventory.
#[derive(Debug, Clone, Default)]
pub struct SoundbankInventory {
    pub sbnk_tag_count: usize,
    pub sample_names: Vec<String>,
}

/// Complete high-level Gen 4 scenario & subsystem inventory.
#[derive(Debug, Clone)]
pub struct ScenarioSummary {
    pub game: Game,
    pub map_name: String,
    pub scenario_path: String,
    pub tag_count: usize,
    pub loaded_tag_count: usize,
    pub group_count: usize,
    pub page_count: usize,
    pub resource_count: usize,
    pub bsps: Vec<BspSummary>,
    pub structure_design_count: usize,
    pub skies: Vec<String>,
    pub scenery_palette: Vec<String>,
    pub scenery_placements: Vec<SceneryPlacement>,
    pub biped_palette_count: usize,
    pub vehicle_palette_count: usize,
    pub equipment_palette_count: usize,
    pub weapon_palette_count: usize,
    pub machine_palette_count: usize,
    pub control_palette_count: usize,
    pub sound_scenery_palette_count: usize,
    pub materials: MaterialInventory,
    pub soundbanks: SoundbankInventory,
    pub scripts: SplitScriptInventory,
    pub atmosphere_globals: Vec<String>,
    pub fog_tags: Vec<String>,
    pub animation_graph_count: usize,
    pub decorator_set_count: usize,
    pub render_model_count: usize,
    pub collision_model_count: usize,
}

fn read_palette(map: &CacheFile, block_off: usize) -> Vec<String> {
    let Some((n, off)) = map.block_checked(block_off, 0x10) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let name = map
            .tagref(off + i * 0x10)
            .map(|(_, d)| map.tag_name(d).to_string())
            .unwrap_or_default();
        out.push(name);
    }
    out
}

fn read_sbsp_bounds(map: &CacheFile, sbsp_off: usize) -> Option<[f32; 6]> {
    let vals = [
        f32_at(&map.data, sbsp_off + 0x10C)?,
        f32_at(&map.data, sbsp_off + 0x110)?,
        f32_at(&map.data, sbsp_off + 0x114)?,
        f32_at(&map.data, sbsp_off + 0x118)?,
        f32_at(&map.data, sbsp_off + 0x11C)?,
        f32_at(&map.data, sbsp_off + 0x120)?,
    ];
    if vals.iter().all(|v| v.is_finite())
        && vals[0] < vals[1]
        && vals[2] < vals[3]
        && vals[4] < vals[5]
    {
        Some(vals)
    } else {
        None
    }
}

fn inspect_scripts(map: &CacheFile) -> SplitScriptInventory {
    let mut inv = SplitScriptInventory {
        hsdt_tag_count: map.tags_of(Group::new(b"hsdt")).count(),
        hscn_tag_count: map.tags_of(Group::new(b"hscn")).count(),
        ..Default::default()
    };
    for t in map.tags_of(Group::new(b"hsdt")) {
        let Some(off) = t.offset else { continue };
        // Gen 4 `hsdt` blocks: +0x0C globals/scripts, +0x18 scripts, +0x48 syntax expressions.
        if let Some((n, _)) = map.block(off + 0x0C) {
            inv.total_globals = inv.total_globals.saturating_add(n);
        }
        if let Some((n, _)) = map.block(off + 0x18) {
            inv.total_scripts = inv.total_scripts.saturating_add(n);
        }
        if let Some((n, _)) = map.block(off + 0x48) {
            inv.total_expressions = inv.total_expressions.saturating_add(n);
        }
    }
    inv
}

fn inspect_soundbanks(map: &CacheFile) -> SoundbankInventory {
    let mut sbnks: Vec<String> = map
        .tags_of(Group::new(b"sbnk"))
        .map(|t| t.name.clone())
        .collect();
    let count = sbnks.len();
    sbnks.truncate(8);
    SoundbankInventory {
        sbnk_tag_count: count,
        sample_names: sbnks,
    }
}

/// Inspect a Gen 4 (`Halo 4` or `H2A MP`) cache's scenario, BSPs, materials,
/// Wwise soundbanks, and split script containers.
pub fn inspect_scenario(map: &CacheFile) -> ScenarioSummary {
    let mut bsps = Vec::new();
    let mut structure_design_count = 0usize;
    let mut skies = Vec::new();
    let mut scenery_palette = Vec::new();
    let mut scenery_placements = Vec::new();
    let mut biped_palette_count = 0usize;
    let mut vehicle_palette_count = 0usize;
    let mut equipment_palette_count = 0usize;
    let mut weapon_palette_count = 0usize;
    let mut machine_palette_count = 0usize;
    let mut control_palette_count = 0usize;
    let mut sound_scenery_palette_count = 0usize;

    if let Some(scnr_off) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) {
        if let Some((n, off)) = map.block_checked(scnr_off + 0xA4, 0x150) {
            for i in 0..n {
                if let Some((grp, datum)) = map.tagref(off + i * 0x150) {
                    if grp != Group::new(b"sbsp") {
                        continue;
                    }
                    let world_bounds = map
                        .tag_offset(datum)
                        .and_then(|so| read_sbsp_bounds(map, so));
                    bsps.push(BspSummary {
                        index: i,
                        datum,
                        path: map.tag_name(datum).to_string(),
                        world_bounds,
                    });
                }
            }
        }
        if let Some((n, _)) = map.block_checked(scnr_off + 0xB0, 0x10) {
            structure_design_count = n;
        }
        if let Some((n, off)) = map.block_checked(scnr_off + 0xDC, 0x1C) {
            for i in 0..n {
                if let Some((_, d)) = map.tagref(off + i * 0x1C) {
                    let s = map.tag_name(d);
                    if !s.is_empty() {
                        skies.push(s.to_string());
                    }
                }
            }
        }
        scenery_palette = read_palette(map, scnr_off + 0x15C);
        biped_palette_count = map.block_checked(scnr_off + 0x174, 0x10).map(|(n, _)| n).unwrap_or(0);
        vehicle_palette_count = map.block_checked(scnr_off + 0x18C, 0x10).map(|(n, _)| n).unwrap_or(0);
        equipment_palette_count = map.block_checked(scnr_off + 0x1A4, 0x10).map(|(n, _)| n).unwrap_or(0);
        weapon_palette_count = map.block_checked(scnr_off + 0x1BC, 0x10).map(|(n, _)| n).unwrap_or(0);
        machine_palette_count = map.block_checked(scnr_off + 0x1E0, 0x10).map(|(n, _)| n).unwrap_or(0);
        control_palette_count = map.block_checked(scnr_off + 0x210, 0x10).map(|(n, _)| n).unwrap_or(0);
        sound_scenery_palette_count = map.block_checked(scnr_off + 0x240, 0x10).map(|(n, _)| n).unwrap_or(0);

        // Placement stride differs by +4 bytes between Halo 4 (0x17C) and H2A MP (0x180).
        let placement_stride = match map.game {
            Game::Halo2Anniversary => 0x180,
            _ => 0x17C,
        };
        if let Some((n, off)) = map.block_checked(scnr_off + 0x150, placement_stride) {
            for i in 0..n {
                let e = off + i * placement_stride;
                let pal = i16_at(&map.data, e).unwrap_or(-1);
                if pal < 0 {
                    continue;
                }
                let pal_idx = pal as usize;
                let Some(asset) = scenery_palette.get(pal_idx) else {
                    continue;
                };
                if asset.is_empty() {
                    continue;
                }
                let pos = [
                    f32_at(&map.data, e + 0x08).unwrap_or(0.0),
                    f32_at(&map.data, e + 0x0C).unwrap_or(0.0),
                    f32_at(&map.data, e + 0x10).unwrap_or(0.0),
                ];
                let rot = [
                    f32_at(&map.data, e + 0x14).unwrap_or(0.0),
                    f32_at(&map.data, e + 0x18).unwrap_or(0.0),
                    f32_at(&map.data, e + 0x1C).unwrap_or(0.0),
                ];
                if !pos.iter().all(|v| v.is_finite()) || !rot.iter().all(|v| v.is_finite()) {
                    continue;
                }
                scenery_placements.push(SceneryPlacement {
                    palette_index: pal_idx,
                    asset: asset.clone(),
                    position: pos,
                    rotation_rad: rot,
                });
            }
        }
    }

    ScenarioSummary {
        game: map.game,
        map_name: map.name.clone(),
        scenario_path: map.scenario.clone(),
        tag_count: map.tags.len(),
        loaded_tag_count: map.tags.iter().filter(|t| t.offset.is_some()).count(),
        group_count: map.groups.len(),
        page_count: map.pages.len(),
        resource_count: map.resources.len(),
        bsps,
        structure_design_count,
        skies,
        scenery_palette,
        scenery_placements,
        biped_palette_count,
        vehicle_palette_count,
        equipment_palette_count,
        weapon_palette_count,
        machine_palette_count,
        control_palette_count,
        sound_scenery_palette_count,
        materials: material::inspect_materials(map),
        soundbanks: inspect_soundbanks(map),
        scripts: inspect_scripts(map),
        atmosphere_globals: map
            .tags_of(Group::new(b"atgf"))
            .map(|t| t.name.clone())
            .collect(),
        fog_tags: map
            .tags_of(Group::new(b"fogg"))
            .map(|t| t.name.clone())
            .collect(),
        animation_graph_count: map.tags_of(Group::new(b"jmad")).count(),
        decorator_set_count: map.tags_of(Group::new(b"dctr")).count(),
        render_model_count: map.tags_of(Group::new(b"mode")).count(),
        collision_model_count: map.tags_of(Group::new(b"coll")).count(),
    }
}
