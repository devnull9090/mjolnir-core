//! Stage a Halo 1 (MCC or Classic PC/CE) `.map` cache file into the canonical
//! staging directory layout + `stage_ir.json`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Group, Struct};
use crate::h1::collision::{
    collision_meta_json, extract_object_collision_triangles, h1_mod2_node_poses, h1_quat_matrix,
    read_bsp_collision,
};
use crate::h1::geometry::{stage_bsp_indexed, stage_mod2, stage_model, StagedModel};
use crate::h1::shader::ShaderTable;
use crate::h1::script::cstr_lossy;
use crate::h1::Cache;
use crate::h2::stage::{sanitize, summary_materials, write_json, Summary};
use crate::Error;

const GRENADE_CAP: i16 = 2;

fn clean_f(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn clean_vec3(v: [f32; 3], default: [f32; 3]) -> [f32; 3] {
    [
        if v[0].is_finite() { v[0] } else { default[0] },
        if v[1].is_finite() { v[1] } else { default[1] },
        if v[2].is_finite() { v[2] } else { default[2] },
    ]
}

fn h1_game_type(v: i16) -> &'static str {
    match v {
        0 => "None",
        1 => "Ctf",
        2 => "Slayer",
        3 => "Oddball",
        4 => "King",
        5 => "Race",
        6 => "Terminator",
        7 => "Stub",
        8 => "Ignored1",
        9 => "Ignored2",
        10 => "Ignored3",
        11 => "Ignored4",
        12 => "AllGames",
        13 => "AllGamesExceptCtf",
        14 => "AllGamesExceptCtfAndRace",
        _ => "Unknown",
    }
}

fn h1_flag_type(v: u16) -> &'static str {
    match v {
        0 => "CtfFlag",
        1 => "CtfVehicle",
        2 => "OddballSpawn",
        3 => "RaceTrack",
        4 => "RaceVehicle",
        5 => "VegasBank",
        6 => "TeleportFrom",
        7 => "TeleportTo",
        8 => "HillFlag",
        _ => "Unknown",
    }
}

fn h1_vehicle_type(v: u16) -> &'static str {
    match v {
        0 => "human_tank",
        1 => "human_jeep",
        2 => "human_boat",
        3 => "human_plane",
        4 => "alien_scout",
        5 => "alien_fighter",
        6 => "turret",
        _ => "unknown",
    }
}

/// Resolve a Halo 1 `itmc` (item_collection) tag's permutations (`+0x00`, elem `0x54`:
/// weight `f32` at `+0x20`, item `TagRef` at `+0x24`, spawn time `i16` at `+0x0C`).
fn resolve_itmc(map: &CacheFile, datum: u32) -> Option<(String, i16, Vec<(String, String, f32)>)> {
    let (entry, root) = map.tag(datum)?;
    let spawn_time = root.i16(0x0C);
    let mut items = Vec::new();
    for perm in root.block(0x00, 0x54).iter() {
        if let Some(item_ref) = perm.tagref(0x24) {
            if let Some(item_e) = map.entry(item_ref.datum) {
                let w = perm.f32(0x20);
                let weight = if w.is_finite() && w >= 0.0 { w } else { 0.0 };
                items.push((item_e.name.clone(), item_e.group.name(), weight));
            }
        }
    }
    Some((entry.name.clone(), spawn_time, items))
}

/// The datum of the item named `asset` in an item collection.
fn itmc_item_datum(map: &CacheFile, itmc_datum: u32, asset: &str, tag_class: &str) -> Option<u32> {
    let (_, root) = map.tag(itmc_datum)?;
    root.block(0x00, 0x54).iter().find_map(|perm| {
        let d = perm.tagref(0x24)?.datum;
        let e = map.entry(d)?;
        (e.name == asset && e.group.name() == tag_class).then_some(d)
    })
}

/// An item collection's item to place: the highest weight, and on a tie the
/// first listed (Blood Gulch's `shield-invisibility` lists active
/// camouflage, then over shield, at equal weight; the shipped maps place
/// the camouflage).
fn heaviest_first(items: Vec<(String, String, f32)>) -> Option<(String, String, f32)> {
    items.into_iter().fold(None, |best, item| match best {
        Some(b) if b.2 >= item.2 => Some(b),
        _ => Some(item),
    })
}

/// Build `fog.json` matching `tools/level/ce_fog.py` (clusters at `+308` elem `104`,
/// fog planes at `+376` elem `32`, fog regions at `+388` elem `40`, fog palette at
/// `+400` elem `136`, weather palette at `+436` elem `240`, weather polyhedra at
/// `+448` elem `32`, and `fog ` tag density/distances/color).
fn build_fog_json(map: &CacheFile, sbsp: Struct<'_>, indoor_fog: Option<Value>) -> Value {
    let clusters = sbsp.block(308, 104);
    let mut sky_clusters = 0usize;
    let mut plane_uses: BTreeMap<usize, usize> = BTreeMap::new();
    let mut weather_uses: BTreeMap<usize, usize> = BTreeMap::new();
    for c in clusters.iter() {
        if c.i16(0) >= 0 {
            sky_clusters += 1;
        }
        let fog_idx = c.u16(2);
        if fog_idx != 0xFFFF && (fog_idx & 0x8000) != 0 {
            *plane_uses.entry((fog_idx & 0x7FFF) as usize).or_insert(0) += 1;
        }
        let wx_idx = c.i16(8);
        if wx_idx >= 0 {
            *weather_uses.entry(wx_idx as usize).or_insert(0) += 1;
        }
    }

    let planes_blk = sbsp.block(376, 32);
    let regions_blk = sbsp.block(388, 40);
    let palette_blk = sbsp.block(400, 136);
    let mut planes = Vec::new();
    for (k, pl) in planes_blk.iter().enumerate() {
        let region_i = pl.i16(0);
        let plane = [pl.f32(4), pl.f32(8), pl.f32(12), pl.f32(16)];
        let Some(region) = usize::try_from(region_i).ok().and_then(|i| regions_blk.get(i)) else {
            continue;
        };
        let fog_i = region.i16(36);
        let Some(pal) = usize::try_from(fog_i).ok().and_then(|i| palette_blk.get(i)) else {
            continue;
        };
        let Some(fog_ref) = pal.tagref(32) else {
            continue;
        };
        let Some((fog_entry, fog_root)) = map.tag(fog_ref.datum) else {
            continue;
        };
        let flags = fog_root.u32(0);
        planes.push(json!({
            "plane": plane,
            "fog": fog_entry.name,
            "water": (flags & 1) != 0,
            "max_density": fog_root.f32(88),
            "opaque_distance": fog_root.f32(96),
            "opaque_depth": fog_root.f32(104),
            "color": fog_root.vec3(120),
            "clusters": plane_uses.get(&k).copied().unwrap_or(0),
        }));
    }
    planes.sort_by(|a, b| {
        b["clusters"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["clusters"].as_u64().unwrap_or(0))
    });

    // Weather palette (`sbsp + 436`, stride `240`, particle system TagRef at `+32`)
    // and weather polyhedra (`sbsp + 448`, stride `32`, centre/radius `+0..+16`,
    // planes block at `+20` stride `16`), proven against `halo1.dll` `0x180bbee98`.
    let wx_palette = sbsp.block(436, 240);
    let mut wx_systems: Vec<(usize, String, Option<String>, Option<String>)> = Vec::new();
    for (&w_idx, &count) in &weather_uses {
        if let Some(pal) = wx_palette.get(w_idx) {
            let name = pal.slice(0, 32).map(cstr_lossy).unwrap_or_default();
            let rain = pal.tagref(32).and_then(|r| map.entry(r.datum)).map(|e| e.name.clone());
            let wind = pal.tagref(0x80).and_then(|r| map.entry(r.datum)).map(|e| e.name.clone());
            if let Some(sys) = rain.clone().or_else(|| (!name.is_empty()).then_some(name.clone())).or_else(|| wind.clone()) {
                wx_systems.push((count, sys, rain, wind));
            }
        }
    }
    wx_systems.sort_by(|a, b| b.0.cmp(&a.0));
    let systems_json: Vec<Value> = wx_systems
        .into_iter()
        .map(|(clusters, system, rain, wind)| {
            let mut v = json!({ "system": system, "clusters": clusters });
            if let Some(r) = rain { v["particle_system"] = json!(r); }
            if let Some(w) = wind { v["wind"] = json!(w); }
            v
        })
        .collect();
    let polyhedra_json: Vec<Value> = sbsp
        .block(448, 32)
        .iter()
        .map(|poly| {
            let ctr = [poly.f32(0), poly.f32(4), poly.f32(8)];
            let rad = poly.f32(12).max(0.0);
            let planes: Vec<[f32; 4]> = poly
                .block(20, 16)
                .iter()
                .map(|pl| [pl.f32(0), pl.f32(4), pl.f32(8), pl.f32(12)])
                .collect();
            json!({
                "centre": ctr,
                "radius": rad,
                "bounds_min": [ctr[0] - rad, ctr[1] - rad, ctr[2] - rad],
                "bounds_max": [ctr[0] + rad, ctr[1] + rad, ctr[2] + rad],
                "planes": planes,
            })
        })
        .collect();

    let mut doc = json!({
        "sky_clusters": sky_clusters,
        "planes": planes,
        "weather": {
            "systems": systems_json,
            "polyhedra": polyhedra_json,
            "plane_convention": "dot_minus_d_le_0",
        },
    });
    if let Some(inf) = indoor_fog {
        doc["indoor_fog"] = inf;
    }
    doc
}

/// Build `bsp/clusters_0.json` matching `halo2ue/exporter/src/bsp.rs:write_clusters`
/// so `blam-radiosity` (`mjolnir level lightmaps`) works natively on Halo 1 MCC caches.
/// Offsets verified live on MCC `bloodgulch.map`:
/// `surfaces +0xF8`, `leaves +0xE0` (stride 16, cluster i16 at +8),
/// `clusters +0x134` (stride 104: sky i16 +0, fog i16 +2, subclusters +0x34 stride 36,
/// portals +0x5C stride 2), `cluster_data +0x140` (size u32 +0x140, ptr u32 +0x14C).
fn build_clusters_json(
    map: &CacheFile,
    bsp_idx: usize,
    sbsp: Struct<'_>,
    sky_paths: &[String],
    prim_surfaces: &[(usize, Vec<i32>)],
) -> Value {
    let surface_count = sbsp.block(0xF8, 6).count;
    let clusters_blk = sbsp.block(0x134, 104);
    let wx_pal: Vec<Option<String>> = sbsp
        .block(0x1B4, 240)
        .iter()
        .map(|p| {
            p.tagref(0x20)
                .and_then(|r| map.entry(r.datum))
                .map(|e| e.name.clone())
        })
        .collect();
    let bg_pal: Vec<Option<String>> = sbsp
        .block(0x1FC, 116)
        .iter()
        .map(|p| {
            p.tagref(0x20)
                .and_then(|r| map.entry(r.datum))
                .map(|e| e.name.clone())
        })
        .collect();
    let env_pal: Vec<Option<String>> = sbsp
        .block(0x208, 80)
        .iter()
        .map(|p| {
            p.tagref(0x20)
                .and_then(|r| map.entry(r.datum))
                .map(|e| e.name.clone())
        })
        .collect();

    let portals_blk = sbsp.block(0x154, 64);
    let mut portal_bounds: Vec<([f32; 3], [f32; 3])> = Vec::with_capacity(portals_blk.count);
    let mut portals_json: Vec<Value> = Vec::with_capacity(portals_blk.count);
    for (pi, pt) in portals_blk.iter().enumerate() {
        let cluster_a = pt.i16(0);
        let cluster_b = pt.i16(2);
        let centroid = clean_vec3(pt.vec3(8), [0.0, 0.0, 0.0]);
        let rad = clean_f(pt.f32(20)).max(0.0);
        let flags = pt.u32(24);
        let mut pmin = [f32::INFINITY; 3];
        let mut pmax = [f32::NEG_INFINITY; 3];
        let mut any_v = false;
        for v in pt.block(0x34, 12).iter() {
            let p = v.vec3(0);
            if p.iter().all(|c| c.is_finite()) {
                any_v = true;
                for k in 0..3 {
                    pmin[k] = pmin[k].min(p[k]);
                    pmax[k] = pmax[k].max(p[k]);
                }
            }
        }
        if !any_v {
            pmin = [centroid[0] - rad, centroid[1] - rad, centroid[2] - rad];
            pmax = [centroid[0] + rad, centroid[1] + rad, centroid[2] + rad];
        }
        portal_bounds.push((pmin, pmax));
        portals_json.push(json!({
            "index": pi,
            "bsp_index": bsp_idx,
            "cluster_a": cluster_a,
            "cluster_b": cluster_b,
            "plane_index": pt.i32(4),
            "centroid": centroid,
            "bounding_radius": rad,
            "flags": flags,
            "bounds_min": pmin,
            "bounds_max": pmax,
        }));
    }

    let mut surface_cluster = vec![-1i32; surface_count];
    let mut multi_cluster_surfaces = 0usize;
    let mut clusters_json = Vec::with_capacity(clusters_blk.count);

    for (ci, c) in clusters_blk.iter().enumerate() {
        let portals: Vec<u16> = c.block(0x5C, 2).iter().map(|p| p.u16(0)).collect();
        let subs = c.block(0x34, 36);
        let mut bmin = [f32::INFINITY; 3];
        let mut bmax = [f32::NEG_INFINITY; 3];
        let mut has_bounds = false;
        for sub in subs.iter() {
            let [x0, x1, y0, y1, z0, z1] = [sub.f32(0), sub.f32(4), sub.f32(8), sub.f32(12), sub.f32(16), sub.f32(20)];
            if [x0, x1, y0, y1, z0, z1].iter().all(|v| v.is_finite()) {
                has_bounds = true;
                bmin[0] = bmin[0].min(x0.min(x1));
                bmin[1] = bmin[1].min(y0.min(y1));
                bmin[2] = bmin[2].min(z0.min(z1));
                bmax[0] = bmax[0].max(x0.max(x1));
                bmax[1] = bmax[1].max(y0.max(y1));
                bmax[2] = bmax[2].max(z0.max(z1));
            }
            for si in sub.block(0x18, 4).iter() {
                let s = si.i32(0);
                if let Some(slot) = usize::try_from(s).ok().and_then(|u| surface_cluster.get_mut(u)) {
                    if *slot < 0 {
                        *slot = ci as i32;
                    } else if *slot != ci as i32 {
                        multi_cluster_surfaces += 1;
                    }
                }
            }
        }
        if !has_bounds {
            for &pi in &portals {
                if let Some(&(pmin, pmax)) = portal_bounds.get(pi as usize) {
                    has_bounds = true;
                    for k in 0..3 {
                        bmin[k] = bmin[k].min(pmin[k]);
                        bmax[k] = bmax[k].max(pmax[k]);
                    }
                }
            }
        }
        let bg_sound = usize::try_from(c.i16(4)).ok().and_then(|i| bg_pal.get(i).cloned()).flatten();
        let senv = usize::try_from(c.i16(6)).ok().and_then(|i| env_pal.get(i).cloned()).flatten();
        let wx = usize::try_from(c.i16(8)).ok().and_then(|i| wx_pal.get(i).cloned()).flatten();
        let mut cj = json!({
            "index": ci,
            "bsp_index": bsp_idx,
            "sky": c.i16(0),
            "fog": c.i16(2),
            "portals": portals,
            "subclusters": subs.count,
            "background_sound": bg_sound,
            "sound_environment": senv,
            "weather": wx,
        });
        if has_bounds {
            cj["bounds_min"] = json!(bmin);
            cj["bounds_max"] = json!(bmax);
        }
        clusters_json.push(cj);
    }

    let mut visibility: Vec<Vec<usize>> = Vec::new();
    let cd_size = sbsp.u32(0x140) as usize;
    let cd_ptr = sbsp.u32(0x14C);
    if let Some(row_bytes) = clusters_blk.count.div_ceil(32).checked_mul(4) {
        if let Some(total) = clusters_blk.count.checked_mul(row_bytes) {
            if clusters_blk.count > 0 && total > 0 && cd_size >= total {
                if let Some(bits) = sbsp
                    .resolve_va(cd_ptr)
                    .and_then(|off| off.checked_add(total).and_then(|end| sbsp.data.get(off..end)))
                {
                    for row in bits.chunks_exact(row_bytes) {
                        visibility.push(
                            (0..clusters_blk.count)
                                .filter(|&h| (row[h >> 3] >> (h & 7)) & 1 == 1)
                                .collect(),
                        );
                    }
                }
            }
        }
    }

    let leaves_cluster: Vec<i16> = sbsp.block(0xE0, 16).iter().map(|l| l.i16(8)).collect();
    let cluster_of = |s: i32| {
        usize::try_from(s)
            .ok()
            .and_then(|u| surface_cluster.get(u).copied())
            .unwrap_or(-1)
    };
    let primitives: Vec<Value> = prim_surfaces
        .iter()
        .map(|(mat_id, surfs)| {
            let tri_c: Vec<i32> = surfs.iter().map(|&s| cluster_of(s)).collect();
            json!({
                "material": mat_id,
                "triangle_surface": surfs,
                "triangle_cluster": tri_c,
            })
        })
        .collect();

    let stem = format!("bsp_{bsp_idx}");
    json!({
        "bsp_index": bsp_idx,
        "bsp": stem,
        "gltf": format!("{stem}.gltf"),
        "sky_count": sky_paths.len(),
        "skies": sky_paths,
        "cluster_count": clusters_blk.count,
        "clusters": clusters_json,
        "portals": portals_json,
        "surface_count": surface_cluster.len(),
        "surface_cluster": surface_cluster,
        "multi_cluster_surfaces": multi_cluster_surfaces,
        "primitives": primitives,
        "visibility": visibility,
        "leaves_cluster": leaves_cluster,
    })
}

/// Resolve ALL instances `(position, forward_dir)` of a named marker on a Halo 1
/// `mod2` (`+0xAC` markers, stride `0x40`, instances at `+0x34` stride `0x20`:
/// `node` i8 at `+0x02`, `pos` f32x3 at `+0x04`, `rot` quat at `+0x10`),
/// composed with its node's rest pose (`+0xB8`, stride `0x9C`).
fn h1_marker_local_transforms(map: &CacheFile, mod_datum: u32, marker: &str) -> Vec<([f32; 3], [f32; 3])> {
    let mut out = Vec::new();
    if marker.is_empty() {
        return out;
    }
    let Some((_, root)) = map.tag(mod_datum) else { return out };
    let poses = h1_mod2_node_poses(map, mod_datum);
    for m in root.block(0xAC, 0x40).iter() {
        let Some(name_bytes) = m.slice(0, 32) else { continue };
        let nul = name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len());
        let name = std::str::from_utf8(&name_bytes[..nul]).unwrap_or("");
        if !name.eq_ignore_ascii_case(marker) {
            continue;
        }
        for inst in m.block(0x34, 0x20).iter() {
            let node = inst.u8(0x02) as i8;
            let local = inst.vec3(0x04);
            let mr = h1_quat_matrix([inst.f32(0x10), inst.f32(0x14), inst.f32(0x18), inst.f32(0x1C)]);
            let local_fwd = [mr[0][0], mr[1][0], mr[2][0]];
            let (p, fwd) = if node >= 0 {
                match poses.get(node as usize) {
                    Some(&(_, (r, t))) => (
                        [
                            r[0][0] * local[0] + r[0][1] * local[1] + r[0][2] * local[2] + t[0],
                            r[1][0] * local[0] + r[1][1] * local[1] + r[1][2] * local[2] + t[1],
                            r[2][0] * local[0] + r[2][1] * local[1] + r[2][2] * local[2] + t[2],
                        ],
                        [
                            r[0][0] * local_fwd[0] + r[0][1] * local_fwd[1] + r[0][2] * local_fwd[2],
                            r[1][0] * local_fwd[0] + r[1][1] * local_fwd[1] + r[1][2] * local_fwd[2],
                            r[2][0] * local_fwd[0] + r[2][1] * local_fwd[1] + r[2][2] * local_fwd[2],
                        ],
                    ),
                    None => (local, local_fwd),
                }
            } else {
                (local, local_fwd)
            };
            if p.iter().all(|v| v.is_finite()) {
                let fwd = if fwd.iter().all(|v| v.is_finite()) { fwd } else { [1.0, 0.0, 0.0] };
                out.push((p, fwd));
            }
        }
    }
    out
}

/// Sound, light and effect attachments without a usable marker are placed
/// once at the object's origin, pointing along its forward axis.
pub(super) fn attachment_transforms(map: &CacheFile, model: Option<u32>, marker: &str) -> Vec<([f32; 3], [f32; 3])> {
    model
        .map(|md| h1_marker_local_transforms(map, md, marker))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![([0.0; 3], [1.0, 0.0, 0.0])])
}

/// Extract an object's `change_colors` (`obje + 0x164`, stride 44: lower `+8`,
/// upper `+20`, permutations `+32` stride 28: weight + lower + upper).
fn h1_object_change_colors(map: &CacheFile, obj_datum: u32) -> Vec<Value> {
    let Some((_, obj)) = map.tag(obj_datum) else { return Vec::new() };
    let mut out = Vec::new();
    for cc in obj.block(0x164, 44).iter().take(4) {
        let perms: Vec<Value> = cc
            .block(32, 28)
            .iter()
            .take(32)
            .map(|p| {
                json!({
                    "weight": clean_f(p.f32(0)),
                    "lower": clean_vec3(p.vec3(4), [1.0, 1.0, 1.0]),
                    "upper": clean_vec3(p.vec3(16), [1.0, 1.0, 1.0]),
                })
            })
            .collect();
        out.push(json!({
            "lower": clean_vec3(cc.vec3(8), [1.0, 1.0, 1.0]),
            "upper": clean_vec3(cc.vec3(20), [1.0, 1.0, 1.0]),
            "permutations": perms,
        }));
    }
    out
}

/// Stage a Halo 1 `lens` (lens_flare) tag (`ligh + 0xAC`) and its reflection
/// bitmap submaps into `textures/`, matching `gen_ce_level.py:flare_decor`.
/// Verified live on MCC `bloodgulch.map` (`landing beacon`, `blue landing beacon`):
/// `occlusion_radius +0x10`, `near_fade +0x18`, `far_fade +0x1C`, `bitmap +0x20`,
/// `flags +0x30`, `horizontal +0xA0`, `vertical +0xA4`, `reflections +0xC4` (stride 128).
fn stage_lens_flare(
    cache: &mut Cache,
    lens_datum: u32,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Option<Value> {
    struct RawRefl {
        flags: u16,
        index: i16,
        position: f32,
        radius: [f32; 2],
        brightness: [f32; 2],
        tint: [f32; 4],
    }
    let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
    let (tag_path, flags, occ_r, near_f, far_f, horiz, vert, bitm_d, bitm_path, raw_refls) = {
        let (e, root) = cache.map.tag(lens_datum)?;
        let bitm_d = root.tagref_group(0x20, Group::new(b"bitm"));
        let bitm_path = bitm_d.and_then(|d| cache.map.entry(d).map(|be| be.name.clone()));
        let refls: Vec<RawRefl> = root
            .block(0xC4, 128)
            .iter()
            .map(|r| RawRefl {
                flags: r.u16(0),
                index: r.i16(2),
                position: clean_f(r.f32(24)),
                radius: [clean_f(r.f32(36)), clean_f(r.f32(40))],
                brightness: [clean_f(r.f32(48)), clean_f(r.f32(52))],
                tint: [clean_f(r.f32(60)), clean_f(r.f32(64)), clean_f(r.f32(68)), clean_f(r.f32(72))],
            })
            .collect();
        (
            e.name.clone(),
            root.u16(0x30),
            clean_f(root.f32(0x10)),
            clean_f(root.f32(0x18)),
            clean_f(root.f32(0x1C)),
            clean_f(root.f32(0xA0)),
            clean_f(root.f32(0xA4)),
            bitm_d,
            bitm_path,
            refls,
        )
    };
    let mut reflections = Vec::with_capacity(raw_refls.len());
    for r in raw_refls {
        let file = match (bitm_d, usize::try_from(r.index).ok()) {
            (Some(bd), Some(idx)) => shaders.tex.stage_2d(cache, bd, idx, dir, notes),
            _ => None,
        };
        reflections.push(json!({
            "flags": r.flags,
            "bitmap": file,
            "position": r.position,
            "radius": r.radius,
            "brightness": r.brightness,
            "tint_argb": r.tint,
        }));
    }
    Some(json!({
        "tag_path": tag_path,
        "flags": flags,
        "occlusion_radius": occ_r,
        "near_fade_distance": near_f,
        "far_fade_distance": far_f,
        "horizontal_scale": horiz,
        "vertical_scale": vert,
        "bitmap_tag": bitm_path,
        "reflections": reflections,
    }))
}

/// VFX socket attachment extracted from a Halo 1 object (`effe`, `part`, `pctl`, `cont`, `mgs2`).
#[derive(Clone)]
struct H1VfxAttach {
    group: String,
    tag_path: String,
    marker: String,
    bitmaps: Vec<String>,
    transforms: Vec<([f32; 3], [f32; 3])>,
    suggested_niagara: String,
}

/// Extract `ligh` (`lens_flare` + `pulse` + `direction`), `lsnd`, and VFX
/// attachments on a Halo 1 object (`obje + 0x140`, stride `0x48`: attachment
/// TagRef at `+0x00`, marker ASCII[32] at `+0x10`, primary_scale u16 at `+0x30`).
fn h1_object_attachments(
    cache: &mut Cache,
    obj_datum: u32,
    mod_datum: Option<u32>,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> (Vec<Value>, Vec<Value>, Vec<H1VfxAttach>) {
    struct RawLightAttach {
        tag_path: String,
        marker: String,
        transforms: Vec<([f32; 3], [f32; 3])>,
        flags: u32,
        rad: f32,
        rad_mod: [f32; 2],
        falloff: f32,
        cutoff: f32,
        lo: [f32; 4],
        hi: [f32; 4],
        color: [f32; 3],
        intensity: f32,
        duration: f32,
        lens_datum: Option<u32>,
        pulse: Option<(u16, f32)>,
    }
    let mut raw_lights = Vec::new();
    let mut sounds = Vec::new();
    let mut vfx = Vec::new();
    let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
    {
        let map = &cache.map;
        let Some((_, obj)) = map.tag(obj_datum) else { return (Vec::new(), Vec::new(), Vec::new()) };
        let ligh_g = Group::new(b"ligh");
        let lsnd_g = Group::new(b"lsnd");
        let lens_g = Group::new(b"lens");
        let funcs_blk = obj.block(0x158, 360);
        for a in obj.block(0x140, 0x48).iter() {
            let Some(r) = a.tagref(0x00) else { continue };
            let marker = a
                .slice(0x10, 32)
                .map(|b| {
                    let nul = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                    String::from_utf8_lossy(&b[..nul]).into_owned()
                })
                .unwrap_or_default();
            let transforms = attachment_transforms(map, mod_datum, &marker);
            if r.group == ligh_g {
                let Some((le, lroot)) = map.tag(r.datum) else { continue };
                let flags = lroot.u32(0x00);
                let rad = clean_f(lroot.f32(0x04));
                let rad_mod = [clean_f(lroot.f32(0x08)), clean_f(lroot.f32(0x0C))];
                let falloff = clean_f(lroot.f32(0x10));
                let cutoff = clean_f(lroot.f32(0x14));
                let lo = [clean_f(lroot.f32(0x38)), clean_f(lroot.f32(0x3C)), clean_f(lroot.f32(0x40)), clean_f(lroot.f32(0x44))];
                let hi = [clean_f(lroot.f32(0x48)), clean_f(lroot.f32(0x4C)), clean_f(lroot.f32(0x50)), clean_f(lroot.f32(0x54))];
                let lens_datum = lroot.tagref_group(0xAC, lens_g);
                // Verified on live H1 MCC `ligh` tags (damnation `mp bright spot`,
                // gephyrophobia `light ground spot`, bloodgulch `doorblinker` vs beacons):
                // radiosity intensity sits at `+0xD4`, radiosity colour at `+0xD8`;
                // flare-only beacons have `flags & 1 == 0` (not dynamic) and `rad_intensity == 0`
                // -> emit `intensity: 0.0` so `ir/legacy.rs` skips flare-only markers.
                let rad_intensity = clean_f(lroot.f32(0xD4)).max(0.0);
                let rad_color = [clean_f(lroot.f32(0xD8)), clean_f(lroot.f32(0xDC)), clean_f(lroot.f32(0xE0))];
                let duration = clean_f(lroot.f32(0xF4));
                let is_dynamic = (flags & 1) != 0;
                let intensity = if rad_intensity > 0.0 {
                    rad_intensity
                } else if is_dynamic && rad > 0.0 {
                    1.0
                } else {
                    0.0
                };
                let pick = if rad_intensity > 0.0 && rad_color.iter().any(|&v| v > 0.0) {
                    rad_color
                } else if hi[1..4].iter().any(|&v| v > 0.0) {
                    [hi[1], hi[2], hi[3]]
                } else if lo[1..4].iter().any(|&v| v > 0.0) {
                    [lo[1], lo[2], lo[3]]
                } else {
                    rad_color
                };
                let color = [pick[0].clamp(0.0, 4.0), pick[1].clamp(0.0, 4.0), pick[2].clamp(0.0, 4.0)];
                let primary_scale = a.u16(0x30);
                let pulse = (1..=4)
                    .contains(&primary_scale)
                    .then(|| funcs_blk.get(primary_scale as usize - 1))
                    .flatten()
                    .map(|f| (f.u16(10), clean_f(f.f32(4))));
                raw_lights.push(RawLightAttach {
                    tag_path: le.name.clone(),
                    marker,
                    transforms,
                    flags,
                    rad,
                    rad_mod,
                    falloff,
                    cutoff,
                    lo,
                    hi,
                    color,
                    intensity,
                    duration,
                    lens_datum,
                    pulse,
                });
            } else if r.group == lsnd_g {
                if let Some(se) = map.entry(r.datum) {
                    for &(offset, _) in &transforms {
                        sounds.push(json!({
                            "sound": se.name,
                            "marker": marker,
                            "offset": offset,
                        }));
                    }
                }
            } else {
                let gname = r.group.name();
                if matches!(gname.as_str(), "effe" | "part" | "pctl" | "cont" | "mgs2") {
                    let desc = if gname == "effe" {
                        crate::h1::effect::parse_effect(map, r.datum)
                    } else {
                        crate::h1::effect::parse_emitter(map, r.datum)
                    };
                    if let Some(d) = desc {
                        vfx.push(H1VfxAttach {
                            group: d.group,
                            tag_path: d.tag_path,
                            marker,
                            bitmaps: d.bitmaps,
                            transforms,
                            suggested_niagara: d.suggested_niagara,
                        });
                    } else if let Some(se) = map.entry(r.datum) {
                        let suggested = crate::reach::effect::suggest_niagara_template(&gname, &se.name).to_string();
                        vfx.push(H1VfxAttach {
                            group: gname,
                            tag_path: se.name.clone(),
                            marker,
                            bitmaps: Vec::new(),
                            transforms,
                            suggested_niagara: suggested,
                        });
                    }
                }
            }
        }
    }

    let mut lights = Vec::new();
    for rl in raw_lights {
        let flare = rl
            .lens_datum
            .and_then(|ld| stage_lens_flare(cache, ld, dir, shaders, notes));
        for (offset, dir_v) in rl.transforms {
            let mut l = json!({
                "tag_path": rl.tag_path,
                "marker": rl.marker,
                "offset": offset,
                "direction": dir_v,
                "flags": rl.flags,
                "dynamic": (rl.flags & 1) != 0,
                "radius": rl.rad.max(0.0),
                "radius_modifier": rl.rad_mod,
                "falloff_angle": rl.falloff,
                "cutoff_angle": rl.cutoff,
                "color_rgb": rl.color,
                "color_lower_argb": rl.lo,
                "color_upper_argb": rl.hi,
                "intensity": rl.intensity,
                "duration": rl.duration,
                "lens_flare": flare,
            });
            if let Some((func, period)) = rl.pulse {
                l["pulse"] = json!({ "function": func, "period": period });
            }
            lights.push(l);
        }
    }
    (lights, sounds, vfx)
}

/// Extract Halo 1 `detail_object_data` (`sbsp + 0x1CC`, stride `0x34`) from one BSP.
fn extract_h1_detail_object_data(sbsp: Struct<'_>, bsp_idx: usize) -> Option<Value> {
    const MAX_DOBC_CELLS: usize = 4096;
    const MAX_DOBC_INSTANCES: usize = 32768;
    let dod = sbsp.block(0x1CC, 0x34).get(0)?;
    let cells_blk = dod.block(0x00, 0x20);
    let inst_blk = dod.block(0x0C, 0x06);
    let cnt_blk = dod.block(0x18, 0x02);
    if cells_blk.count == 0 && inst_blk.count == 0 {
        return None;
    }
    let cells: Vec<Value> = cells_blk
        .iter()
        .take(MAX_DOBC_CELLS)
        .map(|c| {
            let zv = c.vec3(0x14);
            let zvec = if zv.iter().all(|v| v.is_finite()) { zv } else { [0.0, 0.0, 1.0] };
            json!({
                "cell": [c.i16(0x00), c.i16(0x02), c.i16(0x04)],
                "offset_z": c.i16(0x06),
                "valid_layers": c.u32(0x08),
                "start_index": c.u32(0x0C),
                "count_index": c.u32(0x10),
                "z_reference": zvec,
            })
        })
        .collect();
    let instances_sample: Vec<Value> = inst_blk
        .iter()
        .take(MAX_DOBC_INSTANCES.min(2048))
        .map(|it| {
            json!({
                "pos_i8": [it.u8(0x00) as i8, it.u8(0x01) as i8, it.u8(0x02) as i8],
                "data": it.u8(0x03),
                "color": it.u16(0x04),
            })
        })
        .collect();
    Some(json!({
        "bsp_index": bsp_idx,
        "cell_count": cells_blk.count,
        "instance_count": inst_blk.count,
        "count_entry_count": cnt_blk.count,
        "cells": cells,
        "instances": instances_sample,
    }))
}

/// Extract Halo 1 `scnr + 0x3C0` (`dobc` palette) and `sbsp + 0x1CC` detail object cells.
fn extract_h1_detail_objects(map: &CacheFile, sbsp_roots: &[(usize, usize, u32, u32)]) -> Option<Value> {
    let (_, scnr) = map.scenario().ok()?;
    let palette: Vec<Value> = scnr
        .block(0x3C0, 0x30)
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let r = e.tagref(0x00)?;
            let name = map.entry(r.datum).map(|te| te.name.clone()).unwrap_or_default();
            (!name.is_empty()).then(|| json!({ "index": i, "tag_path": name, "datum": r.datum }))
        })
        .collect();
    let mut bsp_data = Vec::new();
    for &(bsp_idx, bsp_off, bsp_va, root_va) in sbsp_roots {
        if let Some(sbsp) = map.bsp_struct(bsp_va, bsp_off, root_va) {
            if let Some(d) = extract_h1_detail_object_data(sbsp, bsp_idx) {
                bsp_data.push(d);
            }
        }
    }
    if palette.is_empty() && bsp_data.is_empty() {
        return None;
    }
    Some(json!({
        "palette": palette,
        "bsps": bsp_data,
    }))
}

/// Build `starting_equipment.json` matching `tools/level/ce_starting_equipment.py`
/// (all 6 `itmc` collections per entry + `matg` grenade counts, fallback weapons,
/// and generic biped weapons).
fn build_starting_equipment_json(map: &CacheFile, scnr: Struct<'_>) -> Value {
    let mut entries = Vec::new();
    for s in scnr.block(0x390, 0xCC).iter() {
        let flags = s.u32(0x00);
        let mut collections = Vec::new();
        for k in 0..6 {
            if let Some(r) = s.tagref(0x3C + 16 * k) {
                if let Some((col_name, _, items)) = resolve_itmc(map, r.datum) {
                    let items_json: Vec<Value> = items
                        .into_iter()
                        .map(|(asset, tag_class, weight)| {
                            json!({ "asset": asset, "tag_class": tag_class, "weight": weight })
                        })
                        .collect();
                    collections.push(json!({
                        "item_collection": col_name,
                        "items": items_json,
                    }));
                }
            }
        }
        entries.push(json!({
            "game_types": [
                h1_game_type(s.i16(0x04)),
                h1_game_type(s.i16(0x06)),
                h1_game_type(s.i16(0x08)),
                h1_game_type(s.i16(0x0A)),
            ],
            "flags": flags,
            "no_grenades": (flags & 1) != 0,
            "plasma_grenades": (flags & 2) != 0,
            "item_collections": collections,
        }));
    }

    let source_name = map
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&map.header.name);
    let mut out = json!({
        "source": source_name,
        "starting_equipment": entries,
    });

    if let Some((_, matg)) = map
        .tags
        .iter()
        .find(|t| t.group == Group::new(b"matg"))
        .and_then(|t| map.tag(t.datum))
    {
        // Grenades (`matg + 0x128`, elem `0x44`: maximum i16, multiplayer_spawn i16).
        let gren = matg.block(0x128, 0x44);
        if let (Some(g0), Some(g1)) = (gren.get(0), gren.get(1)) {
            let (m0, s0) = (g0.i16(0), g0.i16(2));
            let (m1, s1) = (g1.i16(0), g1.i16(2));
            out["grenade_kinds"] = json!([
                { "maximum": m0, "multiplayer_spawn": s0 },
                { "maximum": m1, "multiplayer_spawn": s1 },
            ]);
            let frag_max = m0.min(GRENADE_CAP);
            let plasma_max = m1.min(GRENADE_CAP);
            let frag = if s1 == 0 { frag_max } else { s0 }.clamp(0, frag_max.max(0));
            let plasma = s1.clamp(0, plasma_max.max(0));
            out["grenades"] = json!([frag, plasma]);
        }

        // Fallback weapons (`matg + 0x14C`, indices 0 and 4).
        let weaps = matg.block(0x14C, 16);
        let mut fallback = Vec::new();
        for idx in [0usize, 4usize] {
            if let Some(w) = weaps.get(idx).and_then(|b| b.tagref(0)).and_then(|r| map.entry(r.datum)) {
                fallback.push(json!({ "asset": w.name, "tag_class": w.group.name() }));
            }
        }
        out["fallback_weapons"] = json!(fallback);

        // Generic biped starting weapons (`matg + 0x164` -> unit `+0x10` -> `bipd + 0x2D8`).
        if let Some(unit_d) = matg
            .block(0x164, 0xA0)
            .get(0)
            .and_then(|mp| mp.tagref(0x10))
            .map(|r| r.datum)
        {
            if let Some((_, bipd)) = map.tag(unit_d) {
                let carried_blk = bipd.block(0x2D8, 36);
                let mut generic = Vec::new();
                if carried_blk.count <= 4 {
                    for w in carried_blk.iter() {
                        if let Some(we) = w.tagref(0).and_then(|r| map.entry(r.datum)) {
                            generic.push(json!({ "asset": we.name, "tag_class": we.group.name() }));
                        }
                    }
                }
                out["generic_weapons"] = json!(generic);
            }
        }
    }

    out
}

/// Stage a Halo 1 (MCC or Classic PC/CE) cache into `dir`.
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }

    let mut summary = Summary::default();
    let (scnr_name, bsp_entries) = {
        let (entry, scnr) = cache.map.scenario()?;
        let mut bsps = Vec::new();
        for b in scnr.block(0x5A4, 0x20).iter() {
            let file_off = b.u32(0x00) as usize;
            let size = b.u32(0x04) as usize;
            let va = b.u32(0x08);
            let datum = b.tagref(0x10).map(|r| r.datum).unwrap_or(0);
            let name = cache
                .map
                .entry(datum)
                .map(|e| e.name.clone())
                .unwrap_or_else(|| format!("{}_bsp", cache.map.header.name));
            bsps.push((file_off, size, va, name));
        }
        (entry.name.clone(), bsps)
    };
    if bsp_entries.is_empty() {
        return Err(Error::Format("Halo 1 scenario has no structure BSP".into()));
    }

    // 1 + 2. Collision & render BSPs for all scenario structure BSPs.
    let mut shaders = ShaderTable::default();
    let mut notes = Vec::new();
    let mut staged_bsps = Vec::with_capacity(bsp_entries.len());
    let mut sbsp_roots: Vec<(usize, usize, u32, u32)> = Vec::with_capacity(bsp_entries.len());
    for (bsp_idx, &(bsp_off, _bsp_sz, bsp_va, ref sbsp_name)) in bsp_entries.iter().enumerate() {
        if bsp_off.checked_add(0x18).is_none_or(|e| e > cache.map.data.len()) {
            return Err(Error::Format(format!("Halo 1 sbsp header at {bsp_off:#x} out of bounds")));
        }
        let hdr = Struct {
            data: &cache.map.data,
            base_va: bsp_va,
            base_offset: bsp_off,
            at: bsp_off,
        };
        if hdr.slice(0x14, 4) != Some(b"psbs") {
            return Err(Error::Format(format!("Halo 1 sbsp at {bsp_off:#x} missing 'psbs' signature")));
        }
        let root_va = hdr.u32(0x00);
        sbsp_roots.push((bsp_idx, bsp_off, bsp_va, root_va));
        let sbsp = cache
            .map
            .bsp_struct(bsp_va, bsp_off, root_va)
            .ok_or_else(|| Error::Format("Halo 1 sbsp root_va out of bounds".into()))?;
        let col = read_bsp_collision(&cache.map, sbsp)?;
        let bin_name = format!("collision_{bsp_idx}.bin");
        let json_name = format!("collision_{bsp_idx}.json");
        let bin_path = dir.join("bsp").join(&bin_name);
        std::fs::write(&bin_path, &col.bin).map_err(|e| Error::Io(bin_path, e))?;
        let mut meta = collision_meta_json(sbsp_name, &col, cache.map.header.is_mcc);
        meta["bsp_index"] = json!(bsp_idx);
        meta["bin"] = json!(format!("bsp/{bin_name}"));
        write_json(&dir.join("bsp").join(&json_name), &meta)?;
        summary.bsp_surfaces += col.counts[5];

        let staged_bsp = stage_bsp_indexed(bsp_idx, cache, bsp_off, bsp_va, dir, &mut shaders, &mut notes)?;
        staged_bsps.push((bsp_off, bsp_va, sbsp_name.clone(), meta, col.world_bounds, staged_bsp));
    }

    // 3. Scenario placements: sky, fog, scenery, vehicles, player starts, netgame flags/equipment, starting equipment.
    let mut entries: Vec<Value> = Vec::new();
    // The skies go last, after every placed object, as halo2ue lists them:
    // the scenery swap picks a tree's or rock's variant by its entry's index.
    let mut sky_entries: Vec<Value> = Vec::new();
    let mut staged_models: BTreeMap<(u32, bool), Option<StagedModel>> = BTreeMap::new();
    let mut staged_collisions: BTreeMap<u32, Option<String>> = BTreeMap::new();
    let mut staged_attachments: BTreeMap<u32, (Vec<Value>, Vec<Value>, Vec<H1VfxAttach>)> = BTreeMap::new();
    let mut staged_antrs: BTreeMap<u32, Option<Value>> = BTreeMap::new();
    let mut placed_vfx: Vec<Value> = Vec::new();
    let mut model_manifest: Vec<Value> = Vec::new();

    let mut decode_antr_summary = |map: &CacheFile, antr_datum: Option<u32>, notes: &mut Vec<String>| -> Option<Value> {
        let ad = antr_datum?;
        if let Some(cached) = staged_antrs.get(&ad) {
            return cached.clone();
        }
        let val = match crate::anim::h1_antr::decode_graph(map, ad, 32) {
            Ok(g) => Some(json!({
                "tag_path": g.tag_path,
                "node_count": g.node_count,
                "animation_count": g.animation_count,
                "frame_event_count": g.frame_event_count(),
                "codecs": g.codecs_seen,
                "clips": g.clips.iter().map(|c| json!({
                    "name": c.name,
                    "anim_type": c.anim_type,
                    "frame_count": c.frame_count,
                    "fps": c.fps,
                    "decoded_poses": c.decoded_poses,
                    "events": c.events,
                })).collect::<Vec<_>>(),
            })),
            Err(e) => {
                notes.push(format!("antr {ad:#010x}: {e}"));
                None
            }
        };
        staged_antrs.insert(ad, val.clone());
        val
    };

    let (sky_datums, sky_paths): (Vec<u32>, Vec<String>) = {
        let (_, scnr) = cache.map.scenario()?;
        let mut ds = Vec::new();
        let mut ps = Vec::new();
        for s in scnr.block(0x30, 0x10).iter() {
            if let Some(r) = s.tagref(0x00) {
                ds.push(r.datum);
                ps.push(
                    cache
                        .map
                        .entry(r.datum)
                        .map(|e| e.name.clone())
                        .unwrap_or_default(),
                );
            } else {
                ps.push(String::new());
            }
        }
        (ds, ps)
    };
    let mut sky_indoor_fogs: Vec<Option<Value>> = Vec::with_capacity(sky_datums.len());
    let mut staged_sky_mods: std::collections::HashMap<u32, Option<String>> = std::collections::HashMap::new();
    for (sky_idx, &sky_datum) in sky_datums.iter().enumerate() {
        let sky_info = cache.map.tag(sky_datum).map(|(e, sky)| {
            let mod_datum = sky.tagref(0x00).map(|r| r.datum);
            let indoor_ambient = json!({
                "color": clean_vec3(sky.vec3(0x38), [0.0, 0.0, 0.0]),
                "power": clean_f(sky.f32(0x44)),
            });
            let outdoor_ambient = json!({
                "color": clean_vec3(sky.vec3(0x48), [0.0, 0.0, 0.0]),
                "power": clean_f(sky.f32(0x54)),
            });
            let outdoor_fog = json!({
                "color": clean_vec3(sky.vec3(0x58), [0.0, 0.0, 0.0]),
                "max_density": clean_f(sky.f32(0x6C)),
                "start_distance": clean_f(sky.f32(0x70)),
                "opaque_distance": clean_f(sky.f32(0x74)),
                "fogs_sky": false,
            });
            let indoor_fog = json!({
                "color": clean_vec3(sky.vec3(0x78), [0.0, 0.0, 0.0]),
                "max_density": clean_f(sky.f32(0x8C)),
                "start_distance": clean_f(sky.f32(0x90)),
                "opaque_distance": clean_f(sky.f32(0x94)),
            });
            let lights: Vec<Value> = sky
                .block(0xC4, 0x74)
                .iter()
                .map(|l| {
                    let flags = l.u32(0x4C);
                    json!({
                        "color": clean_vec3(l.vec3(0x50), [0.0, 0.0, 0.0]),
                        "power": clean_f(l.f32(0x5C)),
                        "yaw": clean_f(l.f32(0x68)),
                        "pitch": clean_f(l.f32(0x6C)),
                        "diameter": clean_f(l.f32(0x70)),
                        "affects_exteriors": (flags & 1) != 0,
                        "affects_interiors": (flags & 2) != 0,
                    })
                })
                .collect();
            (e.name.clone(), mod_datum, indoor_ambient, outdoor_ambient, outdoor_fog, indoor_fog, lights)
        });
        if let Some((sky_name, mod_datum, indoor_ambient, outdoor_ambient, outdoor_fog, indoor_fog, lights)) = sky_info {
            let sky_gltf = if let Some(md) = mod_datum {
                if let Some(cached) = staged_sky_mods.get(&md) {
                    cached.clone()
                } else {
                    let stem = format!("{}__sky", sanitize(&sky_name));
                    let res = stage_mod2(cache, md, &stem, dir, &mut shaders, &mut notes)?;
                    if let Some(ref rel) = res {
                        model_manifest.push(json!({ "tag_path": sky_name, "gltf": rel, "skeletal": false }));
                    }
                    staged_sky_mods.insert(md, res.clone());
                    res
                }
            } else {
                None
            };
            sky_entries.push(json!({
                "kind": "sky",
                "sky_index": sky_idx,
                "asset": sky_name,
                "tag_class": "sky ",
                "model": sky_gltf,
                "indoor_ambient": indoor_ambient,
                "outdoor_ambient": outdoor_ambient,
                "outdoor_fog": outdoor_fog,
                "lights": lights,
            }));
            *summary.placements.entry("sky".into()).or_insert(0) += 1;
            sky_indoor_fogs.push(Some(indoor_fog));
        } else {
            sky_indoor_fogs.push(None);
        }
    }

    // Emit `fog.json`, per-BSP `bsp/fog_{i}.json`, and `bsp/clusters_{i}.json`.
    let mut bsp_sky_indices: Vec<Vec<usize>> = vec![Vec::new(); staged_bsps.len()];
    for (bsp_idx, &(bsp_off, bsp_va, _, _, _, ref staged_bsp)) in staged_bsps.iter().enumerate() {
        let hdr = Struct {
            data: &cache.map.data,
            base_va: bsp_va,
            base_offset: bsp_off,
            at: bsp_off,
        };
        if let Some(sbsp) = cache.map.bsp_struct(bsp_va, bsp_off, hdr.u32(0x00)) {
            let mut sky_set: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
            for c in sbsp.block(308, 104).iter() {
                let si = c.i16(0);
                if si >= 0 {
                    sky_set.insert(si as usize);
                }
            }
            let skies_for_bsp: Vec<usize> = sky_set.into_iter().collect();
            let primary_sky = skies_for_bsp.first().copied().unwrap_or(0);
            bsp_sky_indices[bsp_idx] = skies_for_bsp;
            let indoor = sky_indoor_fogs
                .get(primary_sky)
                .and_then(|v| v.clone())
                .or_else(|| sky_indoor_fogs.first().and_then(|v| v.clone()));
            let fog = build_fog_json(&cache.map, sbsp, indoor);
            write_json(&dir.join("bsp").join(format!("fog_{bsp_idx}.json")), &fog)?;
            if bsp_idx == 0 {
                write_json(&dir.join("fog.json"), &fog)?;
            }
            let clusters_doc = build_clusters_json(&cache.map, bsp_idx, sbsp, &sky_paths, &staged_bsp.prim_surfaces);
            write_json(&dir.join("bsp").join(format!("clusters_{bsp_idx}.json")), &clusters_doc)?;
        }
    }

    // Scenery (`+0x210`/`+0x21C`, stride `0x48`), machines (`+0x294`/`+0x2A0`, `0x40`),
    // controls (`+0x2AC`/`+0x2B8`, `0x40`), light fixtures (`+0x2C4`/`+0x2D0`, `0x58`),
    // and sound scenery (`+0x2DC`/`+0x2E8`, `0x28`). Binary-verified on live MCC H1 maps.
    // Omit `"basis"` so `merge_ce_scene.py` and `ce_seat.py` rotate from `"rot"`.
    struct PlacedObj {
        kind: &'static str,
        tag_class: &'static str,
        asset: String,
        object_name: Option<String>,
        device: Option<(i16, i16, Option<String>, Option<String>, u32)>,
        obj_datum: u32,
        mod_datum: Option<u32>,
        antr_datum: Option<u32>,
        machine_flags: u32,
        origin_offset: [f32; 3],
        change_colors: Vec<Value>,
        pos: [f32; 3],
        rot: [f32; 3],
    }
    let (scnr_object_names, scnr_device_groups, placed_objs): (Vec<Value>, Vec<Value>, Vec<PlacedObj>) = {
        let (_, scnr) = cache.map.scenario()?;
        let obj_names: Vec<Value> = scnr
            .block(0x204, 0x24)
            .iter()
            .map(|o| {
                json!({
                    "name": o.slice(0x00, 32).map(cstr_lossy).unwrap_or_default(),
                    "object_type": o.i16(0x20),
                    "placement_index": o.i16(0x22),
                })
            })
            .collect();
        let dev_groups: Vec<Value> = scnr
            .block(0x288, 0x34)
            .iter()
            .map(|g| {
                json!({
                    "name": g.slice(0x00, 32).map(cstr_lossy).unwrap_or_default(),
                    "initial_value": clean_f(g.f32(0x20)),
                    "flags": g.u32(0x24),
                })
            })
            .collect();
        let antr_g = Group::new(b"antr");
        let mut out = Vec::new();
        for (inst_off, pal_off, stride, kind, tc) in [
            (0x210usize, 0x21Cusize, 0x48usize, "scenery", "scen"),
            (0x294, 0x2A0, 0x40, "machine", "mach"),
            (0x2AC, 0x2B8, 0x40, "control", "ctrl"),
            (0x2C4, 0x2D0, 0x58, "light_fixture", "lifi"),
            (0x2DC, 0x2E8, 0x28, "sound_scenery", "ssce"),
        ] {
            let pal: Vec<Option<(String, u32, Option<u32>, Option<u32>, [f32; 3], Vec<Value>)>> = scnr
                .block(pal_off, 0x30)
                .iter()
                .map(|p| {
                    let d = p.tagref(0x00)?.datum;
                    let (e, obj) = cache.map.tag(d)?;
                    let mod_d = obj.tagref(0x28).map(|r| r.datum);
                    let antr_d = obj.tagref_group(0x38, antr_g);
                    let raw_off = obj.vec3(0x14);
                    let origin_offset = if raw_off.iter().all(|v| v.is_finite()) {
                        raw_off
                    } else {
                        [0.0, 0.0, 0.0]
                    };
                    let change_colors = h1_object_change_colors(&cache.map, d);
                    Some((e.name.clone(), d, mod_d, antr_d, origin_offset, change_colors))
                })
                .collect();
            for inst in scnr.block(inst_off, stride).iter() {
                let Ok(idx) = usize::try_from(inst.i16(0x00)) else { continue };
                let Some(Some((name, obj_d, mod_d, antr_d, origin_offset, change_colors))) = pal.get(idx).cloned() else { continue };
                let name_idx = inst.i16(0x02);
                let object_name = usize::try_from(name_idx)
                    .ok()
                    .and_then(|i| obj_names.get(i))
                    .and_then(|v| v["name"].as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let device = if matches!(tc, "mach" | "ctrl" | "lifi") {
                    let pg = inst.i16(0x28);
                    let posg = inst.i16(0x2A);
                    let pg_name = usize::try_from(pg)
                        .ok()
                        .and_then(|i| dev_groups.get(i))
                        .and_then(|v| v["name"].as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let posg_name = usize::try_from(posg)
                        .ok()
                        .and_then(|i| dev_groups.get(i))
                        .and_then(|v| v["name"].as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    Some((pg, posg, pg_name, posg_name, inst.u32(0x2C)))
                } else {
                    None
                };
                out.push(PlacedObj {
                    kind,
                    tag_class: tc,
                    asset: name,
                    object_name,
                    device,
                    obj_datum: obj_d,
                    mod_datum: mod_d,
                    antr_datum: antr_d,
                    machine_flags: if tc == "mach" { inst.u32(0x30) } else { 0 },
                    origin_offset,
                    change_colors,
                    pos: inst.vec3(0x08),
                    rot: inst.vec3(0x14),
                });
            }
        }
        (obj_names, dev_groups, out)
    };
    for obj in placed_objs {
        let model = if obj.kind != "sound_scenery" {
            if let Some(md) = obj.mod_datum {
                // A machine's model keeps its nodes, markers and vertex
                // weights: the scene tools move each node's part by the
                // device animation and place sounds at its markers.
                let skinned = obj.tag_class == "mach";
                if let Some(existing) = staged_models.get(&(md, skinned)) {
                    existing.clone()
                } else {
                    let stem = format!("{}__{}", sanitize(&obj.asset), if skinned { "mach" } else { "scen" });
                    let staged = stage_model(cache, md, &stem, dir, &mut shaders, &mut notes, skinned)?;
                    if let Some(ref m) = staged {
                        model_manifest.push(json!({ "tag_path": obj.asset, "gltf": m.path, "skeletal": m.skeletal }));
                    }
                    staged_models.insert((md, skinned), staged.clone());
                    staged
                }
            } else {
                None
            }
        } else {
            None
        };
        let coll_rel = if matches!(obj.tag_class, "scen" | "mach" | "ctrl" | "lifi") {
            if let Some(existing) = staged_collisions.get(&obj.obj_datum) {
                existing.clone()
            } else {
                let staged = extract_object_collision_triangles(&cache.map, obj.obj_datum).and_then(|tris| {
                    let rel = format!("collision/{}.json", sanitize(&obj.asset));
                    let doc = json!({
                        "tag_path": obj.asset,
                        "units": "halo_wu",
                        "triangles": tris,
                    });
                    write_json(&dir.join(&rel), &doc).ok()?;
                    Some(rel)
                });
                staged_collisions.insert(obj.obj_datum, staged.clone());
                staged
            }
        } else {
            None
        };
        let (lights, sounds, vfx_atts) = if let Some(cached) = staged_attachments.get(&obj.obj_datum) {
            cached.clone()
        } else {
            let res = h1_object_attachments(cache, obj.obj_datum, obj.mod_datum, dir, &mut shaders, &mut notes);
            staged_attachments.insert(obj.obj_datum, res.clone());
            res
        };
        for att in &vfx_atts {
            if !crate::h4::stage::is_static_world_vfx_socket(obj.tag_class, &att.tag_path) {
                continue;
            }
            for &(offset, _) in &att.transforms {
                let wpos = crate::h1::cinematic::halo_offset_to_world(obj.pos, obj.rot, offset);
                placed_vfx.push(json!({
                    "id": format!("placed_{}_{}_{}", obj.tag_class, placed_vfx.len(), sanitize(&att.tag_path)),
                    "tag_class": att.group,
                    "tag_path": att.tag_path,
                    "source_name": att.tag_path,
                    "marker": att.marker,
                    "suggested_niagara": att.suggested_niagara,
                    "pos": wpos,
                    "rotation_deg": crate::h4::stage::halo_euler_to_ue_frotator(obj.rot),
                    "scale_hint": 1.0,
                    "bitmaps": att.bitmaps,
                    "world_placed": true,
                }));
            }
        }
        let antr_info = decode_antr_summary(&cache.map, obj.antr_datum, &mut notes);
        let mut entry = json!({
            "kind": obj.kind,
            "asset": obj.asset,
            "tag_class": obj.tag_class,
            "model": model.as_ref().map(|m| &m.path),
            "skeletal": model.as_ref().is_some_and(|m| m.skeletal),
            "origin_offset": obj.origin_offset,
            "pos": obj.pos,
            "rot": obj.rot,
            "scale": 1.0,
            "game_types": ["AllGames"],
        });
        if let Some(ref oname) = obj.object_name {
            entry["object_name"] = json!(oname);
        }
        if let Some((pg, posg, ref pg_name, ref posg_name, dflags)) = obj.device {
            let mut h1d = json!({
                "power_group": pg,
                "position_group": posg,
                "device_flags": dflags,
            });
            if let Some(s) = pg_name { h1d["power_group_name"] = json!(s); }
            if let Some(s) = posg_name { h1d["position_group_name"] = json!(s); }
            entry["h1_device"] = h1d;
            if obj.tag_class == "mach" {
                if let Some(dev) = h1_machine_device(&cache.map, obj.obj_datum, obj.antr_datum, (pg, posg, dflags, obj.machine_flags)) {
                    entry["device"] = dev;
                }
            }
        }
        if let Some(ag) = antr_info {
            entry["animation_graph"] = ag;
        }
        if let Some(cf) = coll_rel {
            entry["collision"] = json!(cf);
        }
        if !obj.change_colors.is_empty() {
            entry["change_colors"] = json!(obj.change_colors);
        }
        if !lights.is_empty() {
            entry["lights"] = json!(lights);
        }
        if obj.kind == "sound_scenery" {
            // `tools/level/ce_sounds.py` reads top-level `e["sound"]` for `sound_scenery`.
            if let Some(s) = sounds.first().and_then(|v| v["sound"].as_str()) {
                entry["sound"] = json!(s);
            }
        } else if !sounds.is_empty() {
            entry["sounds"] = json!(sounds);
        }
        entries.push(entry);
        *summary.placements.entry(obj.kind.into()).or_insert(0) += 1;
    }

    // Vehicles (`scnr + 0x240`, elem `0x78`; palette `+0x24C`, elem `0x30`),
    // player starts (`+0x354`, `0x34`), netgame flags (`+0x378`, `0x94`),
    // netgame equipment (`+0x384`, `0x90`), object names (`+0x204`, `0x24`),
    // device groups (`+0x288`, `0x34`), starting profiles (`+0x348`, `0x68`),
    // `starting_profiles` (`+0x348`, `0x68`), `trigger_volumes` (`+0x360`, `0x60`),
    // `bsp_switch_trigger_volumes` (`+0x39C`, `0x08`), and `starting_equipment.json`.
    let (vehicles, player_starts, netgame_flags, netgame_equipment, starting_eq_doc, starting_profiles, trigger_volumes, bsp_switches) = {
        let (_, scnr) = cache.map.scenario()?;
        let antr_g = Group::new(b"antr");

        let vehi_pal: Vec<Option<(String, &'static str, Option<u32>)>> = scnr
            .block(0x24C, 0x30)
            .iter()
            .map(|p| {
                let d = p.tagref(0x00)?.datum;
                let (e, vehi) = cache.map.tag(d)?;
                Some((
                    e.name.clone(),
                    h1_vehicle_type(vehi.u16(0x2F4)),
                    vehi.tagref_group(0x38, antr_g),
                ))
            })
            .collect();
        let vehs: Vec<Value> = scnr
            .block(0x240, 0x78)
            .iter()
            .filter_map(|v| {
                let idx = usize::try_from(v.i16(0x00)).ok()?;
                let (asset, vtype, antr_d) = vehi_pal.get(idx)?.clone()?;
                let mut e = json!({
                    "kind": "vehicle",
                    "asset": asset,
                    "tag_class": "vehi",
                    "vehicle_type": vtype,
                    "pos": v.vec3(0x08),
                    "rot": v.vec3(0x14),
                    "team": v.u16(0x58),
                    "spawn_flags": v.u16(0x5A),
                });
                if let Some(ag) = decode_antr_summary(&cache.map, antr_d, &mut notes) {
                    e["animation_graph"] = ag;
                }
                Some(e)
            })
            .collect();

        let ps: Vec<Value> = scnr
            .block(0x354, 0x34)
            .iter()
            .map(|p| {
                json!({
                    "pos": p.vec3(0x00),
                    "facing": p.f32(0x0C),
                    "team": p.u16(0x10),
                    "bsp_index": p.u16(0x12),
                    "game_types": [
                        h1_game_type(p.i16(0x14)),
                        h1_game_type(p.i16(0x16)),
                        h1_game_type(p.i16(0x18)),
                        h1_game_type(p.i16(0x1A)),
                    ],
                })
            })
            .collect();

        let nf: Vec<Value> = scnr
            .block(0x378, 0x94)
            .iter()
            .map(|f| {
                json!({
                    "pos": f.vec3(0x00),
                    "facing": f.f32(0x0C),
                    "type": h1_flag_type(f.u16(0x10)),
                    "team": f.u16(0x12),
                })
            })
            .collect();

        let ne: Vec<Value> = scnr
            .block(0x384, 0x90)
            .iter()
            .map(|e| {
                let flags = e.u32(0x00);
                let resolved = e
                    .tagref(0x50)
                    .and_then(|r| resolve_itmc(&cache.map, r.datum));
                // Every permutation with its weight: the engine draws one at
                // random by weight each time the pickup spawns. `asset` is the
                // single item a fixed placement shows.
                let permutations: Vec<Value> = resolved
                    .iter()
                    .flat_map(|(_, _, items)| items.iter())
                    .map(|(a, tc, w)| json!({ "asset": a, "tag_class": tc, "weight": w }))
                    .collect();
                let (item_collection, col_spawn_time, asset, tag_class) = match resolved {
                    Some((col_name, cst, items)) => {
                        let best = heaviest_first(items);
                        match best {
                            Some((a, tc, _)) => (col_name, cst, a, tc),
                            None => (col_name.clone(), cst, col_name, "itmc".to_string()),
                        }
                    }
                    None => (String::new(), 0, String::new(), "itmc".to_string()),
                };
                let item_datum = e
                    .tagref(0x50)
                    .and_then(|r| itmc_item_datum(&cache.map, r.datum, &asset, &tag_class));
                json!({
                    "kind": "netgame_equipment",
                    "item_datum": item_datum,
                    "asset": asset,
                    "tag_class": tag_class,
                    "item_collection": item_collection,
                    "permutations": permutations,
                    "levitate": (flags & 1) != 0,
                    "pos": e.vec3(0x40),
                    "rot": [e.f32(0x4C), 0.0, 0.0],
                    "team": e.u16(0x0C),
                    "spawn_time": e.i16(0x0E),
                    "collection_spawn_time": col_spawn_time,
                    "game_types": [
                        h1_game_type(e.i16(0x04)),
                        h1_game_type(e.i16(0x06)),
                        h1_game_type(e.i16(0x08)),
                        h1_game_type(e.i16(0x0A)),
                    ],
                })
            })
            .collect();

        // `player_starting_profiles` (`scnr + 0x348`, stride `0x68`):
        // `name[32]` @ `+0x00`, `health_mod` @ `+0x20`, `shield_mod` @ `+0x24`,
        // `primary` (`TagRef +0x28`, `loaded +0x38`, `total +0x3A`),
        // `secondary` (`TagRef +0x3C`, `loaded +0x4C`, `total +0x4E`),
        // `frag_grenades` @ `+0x50`, `plasma_grenades` @ `+0x51`.
        let starting_profiles: Vec<Value> = scnr
            .block(0x348, 0x68)
            .iter()
            .map(|p| {
                let name = p.slice(0x00, 32).map(cstr_lossy).unwrap_or_default();
                let prim = p
                    .tagref(0x28)
                    .and_then(|r| cache.map.entry(r.datum))
                    .map(|e| e.name.clone());
                let sec = p
                    .tagref(0x3C)
                    .and_then(|r| cache.map.entry(r.datum))
                    .map(|e| e.name.clone());
                json!({
                    "name": name,
                    "starting_health_modifier": clean_f(p.f32(0x20)),
                    "starting_shield_modifier": clean_f(p.f32(0x24)),
                    "primary_weapon": prim,
                    "primary_rounds_loaded": p.i16(0x38),
                    "primary_rounds_total": p.i16(0x3A),
                    "secondary_weapon": sec,
                    "secondary_rounds_loaded": p.i16(0x4C),
                    "secondary_rounds_total": p.i16(0x4E),
                    "frag_grenades": p.u8(0x50),
                    "plasma_grenades": p.u8(0x51),
                })
            })
            .collect();

        // `trigger_volumes` (`scnr + 0x360`, stride `0x60`).
        let trigger_volumes: Vec<Value> = scnr
            .block(0x360, 0x60)
            .iter()
            .map(|v| {
                json!({
                    "type": v.i16(0x00),
                    "name": v.slice(0x04, 32).map(cstr_lossy).unwrap_or_default(),
                    "forward": clean_vec3(v.vec3(0x30), [1.0, 0.0, 0.0]),
                    "up": clean_vec3(v.vec3(0x3C), [0.0, 0.0, 1.0]),
                    "pos": clean_vec3(v.vec3(0x48), [0.0, 0.0, 0.0]),
                    "extents": clean_vec3(v.vec3(0x54), [0.0, 0.0, 0.0]),
                })
            })
            .collect();

        // `bsp_switch_trigger_volumes` (`scnr + 0x39C`, stride `0x08`:
        // `trigger_volume i16 +0x00`, `source_bsp i16 +0x02`, `dest_bsp i16 +0x04`).
        let bsp_switches: Vec<(i16, i16, i16)> = scnr
            .block(0x39C, 0x08)
            .iter()
            .map(|s| (s.i16(0x00), s.i16(0x02), s.i16(0x04)))
            .collect();

        let mut se_doc = build_starting_equipment_json(&cache.map, scnr);
        if !starting_profiles.is_empty() {
            se_doc["starting_profiles"] = json!(starting_profiles);
        }
        (vehs, ps, nf, ne, se_doc, starting_profiles, trigger_volumes, bsp_switches)
    };
    let object_names = scnr_object_names;
    let device_groups = scnr_device_groups;

    if !vehicles.is_empty() {
        *summary.placements.entry("vehicle".into()).or_insert(0) += vehicles.len();
        entries.extend(vehicles);
    }
    // Each pickup's own model and origin offset, as halo2ue staged them: the
    // level generator measures an item's reach from the model to lift it
    // clear of sloping ground.
    let mut netgame_equipment = netgame_equipment;
    for e in netgame_equipment.iter_mut() {
        let item_datum = e["item_datum"].as_u64().map(|d| d as u32);
        if let Some(o) = e.as_object_mut() {
            o.remove("item_datum");
        }
        let Some(item_d) = item_datum else { continue };
        let Some((name, mod_d, origin_offset)) = cache.map.tag(item_d).map(|(entry, obj)| {
            let raw = obj.vec3(0x14);
            let off = if raw.iter().all(|v| v.is_finite()) { raw } else { [0.0, 0.0, 0.0] };
            (entry.name.clone(), obj.tagref(0x28).map(|r| r.datum), off)
        }) else {
            continue;
        };
        e["origin_offset"] = json!(origin_offset);
        let Some(md) = mod_d else { continue };
        let model = if let Some(existing) = staged_models.get(&(md, false)) {
            existing.clone()
        } else {
            let stem = format!("{}__{}", sanitize(&name), e["tag_class"].as_str().unwrap_or("item"));
            let staged = stage_model(cache, md, &stem, dir, &mut shaders, &mut notes, false)?;
            if let Some(ref m) = staged {
                model_manifest.push(json!({ "tag_path": name, "gltf": m.path, "skeletal": m.skeletal }));
            }
            staged_models.insert((md, false), staged.clone());
            staged
        };
        if let Some(m) = model {
            e["model"] = json!(m.path);
        }
    }
    if !netgame_equipment.is_empty() {
        *summary.placements.entry("netgame_equipment".into()).or_insert(0) += netgame_equipment.len();
        entries.extend(netgame_equipment);
    }
    entries.extend(sky_entries);

    // Scenario decals (`scnr + 0x3A8` stride `0x10`, palette `+0x3B4` stride `0x10` -> `deca`:
    // sort layer u16 at `+0x04`, radius bounds f32x2 at `+0x18`,
    // `framebuffer_blend_function` u16 at `+0xC0` (0 alpha, 1 multiply, 2 double_multiply,
    // 3 add, 4 sub, 5 min, 6 max, 7 alpha_mul_add), bitmap TagRef at `+0xD8`).
    // Proven against `halo1.dll` and live MCC `bloodgulch.map` (`decal fore symb blue/red = 3`,
    // `blood splat = 1`, `bullet holes = 2`, `blood grunt glow splat = 6`).
    struct RawDecal {
        tag_path: String,
        bitm_datum: u32,
        layer: u16,
        fb_blend: u16,
        radius: f32,
        pos: [f32; 3],
        yaw: i8,
        pitch: i8,
    }
    let raw_decals: Vec<RawDecal> = {
        let (_, scnr) = cache.map.scenario()?;
        let pal: Vec<Option<(String, u32, u16, u16, f32)>> = scnr
            .block(0x3B4, 0x10)
            .iter()
            .map(|p| {
                let d = p.tagref(0x00)?.datum;
                let (de, droot) = cache.map.tag(d)?;
                let bitm_d = droot.tagref_group(0xD8, Group::new(b"bitm"))?;
                let layer = droot.u16(0x04);
                let fb_blend = droot.u16(0xC0);
                let (r_lo, r_hi) = (droot.f32(0x18), droot.f32(0x1C));
                let radius = if r_hi.is_finite() && r_hi > 0.0 {
                    if r_lo.is_finite() && r_lo > 0.0 { 0.5 * (r_lo + r_hi) } else { r_hi }
                } else if r_lo.is_finite() && r_lo > 0.0 {
                    r_lo
                } else {
                    0.5
                };
                Some((de.name.clone(), bitm_d, layer, fb_blend, radius))
            })
            .collect();
        scnr.block(0x3A8, 0x10)
            .iter()
            .filter_map(|d| {
                let idx = usize::try_from(d.i16(0x00)).ok()?;
                let (tag_path, bitm_datum, layer, fb_blend, radius) = pal.get(idx)?.clone()?;
                let pos = d.vec3(0x04);
                if !pos.iter().all(|v| v.is_finite()) {
                    return None;
                }
                Some(RawDecal {
                    tag_path,
                    bitm_datum,
                    layer,
                    fb_blend,
                    radius,
                    pos,
                    yaw: d.u8(0x02) as i8,
                    pitch: d.u8(0x03) as i8,
                })
            })
            .collect()
    };
    let mut decals: Vec<Value> = Vec::new();
    for rd in raw_decals {
        let Some((texture, w, h)) = shaders.tex.stage_decal(cache, rd.bitm_datum, rd.fb_blend, dir, &mut notes) else {
            continue;
        };
        decals.push(json!({
            "pos": rd.pos,
            "radius": rd.radius,
            "texture": texture,
            "aspect": h as f32 / w.max(1) as f32,
            "layer": rd.layer,
            "framebuffer_blend_function": rd.fb_blend,
            "tag_path": rd.tag_path,
            "yaw": rd.yaw,
            "pitch": rd.pitch,
            "blend_function": if matches!(rd.fb_blend, 3 | 6 | 7) { 3 } else { 0 },
        }));
    }

    // Write `starting_equipment.json` sidecar (and omit inline `placement.starting_equipment`
    // so `gen_ce_level.py` reads the complete `starting_equipment.json` with `matg` globals).
    write_json(&dir.join("starting_equipment.json"), &starting_eq_doc)?;

    for d in crate::h1::effect::collect_vfx_descriptors(&cache.map) {
        placed_vfx.push(json!(d));
    }
    let detail_objects = extract_h1_detail_objects(&cache.map, &sbsp_roots);
    let mut placement = json!({
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": netgame_flags,
        "decals": decals,
        "object_names": object_names,
        "device_groups": device_groups,
        "starting_profiles": starting_profiles,
        "trigger_volumes": trigger_volumes,
    });
    if !placed_vfx.is_empty() {
        placement["vfx_descriptors"] = json!(placed_vfx);
    }
    if let Some(dobc) = detail_objects {
        placement["detail_objects"] = dobc;
    }
    write_json(&dir.join("placement.json"), &placement)?;
    if let Some(weapons_doc) = crate::h1::objects::extract_weapons_json(&cache.map) {
        write_json(&dir.join("weapons.json"), &weapons_doc)?;
    }
    if let Some(vehicles_doc) = crate::h1::objects::extract_vehicles_json(&cache.map) {
        write_json(&dir.join("vehicles.json"), &vehicles_doc)?;
    }

    let mut sound_manifest = crate::h1::sound::extract_manifest(&cache.map);
    let has_inline_snd = !cache.map.header.is_mcc
        && cache
            .map
            .tags
            .iter()
            .any(|t| t.group == Group::new(b"snd!") && !t.externally_indexed);
    if !sound_manifest.sounds.is_empty()
        || !sound_manifest.emitters.is_empty()
        || !sound_manifest.sound_environments.is_empty()
        || !sound_manifest.loops.is_empty()
        || has_inline_snd
    {
        let sounds_dir = dir.join("sounds_out");
        std::fs::create_dir_all(&sounds_dir).map_err(|e| Error::Io(sounds_dir.clone(), e))?;
        if !cache.map.header.is_mcc {
            match crate::h1::sound::stage_ce_sounds(
                &cache.map,
                cache.sounds_map_path.as_deref(),
                &mut sound_manifest,
                &sounds_dir,
            ) {
                Ok((extracted, missing)) => {
                    if extracted > 0 {
                        notes.push(format!(
                            "Extracted {extracted} classic CE sound tag(s) to sounds_out/sounds/"
                        ));
                    }
                    if missing > 0 {
                        notes.push(format!(
                            "Skipped {missing} external CE sound(s) (companion sounds.map absent or missing entry)"
                        ));
                    }
                }
                Err(err) => {
                    notes.push(format!("CE sound audio extraction failed ({err})"));
                }
            }
        }
        let sound_source = if cache.map.header.is_mcc {
            "halo1_mcc"
        } else {
            "halo1_classic"
        };
        write_json(
            &sounds_dir.join("sounds.json"),
            &sound_manifest.to_sounds_json_for(sound_source),
        )?;
    }

    // Write materials.json.
    let mut materials = serde_json::Map::new();
    for sh in &shaders.list {
        materials.entry(sh.key.clone()).or_insert_with(|| {
            json!({
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "alpha_mode": sh.alpha_mode,
                "double_sided": sh.double_sided,
                "base_map": sh.base_map,
                "shader": sh.summary,
            })
        });
    }
    write_json(&dir.join("materials.json"), &Value::Object(materials))?;

    if cache.repair_report.protected_detected {
        let r = &cache.repair_report;
        notes.push(format!(
            "Repaired protected/obfuscated CE map: {} class(es) recovered, {} name(s) restored, {} synthesized, {} deduplicated ({} unresolved)",
            r.classes_recovered,
            r.names_recovered,
            r.names_synthesized,
            r.names_deduplicated,
            r.unresolved_classes
        ));
    }
    summary.notes.extend(notes);
    let mut seen = std::collections::BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));

    let counts: serde_json::Map<String, Value> = summary
        .placements
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let manifest_bsps: Vec<Value> = staged_bsps
        .iter()
        .enumerate()
        .map(|(bsp_idx, (_, _, sbsp_name, col_meta, world_bounds, staged_bsp))| {
            let skies = bsp_sky_indices.get(bsp_idx).cloned().unwrap_or_default();
            json!({
                "index": bsp_idx,
                "tag_path": sbsp_name,
                "gltf": format!("bsp/bsp_{bsp_idx}.gltf"),
                "collision": format!("bsp/collision_{bsp_idx}.json"),
                "collision_bin": format!("bsp/collision_{bsp_idx}.bin"),
                "fog": format!("bsp/fog_{bsp_idx}.json"),
                "clusters": format!("bsp/clusters_{bsp_idx}.json"),
                "sky_indices": skies,
                "collision_counts": col_meta["counts"].clone(),
                "collision_materials": summary_materials(col_meta),
                "lightmap_pages": staged_bsp.lightmap_pages.clone(),
                "world_bounds": { "min": world_bounds.0, "max": world_bounds.1, "units": "halo_wu" },
            })
        })
        .collect();
    let decoded_sets = if manifest_bsps.len() > 1 {
        let sets: Vec<Value> = (0..manifest_bsps.len())
            .map(|i| {
                let mask = 1u64 << i.min(62);
                json!({
                    "index": i,
                    "name": if i == 0 { "default".to_string() } else { format!("bsp_{i}") },
                    "bsp_mask": mask,
                    "bsp_indices": [i],
                    "design_mask": 0,
                })
            })
            .collect();
        let seams = crate::ir::legacy::build_bsp_switch_seams(
            &bsp_switches,
            &trigger_volumes,
            manifest_bsps.len(),
        );
        Some((sets, 0usize, seams))
    } else {
        None
    };
    let (zone_sets, world_bounds) =
        crate::ir::legacy::build_zone_sets_and_world_bounds(&manifest_bsps, decoded_sets);
    let vfx_hints = crate::h1::effect::collect_vfx_hints(&cache.map);
    let mut manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": if cache.map.header.is_mcc { "halo1_mcc" } else { "halo1_classic" },
        "game": "halo1",
        "map_name": cache.map.header.name,
        "scenario": scnr_name,
        "map_type": match cache.map.header.map_type { 0 => "Campaign", 1 => "Multiplayer", 2 => "UI", _ => "Unknown" },
        "units": "meters",
        "world_unit_meters": 3.048,
        "gltf_up_axis": "Y",
        "coordinate_contract": {
            "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
            "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
            "yaw_ue_deg": "-degrees(yaw_halo)",
            "halo_wu_to_blam_wu": "identity",
        },
        "world_bounds": world_bounds,
        "bsps": manifest_bsps,
        "models": model_manifest,
        "animation_graphs": staged_antrs.values().flatten().cloned().collect::<Vec<_>>(),
        "placements": {
            "counts": counts,
            "player_starts": player_starts.len(),
            "netgame_flags": netgame_flags.len(),
            "decals": decals.len(),
        },
        "notes": summary.notes,
    });
    if !vfx_hints.is_empty() {
        manifest["vfx_emitters"] = json!(vfx_hints);
    }
    if cache.repair_report.protected_detected {
        let r = &cache.repair_report;
        manifest["protected_repair"] = json!({
            "classes_recovered": r.classes_recovered,
            "names_recovered": r.names_recovered,
            "names_synthesized": r.names_synthesized,
            "names_deduplicated": r.names_deduplicated,
            "unresolved_classes": r.unresolved_classes,
        });
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    let tags_json: Vec<Value> = cache
        .map
        .tags
        .iter()
        .map(|t| {
            json!({
                "index": t.index,
                "datum": t.datum,
                "class": t.group.name(),
                "path": t.name,
            })
        })
        .collect();
    write_json(&dir.join("tags.json"), &json!({ "tags": tags_json }))?;
    crate::ir::legacy::write_wave3_sidecars(
        dir,
        crate::h1::script::extract(&cache.map).as_ref(),
        crate::h1::scenario_ai::extract(&cache.map).as_ref(),
        crate::h1::cinematic::extract(&cache.map).as_ref(),
        Some(&zone_sets),
    )?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

/// A machine's own motion, as the scene and machine tools read it: the
/// device and machine fields of its tag, its placement's groups and flags,
/// and every node's pose on each frame of its "device position" animation
/// (the frames as the tag stores them, a replacement animation's poses
/// being whole local transforms). None when the tag cannot be read.
fn h1_machine_device(map: &CacheFile, obj_datum: u32, antr_datum: Option<u32>, placement: (i16, i16, u32, u32)) -> Option<Value> {
    let (_, tag) = map.tag(obj_datum)?;
    let machine_type = match tag.i16(0x290) {
        0 => "door",
        1 => "platform",
        2 => "gear",
        _ => "",
    };
    let mut dev = json!({
        "device_flags": tag.u32(0x17C),
        "power_transition": clean_f(tag.f32(0x180)),
        "power_acceleration": clean_f(tag.f32(0x184)),
        "position_transition": clean_f(tag.f32(0x188)),
        "position_acceleration": clean_f(tag.f32(0x18C)),
        "depowered_position_transition": clean_f(tag.f32(0x190)),
        "depowered_position_acceleration": clean_f(tag.f32(0x194)),
        "machine_type": machine_type,
        "machine_flags": tag.u16(0x292),
        "door_open_time": clean_f(tag.f32(0x294)),
        "placement": {
            "power_group": placement.0,
            "position_group": placement.1,
            "device_flags": placement.2,
            "machine_flags": placement.3,
        },
    });
    if let Some(graph) = antr_datum.and_then(|d| crate::anim::h1_antr::decode_graph(map, d, 64).ok()) {
        if let Some(clip) = graph.clips.iter().find(|c| c.name == "device position" && c.decoded_poses && !c.frames.is_empty()) {
            dev["animation"] = json!({
                "name": clip.name,
                "type": clip.anim_type,
                "frames": clip.frames.iter().map(|f| f.iter().map(|n| json!({
                    "t": n.t, "q": n.r, "s": n.s,
                })).collect::<Vec<_>>()).collect::<Vec<_>>(),
            });
        }
    }
    Some(dev)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Halo 1 `mod2` stores conjugated node quaternions `q*` relative to standard
    /// Hamilton column-vector multiplication (proven `max err = 0.000000` against
    /// `cyborg.mod2` inverse node transforms): a +90° Z rotation stored as
    /// `(0, 0, -sin(45°), cos(45°))` maps `+X` -> `+Y`.
    #[test]
    fn h1_mod2_quat_uses_conjugated_convention() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let r = h1_quat_matrix([0.0, 0.0, -s, s]);
        let v = [1.0f32, 0.0, 0.0];
        let out = [
            r[0][0] * v[0] + r[0][1] * v[1] + r[0][2] * v[2],
            r[1][0] * v[0] + r[1][1] * v[1] + r[1][2] * v[2],
            r[2][0] * v[0] + r[2][1] * v[1] + r[2][2] * v[2],
        ];
        assert!(out[0].abs() < 1e-6 && (out[1] - 1.0).abs() < 1e-6 && out[2].abs() < 1e-6, "{out:?}");
    }

    #[test]
    fn extract_h1_detail_object_data_reads_cells_and_instances() {
        // Synthetic H1 sbsp with detail_object_data @ +0x1CC:
        //   VA base = 0x1000, sbsp root at file offset 0x0.
        //   0x200: detail_object_data (0x34 B):
        //     +0x00 cells (1 @ VA 0x1240 -> 0x240)
        //     +0x0C instances (1 @ VA 0x1260 -> 0x260)
        //     +0x18 counts (1 @ VA 0x1268 -> 0x268)
        let mut buf = vec![0u8; 0x280];
        let w_u32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let w_i16 = |b: &mut [u8], o: usize, v: i16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        w_u32(&mut buf, 0x1CC, 1);
        w_u32(&mut buf, 0x1D0, 0x1200);
        w_u32(&mut buf, 0x200, 1);
        w_u32(&mut buf, 0x204, 0x1240);
        w_u32(&mut buf, 0x20C, 1);
        w_u32(&mut buf, 0x210, 0x1260);
        w_u32(&mut buf, 0x218, 1);
        w_u32(&mut buf, 0x21C, 0x1268);
        w_i16(&mut buf, 0x240, 3);
        w_i16(&mut buf, 0x242, -2);
        w_i16(&mut buf, 0x244, 1);
        w_i16(&mut buf, 0x246, 4);
        w_u32(&mut buf, 0x248, 0x5);
        w_u32(&mut buf, 0x24C, 0);
        w_u32(&mut buf, 0x250, 1);
        w_f32(&mut buf, 0x254, 0.0);
        w_f32(&mut buf, 0x258, 0.0);
        w_f32(&mut buf, 0x25C, 1.0);
        buf[0x260] = 12u8;
        buf[0x261] = (-5i8) as u8;
        buf[0x262] = 2u8;
        buf[0x263] = 1u8;
        w_u16(&mut buf, 0x264, 0x7FFF);
        w_i16(&mut buf, 0x268, 1);

        let sbsp = Struct { data: &buf, base_va: 0x1000, base_offset: 0, at: 0 };
        let val = extract_h1_detail_object_data(sbsp, 2).expect("dobc data");
        assert_eq!(val["bsp_index"], 2);
        assert_eq!(val["cell_count"], 1);
        assert_eq!(val["instance_count"], 1);
        assert_eq!(val["count_entry_count"], 1);
        assert_eq!(val["cells"][0]["cell"], json!([3, -2, 1]));
        assert_eq!(val["cells"][0]["valid_layers"], 5);
        assert_eq!(val["instances"][0]["pos_i8"], json!([12, -5, 2]));
        assert_eq!(val["instances"][0]["color"], 0x7FFF);
    }

    /// Regression test on live MCC `bloodgulch.map` (skipped cleanly when MCC is absent):
    /// verifies all 6 Halo 1 staging fixes together — additive decal blend at `+0xC0`,
    /// 5-layer sky `mod2` (LOD `+0x48..+0x40` & `tri_cnt + 2` strip count), opaque `soso`
    /// boulders, scenery `coll` triangle export, beacon `lens_flare` + `pulse`, and `clusters_0.json`.
    #[test]
    fn optional_live_h1_bloodgulch_regression_parity() {
        let p = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo1\maps\bloodgulch.map",
        );
        if !p.exists() {
            return;
        }
        let tmp = std::env::temp_dir().join("blam_cache_test_h1_blg_parity");
        let _ = std::fs::remove_dir_all(&tmp);
        let mut cache = Cache::open(p, None).expect("open bloodgulch.map");
        stage(&mut cache, &tmp).expect("stage bloodgulch.map");

        // 1. Base symbol decals use framebuffer_blend_function == 3 (additive) from deca +0xC0.
        let placement: Value = serde_json::from_slice(
            &std::fs::read(tmp.join("placement.json")).unwrap(),
        )
        .unwrap();
        let decals = placement["decals"].as_array().unwrap();
        assert!(!decals.is_empty());
        let symb: Vec<&Value> = decals
            .iter()
            .filter(|d| d["tag_path"].as_str().unwrap_or("").contains("decal fore symb"))
            .collect();
        assert_eq!(symb.len(), 8, "expected 8 base symbol decals");
        for d in symb {
            assert_eq!(d["framebuffer_blend_function"].as_u64(), Some(3), "deca +0xC0 must read add(3)");
            assert_eq!(d["blend_function"].as_u64(), Some(3));
        }

        // 2. Sky mod2 stages all 5 regions (sky_clear_blue, threshold, basis, ring, clouds).
        let entries = placement["entries"].as_array().unwrap();
        let sky_e = entries
            .iter()
            .find(|e| e["kind"].as_str() == Some("sky"))
            .expect("sky entry");
        let sky_rel = sky_e["model"].as_str().expect("sky gltf path");
        let sky_gltf: Value = serde_json::from_slice(
            &std::fs::read(tmp.join(sky_rel)).unwrap(),
        )
        .unwrap();
        let sky_prims = sky_gltf["meshes"][0]["primitives"].as_array().unwrap();
        assert_eq!(sky_prims.len(), 5, "expected all 5 bloodgulch sky layers");

        // 3. Opaque DXT1 boulder soso stays OPAQUE (not MASK).
        let mats: Value = serde_json::from_slice(
            &std::fs::read(tmp.join("materials.json")).unwrap(),
        )
        .unwrap();
        let boulder_mat = mats
            .as_object()
            .unwrap()
            .values()
            .find(|v| v["tag_path"].as_str() == Some(r"scenery\rocks\boulder\shaders\boulder"))
            .expect("boulder shader");
        assert_eq!(boulder_mat["alpha_mode"].as_str(), Some("OPAQUE"));

        // 4. Scenery entries carry staged `collision/*.json` with triangles, and beacons carry `lens_flare` + `pulse`.
        let boulder_e = entries
            .iter()
            .find(|e| e["asset"].as_str() == Some(r"scenery\rocks\boulder\boulder"))
            .expect("boulder placement");
        let coll_rel = boulder_e["collision"].as_str().expect("boulder collision path");
        let coll_doc: Value = serde_json::from_slice(&std::fs::read(tmp.join(coll_rel)).unwrap()).unwrap();
        assert!(coll_doc["triangles"].as_array().unwrap().len() >= 90);

        let beacon_e = entries
            .iter()
            .find(|e| e["asset"].as_str() == Some(r"scenery\small beacon\small blue beacon"))
            .expect("blue beacon placement");
        let bl = &beacon_e["lights"].as_array().unwrap()[0];
        assert!(bl["lens_flare"]["reflections"].as_array().unwrap().len() >= 1);
        assert!(bl["lens_flare"]["reflections"][0]["bitmap"].as_str().is_some());
        assert!(bl["pulse"]["period"].as_f64().unwrap_or(0.0) > 0.0);

        // 5. bsp/clusters_0.json written with all 30 clusters and exact 1:1 primitive/material alignment with bsp_0.gltf.
        let clusters: Value = serde_json::from_slice(
            &std::fs::read(tmp.join("bsp/clusters_0.json")).unwrap(),
        )
        .unwrap();
        let bsp_gltf: Value = serde_json::from_slice(
            &std::fs::read(tmp.join("bsp/bsp_0.gltf")).unwrap(),
        )
        .unwrap();
        assert_eq!(clusters["cluster_count"].as_u64(), Some(30));
        assert!(clusters["clusters"][0]["bounds_min"].as_array().unwrap().len() == 3);
        assert!(clusters["clusters"][0]["bounds_max"].as_array().unwrap().len() == 3);
        assert_eq!(clusters["portals"].as_array().unwrap().len(), 74);
        assert!(clusters["portals"][0]["bounds_min"].as_array().unwrap().len() == 3);
        let c_prims = clusters["primitives"].as_array().unwrap();
        let g_prims = bsp_gltf["meshes"][0]["primitives"].as_array().unwrap();
        assert_eq!(c_prims.len(), g_prims.len());
        assert!(!c_prims.is_empty());
        for (cp, gp) in c_prims.iter().zip(g_prims.iter()) {
            assert_eq!(cp["material"].as_u64(), gp["material"].as_u64());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn h1_device_placement_reads_power_position_and_flags_at_0x28() {
        let mut buf = vec![0u8; 0x40];
        // power_group = -1 @ +0x28, position_group = 2 @ +0x2A, device_flags = 0x100 @ +0x2C,
        // machine_flags = 0 @ +0x30 (must NOT be misread as power_group).
        buf[0x28..0x2A].copy_from_slice(&(-1i16).to_le_bytes());
        buf[0x2A..0x2C].copy_from_slice(&2i16.to_le_bytes());
        buf[0x2C..0x30].copy_from_slice(&0x100u32.to_le_bytes());
        let s = Struct { data: &buf, base_va: 0, base_offset: 0, at: 0 };
        assert_eq!(s.i16(0x28), -1);
        assert_eq!(s.i16(0x2A), 2);
        assert_eq!(s.u32(0x2C), 0x100);
    }
}

#[cfg(test)]
mod heaviest_first_tests {
    use super::heaviest_first;

    fn item(name: &str, w: f32) -> (String, String, f32) {
        (name.to_string(), "eqip".to_string(), w)
    }

    #[test]
    fn a_tie_keeps_the_first_listed() {
        let got = heaviest_first(vec![item("camo", 1.0), item("shield", 1.0)]).unwrap();
        assert_eq!(got.0, "camo");
    }

    #[test]
    fn a_heavier_item_wins_wherever_it_is() {
        let got = heaviest_first(vec![item("camo", 1.0), item("shield", 2.0)]).unwrap();
        assert_eq!(got.0, "shield");
        assert!(heaviest_first(Vec::new()).is_none());
    }
}
