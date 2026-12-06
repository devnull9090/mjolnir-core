//! Stage a Halo 1 (MCC or Classic PC/CE) `.map` cache file into the canonical
//! staging directory layout + `stage_ir.json`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Group, Struct};
use crate::h1::collision::{collision_meta_json, read_bsp_collision};
use crate::h1::geometry::{stage_bsp, stage_mod2};
use crate::h1::shader::ShaderTable;
use crate::h1::Cache;
use crate::h2::stage::{sanitize, summary_materials, write_json, Summary};
use crate::Error;

const GRENADE_CAP: i16 = 2;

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

/// Build `fog.json` matching `tools/level/ce_fog.py` (clusters at `+308` elem `104`,
/// fog planes at `+376` elem `32`, fog regions at `+388` elem `40`, fog palette at
/// `+400` elem `136`, and `fog ` tag density/distances/color).
fn build_fog_json(map: &CacheFile, sbsp: Struct<'_>, indoor_fog: Option<Value>) -> Value {
    let clusters = sbsp.block(308, 104);
    let mut sky_clusters = 0usize;
    let mut plane_uses: BTreeMap<usize, usize> = BTreeMap::new();
    for c in clusters.iter() {
        if c.i16(0) >= 0 {
            sky_clusters += 1;
        }
        let fog_idx = c.u16(2);
        if fog_idx != 0xFFFF && (fog_idx & 0x8000) != 0 {
            *plane_uses.entry((fog_idx & 0x7FFF) as usize).or_insert(0) += 1;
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

    let mut doc = json!({
        "sky_clusters": sky_clusters,
        "planes": planes,
    });
    if let Some(inf) = indoor_fog {
        doc["indoor_fog"] = inf;
    }
    doc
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
    if bsp_entries.len() > 1 {
        summary
            .notes
            .push(format!("{} structure BSPs; only BSP 0 is staged", bsp_entries.len()));
    }
    let (bsp_off, _bsp_sz, bsp_va, sbsp_name) = bsp_entries
        .into_iter()
        .next()
        .ok_or_else(|| Error::Format("Halo 1 scenario has no structure BSP".into()))?;

    // 1. Collision BSP (`ce_pc_v7` native with u32 array counts).
    let (col_meta, world_bounds, bsp_surfaces) = {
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
        let sbsp = cache
            .map
            .bsp_struct(bsp_va, bsp_off, root_va)
            .ok_or_else(|| Error::Format("Halo 1 sbsp root_va out of bounds".into()))?;
        let col = read_bsp_collision(&cache.map, sbsp)?;
        let bin_path = dir.join("bsp").join("collision_0.bin");
        std::fs::write(&bin_path, &col.bin).map_err(|e| Error::Io(bin_path, e))?;
        let meta = collision_meta_json(&sbsp_name, &col, cache.map.header.is_mcc);
        write_json(&dir.join("bsp").join("collision_0.json"), &meta)?;
        (meta, col.world_bounds, col.counts[5])
    };
    summary.bsp_surfaces = bsp_surfaces;

    // 2. Render BSP + lightmap pages.
    let mut shaders = ShaderTable::default();
    let mut notes = Vec::new();
    let lm_pages = stage_bsp(cache, bsp_off, bsp_va, dir, &mut shaders, &mut notes)?;

    // 3. Scenario placements: sky, fog, scenery, vehicles, player starts, netgame flags/equipment, starting equipment.
    let mut entries: Vec<Value> = Vec::new();
    let mut staged_models: BTreeMap<u32, Option<String>> = BTreeMap::new();
    let mut model_manifest: Vec<Value> = Vec::new();
    let mut indoor_fog_val: Option<Value> = None;

    let sky_datums: Vec<u32> = {
        let (_, scnr) = cache.map.scenario()?;
        scnr.block(0x30, 0x10)
            .iter()
            .filter_map(|s| s.tagref(0x00).map(|r| r.datum))
            .collect()
    };
    if let Some(&sky_datum) = sky_datums.first() {
        let sky_info = cache.map.tag(sky_datum).map(|(e, sky)| {
            let mod_datum = sky.tagref(0x00).map(|r| r.datum);
            let outdoor_ambient = json!({
                "color": sky.vec3(0x48),
                "power": sky.f32(0x54),
            });
            let outdoor_fog = json!({
                "color": sky.vec3(0x58),
                "max_density": sky.f32(0x6C),
                "start_distance": sky.f32(0x70),
                "opaque_distance": sky.f32(0x74),
                "fogs_sky": false,
            });
            let indoor_fog = json!({
                "color": sky.vec3(0x78),
                "max_density": sky.f32(0x8C),
                "start_distance": sky.f32(0x90),
                "opaque_distance": sky.f32(0x94),
            });
            let lights: Vec<Value> = sky
                .block(0xC4, 0x74)
                .iter()
                .map(|l| {
                    let flags = l.u32(0x4C);
                    json!({
                        "color": l.vec3(0x50),
                        "power": l.f32(0x5C),
                        "yaw": l.f32(0x68),
                        "pitch": l.f32(0x6C),
                        "diameter": l.f32(0x70),
                        "affects_exteriors": (flags & 1) != 0,
                        "affects_interiors": (flags & 2) != 0,
                    })
                })
                .collect();
            (e.name.clone(), mod_datum, outdoor_ambient, outdoor_fog, indoor_fog, lights)
        });
        if let Some((sky_name, mod_datum, outdoor_ambient, outdoor_fog, indoor_fog, lights)) = sky_info {
            let sky_gltf = if let Some(md) = mod_datum {
                let stem = format!("{}__sky", sanitize(&sky_name));
                let res = stage_mod2(cache, md, &stem, dir, &mut shaders, &mut notes)?;
                if let Some(ref rel) = res {
                    model_manifest.push(json!({ "tag_path": sky_name, "gltf": rel, "skeletal": false }));
                }
                res
            } else {
                None
            };
            entries.push(json!({
                "kind": "sky",
                "asset": sky_name,
                "tag_class": "sky ",
                "model": sky_gltf,
                "outdoor_ambient": outdoor_ambient,
                "outdoor_fog": outdoor_fog,
                "lights": lights,
            }));
            *summary.placements.entry("sky".into()).or_insert(0) += 1;
            indoor_fog_val = Some(indoor_fog);
        }
    }

    // Emit `fog.json` with real `ce_fog.py`-compatible planes and sky_clusters count.
    {
        let hdr = Struct {
            data: &cache.map.data,
            base_va: bsp_va,
            base_offset: bsp_off,
            at: bsp_off,
        };
        if let Some(sbsp) = cache.map.bsp_struct(bsp_va, bsp_off, hdr.u32(0x00)) {
            let fog = build_fog_json(&cache.map, sbsp, indoor_fog_val);
            write_json(&dir.join("fog.json"), &fog)?;
        }
    }

    // Scenery placements (`scnr + 0x210`, palette `+0x21C`). Omit `"basis"` so
    // `merge_ce_scene.py` and `ce_seat.py` rotate from `"rot"` identically to halo2ue.
    let scenery_items: Vec<(String, Option<u32>, [f32; 3], [f32; 3])> = {
        let (_, scnr) = cache.map.scenario()?;
        let pal: Vec<Option<(String, Option<u32>)>> = scnr
            .block(0x21C, 0x30)
            .iter()
            .map(|p| {
                let d = p.tagref(0x00)?.datum;
                let (e, obj) = cache.map.tag(d)?;
                let mod_d = obj.tagref(0x28).map(|r| r.datum);
                Some((e.name.clone(), mod_d))
            })
            .collect();
        scnr.block(0x210, 0x48)
            .iter()
            .filter_map(|inst| {
                let idx = usize::try_from(inst.i16(0x00)).ok()?;
                let (name, mod_d) = pal.get(idx)?.clone()?;
                Some((name, mod_d, inst.vec3(0x08), inst.vec3(0x14)))
            })
            .collect()
    };
    for (asset, mod_d, pos, rot) in scenery_items {
        let model_rel = if let Some(md) = mod_d {
            if let Some(existing) = staged_models.get(&md) {
                existing.clone()
            } else {
                let stem = format!("{}__scen", sanitize(&asset));
                let staged = stage_mod2(cache, md, &stem, dir, &mut shaders, &mut notes)?;
                if let Some(ref rel) = staged {
                    model_manifest.push(json!({ "tag_path": asset, "gltf": rel, "skeletal": false }));
                }
                staged_models.insert(md, staged.clone());
                staged
            }
        } else {
            None
        };
        entries.push(json!({
            "kind": "scenery",
            "asset": asset,
            "tag_class": "scen",
            "model": model_rel,
            "skeletal": false,
            "pos": pos,
            "rot": rot,
            "scale": 1.0,
            "game_types": ["AllGames"],
        }));
        *summary.placements.entry("scenery".into()).or_insert(0) += 1;
    }

    // Vehicles (`scnr + 0x240`, elem `0x78`; palette `+0x24C`, elem `0x30`),
    // player starts (`+0x354`, `0x34`), netgame flags (`+0x378`, `0x94`),
    // netgame equipment (`+0x384`, `0x90`), and `starting_equipment.json`.
    let (vehicles, player_starts, netgame_flags, netgame_equipment, starting_eq_doc) = {
        let (_, scnr) = cache.map.scenario()?;

        let vehi_pal: Vec<Option<(String, &'static str)>> = scnr
            .block(0x24C, 0x30)
            .iter()
            .map(|p| {
                let d = p.tagref(0x00)?.datum;
                let (e, vehi) = cache.map.tag(d)?;
                Some((e.name.clone(), h1_vehicle_type(vehi.u16(0x2F4))))
            })
            .collect();
        let vehs: Vec<Value> = scnr
            .block(0x240, 0x78)
            .iter()
            .filter_map(|v| {
                let idx = usize::try_from(v.i16(0x00)).ok()?;
                let (asset, vtype) = vehi_pal.get(idx)?.clone()?;
                Some(json!({
                    "kind": "vehicle",
                    "asset": asset,
                    "tag_class": "vehi",
                    "vehicle_type": vtype,
                    "pos": v.vec3(0x08),
                    "rot": v.vec3(0x14),
                    "team": v.u16(0x58),
                    "spawn_flags": v.u16(0x5A),
                }))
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
                let (item_collection, col_spawn_time, asset, tag_class) = match resolved {
                    Some((col_name, cst, items)) => {
                        let best = items
                            .into_iter()
                            .max_by(|a, b| a.2.total_cmp(&b.2));
                        match best {
                            Some((a, tc, _)) => (col_name, cst, a, tc),
                            None => (col_name.clone(), cst, col_name, "itmc".to_string()),
                        }
                    }
                    None => (String::new(), 0, String::new(), "itmc".to_string()),
                };
                json!({
                    "kind": "netgame_equipment",
                    "asset": asset,
                    "tag_class": tag_class,
                    "item_collection": item_collection,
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

        let se_doc = build_starting_equipment_json(&cache.map, scnr);
        (vehs, ps, nf, ne, se_doc)
    };

    if !vehicles.is_empty() {
        *summary.placements.entry("vehicle".into()).or_insert(0) += vehicles.len();
        entries.extend(vehicles);
    }
    if !netgame_equipment.is_empty() {
        *summary.placements.entry("netgame_equipment".into()).or_insert(0) += netgame_equipment.len();
        entries.extend(netgame_equipment);
    }

    // Write `starting_equipment.json` sidecar (and omit inline `placement.starting_equipment`
    // so `gen_ce_level.py` reads the complete `starting_equipment.json` with `matg` globals).
    write_json(&dir.join("starting_equipment.json"), &starting_eq_doc)?;

    let placement = json!({
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": netgame_flags,
        "decals": [],
    });
    write_json(&dir.join("placement.json"), &placement)?;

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

    summary.notes.extend(notes);
    let mut seen = std::collections::BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));

    let counts: serde_json::Map<String, Value> = summary
        .placements
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let bsp_entry = json!({
        "tag_path": sbsp_name,
        "gltf": "bsp/bsp_0.gltf",
        "collision": "bsp/collision_0.json",
        "collision_bin": "bsp/collision_0.bin",
        "collision_counts": col_meta["counts"].clone(),
        "collision_materials": summary_materials(&col_meta),
        "lightmap_pages": lm_pages,
        "world_bounds": { "min": world_bounds.0, "max": world_bounds.1, "units": "halo_wu" },
    });
    let manifest = json!({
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
        "world_bounds": { "min": world_bounds.0, "max": world_bounds.1, "units": "halo_wu" },
        "bsps": [bsp_entry],
        "models": model_manifest,
        "placements": {
            "counts": counts,
            "player_starts": player_starts.len(),
            "netgame_flags": netgame_flags.len(),
            "decals": 0,
        },
        "notes": summary.notes,
    });
    write_json(&dir.join("manifest.json"), &manifest)?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}
