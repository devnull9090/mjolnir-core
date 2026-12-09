//! Gen 4 (`scnr`, `sbsp`, `sbnk`, `hsdt`/`hscn`, `atgf`, `fogg`) scenario
//! inspection shared across Halo 4 MCC and H2A MP (`groundhog`).
//!
//! Verified deltas handled explicitly here:
//! - `scnr + 0xA4`: structure BSP block (stride `0x150`, `sbsp` tagref @ `+0x00`;
//!   `sbsp + 0x10C`: `[x0, x1, y0, y1, z0, z1]` world bounds).
//! - `scnr + 0x100`: `zone_sets` (stride `0x1A0`: `name_sid @ +0x00`,
//!   inline ASCII `@ +0x04..+0x24`, `bsp_mask: u32 @ +0x10C`, `design_mask: u32 @ +0x110`).
//! - `scnr + 0x150`: scenery placements (stride `0x17C` in Halo 4, `0x180` in H2A MP).
//! - `scnr + 0x15C..+0x240`: 16-byte bare-tagref object palettes.
//! - `sbnk`: Wwise soundbank inventory; `hsdt`/`hscn`: split script container inventory.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::detect::Game;
use crate::h2::Group;

use super::cache::{f32_at, i16_at, u16_at, u32_at, CacheFile};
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
    pub crate_palette_count: usize,
    pub materials: MaterialInventory,
    pub soundbanks: SoundbankInventory,
    pub scripts: SplitScriptInventory,
    pub atmosphere_globals: Vec<String>,
    pub fog_tags: Vec<String>,
    pub animation_graph_count: usize,
    pub decorator_set_count: usize,
    pub render_model_count: usize,
    pub collision_model_count: usize,
    pub object_name_count: usize,
    pub trigger_volume_count: usize,
    pub kill_trigger_volume_count: usize,
    pub safe_trigger_volume_count: usize,
    pub soft_ceiling_count: usize,
}

/// Gen 4 scenario trigger volume (`scnr + 0x328`, stride `0x84`).
#[derive(Debug, Clone, Serialize)]
pub struct Gen4TriggerVolume {
    pub name: String,
    pub object_name: i16,
    pub node_name: String,
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub position: [f32; 3],
    pub extents: [f32; 3],
    pub is_kill: bool,
    pub is_safe: bool,
}

/// Gen 4 `sddt` soft ceiling / slip surface / soft-kill barrier (`sddt + 0x40`).
#[derive(Debug, Clone, Serialize)]
pub struct Gen4SoftCeiling {
    pub name: String,
    pub kind: String,
    pub plane_count: usize,
    pub sddt: String,
    pub planes: Vec<[f32; 4]>,
    pub triangles: Vec<[f32; 13]>,
}

fn clean_f32(x: f32) -> f32 {
    if !x.is_finite() || x == 0.0 {
        0.0
    } else {
        x
    }
}

fn vec3_at(b: &[u8], o: usize) -> [f32; 3] {
    [
        clean_f32(f32_at(b, o).unwrap_or(0.0)),
        clean_f32(f32_at(b, o + 4).unwrap_or(0.0)),
        clean_f32(f32_at(b, o + 8).unwrap_or(0.0)),
    ]
}

/// Extract Gen 4 scenario `object_names` (`scnr + 0x144`, stride `8`).
pub fn extract_object_names(map: &CacheFile) -> Vec<String> {
    let Some(scnr_off) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };
    let Some((n, at)) = map.block_checked(scnr_off + 0x144, 8) else {
        return Vec::new();
    };
    (0..n)
        .map(|i| {
            u32_at(&map.data, at + i * 8)
                .and_then(|sid| map.string_id(sid))
                .unwrap_or_default()
        })
        .collect()
}

/// Extract Gen 4 scenario `trigger_volumes` (`scnr + 0x328`, stride `0x84`),
/// tagged with `is_kill` (`scnr + 0x4FC`) and `is_safe` (`scnr + 0x508`).
pub fn extract_trigger_volumes(map: &CacheFile) -> Vec<Gen4TriggerVolume> {
    let Some(scnr_off) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };

    let read_index_set = |block_off: usize| -> BTreeSet<i16> {
        let Some((n, at)) = map.block_checked(scnr_off + block_off, 4) else {
            return BTreeSet::new();
        };
        (0..n)
            .filter_map(|i| i16_at(&map.data, at + i * 4))
            .filter(|&idx| idx >= 0)
            .collect()
    };
    let kill_indices = read_index_set(0x4FC);
    let safe_indices = read_index_set(0x508);

    let Some((n, at)) = map.block_checked(scnr_off + 0x328, 0x84) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + i * 0x84;
        let name = u32_at(&map.data, e)
            .and_then(|sid| map.string_id(sid))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("trigger_volume_{i}"));
        let object_name = i16_at(&map.data, e + 0x04).unwrap_or(-1);
        let node_name = u32_at(&map.data, e + 0x08)
            .and_then(|sid| map.string_id(sid))
            .unwrap_or_default();
        let idx16 = i16::try_from(i).ok();
        out.push(Gen4TriggerVolume {
            name,
            object_name,
            node_name,
            forward: vec3_at(&map.data, e + 0x10),
            up: vec3_at(&map.data, e + 0x1C),
            position: vec3_at(&map.data, e + 0x28),
            extents: vec3_at(&map.data, e + 0x3C),
            is_kill: idx16.is_some_and(|idx| kill_indices.contains(&idx)),
            is_safe: idx16.is_some_and(|idx| safe_indices.contains(&idx)),
        });
    }
    out
}

/// Extract Gen 4 soft ceilings, slip surfaces, and soft-kill barriers from
/// `sddt` tags (`scnr + 0x0B0` -> `sddt + 0x40`, stride `0x14`, triangles `0x44`).
pub fn extract_soft_ceilings(map: &CacheFile) -> Vec<Gen4SoftCeiling> {
    let mut sddt_datums = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(scnr_off) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) {
        if let Some((n, at)) = map.block_checked(scnr_off + 0x0B0, 0x10) {
            for i in 0..n {
                if let Some((grp, datum)) = map.tagref(at + i * 0x10) {
                    if grp == Group::new(b"sddt") && seen.insert(datum) {
                        sddt_datums.push(datum);
                    }
                }
            }
        }
    }
    if sddt_datums.is_empty() {
        for t in map.tags_of(Group::new(b"sddt")) {
            if t.offset.is_some() && seen.insert(t.datum) {
                sddt_datums.push(t.datum);
            }
        }
    }

    let mut out = Vec::new();
    for datum in sddt_datums {
        let Some(sddt_off) = map.tag_offset(datum) else { continue };
        let sddt_name = map.tag_name(datum).to_string();
        let Some((cn, cat)) = map.block_checked(sddt_off + 0x40, 0x14) else { continue };
        for ci in 0..cn {
            let c = cat + ci * 0x14;
            let name = u32_at(&map.data, c)
                .and_then(|sid| map.string_id(sid))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("soft_ceiling_{ci}"));
            let kind = match u16_at(&map.data, c + 0x04).unwrap_or(0) {
                1 => "slip_surface",
                2 => "soft_kill",
                _ => "soft_ceiling",
            }
            .to_string();
            let mut planes = Vec::new();
            let mut triangles = Vec::new();
            if let Some((tn, tat)) = map.block_checked(c + 0x08, 0x44) {
                planes.reserve(tn);
                triangles.reserve(tn);
                for ti in 0..tn {
                    let t = tat + ti * 0x44;
                    let (Some(a), Some(b), Some(cc), Some(d)) = (
                        f32_at(&map.data, t),
                        f32_at(&map.data, t + 4),
                        f32_at(&map.data, t + 8),
                        f32_at(&map.data, t + 12),
                    ) else {
                        continue;
                    };
                    if !(a.is_finite() && b.is_finite() && cc.is_finite() && d.is_finite()) {
                        continue;
                    }
                    let (na, nb, nc, nd) = (clean_f32(a), clean_f32(b), clean_f32(cc), clean_f32(d));
                    planes.push([na, nb, nc, nd]);
                    let v = |vo: usize| -> Option<[f32; 3]> {
                        let x = f32_at(&map.data, vo)?;
                        let y = f32_at(&map.data, vo + 4)?;
                        let z = f32_at(&map.data, vo + 8)?;
                        (x.is_finite() && y.is_finite() && z.is_finite())
                            .then_some([clean_f32(x), clean_f32(y), clean_f32(z)])
                    };
                    if let (Some(v0), Some(v1), Some(v2)) = (v(t + 0x20), v(t + 0x2C), v(t + 0x38)) {
                        triangles.push([
                            v0[0], v0[1], v0[2], v1[0], v1[1], v1[2], v2[0], v2[1], v2[2], na,
                            nb, nc, nd,
                        ]);
                    }
                }
            }
            out.push(Gen4SoftCeiling {
                name,
                kind,
                plane_count: planes.len(),
                sddt: sddt_name.clone(),
                planes,
                triangles,
            });
        }
    }
    out
}

/// Extract Gen 4 scenario `zone_sets` (`scnr + 0x100`, stride `0x1A0`:
/// `name_sid @ +0x00`, inline ASCII fallback `@ +0x04..+0x24`,
/// `bsp_mask: u32 @ +0x10C`, `design_mask: u32 @ +0x110`).
pub fn extract_zone_sets(
    map: &CacheFile,
    bsp_count: usize,
) -> Option<(Vec<serde_json::Value>, usize, Vec<serde_json::Value>)> {
    let scnr_off = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset)?;
    let (n, at) = map.block_checked(scnr_off + 0x100, 0x1A0)?;
    if n == 0 || bsp_count == 0 {
        return None;
    }
    let valid_mask: u64 = if bsp_count >= 64 { u64::MAX } else { (1u64 << bsp_count) - 1 };
    let mut sets = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + i * 0x1A0;
        let sid_name = u32_at(&map.data, e)
            .filter(|&sid| sid != 0)
            .and_then(|sid| map.string_id(sid))
            .filter(|s| !s.is_empty());
        let name = sid_name
            .or_else(|| {
                let raw = map.data.get(e + 4..e + 0x24)?;
                let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                std::str::from_utf8(&raw[..len])
                    .ok()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("zone_set_{i}"));
        let raw_mask = u64::from(u32_at(&map.data, e + 0x10C).unwrap_or(1));
        let masked = raw_mask & valid_mask;
        let mut bsp_indices = crate::ir::legacy::expand_bsp_indices(masked, bsp_count);
        let bsp_mask = if bsp_indices.is_empty() {
            bsp_indices.push(0);
            1u64
        } else {
            masked
        };
        let design_mask = u64::from(u32_at(&map.data, e + 0x110).unwrap_or(0));
        sets.push(serde_json::json!({
            "index": i,
            "name": name,
            "bsp_mask": bsp_mask,
            "bsp_indices": bsp_indices,
            "design_mask": design_mask,
        }));
    }
    let initial = sets
        .iter()
        .find(|z| z["bsp_indices"].as_array().is_some_and(|a| !a.is_empty()))
        .and_then(|z| z["index"].as_u64())
        .unwrap_or(0) as usize;
    Some((sets, initial, Vec::new()))
}

/// Infer Gen 4 `map_type` ("Campaign", "Multiplayer", "UI") from `scenario_path`.
pub fn map_type_name(scenario_path: &str) -> &'static str {
    let lower = scenario_path.to_ascii_lowercase();
    if lower.contains("\\solo\\") || lower.contains("/solo/") || lower.starts_with("levels\\solo") {
        "Campaign"
    } else if lower.contains("\\ui\\") || lower.contains("mainmenu") {
        "UI"
    } else {
        "Multiplayer"
    }
}

/// Build canonical `bsp/clusters_{bsp_idx}.json` for a Gen 4 `sbsp`.
/// Verified on live MCC `ca_basin.map`:
/// `sbsp + 0x13C` portals (stride `0x50`: `back @ +0x28`, `front @ +0x2A`, `flags @ +0x2C`,
/// `centroid @ +0x30`, `bounding_radius @ +0x3C`, `vertices @ +0x40` stride `12`),
/// `sbsp + 0x154` clusters (stride `0x80`: bounds `0..0x18`, `sound_idx: i16 @ +0x1C`,
/// `portals @ +0x28` stride `2`), `sbsp + 0x1B4` sound palette (stride `0x98`).
pub fn extract_clusters_json(map: &CacheFile, sbsp_off: usize, bsp_idx: usize) -> serde_json::Value {
    let palette: Vec<(Option<String>, Option<String>)> = map
        .block_checked(sbsp_off + 0x1B4, 0x98)
        .map(|(pc, pp)| {
            (0..pc)
                .map(|i| {
                    let po = pp + i * 0x98;
                    let snde = map
                        .tagref(po + 0x04)
                        .filter(|(g, _)| *g == Group::new(b"snde"))
                        .map(|(_, d)| map.tag_name(d).to_string())
                        .filter(|s| !s.is_empty());
                    let lsnd = (0..=0x98usize.saturating_sub(16))
                        .step_by(4)
                        .find_map(|rel| {
                            map.tagref(po + rel)
                                .filter(|(g, _)| *g == Group::new(b"lsnd"))
                                .map(|(_, d)| map.tag_name(d).to_string())
                                .filter(|s| !s.is_empty())
                        });
                    (lsnd, snde)
                })
                .collect()
        })
        .unwrap_or_default();

    let mut portals = Vec::new();
    if let Some((pt_c, pt_p)) = map.block_checked(sbsp_off + 0x13C, 0x50) {
        portals.reserve(pt_c);
        for pi in 0..pt_c {
            let po = pt_p + pi * 0x50;
            let back = i16_at(&map.data, po + 0x28).unwrap_or(-1);
            let front = i16_at(&map.data, po + 0x2A).unwrap_or(-1);
            let flags = u32_at(&map.data, po + 0x2C).unwrap_or(0);
            let cx = clean_f32(f32_at(&map.data, po + 0x30).unwrap_or(0.0));
            let cy = clean_f32(f32_at(&map.data, po + 0x34).unwrap_or(0.0));
            let cz = clean_f32(f32_at(&map.data, po + 0x38).unwrap_or(0.0));
            let centroid = [cx, cy, cz];
            let rad = clean_f32(f32_at(&map.data, po + 0x3C).unwrap_or(0.0)).max(0.0);
            let mut pmin = [f32::INFINITY; 3];
            let mut pmax = [f32::NEG_INFINITY; 3];
            let mut any_v = false;
            if let Some((vc, vp)) = map.block_checked(po + 0x40, 12) {
                for vi in 0..vc {
                    let vo = vp + vi * 12;
                    if let (Some(vx), Some(vy), Some(vz)) = (
                        f32_at(&map.data, vo),
                        f32_at(&map.data, vo + 4),
                        f32_at(&map.data, vo + 8),
                    ) {
                        if vx.is_finite() && vy.is_finite() && vz.is_finite() {
                            any_v = true;
                            pmin[0] = pmin[0].min(vx);
                            pmin[1] = pmin[1].min(vy);
                            pmin[2] = pmin[2].min(vz);
                            pmax[0] = pmax[0].max(vx);
                            pmax[1] = pmax[1].max(vy);
                            pmax[2] = pmax[2].max(vz);
                        }
                    }
                }
            }
            if !any_v {
                pmin = [cx - rad, cy - rad, cz - rad];
                pmax = [cx + rad, cy + rad, cz + rad];
            }
            portals.push(serde_json::json!({
                "index": pi,
                "bsp_index": bsp_idx,
                "cluster_a": back,
                "cluster_b": front,
                "centroid": centroid,
                "bounding_radius": rad,
                "flags": flags,
                "bounds_min": pmin,
                "bounds_max": pmax,
            }));
        }
    }

    let mut clusters = Vec::new();
    if let Some((cc, cp)) = map.block_checked(sbsp_off + 0x154, 0x80) {
        clusters.reserve(cc);
        for ci in 0..cc {
            let co = cp + ci * 0x80;
            let b: [f32; 6] = std::array::from_fn(|k| f32_at(&map.data, co + 4 * k).unwrap_or(0.0));
            let valid_b = b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6);
            let idx = i16_at(&map.data, co + 0x1C).unwrap_or(-1);
            let (bg, senv) = usize::try_from(idx)
                .ok()
                .and_then(|u| palette.get(u).cloned())
                .unwrap_or((None, None));
            let c_portals: Vec<u16> = map
                .block_checked(co + 0x28, 2)
                .map(|(pc_i, pp_i)| (0..pc_i).filter_map(|k| u16_at(&map.data, pp_i + k * 2)).collect())
                .unwrap_or_default();
            let mut item = serde_json::json!({
                "index": ci,
                "bsp_index": bsp_idx,
                "portals": c_portals,
                "background_sound": bg,
                "sound_environment": senv,
            });
            if valid_b {
                item["bounds_min"] = serde_json::json!([b[0], b[2], b[4]]);
                item["bounds_max"] = serde_json::json!([b[1], b[3], b[5]]);
            }
            clusters.push(item);
        }
    }

    serde_json::json!({
        "bsp_index": bsp_idx,
        "bsp": format!("bsp_{bsp_idx}"),
        "cluster_count": clusters.len(),
        "clusters": clusters,
        "portals": portals,
    })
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
    let mut crate_palette_count = 0usize;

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
        crate_palette_count = map.block_checked(scnr_off + 0x644, 0x10).map(|(n, _)| n).unwrap_or(0);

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

    let object_names = extract_object_names(map);
    let trigger_volumes = extract_trigger_volumes(map);
    let soft_ceilings = extract_soft_ceilings(map);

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
        crate_palette_count,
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
        object_name_count: object_names.len(),
        trigger_volume_count: trigger_volumes.len(),
        kill_trigger_volume_count: trigger_volumes.iter().filter(|v| v.is_kill).count(),
        safe_trigger_volume_count: trigger_volumes.iter().filter(|v| v.is_safe).count(),
        soft_ceiling_count: soft_ceilings.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h4::HEADER_SIZE;

    fn put_i16(b: &mut [u8], o: usize, v: i16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u16(b: &mut [u8], o: usize, v: u16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(b: &mut [u8], o: usize, v: u64) {
        b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_f32(b: &mut [u8], o: usize, v: f32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_block(b: &mut [u8], at: usize, count: u32, ptr: u32) {
        put_u32(b, at, count);
        put_u32(b, at + 4, ptr);
    }
    fn put_tagref(b: &mut [u8], at: usize, grp: &[u8; 4], datum: u32) {
        put_u32(b, at, u32::from_be_bytes(*grp));
        put_u32(b, at + 12, datum);
    }

    #[test]
    fn extracts_gen4_trigger_volumes_and_soft_ceilings() {
        for (game_byte, expected_game) in [(3u8, Game::Halo4), (4u8, Game::Halo2Anniversary)] {
            let debug_off: usize = HEADER_SIZE;
            let debug_sz: usize = 0x1000;
            let tag_off: usize = debug_off + debug_sz;
            let tag_sz: usize = 0x4000;
            let total = tag_off + tag_sz;
            let mut buf = vec![0u8; total];

            let vbase: u64 = 0x1_C000_0000;
            let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
            let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
            let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

            buf[0..4].copy_from_slice(b"daeh");
            put_u32(&mut buf, 4, 13);
            put_u32(&mut buf, 8, total as u32);
            buf[0x0C] = game_byte;
            put_u64(&mut buf, 0x2D8, vbase);
            put_u64(&mut buf, 0x2E0, to_va(tag_off));
            put_u32(&mut buf, 0x4D4, debug_off as u32);
            put_u32(&mut buf, 0x4D8, debug_sz as u32);
            put_u32(&mut buf, 0x4E4, tag_off as u32);
            put_u32(&mut buf, 0x4E8, tag_sz as u32);

            let tn_buf = debug_off;
            let tn_idx = debug_off + 0x100;
            let names = [b"levels\\gen4\\test\0".as_slice(), b"levels\\gen4\\design\0"];
            let mut cur = 0usize;
            for (i, n) in names.iter().enumerate() {
                buf[tn_buf + cur..tn_buf + cur + n.len()].copy_from_slice(n);
                put_u32(&mut buf, tn_idx + i * 4, cur as u32);
                cur += n.len();
            }
            put_u32(&mut buf, 0x20, 2);
            put_u32(&mut buf, 0x24, tn_buf as u32);
            put_u32(&mut buf, 0x28, cur as u32);
            put_u32(&mut buf, 0x2C, tn_idx as u32);

            let sid_buf = debug_off + 0x200;
            let sid_idx = debug_off + 0x300;
            let sid_sets = debug_off + 0x380;
            let sids = [
                b"\0".as_slice(),
                b"death_water\0",
                b"play_bounds\0",
                b"sky_cap\0",
                b"lift_crate\0",
            ];
            let mut scur = 0usize;
            for (i, s) in sids.iter().enumerate() {
                buf[sid_buf + scur..sid_buf + scur + s.len()].copy_from_slice(s);
                put_u32(&mut buf, sid_idx + i * 4, scur as u32);
                scur += s.len();
            }
            put_u32(&mut buf, sid_sets, sids.len() as u32);
            put_u32(&mut buf, 0x30, sids.len() as u32);
            put_u32(&mut buf, 0x34, sid_buf as u32);
            put_u32(&mut buf, 0x38, scur as u32);
            put_u32(&mut buf, 0x3C, sid_idx as u32);
            put_u32(&mut buf, 0x40, 1);
            put_u32(&mut buf, 0x44, sid_sets as u32);

            let ih_off = tag_off;
            let groups_off = tag_off + 0x100;
            let inst_off = tag_off + 0x200;
            let scnr_off = tag_off + 0x300;
            let sdref_off = tag_off + 0xA00;
            let objn_off = tag_off + 0xB00;
            let tv_off = tag_off + 0xC00;
            let kill_off = tag_off + 0xE00;
            let safe_off = tag_off + 0xE20;
            let sddt_off = tag_off + 0x1000;
            let sc_off = tag_off + 0x1100;
            let tri_off = tag_off + 0x1200;

            put_u32(&mut buf, ih_off, 2);
            put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
            put_u32(&mut buf, ih_off + 0x10, 2);
            put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
            buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");

            for (i, (&g, o)) in [b"scnr", b"sddt"].iter().zip([scnr_off, sddt_off]).enumerate() {
                put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(*g));
                put_u16(&mut buf, inst_off + i * 8, i as u16);
                put_u16(&mut buf, inst_off + i * 8 + 2, 0x400 + i as u16);
                put_u32(&mut buf, inst_off + i * 8 + 4, to_ptr(o));
            }
            let sddt_datum = (0x401u32 << 16) | 1;

            put_block(&mut buf, scnr_off + 0x0B0, 1, to_ptr(sdref_off));
            put_tagref(&mut buf, sdref_off, b"sddt", sddt_datum);

            put_block(&mut buf, scnr_off + 0x144, 1, to_ptr(objn_off));
            put_u32(&mut buf, objn_off, 4);

            put_block(&mut buf, scnr_off + 0x328, 2, to_ptr(tv_off));
            // tv 0 (stride 0x84, extents @ +0x3C)
            put_u32(&mut buf, tv_off, 1);
            put_i16(&mut buf, tv_off + 0x04, -1);
            put_f32(&mut buf, tv_off + 0x10, 1.0);
            put_f32(&mut buf, tv_off + 0x24, 1.0);
            put_f32(&mut buf, tv_off + 0x30, -8.0);
            put_f32(&mut buf, tv_off + 0x3C, 40.0);
            put_f32(&mut buf, tv_off + 0x40, 40.0);
            put_f32(&mut buf, tv_off + 0x44, 2.0);
            // tv 1
            let tv1 = tv_off + 0x84;
            put_u32(&mut buf, tv1, 2);
            put_i16(&mut buf, tv1 + 0x04, 0);
            put_f32(&mut buf, tv1 + 0x10, 1.0);
            put_f32(&mut buf, tv1 + 0x24, 1.0);
            put_f32(&mut buf, tv1 + 0x3C, 100.0);
            put_f32(&mut buf, tv1 + 0x40, 100.0);
            put_f32(&mut buf, tv1 + 0x44, 50.0);

            put_block(&mut buf, scnr_off + 0x4FC, 1, to_ptr(kill_off));
            put_i16(&mut buf, kill_off, 0);
            put_block(&mut buf, scnr_off + 0x508, 1, to_ptr(safe_off));
            put_i16(&mut buf, safe_off, 1);

            put_block(&mut buf, sddt_off + 0x40, 1, to_ptr(sc_off));
            put_u32(&mut buf, sc_off, 3);
            put_u16(&mut buf, sc_off + 0x04, 1); // slip_surface
            put_block(&mut buf, sc_off + 0x08, 1, to_ptr(tri_off));
            put_f32(&mut buf, tri_off, 0.707);
            put_f32(&mut buf, tri_off + 8, 0.707);
            put_f32(&mut buf, tri_off + 12, -15.0);

            let map = CacheFile::from_image("synth_gen4".into(), buf).unwrap();
            assert_eq!(map.game, expected_game);
            assert_eq!(extract_object_names(&map), vec!["lift_crate"]);
            let tvs = extract_trigger_volumes(&map);
            assert_eq!(tvs.len(), 2);
            assert_eq!(tvs[0].name, "death_water");
            assert!(tvs[0].is_kill && !tvs[0].is_safe);
            assert_eq!(tvs[0].extents, [40.0, 40.0, 2.0]);
            assert_eq!(tvs[1].name, "play_bounds");
            assert!(!tvs[1].is_kill && tvs[1].is_safe);
            assert_eq!(tvs[1].extents, [100.0, 100.0, 50.0]);
            let scs = extract_soft_ceilings(&map);
            assert_eq!(scs.len(), 1);
            assert_eq!(scs[0].name, "sky_cap");
            assert_eq!(scs[0].kind, "slip_surface");
            assert_eq!(scs[0].plane_count, 1);

            // Also verify Gen 4 zone_sets @ scnr+0x100 (stride 0x1A0).
            let mut zbuf = map.data;
            let zs_off = tag_off + 0x1400;
            if zs_off + 0x1A0 <= zbuf.len() {
                put_block(&mut zbuf, scnr_off + 0x100, 1, to_ptr(zs_off));
                put_u32(&mut zbuf, zs_off, 1);
                put_u32(&mut zbuf, zs_off + 0x10C, 0b11);
                put_u32(&mut zbuf, zs_off + 0x110, 1);
                let zmap = CacheFile::from_image("synth_gen4_zs".into(), zbuf).unwrap();
                let (sets, init_idx, seams) = extract_zone_sets(&zmap, 2).expect("gen4 zone_sets");
                assert_eq!(init_idx, 0);
                assert!(seams.is_empty());
                assert_eq!(sets[0]["bsp_indices"], serde_json::json!([0, 1]));
                assert_eq!(sets[0]["bsp_mask"], 3);
            }
        }
    }
}
