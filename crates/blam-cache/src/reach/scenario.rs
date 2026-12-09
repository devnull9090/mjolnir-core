//! MCC Halo: Reach scenario (`scnr`), multi-BSP (`sbsp`), atmosphere (`atgf`/`fogg`),
//! and object palette/placement extraction.
//!
//! Verified on live MCC Halo: Reach maps (`20_sword_slayer.map`, `45_launch_station.map`, `m70_bonus.map`, `m10.map`, `forge_halo.map`):
//! - `scnr + 0x050`: `structure_bsps` (stride `0xAC`, `sbsp` TagRef at `+0x00`)
//! - `scnr + 0x0AC`: `zone_sets` (stride `0x13C`: `name_sid @ +0x00`, inline ASCII @ `+0x04..+0x24`, `bsp_mask: u32 @ +0x10C`, `design_mask: u32 @ +0x110`)
//! - `scnr + 0x088`: `skies` (`scen` TagRef at `+0x00`)
//! - `scnr + 0x0FC` / `+0x108`: `scenery` (stride `0xDC`: `palette: i16 @ 0x00`, `pos: [f32;3] @ 0x08`, `rot: [f32;3] @ 0x14`) / `scenery_palette` (stride `0x20`)
//! - `scnr + 0x12C` / `+0x138`: `vehicles` / `vehicle_palette`
//! - `scnr + 0x144` / `+0x150`: `equipment` / `equipment_palette`
//! - `scnr + 0x15C` / `+0x168`: `weapons` / `weapon_palette`
//! - `scnr + 0x180` / `+0x18C`: `machines` / `machine_palette`
//! - `scnr + 0x1B0` / `+0x1BC`: `controls` / `control_palette`
//! - `scnr + 0x600` / `+0x60C`: `crates` / `crate_palette`
//! - `sbsp + 0x058`: `collision_materials`, `sbsp + 0x0F0`: `world_bounds` (`[f32; 6]`), `sbsp + 0x144`: `materials`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::h2::cache::Group;
use crate::ir::WorldBounds;
use crate::reach::cache::{f32_at, i16_at, u16_at, u32_at};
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
pub struct ReachTriggerVolume {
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

#[derive(Debug, Clone, Serialize)]
pub struct ReachSoftCeiling {
    pub name: String,
    pub kind: String,
    pub plane_count: usize,
    pub sddt: String,
    pub planes: Vec<[f32; 4]>,
    pub triangles: Vec<[f32; 13]>,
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
    pub object_name_count: usize,
    pub trigger_volume_count: usize,
    pub kill_trigger_volume_count: usize,
    pub safe_trigger_volume_count: usize,
    pub soft_ceiling_count: usize,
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

/// Extract scenario `object_names` (`scnr + 0x0F0`, stride `8`).
pub fn extract_object_names(map: &CacheFile) -> Vec<String> {
    let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };
    let (n, at) = map.block(scnr.saturating_add(0x0F0), 8);
    (0..n)
        .map(|i| {
            u32_at(&map.data, at + i * 8)
                .filter(|&sid| sid != 0)
                .map(|sid| map.string(sid).to_string())
                .unwrap_or_default()
        })
        .collect()
}

/// Extract scenario `trigger_volumes` (`scnr + 0x280`, stride `0x7C`), tagged
/// with `is_kill` (`scnr + 0x4C8`) and `is_safe` (`scnr + 0x4D4`).
pub fn extract_trigger_volumes(map: &CacheFile) -> Vec<ReachTriggerVolume> {
    let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };

    let read_index_set = |block_off: usize| -> BTreeSet<i16> {
        let (n, at) = map.block(scnr.saturating_add(block_off), 4);
        (0..n)
            .filter_map(|i| i16_at(&map.data, at + i * 4))
            .filter(|&idx| idx >= 0)
            .collect()
    };
    let kill_indices = read_index_set(0x4C8);
    let safe_indices = read_index_set(0x4D4);

    let (n, at) = map.block(scnr.saturating_add(0x280), 0x7C);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + i * 0x7C;
        let name = u32_at(&map.data, e)
            .filter(|&sid| sid != 0)
            .map(|sid| map.string(sid).to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("trigger_volume_{i}"));
        let object_name = i16_at(&map.data, e + 0x04).unwrap_or(-1);
        let node_name = u32_at(&map.data, e + 0x08)
            .filter(|&sid| sid != 0)
            .map(|sid| map.string(sid).to_string())
            .unwrap_or_default();
        let idx16 = i16::try_from(i).ok();
        out.push(ReachTriggerVolume {
            name,
            object_name,
            node_name,
            forward: vec3_at(&map.data, e + 0x10),
            up: vec3_at(&map.data, e + 0x1C),
            position: vec3_at(&map.data, e + 0x28),
            extents: vec3_at(&map.data, e + 0x34),
            is_kill: idx16.is_some_and(|idx| kill_indices.contains(&idx)),
            is_safe: idx16.is_some_and(|idx| safe_indices.contains(&idx)),
        });
    }
    out
}

/// Extract soft ceilings, slip surfaces, and soft-kill barriers from `sddt`
/// tags (`scnr + 0x05C` -> `sddt + 0x40`, stride `0x14`, triangles `0x44`).
pub fn extract_soft_ceilings(map: &CacheFile) -> Vec<ReachSoftCeiling> {
    let mut sddt_datums = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) {
        let (n, at) = map.block(scnr.saturating_add(0x05C), 0x10);
        for i in 0..n {
            if let Some((grp, datum)) = map.tagref(at + i * 0x10) {
                if grp == Group::new(b"sddt") && seen.insert(datum) {
                    sddt_datums.push(datum);
                }
            }
        }
    }
    if sddt_datums.is_empty() {
        let grp = Group::new(b"sddt");
        for t in &map.tags {
            if t.group == grp && t.offset.is_some() && seen.insert(t.datum) {
                sddt_datums.push(t.datum);
            }
        }
    }

    let mut out = Vec::new();
    for datum in sddt_datums {
        let Some(entry) = map.entry(datum) else { continue };
        let Some(sddt_off) = entry.offset else { continue };
        let (cn, cat) = map.block(sddt_off.saturating_add(0x40), 0x14);
        for ci in 0..cn {
            let c = cat + ci * 0x14;
            let name = u32_at(&map.data, c)
                .filter(|&sid| sid != 0)
                .map(|sid| map.string(sid).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("soft_ceiling_{ci}"));
            let kind = match u16_at(&map.data, c + 0x04).unwrap_or(0) {
                1 => "slip_surface",
                2 => "soft_kill",
                _ => "soft_ceiling",
            }
            .to_string();
            let (tn, tat) = map.block(c + 0x08, 0x44);
            let mut planes = Vec::with_capacity(tn);
            let mut triangles = Vec::with_capacity(tn);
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
                        v0[0], v0[1], v0[2], v1[0], v1[1], v1[2], v2[0], v2[1], v2[2], na, nb, nc,
                        nd,
                    ]);
                }
            }
            out.push(ReachSoftCeiling {
                name,
                kind,
                plane_count: planes.len(),
                sddt: entry.name.clone(),
                planes,
                triangles,
            });
        }
    }
    out
}

/// Extract Reach scenario `zone_sets` (`scnr + 0x0AC`, stride `0x13C`:
/// `name_sid @ +0x00`, inline ASCII fallback `@ +0x04..+0x24`,
/// `bsp_zone_flags: u32 @ +0x10C`, `design_mask: u32 @ +0x110`).
pub fn extract_zone_sets(
    map: &CacheFile,
    bsp_count: usize,
) -> Option<(Vec<serde_json::Value>, usize, Vec<serde_json::Value>)> {
    let scnr = map.first(Group::new(b"scnr"))?.offset?;
    let (n, at) = map.block(scnr.saturating_add(0x0AC), 0x13C);
    if n == 0 || bsp_count == 0 {
        return None;
    }
    let valid_mask: u64 = if bsp_count >= 64 { u64::MAX } else { (1u64 << bsp_count) - 1 };
    let mut sets = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + i * 0x13C;
        let sid_name = u32_at(&map.data, e)
            .filter(|&sid| sid != 0)
            .map(|sid| map.string(sid).to_string())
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

/// Decode Reach `scnr + 0x00` `i16` map_type into canonical manifest string.
pub fn map_type_name(map: &CacheFile) -> &'static str {
    let raw = map
        .first(Group::new(b"scnr"))
        .and_then(|t| t.offset)
        .and_then(|off| i16_at(&map.data, off));
    match raw {
        Some(0) => "Campaign",
        Some(2) => "UI",
        _ => "Multiplayer",
    }
}

/// Build canonical `bsp/clusters_{bsp_idx}.json` for a Reach `sbsp`.
/// Verified on live MCC `20_sword_slayer.map`:
/// `sbsp + 0x120` portals (stride `0x50`: `back @ +0x28`, `front @ +0x2A`, `flags @ +0x2C`,
/// `centroid @ +0x30`, `bounding_radius @ +0x3C`, `vertices @ +0x40` stride `12`),
/// `sbsp + 0x138` clusters (stride `0x8C`: bounds `0..0x18`, `sound_idx: i16 @ +0x1C`,
/// `portals @ +0x34` stride `2`), `sbsp + 0x18C` sound palette (stride `0x78`).
pub fn extract_clusters_json(map: &CacheFile, sbsp_off: usize, bsp_idx: usize) -> serde_json::Value {
    let (pc, pp) = map.block(sbsp_off + 0x18C, 0x78);
    let palette: Vec<(Option<String>, Option<String>)> = (0..pc)
        .map(|i| {
            let po = pp + i * 0x78;
            let snde = map
                .tagref(po + 0x04)
                .filter(|(g, _)| *g == Group::new(b"snde"))
                .and_then(|(_, d)| map.entry(d))
                .map(|e| e.name.clone());
            let lsnd = map
                .tagref(po + 0x20)
                .filter(|(g, _)| *g == Group::new(b"lsnd"))
                .and_then(|(_, d)| map.entry(d))
                .map(|e| e.name.clone());
            (lsnd, snde)
        })
        .collect();

    let (pt_c, pt_p) = map.block(sbsp_off + 0x120, 0x50);
    let mut portals = Vec::with_capacity(pt_c);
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
        let (vc, vp) = map.block(po + 0x40, 12);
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

    let (cc, cp) = map.block(sbsp_off + 0x138, 0x8C);
    let mut clusters = Vec::with_capacity(cc);
    for ci in 0..cc {
        let co = cp + ci * 0x8C;
        let b: [f32; 6] = std::array::from_fn(|k| f32_at(&map.data, co + 4 * k).unwrap_or(0.0));
        let valid_b = b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6);
        let idx = i16_at(&map.data, co + 0x1C).unwrap_or(-1);
        let (bg, senv) = usize::try_from(idx)
            .ok()
            .and_then(|u| palette.get(u).cloned())
            .unwrap_or((None, None));
        let (pc_i, pp_i) = map.block(co + 0x34, 2);
        let c_portals: Vec<u16> = (0..pc_i)
            .filter_map(|k| u16_at(&map.data, pp_i + k * 2))
            .collect();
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

    serde_json::json!({
        "bsp_index": bsp_idx,
        "bsp": format!("bsp_{bsp_idx}"),
        "cluster_count": clusters.len(),
        "clusters": clusters,
        "portals": portals,
    })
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

    let object_names = extract_object_names(map);
    let trigger_volumes = extract_trigger_volumes(map);
    let soft_ceilings = extract_soft_ceilings(map);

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
    use crate::reach::cache::HEADER_SIZE;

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
    fn extracts_trigger_volumes_object_names_and_soft_ceilings() {
        let debug_off: usize = HEADER_SIZE;
        let debug_sz: usize = 0x1000;
        let tag_off: usize = debug_off + debug_sz;
        let tag_sz: usize = 0x4000;
        let mut buf = vec![0u8; tag_off + tag_sz];

        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

        buf[0..4].copy_from_slice(b"daeh");
        put_u32(&mut buf, 4, 13);
        buf[0x0C] = 6;
        put_u64(&mut buf, 0x2E0, vbase);
        put_u32(&mut buf, 0x4DC, debug_off as u32);
        put_u32(&mut buf, 0x4E0, debug_sz as u32);
        put_u32(&mut buf, 0x4DC + 16, tag_off as u32);
        put_u32(&mut buf, 0x4E0 + 16, tag_sz as u32);

        // Tag names: scnr, sddt
        let tn_buf = debug_off;
        let tn_idx = debug_off + 0x100;
        let names = [b"levels\\test\\test\0".as_slice(), b"levels\\test\\design\0"];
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

        // String IDs
        let sid_buf = debug_off + 0x200;
        let sid_idx = debug_off + 0x300;
        let sid_sets = debug_off + 0x380;
        let sids = [
            b"\0".as_slice(),
            b"kill_pit\0",
            b"safe_arena\0",
            b"ceiling_barrier\0",
            b"death_ceiling\0",
            b"crate_obj\0",
            b"root_node\0",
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
        put_u64(&mut buf, 0x2E8, to_va(ih_off));

        for (i, (&g, o)) in [b"scnr", b"sddt"].iter().zip([scnr_off, sddt_off]).enumerate() {
            put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(*g));
            put_u16(&mut buf, inst_off + i * 8, i as u16);
            put_u16(&mut buf, inst_off + i * 8 + 2, 0x200 + i as u16);
            put_u32(&mut buf, inst_off + i * 8 + 4, to_ptr(o));
        }
        let sddt_datum = (0x201u32 << 16) | 1;

        put_block(&mut buf, scnr_off + 0x05C, 1, to_ptr(sdref_off));
        put_tagref(&mut buf, sdref_off, b"sddt", sddt_datum);

        put_block(&mut buf, scnr_off + 0x0F0, 1, to_ptr(objn_off));
        put_u32(&mut buf, objn_off, 5); // "crate_obj"

        put_block(&mut buf, scnr_off + 0x280, 2, to_ptr(tv_off));
        // tv 0: kill_pit
        put_u32(&mut buf, tv_off, 1);
        put_i16(&mut buf, tv_off + 0x04, -1);
        put_f32(&mut buf, tv_off + 0x10, 1.0);
        put_f32(&mut buf, tv_off + 0x24, 1.0);
        put_f32(&mut buf, tv_off + 0x28, 10.0);
        put_f32(&mut buf, tv_off + 0x34, 5.0);
        put_f32(&mut buf, tv_off + 0x38, 6.0);
        put_f32(&mut buf, tv_off + 0x3C, 7.0);
        // tv 1: safe_arena attached to crate_obj / root_node
        let tv1 = tv_off + 0x7C;
        put_u32(&mut buf, tv1, 2);
        put_i16(&mut buf, tv1 + 0x04, 0);
        put_u32(&mut buf, tv1 + 0x08, 6);
        put_f32(&mut buf, tv1 + 0x14, 1.0);
        put_f32(&mut buf, tv1 + 0x24, 1.0);
        put_f32(&mut buf, tv1 + 0x2C, -2.5);
        put_f32(&mut buf, tv1 + 0x34, 20.0);
        put_f32(&mut buf, tv1 + 0x38, 20.0);
        put_f32(&mut buf, tv1 + 0x3C, 12.0);

        put_block(&mut buf, scnr_off + 0x4C8, 1, to_ptr(kill_off));
        put_i16(&mut buf, kill_off, 0);
        put_block(&mut buf, scnr_off + 0x4D4, 1, to_ptr(safe_off));
        put_i16(&mut buf, safe_off, 1);

        // sddt: 2 soft ceilings (type 0 soft_ceiling with 1 tri, type 2 soft_kill with 2 tris)
        put_block(&mut buf, sddt_off + 0x40, 2, to_ptr(sc_off));
        put_u32(&mut buf, sc_off, 3);
        put_u16(&mut buf, sc_off + 0x04, 0);
        put_block(&mut buf, sc_off + 0x08, 1, to_ptr(tri_off));
        put_f32(&mut buf, tri_off + 8, 1.0);
        put_f32(&mut buf, tri_off + 12, -30.0);

        let sc1 = sc_off + 0x14;
        put_u32(&mut buf, sc1, 4);
        put_u16(&mut buf, sc1 + 0x04, 2);
        put_block(&mut buf, sc1 + 0x08, 2, to_ptr(tri_off + 0x44));
        put_f32(&mut buf, tri_off + 0x44 + 8, -1.0);
        put_f32(&mut buf, tri_off + 0x44 + 12, 40.0);
        put_f32(&mut buf, tri_off + 0x88 + 8, -1.0);
        put_f32(&mut buf, tri_off + 0x88 + 12, 42.0);

        let map = CacheFile::from_image("synth".into(), buf).unwrap();
        let names_out = extract_object_names(&map);
        assert_eq!(names_out, vec!["crate_obj"]);

        let tvs = extract_trigger_volumes(&map);
        assert_eq!(tvs.len(), 2);
        assert_eq!(tvs[0].name, "kill_pit");
        assert!(tvs[0].is_kill && !tvs[0].is_safe);
        assert_eq!(tvs[0].extents, [5.0, 6.0, 7.0]);
        assert_eq!(tvs[1].name, "safe_arena");
        assert_eq!(tvs[1].object_name, 0);
        assert_eq!(tvs[1].node_name, "root_node");
        assert!(!tvs[1].is_kill && tvs[1].is_safe);

        let scs = extract_soft_ceilings(&map);
        assert_eq!(scs.len(), 2);
        assert_eq!(scs[0].name, "ceiling_barrier");
        assert_eq!(scs[0].kind, "soft_ceiling");
        assert_eq!(scs[0].plane_count, 1);
        assert_eq!(scs[0].planes[0], [0.0, 0.0, 1.0, -30.0]);
        assert_eq!(scs[1].name, "death_ceiling");
        assert_eq!(scs[1].kind, "soft_kill");
        assert_eq!(scs[1].plane_count, 2);

        let summary = inspect_scenario(&map);
        assert_eq!(summary.object_name_count, 1);
        assert_eq!(summary.trigger_volume_count, 2);
        assert_eq!(summary.kill_trigger_volume_count, 1);
        assert_eq!(summary.safe_trigger_volume_count, 1);
        assert_eq!(summary.soft_ceiling_count, 2);
    }

    #[test]
    fn extract_zone_sets_reads_reach_bitmasks_and_excludes_hidden_bsps() {
        let debug_off: usize = HEADER_SIZE;
        let debug_sz: usize = 0x1000;
        let tag_off: usize = debug_off + debug_sz;
        let tag_sz: usize = 0x4000;
        let mut buf = vec![0u8; tag_off + tag_sz];

        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

        buf[0..4].copy_from_slice(b"daeh");
        put_u32(&mut buf, 4, 13);
        buf[0x0C] = 6;
        put_u64(&mut buf, 0x2E0, vbase);
        put_u32(&mut buf, 0x4DC, debug_off as u32);
        put_u32(&mut buf, 0x4E0, debug_sz as u32);
        put_u32(&mut buf, 0x4DC + 16, tag_off as u32);
        put_u32(&mut buf, 0x4E0 + 16, tag_sz as u32);

        let tn_buf = debug_off;
        let tn_idx = debug_off + 0x100;
        buf[tn_buf..tn_buf + 17].copy_from_slice(b"levels\\test\\test\0");
        put_u32(&mut buf, tn_idx, 0);
        put_u32(&mut buf, 0x20, 1);
        put_u32(&mut buf, 0x24, tn_buf as u32);
        put_u32(&mut buf, 0x28, 17);
        put_u32(&mut buf, 0x2C, tn_idx as u32);

        let sid_buf = debug_off + 0x200;
        let sid_idx = debug_off + 0x300;
        let sid_sets = debug_off + 0x380;
        let sids: &[&[u8]] = &[b"\0", b"mp\0", b"set_alt\0"];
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
        let zs_off = tag_off + 0x1000;

        put_u32(&mut buf, ih_off, 1);
        put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
        put_u32(&mut buf, ih_off + 0x10, 1);
        put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
        buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");
        put_u64(&mut buf, 0x2E8, to_va(ih_off));

        put_u32(&mut buf, groups_off, u32::from_be_bytes(*b"scnr"));
        put_u16(&mut buf, inst_off, 0);
        put_u16(&mut buf, inst_off + 2, 0x200);
        put_u32(&mut buf, inst_off + 4, to_ptr(scnr_off));

        put_block(&mut buf, scnr_off + 0x0AC, 2, to_ptr(zs_off));
        // zone_set[0]: "mp", bsp_mask = 0b101 (BSP 0 + BSP 2, excluding BSP 1 _hidden)
        put_u32(&mut buf, zs_off, 1);
        put_u32(&mut buf, zs_off + 0x10C, 0b101);
        put_u32(&mut buf, zs_off + 0x110, 0b111);
        // zone_set[1]: "set_alt", bsp_mask = 0b010
        put_u32(&mut buf, zs_off + 0x13C, 2);
        put_u32(&mut buf, zs_off + 0x13C + 0x10C, 0b010);
        put_u32(&mut buf, zs_off + 0x13C + 0x110, 0b001);

        let map = CacheFile::from_image("synth_zs".into(), buf).unwrap();
        let (sets, init_idx, seams) = extract_zone_sets(&map, 3).expect("zone sets");
        assert_eq!(init_idx, 0);
        assert!(seams.is_empty());
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0]["name"], "mp");
        assert_eq!(sets[0]["bsp_mask"], 5);
        assert_eq!(sets[0]["bsp_indices"], serde_json::json!([0, 2]));
        assert_eq!(sets[0]["design_mask"], 7);
        assert_eq!(sets[1]["name"], "set_alt");
        assert_eq!(sets[1]["bsp_indices"], serde_json::json!([1]));
    }
}
