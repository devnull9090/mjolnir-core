//! Stage an MCC Halo 2 map for the conversion pipeline: the same staging
//! directory halo2ue writes for a Halo 1 map (docs/ce_map_conversion.md), so
//! every step after it runs unchanged.
//!
//! What differs from Halo 1 is folded in here, not downstream:
//!
//! - **Collision** goes out in the CE element layout (`layout: "ce_pc_v7"`
//!   names the `.bin`'s encoding; [`super::collision`] widens Halo 2's
//!   16-bit tables). Instanced geometry, which CE never had, is baked into
//!   world space and appended as a tail of standalone surfaces with
//!   `scenery_surfaces` counting it, the route CE scenery already takes
//!   (`mjolnir level collision` links the tail into the tree).
//! - **Materials** carry `game_material`: Halo 2 shaders name a global
//!   material (`hard_terrain_concrete`), not CE's material type number, and
//!   the name maps onto the materials the game ships ([`game_material`]).
//! - **Placements** use halo2ue's vocabulary: netgame flag types by their CE
//!   names (`CtfFlag`, `OddballSpawn`, `HillFlag`, `TeleportFrom`...), game
//!   types as CE's enum strings, item collections resolved to their item.
//!   Halo 2's multiplayer pickups and vehicles all come from netgame
//!   equipment (item and vehicle collections); props are scenery and crates.
//! - `manifest.json` says `"source": "halo2_mcc"`, which the scripts branch on.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h1::script::cstr_lossy;
use crate::h2::collision::{self, Collision, ARRAY_ORDER, CE_SIZES, TWO_SIDED};
use crate::h2::effect::{self, Emission};
use crate::h2::render::Renderer;
use crate::h2::sound::Sounds;
use crate::h2::variant::{self, Look};
use crate::h2::{Block, Cache, Group, Struct, Tag};
use crate::Error;

/// The surface materials the game ships a `shaders\<name>` for (CU4,
/// 2026-10-21: `mjolnir list --group shader`, the top-level `shaders\`
/// tags). `mjolnir level collision` refuses any other name.
pub const GAME_MATERIALS: &[&str] = &[
    "brittle",
    "brittle_glass",
    "brittle_glass_for",
    "brittle_glass_reinforced",
    "default_material",
    "energy_hologram",
    "energy_shield_thick_cov_jackal",
    "energy_shield_thin_cov_elite",
    "hard_metal_solid",
    "hard_metal_thick",
    "hard_metal_thick_for",
    "hard_metal_thick_hum",
    "hard_metal_thin",
    "hard_terrain_ice",
    "hard_terrain_stone",
    "invalid",
    "liquid_thin_water",
    "soft_floodflesh",
    "soft_organic_cloth",
    "soft_organic_plant",
    "soft_terrain_snow",
    "tough_inorganic_rubber",
    "tough_organic_wood",
    "tough_terrain_dirt",
    "tough_terrain_grass",
    "tough_terrain_gravel",
    "tough_terrain_mud",
    "tough_terrain_sand",
    "tough_terrain_woodfloor",
];

/// Halo 2 material names (or name stems) with no namesake in the game.
const MATERIAL_ALIASES: &[(&str, &str)] = &[
    ("hard_terrain_concrete", "hard_terrain_stone"),
    ("hard_terrain_rock", "hard_terrain_stone"),
    ("hard_terrain_metal", "hard_metal_thick"),
    ("energy", "energy_hologram"),
    ("liquid_thin", "liquid_thin_water"),
    ("liquid", "liquid_thin_water"),
    ("soft_terrain", "soft_terrain_snow"),
    ("tough_terrain", "tough_terrain_dirt"),
    ("hard_metal", "hard_metal_thick"),
    ("brittle_glass_unbreakable", "brittle_glass_reinforced"),
    // Turf's storefront doors (`windows_basic_glass`): glass a shot or a
    // melee shatters in Halo 2 and a player cannot walk through. Shortened a
    // word at a time it reached brittle_glass_for, the game's Forerunner
    // glass, whose impacts spark like an energy shield. brittle_glass's
    // shatter (globals\glass) breaks on any touch (collision impulse
    // threshold 0: a player walking in shattered it); brittle_glass_reinforced's
    // (globals\glass_walkable) takes an impulse of 500, any shot still breaks it.
    ("brittle_glass_for_unbreakable", "brittle_glass_reinforced"),
];

/// The game material a Halo 2 global material name becomes: itself when the
/// game ships it, else an alias, else the name with its last `_word` cut
/// (`hard_metal_thin_hum_grating` -> `hard_metal_thin`), else
/// `default_material`. The flag says whether the name was the game's own.
pub fn game_material(h2: &str) -> (String, bool) {
    let known = |n: &str| GAME_MATERIALS.contains(&n);
    if known(h2) {
        return (h2.to_string(), true);
    }
    let mut name = h2;
    loop {
        if known(name) {
            return (name.to_string(), false);
        }
        if let Some((_, to)) = MATERIAL_ALIASES.iter().find(|(from, _)| *from == name) {
            return (to.to_string(), false);
        }
        match name.rfind('_') {
            Some(i) => name = &name[..i],
            None => return ("default_material".to_string(), false),
        }
    }
}

/// halo2ue's file-name rule: lowercase, anything outside `[a-z0-9-]` an
/// underscore, runs collapsed, ends trimmed (so `__` never occurs in a name
/// and can separate a suffix).
pub fn sanitize(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' };
        if c == '_' && out.ends_with('_') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('_').to_string()
}

/// Halo 2's game type enum (player starts, netgame equipment, starting
/// equipment) in the names halo2ue gives CE's, and Halo 2's own
/// (Headhunter, Juggernaut, Territories, Assault) in names of their own.
/// The engine reads a slot of 1 or 9 as both CTF and Assault, 12 as every
/// game, and 13 and 14 alike as every game but those two (halo2.dll
/// 0x698ff0).
fn game_type(v: i16) -> String {
    match v {
        0 => "None".into(),
        1 => "Ctf".into(),
        2 => "Slayer".into(),
        3 => "Oddball".into(),
        4 => "King".into(),
        5 => "Race".into(),
        6 => "Headhunter".into(),
        7 => "Juggernaut".into(),
        8 => "Territories".into(),
        9 => "Assault".into(),
        12 => "AllGames".into(),
        13 | 14 => "AllGamesExceptCtf".into(),
        n => format!("Unknown({n})"),
    }
}

/// A player start's spawn type, one per game type slot: which spawns the
/// start serves for that game type. CE's starts have none (both).
fn spawn_type(v: i16) -> String {
    match v {
        0 => "Both".into(),
        1 => "InitialOnly".into(),
        2 => "RespawnOnly".into(),
        n => format!("Unknown({n})"),
    }
}

/// Scenario overrides for influences centred on live players, vehicles and
/// objectives. Keep source order and the numeric type even for unknown roles.
/// These have no fixed position and never enter the static spawn scores.
fn spawn_overrides(data: Struct<'_>) -> Vec<Value> {
    let rows = data.block(0x48, 0x10);
    // Reject a truncated table before iterating a potentially corrupt count.
    let Some(last) = rows.count.checked_sub(1).and_then(|i| rows.get(i)) else {
        return Vec::new();
    };
    let h = &data.file.header;
    if last.at + 0x10 > h.index_offset as usize + h.index_size as usize + h.meta_size as usize {
        return Vec::new();
    }
    rows.iter()
        .filter_map(|row| {
            let (inner, outer, weight) = (row.f32(4), row.f32(8), row.f32(12));
            if ![inner, outer, weight].iter().all(|v| v.is_finite()) || inner < 0.0 || outer < inner {
                return None;
            }
            let id = row.i16(0);
            let role = match id {
                0 => "Opponent",
                1 => "Teammate",
                2 => "OpponentVehicle",
                3 => "TeamVehicle",
                4 => "VacantVehicle",
                5 => "OddballAttraction",
                6 => "OddballAvoidance",
                7 => "HillAttraction",
                8 => "HillAvoidance",
                9 => "PreviousRaceCheckpoint",
                10 => "TeammateDeath",
                11 => "OwnedTerritory",
                _ => "Unknown",
            };
            Some(json!({
                "type": role, "h2_type": id, "inner": inner, "outer": outer, "weight": weight,
            }))
        })
        .collect()
}

/// Two independent lists of static cylinders. A zero height inherits the
/// scenario height on that side, then the multiplayer default (three world
/// units). Dynamic metadata keeps only explicit scenario overrides.
fn spawn_zones(root: Struct<'_>) -> Option<Value> {
    let data = root.block(0x318, 0x60).get(0)?;
    let height = |local: f32, default: f32| {
        [local, default].into_iter().find(|v| v.is_finite() && *v != 0.0).unwrap_or(3.0).abs()
    };
    let zones = |offset| {
        data.block(offset, 0x30)
            .iter()
            .map(|z| {
                json!({
                    "team_mask": z.u32(0x04), "game_mask": z.u32(0x08), "flags": z.u32(0x0C),
                    "pos": z.vec3(0x10),
                    "lower": height(z.f32(0x1C), data.f32(0)),
                    "upper": height(z.f32(0x20), data.f32(4)),
                    "inner": z.f32(0x24), "outer": z.f32(0x28), "weight": z.f32(0x2C),
                })
            })
            .collect::<Vec<_>>()
    };
    // An absolute height in the source world. Zero disables the return
    // before any canvas translation, and a positive height is valid.
    let reset = data.f32(8);
    let mut value = json!({ "respawn": zones(0x50), "initial": zones(0x58) });
    if reset.is_finite() && reset != 0.0 {
        value["objective_reset_z"] = json!(reset);
    }
    let mut dynamic = serde_json::Map::new();
    for (side, v) in [("lower", data.f32(0)), ("upper", data.f32(4))] {
        if v.is_finite() && v != 0.0 {
            dynamic.insert(side.into(), json!(v));
        }
    }
    let overrides = spawn_overrides(data);
    if !overrides.is_empty() {
        dynamic.insert("overrides".into(), Value::Array(overrides));
    }
    if !dynamic.is_empty() {
        value["dynamic"] = Value::Object(dynamic);
    }
    Some(value)
}

/// A netgame flag's type in halo2ue's names where CE has the same thing;
/// Halo 2's own (assault, territories, headhunter) keep a name of their
/// own, which the tag map leaves unmapped.
fn flag_type(v: i16) -> String {
    match v {
        0 => "CtfFlag".into(),
        1 => "CtfFlagReturn".into(),
        2 => "AssaultBombSpawn".into(),
        3 => "AssaultBombReturn".into(),
        4 => "OddballSpawn".into(),
        6 => "RaceTrack".into(),
        7 => "TeleportFrom".into(),
        8 => "TeleportTo".into(),
        9 => "HeadhunterBin".into(),
        10 => "Territory".into(),
        11..=18 => "HillFlag".into(),
        n => format!("Unknown({n})"),
    }
}

/// What staging found and did, for the command to print.
#[derive(Debug, Default)]
pub struct Summary {
    pub notes: Vec<String>,
    pub bsp_surfaces: usize,
    pub instance_surfaces: usize,
    pub instances: usize,
    pub placements: BTreeMap<String, usize>,
}

/// The tag a reference names, or a note when it cannot be found.
fn follow<'a>(cache: &'a Cache, s: Struct<'a>, off: usize, notes: &mut Vec<String>) -> Option<Tag<'a>> {
    let r = s.tagref(off)?;
    let t = cache.follow(r);
    if t.is_none() {
        notes.push(format!("{} {} has no data in the open maps", r.group.name(), r.name()));
    }
    t
}

/// The global material name a `shad` tag gives (+0x08).
fn shader_material<'a>(shader: Option<Tag<'a>>) -> &'a str {
    shader.map(|t| t.root.sid(0x08)).unwrap_or("")
}

/// The sbsp's collision materials (20-byte elements: old shader ref, i16
/// global material index, i16 conveyor surface, shader ref) as staging
/// material records.
fn collision_materials(cache: &Cache, sbsp: &Tag<'_>, notes: &mut Vec<String>) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, m) in sbsp.root.block(0x0C, 0x14).iter().enumerate() {
        let shader = follow(cache, m, 0x0C, notes).or_else(|| follow(cache, m, 0x00, notes));
        let path = shader.map(|t| t.name()).unwrap_or("");
        let h2 = shader_material(shader);
        let (game, exact) = game_material(h2);
        if !exact {
            notes.push(format!("material {i} ({path}): {h2:?} -> {game}"));
        }
        out.push(json!({
            "index": i,
            "shader_class": "shad",
            "shader_path": path,
            "datum": 4294967295u32,
            "material_type": Value::Null,
            "game_material": game,
            "h2_material": h2,
        }));
    }
    out
}

/// Instanced geometry, baked into world space onto the end of `col`:
/// each instance's definition collision, transformed by its scale and
/// forward/left/up/position frame (world = position + scale * (x F + y L +
/// z U)), every polygon fan-split into standalone triangles that keep its
/// material and its invisible/climbable/breakable flags and are marked two
/// sided, as CE scenery is.
fn add_instances(sbsp: &Tag<'_>, col: &mut Collision, summary: &mut Summary) {
    let defs: Vec<Collision> = sbsp.root.block(0x138, 0xC8).iter().map(|d| collision::read(d.at(0x70))).collect();
    let instances = sbsp.root.block(0x140, 0x58);
    for inst in instances.iter() {
        let scale = match inst.f32(0x00) {
            s if s == 0.0 => 1.0,
            s => s,
        };
        let (f, l, u, p) = (inst.vec3(0x04), inst.vec3(0x10), inst.vec3(0x1C), inst.vec3(0x28));
        let Some(def) = defs.get(inst.i16(0x34).max(0) as usize) else {
            summary.notes.push(format!("instance {} names a missing definition", inst.sid(0x50)));
            continue;
        };
        let world = |v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|k| p[k] + scale * (v[0] * f[k] + v[1] * l[k] + v[2] * u[k]))
        };
        // Breakable panes keep both of Halo 2's faces (the quad once each way
        // round), as shipped glass has its front and back
        // (blam_sbsp::pack16::pack_breakable stitches them closed).
        for s in 0..def.surfaces.len() {
            let pts: Vec<[f32; 3]> = def.polygon(s).into_iter().map(world).collect();
            let (_, _, flags, _, material) = def.surfaces[s];
            summary.instance_surfaces += col.push_standalone(&pts, (flags & 0x0E) | TWO_SIDED, material);
        }
        summary.instances += 1;
    }
}

pub(crate) fn write_json(path: &Path, v: &Value) -> Result<(), Error> {
    let text = serde_json::to_string_pretty(v).map_err(|e| Error::Format(e.to_string()))?;
    std::fs::write(path, text + "\n").map_err(|e| Error::Io(path.to_path_buf(), e))
}

/// Halo 2 keeps its aircraft limits on each structure BSP, in the map's
/// original coordinates. Zero disables a bound. In particular a floor of
/// zero would put Coagulation's parked aircraft below the flight area.
/// Keep this metadata separate from the collision bounds and soft ceilings.
fn flight_limits(sbsp: &Tag<'_>) -> Option<Value> {
    let root = sbsp.root;
    if sbsp.entry.size < 0x1D0 || root.file.data.len().saturating_sub(root.at) < 0x1D0 {
        return None;
    }
    let floor = root.f32(0x1C);
    let ceiling = root.f32(0x20);
    let radius = root.f32(0x1C0);
    let mut limits = json!({});
    for (name, height) in [("floor", floor), ("ceiling", ceiling)] {
        if height != 0.0 && height.is_finite() {
            limits[name] = json!(height);
        }
    }
    let center = root.vec3(0x1C4);
    if radius > 0.0 && radius.is_finite() && center.iter().all(|v| v.is_finite()) {
        limits["radius"] = json!(radius);
        limits["center"] = json!(center);
    }
    if limits.as_object()?.is_empty() {
        return None;
    }
    limits["units"] = json!("halo_wu");
    Some(limits)
}

/// Write `collision_{bsp_idx}.json` and its `.bin`.
fn write_collision(dir: &Path, bsp_idx: usize, sbsp: &Tag<'_>, col: &Collision, materials: Vec<Value>, summary: &Summary) -> Result<Value, Error> {
    let bin_name = format!("collision_{bsp_idx}.bin");
    let json_name = format!("collision_{bsp_idx}.json");
    let bin = dir.join("bsp").join(&bin_name);
    std::fs::write(&bin, col.to_bin()).map_err(|e| Error::Io(bin.clone(), e))?;
    let (lo, hi) = col.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let counts: serde_json::Map<String, Value> =
        ARRAY_ORDER.iter().zip(col.counts()).map(|(n, c)| (n.to_string(), json!(c))).collect();
    let sizes: serde_json::Map<String, Value> =
        ARRAY_ORDER.iter().zip(CE_SIZES).map(|(n, s)| (n.to_string(), json!(s))).collect();
    let meta = json!({
        "layout": "ce_pc_v7",
        "source_layout": "h2_mcc",
        "coordinate_space": "halo_wu",
        "tag_path": sbsp.name(),
        "bsp_index": bsp_idx,
        "bin": format!("bsp/{bin_name}"),
        "array_order": ARRAY_ORDER,
        "counts": counts,
        "element_sizes": sizes,
        "world_bounds": {"min": lo, "max": hi},
        "child_encoding": {"none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000"},
        "plane_encoding": {"flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"]},
        "surface_flag_bits": {"two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8},
        "materials": materials,
        "scenery_surfaces": {
            "objects": summary.instances,
            "surfaces": summary.instance_surfaces,
            "note": "Halo 2 instanced geometry baked to world space after the BSP's own surfaces; mjolnir level collision links them into the tree",
        },
    });
    write_json(&dir.join("bsp").join(&json_name), &meta)?;
    Ok(json!({
        "collision": format!("bsp/{json_name}"),
        "collision_bin": format!("bsp/{bin_name}"),
        "collision_counts": counts,
        "collision_materials": summary_materials(&meta),
        "world_bounds": {"min": lo, "max": hi, "units": "halo_wu"},
    }))
}

/// A turning machine's collision BSP as it is, in its node's space, in the
/// layout `bsp/collision_0` has (`collision/<name>.bsp.json` and `.bin`), for
/// `mjolnir level machine-collision`: the collision model the simulation
/// turns with the part. `None` (with a note) unless the model has exactly
/// one BSP on its first node (Ascension's antennas, Zanzibar's wheels,
/// Foundation's fans). A machine placement names no variant, so every one of
/// a kind has the same `look` and its files need no name for it.
fn machine_bsp(cache: &Cache, object: &Tag<'_>, look: &Look, dir: &Path, notes: &mut Vec<String>) -> Result<Option<String>, Error> {
    let Some(model) = follow(cache, object.root, 0x34, notes) else { return Ok(None) };
    let Some(coll) = model.root.tagref(0x08).and_then(|r| cache.follow(r)) else { return Ok(None) };
    let bsps: Vec<Struct<'_>> = coll
        .root
        .block(0x1C, 0x0C)
        .iter()
        .enumerate()
        .filter_map(|(r, region)| region.block(0x04, 0x14).get(look.collision(r)?))
        .flat_map(|perm| perm.block(0x04, 0x44).iter().collect::<Vec<_>>())
        .collect();
    if bsps.len() != 1 || bsps[0].i16(0) > 0 {
        notes.push(format!("{}: {} collision BSP(s); its collision stays at rest", object.name(), bsps.len()));
        return Ok(None);
    }
    let col = collision::read(bsps[0].at(0x04));
    let stem = format!("collision/{}.bsp", sanitize(object.name()));
    let bin = dir.join(format!("{stem}.bin"));
    std::fs::write(&bin, col.to_bin()).map_err(|e| Error::Io(bin.clone(), e))?;
    let (lo, hi) = col.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let counts: serde_json::Map<String, Value> =
        ARRAY_ORDER.iter().zip(col.counts()).map(|(n, c)| (n.to_string(), json!(c))).collect();
    write_json(
        &dir.join(format!("{stem}.json")),
        &json!({
            "layout": "ce_pc_v7", "source_layout": "h2_mcc", "coordinate_space": "halo_wu_node_local",
            "tag_path": coll.name(), "bin": format!("{stem}.bin"),
            "array_order": ARRAY_ORDER, "counts": counts,
            "world_bounds": {"min": lo, "max": hi},
        }),
    )?;
    Ok(Some(format!("{stem}.json")))
}

/// Direct object inputs used by moving shaders. Limit this to the
/// unscaled, linear mappings we can reproduce from the simulation.
fn glow_inputs(object: &Tag<'_>) -> Value {
    let mut out = json!({});
    for f in object.root.block(0x64, 0x20).iter() {
        let (source, name) = (f.sid(4), f.sid(8));
        if !matches!(source, "position" | "body_vitality") || name.is_empty() || f.u32(0) > 1 || f.f32(12) != 0.0
            || !f.sid(16).is_empty() || !f.sid(28).is_empty() || f.u32(20) < 20 {
            continue;
        }
        let Some(at) = f.file.offset(f.u32(24)) else { continue };
        let Some(raw) = f.file.data.get(at..at + 20) else { continue };
        if raw[0] != 0 || raw[1] != 0 {
            continue;
        }
        let mut bounds = [4, 8].map(|i| f32::from_le_bytes(raw[i..i + 4].try_into().unwrap()));
        if !bounds.iter().all(|v| v.is_finite()) {
            continue;
        }
        if f.u32(0) == 1 {
            bounds.reverse();
        }
        out[name] = json!({"source": source, "range": bounds});
    }
    out
}

/// A placed machine's or control's device groups, by its power and position
/// indices (-1: none), each with the value it starts the match at and its
/// flags: bit 0, it may change only once (halo2.dll 0x921120 refuses the
/// second change). Zanzibar's `gate` has it, so its keypad opens the gate for
/// good, and Relic's `shrouds`; Gemini's `lift_power` starts at 1.
/// h2_door_machines.py gives them to the simulation's group.
fn placed_device_groups(groups: &[Value], power: i16, position: i16) -> Option<Value> {
    let mut out = serde_json::Map::new();
    for (key, index) in [("power", power), ("position", position)] {
        if let Some(g) = usize::try_from(index).ok().and_then(|i| groups.get(i)) {
            let mut g = g.clone();
            g["initial"] = g["initial_value"].clone();
            out.insert(key.to_string(), g);
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// Every collision BSP of a door or a hinged crate, each written as
/// `collision/<object>.node<n>_<k>.bsp.json` (node-local, as `machine_bsp`
/// writes a gear's), with the node it hangs on: the parts that move become
/// machines of their own (tools/level/h2_door_machines.py).
fn part_bsps(cache: &Cache, object: &Tag<'_>, look: &Look, dir: &Path, notes: &mut Vec<String>, jointed: bool) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    let Some(model) = follow(cache, object.root, 0x34, notes) else { return Ok(out) };
    let Some(coll) = model.root.tagref(0x08).and_then(|r| cache.follow(r)) else { return Ok(out) };
    for (r, region) in coll.root.block(0x1C, 0x0C).iter().enumerate() {
        let Some(perm) = look.collision(r).and_then(|p| region.block(0x04, 0x14).get(p)) else { continue };
        for (k, b) in perm.block(0x04, 0x44).iter().enumerate() {
            let node = b.i16(0);
            let col = collision::read(b.at(0x04));
            let stem = format!("collision/{}.node{}_{}.bsp", sanitize(object.name()), node, k);
            let bin = dir.join(format!("{stem}.bin"));
            std::fs::write(&bin, col.to_bin()).map_err(|e| Error::Io(bin.clone(), e))?;
            let (lo, hi) = col.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
            let counts: serde_json::Map<String, Value> =
                ARRAY_ORDER.iter().zip(col.counts()).map(|(n, c)| (n.to_string(), json!(c))).collect();
            write_json(
                &dir.join(format!("{stem}.json")),
                &json!({
                    "layout": "ce_pc_v7", "source_layout": "h2_mcc", "coordinate_space": "halo_wu_node_local",
                    "tag_path": coll.name(), "bin": format!("{stem}.bin"), "node": node,
                    "array_order": ARRAY_ORDER, "counts": counts,
                    "world_bounds": {"min": lo, "max": hi},
                }),
            )?;
            let mut row = json!({"node": node, "bsp": format!("{stem}.json")});
            if jointed {
                row["region"] = json!(region.sid(0));
                row["permutation"] = json!(perm.sid(0));
                row["material"] = json!(col.surfaces.first().map(|s| s.4));
            }
            out.push(row);
        }
    }
    Ok(out)
}

pub(crate) fn summary_materials(meta: &Value) -> usize {
    meta["materials"].as_array().map(|a| a.len()).unwrap_or(0)
}

/// The item an item collection spawns: its heaviest permutation (16-byte
/// elements: f32 weight, item tag ref, variant string id). Halo 2 spawns a
/// collection of one permutation as that item and draws from a longer one
/// by weight at every spawn (halo2.dll 0x6ab640); the game places one object
/// per placement, so the likeliest stands in and `collection_permutations`
/// carries the rest.
fn collection_item<'a>(cache: &'a Cache, collection: &Tag<'a>, notes: &mut Vec<String>) -> Option<Tag<'a>> {
    let perms = collection.root.block(0x00, 0x10);
    let best = perms.iter().max_by(|a, b| a.f32(0).total_cmp(&b.f32(0)))?;
    follow(cache, best, 0x04, notes)
}

/// Every permutation of an item or vehicle collection: its object, weight
/// and (a vehicle's) model variant.
fn collection_permutations(cache: &Cache, collection: &Tag<'_>, notes: &mut Vec<String>) -> Vec<Value> {
    collection
        .root
        .block(0x00, 0x10)
        .iter()
        .filter_map(|p| {
            let item = follow(cache, p, 0x04, notes)?;
            let mut v = json!({"asset": item.name(), "tag_class": item.group().name(), "weight": p.f32(0x00)});
            let variant = collection.file.string(p.u32(0x0C));
            if !variant.is_empty() {
                v["variant"] = json!(variant);
            }
            Some(v)
        })
        .collect()
}

/// The scenario's starting equipment (+0x128, 0x9C each): what a player
/// spawns holding, by game type. An entry is its flags (bit 0 no starting
/// grenades, bit 1 the starting grenades are plasma), four game type slots
/// (+0x04) and five playable item collections (+0x3C, 8 bytes apart).
/// The tag reserves space for six, but the game ignores the last. A player
/// takes the first entry whose game types include the game's; its primary
/// weapon is the first collection's and its secondary the next collection
/// that gives a different weapon, and the game variant's own weapon
/// settings may replace either (halo2.dll 0x6aa460). The grenades are two
/// fragmentation grenades before the flags apply (0x68ab10). Every entry is
/// staged, in the scenario's order, with each collection's permutations.
fn starting_equipment(cache: &Cache, root: Struct<'_>, notes: &mut Vec<String>) -> Vec<Value> {
    root.block(0x128, 0x9C)
        .iter()
        .map(|e| {
            let flags = e.u32(0x00);
            let collections: Vec<Value> = (0..5)
                .filter_map(|k| {
                    let collection = follow(cache, e, 0x3C + 8 * k, notes)?;
                    Some(json!({
                        "item_collection": collection.name(),
                        "items": collection_permutations(cache, &collection, notes),
                    }))
                })
                .collect();
            json!({
                "game_types": (0..4).map(|k| game_type(e.i16(0x04 + 2 * k))).collect::<Vec<_>>(),
                "flags": flags,
                "no_grenades": flags & 1 != 0,
                "plasma_grenades": flags & 2 != 0,
                "item_collections": collections,
            })
        })
        .collect()
}

/// A placement's flag (+0x04) for "not placed automatically": the map does
/// not start with the object, a script creates it when it wants it. Every
/// pass that places a map's objects skips it (halo2.dll 0x903470, asked by
/// 0x902a50, 0x902760 and 0x9032b0).
const CREATED_BY_SCRIPT: u32 = 1;

/// placement.json: player starts, netgame flags, netgame equipment (as
/// halo2ue's `netgame_equipment` and `vehicle` entries), scenery and crates.
fn placements<'c>(
    cache: &'c Cache,
    scnr: &Tag<'c>,
    bsps: &[Tag<'c>],
    dir: &Path,
    summary: &mut Summary,
    render: &mut Renderer<'c>,
    sounds: &mut Sounds<'c>,
) -> Result<(Value, Vec<Value>), Error> {
    let root = scnr.root;
    let mut entries = Vec::new();
    let mut notes = Vec::new();
    let count = |summary: &mut Summary, kind: &str| *summary.placements.entry(kind.to_string()).or_default() += 1;
    // Vehicles and legacy readers use the nearer flag. The level generator
    // selects a player's CTF sides from the zones in the scenario instead.
    let flags = root.block(0x118, 0x20);
    let ctf: Vec<(i16, [f32; 3])> = flags
        .iter()
        .filter(|f| f.i16(0x10) == 0 && matches!(f.i16(0x12), 0 | 1))
        .map(|f| (f.i16(0x12), f.vec3(0x00)))
        .collect();
    let both_sides = ctf.iter().any(|f| f.0 == 0) && ctf.iter().any(|f| f.0 == 1);
    let side = |p: [f32; 3], own: i16| -> i16 {
        if !both_sides {
            return own;
        }
        let d = |q: [f32; 3]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>();
        ctf.iter().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).map_or(own, |f| f.0)
    };

    // Netgame equipment (+0x120, 0x90 each): flags (bit 0 levitate, bit 1
    // destroy the old object when a new one spawns), four game type slots
    // (+0x04), spawn time in seconds (+0x0E: 0 takes the collection's own
    // at +0x08, and 0 there takes 30; a negative time never spawns again),
    // respawn on empty time (+0x10: a vehicle left unmanned away from its
    // spot this many seconds is replaced), what starts the respawn timer
    // (+0x12: 0 the item being picked up or moved, 1 the object being
    // gone), a classification the game variant's vehicle and weapon
    // settings key on (+0x14: 0 weapon, 1-7 vehicle classes, 8 grenade, 9
    // powerup), position (+0x40), rotation (+0x4C) and the item or vehicle
    // collection (+0x58). halo2.dll 0x699a30 runs them, 0x68a7b0 spawns one.
    for e in root.block(0x120, 0x90).iter() {
        let Some(collection) = follow(cache, e, 0x58, &mut notes) else { continue };
        let game_types: Vec<String> = (0..4).map(|k| game_type(e.i16(0x04 + 2 * k))).collect();
        let (pos, rot) = (e.vec3(0x40), e.vec3(0x4C));
        let flags = e.u32(0x00);
        let Some(item) = collection_item(cache, &collection, &mut notes) else { continue };
        let permutations = collection_permutations(cache, &collection, &mut notes);
        let timer_starts = match e.i16(0x12) {
            0 => "OnPickUp".to_string(),
            1 => "OnBodyDepletion".to_string(),
            n => format!("Unknown({n})"),
        };
        if collection.group() == Group::new(b"vehc") {
            // CE's vehicle spawn flags: bits 0-3 default in Slayer, CTF,
            // King and Oddball, bits 8-11 allowed there.
            let mask = (0..4).fold(0u16, |m, k| m | match e.i16(0x04 + 2 * k) {
                1 => 2,
                2 => 1,
                3 => 8,
                4 => 4,
                12 => 0x0F,
                13 | 14 => 0x0D,
                _ => 0,
            });
            entries.push(json!({
                "kind": "vehicle",
                "asset": item.name(),
                "tag_class": item.group().name(),
                "vehicle_collection": collection.name(),
                "model": Value::Null, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
                "pos": pos, "rot": rot,
                "team": side(pos, e.i16(0x0C)), "h2_team": e.i16(0x0C), "spawn_flags": mask | mask << 8,
                "spawn_time": e.i16(0x0E), "game_types": game_types,
                "collection_spawn_time": collection.root.i16(0x08),
                "respawn_on_empty_time": e.i16(0x10), "respawn_timer_starts": timer_starts,
                "destroy_existing": flags & 2 != 0,
                "classification": e.u8(0x14),
                "collection_permutations": permutations,
            }));
            count(summary, "vehicle");
        } else {
            entries.push(json!({
                "kind": "netgame_equipment",
                "asset": item.name(),
                "tag_class": item.group().name(),
                "item_collection": collection.name(),
                "model": Value::Null, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
                "pos": pos, "rot": rot,
                "team": e.i16(0x0C), "levitate": flags & 1 != 0,
                "spawn_time": e.i16(0x0E),
                "collection_spawn_time": collection.root.i16(0x08),
                "respawn_timer_starts": timer_starts,
                "destroy_existing": flags & 2 != 0,
                "classification": e.u8(0x14),
                "game_types": game_types,
                "collection_permutations": permutations,
            }));
            count(summary, "netgame_equipment");
        }
    }

    // `object_names` (`scnr + 0x48`, stride `0x24`) & `device_groups` (`scnr + 0xA0`, stride `0x28`)
    // decoded up front so placed objects/machines/controls resolve their symbolic names.
    let object_names: Vec<Value> = root
        .block(0x48, 0x24)
        .iter()
        .map(|o| {
            json!({
                "name": cstr_lossy(o.bytes(0x00, 32)),
                "object_type": o.i16(0x20),
                "placement_index": o.i16(0x22),
            })
        })
        .collect();
    let device_groups: Vec<Value> = root
        .block(0xA0, 0x28)
        .iter()
        .map(|g| {
            json!({
                "name": cstr_lossy(g.bytes(0x00, 32)),
                "initial_value": g.f32(0x20),
                "flags": g.u32(0x24),
            })
        })
        .collect();

    let globals = global_materials(cache);
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut lifts = Vec::new();
    let mut placed_vfx: Vec<Value> = Vec::new();
    // The placed effects no Unreal system comes near, for the notes.
    let mut undrawn_vfx: BTreeMap<String, usize> = BTreeMap::new();
    let mut jmad_summaries: BTreeMap<String, (crate::anim::DecodedGraphSummary, bool)> = BTreeMap::new();
    // Scenery (0x5C), crates (0x4C) and machines (0x48): props, each placed
    // by its palette's object, with the object's collision model staged in
    // object space for tools/level/merge_ce_collision.py to place. A machine
    // goes in only when its motion can be drawn: a gear that turns about its
    // own vertical axis (crate::h2::animation; Ascension's antennas), as
    // scenery carrying the turn (`h2_motion`), which
    // tools/level/merge_ce_scene.py gives a mesh of its own for the level
    // loader to turn; its collision stays at rest (the simulation cannot
    // move it). Any other machine whose opening animation decodes (a door,
    // a platform, Triplicate's train) is staged as a door (`h2_door`, below),
    // whose parts become machines of the simulation's own. One whose motion
    // cannot be decoded is left out: still, with its collision, a closed
    // gate would block a way Halo 2 opens.
    for (kind_block, palette_block, size, group) in
        [(0x50usize, 0x58usize, 0x5Cusize, "scen"), (0x60, 0x68, 0x54, "bipd"), (0x328, 0x330, 0x4C, "bloc"), (0xA8, 0xB0, 0x48, "mach"), (0xB8, 0xC0, 0x44, "ctrl")]
    {
        let palette = root.block(palette_block, 0x28);
        for e in root.block(kind_block, size).iter() {
            let i = e.i16(0x00);
            if i < 0 {
                continue;
            }
            let Some(object) = palette.get(i as usize).and_then(|p| follow(cache, p, 0x00, &mut notes)) else { continue };
            // Left for a script to create, lift and all: Backwash's two
            // short vents, Zanzibar's E3 coils, Elongation's crates.
            if e.u32(0x04) & CREATED_BY_SCRIPT != 0 {
                *skipped.entry(format!("{} (created only by a script)", object.name())).or_default() += 1;
                continue;
            }
            // Scenery for some game types only (+0x5A, bit 1 Slayer): the
            // CTF and territory flag bases, which the level generator's own
            // CTF stands replace. Teleporter scenery is placed like any other:
            // the generator's working pads on the teleporter flags draw
            // nothing, so the base and its glow are Halo 2's own.
            let games = if group == "scen" { e.u16(0x5A) } else { 0 };
            if games != 0 && games & 2 == 0 {
                *skipped.entry(format!("{} (game-type prop, flags {games:#x})", object.name())).or_default() += 1;
                continue;
            }
            // A lift, jump pad or vent pushes through its physics model's
            // phantoms (crate::h2::phantom), whether or not the prop itself
            // is drawn: the level loader pushes the players in them.
            let pushes = crate::h2::phantom::lifts(cache, &object);
            if !pushes.is_empty() {
                let scale = match e.f32(0x20) {
                    s if s == 0.0 => 1.0,
                    s => s,
                };
                lifts.push(json!({
                    "asset": object.name(), "tag_class": group, "pos": e.vec3(0x08), "rot": e.vec3(0x14),
                    "scale": scale, "phantoms": pushes,
                }));
            }
            // A machine that is not a one-node gear, of any type (a door 0,
            // a platform 1, a gear 2 of several parts), whose
            // `device:position` animation decodes (crate::h2::door:
            // Zanzibar's house gate, Containment's base gates, Triplicate's
            // garage gates and train) is staged at rest with its opening,
            // without collision of its own: tools/level/h2_door_machines.py
            // makes each of its parts a machine of the simulation's own,
            // which carries the part's collision.
            let mut door = false;
            let turn = match group {
                "mach" => match crate::h2::animation::gear_turn(cache, &object) {
                    Ok(turn) => Some(turn),
                    Err(gear_why) => match crate::h2::door::opening(cache, &object) {
                        Ok(_) => {
                            door = true;
                            None
                        }
                        // No motion at all (no animation graph, or none
                        // for its position: Dune's watchtowers and lights):
                        // it never moves, so it is scenery, collision and all.
                        Err(why) if why == "no animation graph" || why == "no device:position animation" => None,
                        Err(why) => {
                            let key = format!("{} (a machine whose motion is not drawn: {gear_why}; {why})", object.name());
                            *skipped.entry(key).or_default() += 1;
                            continue;
                        }
                    },
                },
                _ => None,
            };
            // A placement's scale (0 means 1; Zanzibar's bushes are placed
            // at 2, 3 and 4) is baked into a copy of the model and its
            // collision, since the placement contract carries none.
            let scale = match e.f32(0x20) {
                s if s == 0.0 || (s - 1.0).abs() < 1e-4 => 1.0,
                s => s,
            };
            // The variant it wears (crate::h2::variant): the placement's own,
            // else its object's. A machine's or a control's placement has
            // neither a variant nor colours; its device's fields are there.
            let dressed = matches!(group, "scen" | "bipd" | "bloc");
            let look = variant::look(cache, &object, if dressed { e.sid(0x34) } else { "" });
            for (region, from, chosen) in &look.random {
                notes.push(format!("{}: Halo 2 draws its {region} at random from {}; here it is always {chosen}", object.name(), from.join(", ")));
            }
            let collision = if door { None } else { stage_object_collision(cache, &object, &look, dir, &mut notes, scale, globals)? };
            let mut entry = json!({
                "kind": if group == "bipd" { "biped" } else { "scenery" },
                "asset": object.name(),
                "tag_class": group,
                "model": Value::Null, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
                "pos": e.vec3(0x08), "rot": e.vec3(0x14),
            });
            if let Some(oname) = usize::try_from(e.i16(0x02))
                .ok()
                .and_then(|idx| object_names.get(idx))
                .and_then(|v| v["name"].as_str())
                .filter(|s| !s.is_empty())
            {
                entry["object_name"] = json!(oname);
            }
            if let Some(c) = collision {
                entry["collision"] = json!(c);
            }
            // A device's groups (power 0x34, position 0x36): a control
            // (Zanzibar's keypad) sets its position group, and the machine
            // of the same position group (the house gate) opens.
            if group == "mach" || group == "ctrl" {
                let pg = e.i16(0x34);
                let posg = e.i16(0x36);
                let mut dev = json!({"power_group": pg, "position_group": posg});
                if let Some(s) = usize::try_from(pg).ok().and_then(|idx| device_groups.get(idx)).and_then(|v| v["name"].as_str()).filter(|s| !s.is_empty()) {
                    dev["power_group_name"] = json!(s);
                }
                if let Some(s) = usize::try_from(posg).ok().and_then(|idx| device_groups.get(idx)).and_then(|v| v["name"].as_str()).filter(|s| !s.is_empty()) {
                    dev["position_group_name"] = json!(s);
                }
                entry["h2_device"] = dev;
                if let Some(g) = placed_device_groups(&device_groups, pg, posg) {
                    entry["device_groups"] = g;
                }
            }
            // A machine placement's own flags (device 0x38: initially open,
            // initially off, position reversed...; machine 0x3C: bit 0 does
            // not operate automatically, bit 5 does not close
            // automatically). Containment's base gates are doors marked not
            // to operate automatically: only their switches move them.
            if group == "mach" {
                entry["h2_device"]["device_flags"] = json!(e.u32(0x38));
                entry["h2_device"]["machine_flags"] = json!(e.u32(0x3C));
            }
            // What a press does (ctrl: type 0x11C, 0 toggles the group, 1
            // only turns it on, 2 only off, 3 sets it to the call value
            // 0x120; halo2.dll 0x949ea0), and what counts as one (0x11E, 0 a
            // player's touch: every control placed in MCC). Zanzibar's
            // keypad is a toggle; Containment's two gate switches and
            // Relic's one only turn on.
            if group == "ctrl" {
                let r = object.root;
                entry["h2_device"]["control"] =
                    json!({"type": r.u16(0x11C), "trigger": r.u16(0x11E), "call_value": r.f32(0x120)});
            }
            // A control's press sound (its device "open" sound, 0xDC: the
            // keypad's button_push).
            if group == "ctrl" {
                if let Some(id) = object.root.tagref(0xDC).and_then(|r| cache.follow(r)).and_then(|t| sounds.sound(&t, false)) {
                    entry["h2_device"]["press_sound"] = json!(id);
                }
            }
            if door {
                match crate::h2::door::opening(cache, &object) {
                    Ok(o) => {
                        let nodes: Vec<Value> = o
                            .nodes
                            .iter()
                            .map(|n| json!({"name": n.name, "parent": n.parent, "t": n.translation, "r": n.rotation}))
                            .collect();
                        let poses: Vec<Value> = o
                            .poses
                            .iter()
                            .map(|f| json!(f.iter().map(|(t, r)| json!([t, r])).collect::<Vec<_>>()))
                            .collect();
                        // The machine's own behaviour (mach: type 0x11C,
                        // flags 0x11E, door open time 0x120; device:
                        // automatic activation radius 0x118), for its
                        // machines' tags. Each part moves from the rest
                        // pose its mesh is drawn in (`anchor`), not from
                        // frame 0: Terminal's garage gate and Relic's
                        // collapsing teleporter start 0.3 degrees off it.
                        let r = object.root;
                        entry["h2_door"] = json!({
                            "anchor": "rest",
                            "frames": o.frames, "seconds": o.seconds, "nodes": nodes, "poses": poses,
                            "machine": {
                                "type": r.u16(0x11C), "flags": r.u16(0x11E), "door_open_time": r.f32(0x120),
                                "automatic_radius": r.f32(0x118),
                            },
                        });
                        // Compiled device tags store rates, despite the time
                        // labels in the destination. The wait is in seconds.
                        if r.u16(0x11C) == 0 {
                            let machine = &mut entry["h2_door"]["machine"];
                            for (key, offset) in [
                                ("position_acceleration", 0xCC),
                                ("depowered_speed", 0xD0),
                                ("depowered_acceleration", 0xD4),
                                ("delay_seconds", 0x10C),
                            ] {
                                let value = r.f32(offset);
                                if value.is_finite() && value >= 0.0 {
                                    machine[key] = json!(value);
                                }
                            }
                        }
                        entry["h2_door"]["collision"] = Value::Array(part_bsps(cache, &object, &look, dir, &mut notes, false)?);
                        if let Some(shape) = super::joints::machine_shape(cache, &object, &o.nodes) {
                            entry["h2_door"]["physics_shape"] = shape;
                        }
                        // Its sounds (mach: open 0xDC, close 0xE4, opened
                        // 0xEC, closed 0xF4), staged as one-shots.
                        for (key, off) in [("open", 0xDCusize), ("close", 0xE4), ("opened", 0xEC), ("closed", 0xF4)] {
                            if let Some(id) = object.root.tagref(off).and_then(|r| cache.follow(r)).and_then(|t| sounds.sound(&t, false)) {
                                entry["h2_door"]["sounds"][key] = json!(id);
                            }
                        }
                        // A multipart machine can raise several sounds in
                        // the same frame. The simulation drives its position,
                        // so keep the fraction of the motion, not wall time.
                        let mut cues = Vec::new();
                        for ev in crate::h2::animation::gear_events(cache, &object, 1.0) {
                            if ev.t > 1.0 {
                                continue;
                            }
                            let Some(id) = sounds.sound(&ev.sound, false) else { continue };
                            let mut markers = marker_instances(cache, &object, ev.marker, scale);
                            if markers.is_empty() {
                                markers.push(([0.0; 3], [1.0, 0.0, 0.0], None));
                            }
                            for (offset, _, node) in markers {
                                cues.push(json!({"phase": ev.t, "sound": id, "node": node, "offset": offset}));
                            }
                        }
                        if !cues.is_empty() {
                            entry["h2_door"]["cues"] = json!(cues);
                        }
                    }
                    Err(why) => notes.push(format!("{}: its opening not read: {why}", object.name())),
                }
            }
            if group != "mach" {
                if let Some(cc) = change_colors(&object, &e, &look.variant, dressed) {
                    entry["change_colors"] = cc;
                }
                // What Halo 2 does with it (crate::h2::props): a prop whose
                // physics model has a moving rigid body is a physics object
                // (tools/level/upgrade_ce_map.py makes it one); its damage
                // info's vitality and responses, with the sounds and decals
                // their effects play (staged as one-shots), say how it
                // breaks; its functions are what its shaders animate by.
                if let Some(p) = crate::h2::props::physics(cache, &object) {
                    entry["h2_physics"] = json!({"mass": p.mass, "motion": p.motion, "bodies": p.bodies, "constraints": p.constraints});
                    if group == "bloc" && p.constraints > 0 && scale == 1.0 {
                        if let Some(mut rig) = super::joints::read(cache, &object) {
                            let parts = part_bsps(cache, &object, &look, dir, &mut notes, true)?;
                            if !parts.is_empty() {
                                rig["collision"] = Value::Array(parts);
                                entry["h2_jointed"] = rig;
                            }
                        }
                    }
                }
                if let Some(d) = crate::h2::props::damage(cache, &object) {
                    let responses: Vec<Value> = d
                        .responses
                        .iter()
                        .map(|r| {
                            let mut v = json!({
                                "section": r.section, "threshold": r.threshold, "flags": r.flags, "delay": r.delay,
                                "effect": r.effect.as_ref().map(|t| t.name()),
                                "damage_effect": r.damage_effect.as_ref().map(|t| t.name()),
                            });
                            if let Some(blast) = r.damage_effect.as_ref().and_then(crate::h2::props::blast) {
                                v["blast"] = json!(blast);
                            }
                            if let Some(fx) = &r.effect {
                                let snds: Vec<String> = crate::h2::props::references(cache, fx, b"snd!")
                                    .iter()
                                    .filter_map(|s| sounds.sound(s, false))
                                    .collect();
                                let decals: Vec<&str> =
                                    crate::h2::props::references(cache, fx, b"deca").iter().map(|t| t.name()).collect();
                                v["sounds"] = json!(snds);
                                v["decals"] = json!(decals);
                            }
                            v
                        })
                        .collect();
                    entry["h2_damage"] = json!({"vitality": d.vitality, "responses": responses});
                }
                let functions = crate::h2::props::functions(&object);
                if !functions.is_empty() {
                    entry["h2_functions"] = json!(functions);
                }
            }
            if door || group == "bloc" {
                let inputs = glow_inputs(&object);
                if inputs.as_object().is_some_and(|v| !v.is_empty()) {
                    entry["h2_glow_inputs"] = inputs;
                }
            }
            if let Some(model) = object_model(cache, &object, &mut notes) {
                let jmad = object_jmad(cache, &object);
                if let Some(record) = render.model_look(&model, jmad.as_ref(), object.name(), group, scale, &look)? {
                    entry["model"] = record["gltf"].clone();
                    if let Some(stencils) = record["gltf"].as_str().and_then(|path| render.stencils(path, e.u32(0x28))) {
                        entry["h2_stencils"] = stencils;
                    }
                    if record["skeletal"].as_bool().unwrap_or(false) {
                        entry["skeletal"] = json!(true);
                    }
                    if let Some(ref g) = jmad {
                        let used_rigid = record["has_rigid_node_skin"].as_bool().unwrap_or(false);
                        let (graph_sum, rigid_acc) = jmad_summaries
                            .entry(g.name().to_string())
                            .or_insert_with(|| (crate::h2::animation::decode_graph_summary(g, &[], 32), false));
                        *rigid_acc |= used_rigid;
                        entry["animation_graph"] = graph_sum.to_manifest_json_with_skin(*rigid_acc, false);
                    }
                }
            }
            if let Some(turn) = &turn {
                entry["h2_motion"] = turn.to_json();
                if let Some(bsp) = machine_bsp(cache, &object, &look, dir, &mut notes)? {
                    entry["h2_motion"]["bsp"] = json!(bsp);
                }
                // The sounds its turn raises (the antennas' starts and
                // stops), as one-shots.
                let events: Vec<Value> = crate::h2::animation::gear_events(cache, &object, turn.period)
                    .iter()
                    .filter_map(|ev| sounds.sound(&ev.sound, false).map(|s| json!([(ev.t * 1000.0).round() / 1000.0, s])))
                    .collect();
                if !events.is_empty() {
                    entry["h2_motion"]["events"] = json!(events);
                }
            }
            let lights = object_lights(cache, &object, scale, render);
            if !lights.is_empty() {
                entry["lights"] = json!(lights);
            }
            for (gname, attachment, fx_tag) in effect::object_vfx_refs(cache, &object) {
                // World furniture only: a vehicle's or a character's effects
                // are its own to raise.
                if !matches!(group, "scen" | "mach" | "bloc") {
                    continue;
                }
                let parsed = if gname == "effe" {
                    effect::parse_effect_with_emission(cache, &fx_tag)
                } else {
                    effect::parse_emitter(cache, &fx_tag).map(|d| (d, None))
                };
                let Some((descriptor, emission)) = parsed else { continue };
                let obj_pos = e.vec3(0x08);
                let obj_rot = e.vec3(0x14);
                let marker = emission.map_or(attachment, |s| s.marker);
                let mut xfs = emission.map(|s| placed_emission(cache, &object, scale, obj_pos, obj_rot, s)).unwrap_or_default();
                let suggested = descriptor.suggested_niagara.filter(|_| !xfs.is_empty());
                if xfs.is_empty() {
                    // Keep the inventory of undrawn attachments, including
                    // light volumes. Never draw a missing socket at the pivot.
                    let rotation = crate::h4::stage::halo_euler_to_ue_frotator(obj_rot);
                    for (p, _, _) in marker_instances(cache, &object, marker, scale) {
                        xfs.push((crate::h1::cinematic::halo_offset_to_world(obj_pos, obj_rot, p), rotation));
                    }
                    if xfs.is_empty() {
                        xfs.push((obj_pos, rotation));
                    }
                    *undrawn_vfx.entry(fx_tag.name().to_string()).or_default() += xfs.len();
                }
                for (wpos, rotation) in xfs {
                    let mut fx = json!({
                        "id": format!("placed_{}_{}_{}", group, placed_vfx.len(), sanitize(fx_tag.name())),
                        "tag_class": gname,
                        "tag_path": fx_tag.name(),
                        "source_name": fx_tag.name(),
                        "marker": marker,
                        "suggested_niagara": suggested,
                        "pos": wpos,
                        "rotation_deg": rotation,
                        "scale_hint": scale.clamp(0.25, 4.0),
                        "bitmaps": descriptor.bitmaps,
                        "world_placed": true,
                    });
                    if let Some(color) = descriptor.color {
                        fx["color"] = json!(color);
                    }
                    placed_vfx.push(fx);
                }
            }
            let machine = entry.get("h2_door").map(|_| entries.len());
            sounds.placed_object(&object, e.vec3(0x08), e.vec3(0x14), scale, machine);
            entries.push(entry);
            count(summary, match group { "scen" => "scenery", "bipd" => "biped", "bloc" => "crate", "ctrl" => "control", _ => "machine" });
        }
    }

    for (what, n) in skipped {
        notes.push(format!("{n} x {what} not placed"));
    }
    if !undrawn_vfx.is_empty() {
        let list: Vec<String> = undrawn_vfx.iter().map(|(name, n)| format!("{n} x {name}")).collect();
        notes.push(format!(
            "{} of {} placed effect(s) not drawn, no particle system being near them: {}",
            undrawn_vfx.values().sum::<usize>(),
            placed_vfx.len(),
            list.join(", "),
        ));
    }

    // Placed scenario lights (`scnr +0xE8`, stride `0x6C`, palette `scnr +0xF0` stride `0x28`).
    let light_palette = root.block(0xF0, 0x28);
    for el in root.block(0xE8, 0x6C).iter() {
        let idx = el.i16(0x00);
        if idx < 0 {
            continue;
        }
        let Some(pal) = light_palette.get(idx as usize) else {
            continue;
        };
        let Some(ligh) = pal
            .tagref(0x00)
            .filter(|r| r.group == Group::new(b"ligh"))
            .and_then(|r| cache.follow(r))
        else {
            continue;
        };
        let geometry = super::light::ScenarioLight::read(el, ligh.root);
        let Some(mut lj) = build_h2_light_json(
            cache,
            &ligh,
            [0.0, 0.0, 0.0],
            geometry.local_direction(el.vec3(0x14)),
            "",
            render,
        ) else {
            continue;
        };
        lj["h2"]["type"] = json!(geometry.kind);
        let placed_radius = if geometry.aim.is_some() {
            lj["h2"]["fov_rad"] = json!(geometry.fov_rad);
            lj["h2"]["falloff_distance"] = json!(geometry.falloff);
            lj["cutoff_distance"] = json!(geometry.cutoff);
            geometry.cutoff
        } else {
            el.f32(0x68)
        };
        if placed_radius.is_finite() && placed_radius > 0.0 {
            lj["radius"] = json!(placed_radius);
        }
        entries.push(json!({
            "kind": "light",
            "asset": ligh.name(),
            "tag_class": "ligh",
            "model": Value::Null,
            "skeletal": false,
            "origin_offset": [0.0, 0.0, 0.0],
            "pos": el.vec3(0x08),
            "rot": el.vec3(0x14),
            "scale": 1.0,
            "lights": [lj],
        }));
        count(summary, "light");
    }

    // The first sky, at the origin (sky render model ref at 0x00).
    if let Some(sky) = root.block(0x08, 0x08).get(0).and_then(|s| follow(cache, s, 0x00, &mut notes)) {
        if let Some(model) = follow(cache, sky.root, 0x00, &mut notes) {
            if let Some(record) = render.model(&model, None, sky.name(), "sky", 1.0)? {
                let mut entry = json!({
                    "kind": "sky", "asset": sky.name(), "tag_class": "sky", "model": record["gltf"],
                    "skeletal": false, "origin_offset": [0.0, 0.0, 0.0], "pos": [0.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0],
                });
                sky_lighting(&sky, &mut entry);
                // Keep the picture with its own light. The staged yaw
                // already includes the sky's rotation.
                for (data, light) in sky.root.block(0x78, 0x34).iter().zip(entry["lights"].as_array_mut().unwrap()) {
                    if let Some(flare) = data
                        .tagref(0x14)
                        .filter(|r| r.group == Group::new(b"lens"))
                        .and_then(|r| cache.follow(r))
                        .and_then(|lens| stage_h2_lens_flare(cache, &lens, render))
                    {
                        light["lens_flare"] = flare;
                    }
                }
                entries.push(entry);
                count(summary, "sky");
            }
        }
    }

    let player_starts: Vec<Value> = root
        .block(0x100, 0x34)
        .iter()
        .map(|s| {
            let pos = s.vec3(0x00);
            json!({
                "pos": pos, "facing": s.f32(0x0C), "team": side(pos, s.i16(0x10)), "h2_team": s.i16(0x10),
                "bsp_index": s.i16(0x12),
                "game_types": (0..4).map(|k| game_type(s.i16(0x14 + 2 * k))).collect::<Vec<_>>(),
                "spawn_types": (0..4).map(|k| spawn_type(s.i16(0x1C + 2 * k))).collect::<Vec<_>>(),
            })
        })
        .collect();
    let netgame_flags: Vec<Value> = root
        .block(0x118, 0x20)
        .iter()
        .map(|f| {
            let t = f.i16(0x10);
            let mut v = json!({
                "pos": f.vec3(0x00), "facing": f.f32(0x0C), "type": flag_type(t), "h2_type": t,
                "team": f.i16(0x12), "identifier": f.i16(0x14), "weapon_group": 0,
            });
            match t {
                // Low three bits select multi, one-sided and neutral play.
                0..=3 => v["variant_mask"] = json!(f.u16(0x16)),
                // Teleporters pair source and destination by identifier.
                7 | 8 => v["channel"] = json!(f.i16(0x14)),
                // A hill is the ring of flags of one type, 11 hill 0 to 18 hill 7;
                // halo2ue's hill flags carry the hill in `team` too, which the
                // level generator reads.
                11..=18 => {
                    v["hill_index"] = json!(t - 11);
                    v["team"] = json!(t - 11);
                }
                _ => {}
            }
            v
        })
        .collect();
    // Decals (+0x138, 0x10: i16 palette index, i8 yaw, i8 pitch, position
    // 0x04) from the palette (+0x140: `deca` references). A `deca`: u16
    // flags, u16 type (0 scratch .. 3 painted sign), u16 layer at 0x04 (0
    // lit alpha blend prelight, 1 lit alpha blend, 2 double multiply, 3
    // multiply, 4 max, 5 add), radius 0x10 (world units), bitmap 0x88. Zanzibar's caution and safety signs;
    // tools/level/gen_ce_level.py lays each on the nearest surface.
    let origins = super::decal::Origins::new(bsps);
    let mut decals = Vec::new();
    for (d, slot) in super::decal::placed(root) {
        let Some(deca) = follow(cache, slot, 0x00, &mut notes) else { continue };
        let Some(bitm) = deca.root.tagref(0x88).and_then(|r| cache.follow(r)) else { continue };
        let layer = deca.root.u16(0x04);
        let Some(mark) = super::decal::mark(d, deca.root, &bitm, &origins) else {
            notes.push(format!("{} has no usable decal picture", deca.name()));
            continue;
        };
        let Some(texture) = render.decal_picture(&bitm, layer, mark.image, mark.crop) else { continue };
        decals.push(json!({
            "pos": d.vec3(0x04), "radius": mark.radius, "texture": texture,
            "aspect": mark.size[1] / mark.size[0], "layer": layer, "tag_path": deca.name(),
            "projection": {"cast": mark.cast, "turn": mark.turn, "size": mark.size, "center": mark.center},
            "yaw": d.u8(0x02) as i8, "pitch": d.u8(0x03) as i8,
            // CE's framebuffer blend: max (4) and add (5) as add, the rest
            // (the multiplies baked) alpha blended.
            "blend_function": if matches!(layer, 4 | 5) { 3 } else { 0 },
        }));
    }
    if !decals.is_empty() {
        notes.push(format!("{} decal(s)", decals.len()));
    }
    if !lifts.is_empty() {
        notes.push(format!("{} lift(s)", lifts.len()));
    }
    let starting = starting_equipment(cache, root, &mut notes);
    notes.push(format!("{} starting equipment entr{}", starting.len(), if starting.len() == 1 { "y" } else { "ies" }));

    // `player_starting_profiles` (`scnr + 0xF8`, stride `0x44`).
    let starting_profiles: Vec<Value> = root
        .block(0xF8, 0x44)
        .iter()
        .map(|p| {
            let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
            let prim = p.tagref(0x28).map(|r| r.name().to_string()).filter(|s| !s.is_empty());
            let sec = p.tagref(0x34).map(|r| r.name().to_string()).filter(|s| !s.is_empty());
            json!({
                "name": cstr_lossy(p.bytes(0x00, 32)),
                "starting_health_damage": clean(p.f32(0x20)),
                "starting_shield_damage": clean(p.f32(0x24)),
                "primary_weapon": prim,
                "primary_rounds_loaded": p.i16(0x30),
                "primary_rounds_total": p.i16(0x32),
                "secondary_weapon": sec,
                "secondary_rounds_loaded": p.i16(0x3C),
                "secondary_rounds_total": p.i16(0x3E),
                "frag_grenades": p.u8(0x40),
                "plasma_grenades": p.u8(0x41),
            })
        })
        .collect();

    // `trigger_volumes` (`scnr + 0x108`, stride `0x44`).
    let trigger_volumes: Vec<Value> = root
        .block(0x108, 0x44)
        .iter()
        .map(|v| {
            let kill_idx = v.i16(0x40);
            json!({
                "name": v.sid(0x00),
                "object_name_index": v.i16(0x04),
                "node_name": v.sid(0x08),
                "forward": v.vec3(0x0C),
                "up": v.vec3(0x18),
                "pos": v.vec3(0x24),
                "extents": v.vec3(0x30),
                "kill_trigger_volume_index": kill_idx,
                "is_kill": kill_idx >= 0,
                "is_safe": false,
            })
        })
        .collect();

    summary.notes.extend(notes);
    let anim_graphs: Vec<Value> = jmad_summaries
        .into_values()
        .map(|(s, used_rigid)| s.to_manifest_json_with_skin(used_rigid, false))
        .collect();
    for d in crate::h2::effect::collect_vfx_descriptors(cache) {
        placed_vfx.push(json!(d));
    }
    let mut placement_doc = json!({
        "world_unit_meters": 3.048,
        "rotation_convention": "halo_yaw_pitch_roll_radians",
        "entries": entries,
        "player_starts": player_starts,
        "spawn_zones": spawn_zones(root),
        "starting_equipment": starting,
        "netgame_flags": netgame_flags,
        "decals": decals,
        "lifts": lifts,
        "object_names": object_names,
        "device_groups": device_groups,
        "starting_profiles": starting_profiles,
        "trigger_volumes": trigger_volumes,
    });
    crate::locations::stage(&mut placement_doc, crate::locations::halo2(&cache.map), &mut summary.notes);
    if !placed_vfx.is_empty() {
        placement_doc["vfx_descriptors"] = json!(placed_vfx);
    }
    Ok((placement_doc, anim_graphs))
}

/// The sky's light, ambient and fog, in the terms halo2ue gives a CE
/// sky's (which tools/level/gen_ce_level.py and ce_material_spec.py read):
/// each light's yaw and pitch (radians, towards the sun), its radiosity
/// colour and power, the disc's angular diameter and whether it lights
/// exteriors and the lightmaps (radiosity flags bits 0 and 2: Lockout's
/// light has neither set, and its lightmaps were lit by the sky model, so
/// the generator falls back to the lightmaps' own incident directions); the
/// outdoor ambient colour (power 1) when it is not black; the atmospheric
/// fog's colour, maximum density and start and opaque distances (world
/// units). Sky tag: outdoor ambient 0x34, atmospheric fog block 0x48 (0x18:
/// colour, density 0x0C, start 0x10, opaque 0x14), sky fog block 0x58
/// (0x10: colour, density 0x0C), lights 0x78 (0x34: yaw
/// 0x0C, pitch 0x10, radiosity block 0x2C (0x28: flags, colour 0x04, power
/// 0x10, diameter 0x24)), rotation 0x80.
///
/// The atmospheric fog leaves the sky clear, however dense it is: only the
/// sky fog block covers it on these maps (a light can add fog of its own,
/// 0x1C and 0x24, empty on all 25), as `sky_fog` (halo2.dll 0x762230 and 0x7645c0
/// keep the two apart, and the full-screen pixel shader at 0xb62af0 goes
/// from the one to the other by the depth cubed, so a sky pixel, which
/// writes no depth, has the sky fog alone). Two maps have one, in the
/// atmospheric fog's own colour: Backwash at density 1, Tombstone at 0.15.
/// Headlong has none under an atmospheric fog of density 1.
///
/// The rotation (radians, counter-clockwise from above: 190 degrees on
/// Headlong, 90 on District, 0 on the other maps) turns the whole sky, its
/// model and its lights alike (halo2.dll 0x7ecd30 and 0x7ed130 the model,
/// 0x7ed3e0 a light's direction). A light's yaw is written already turned,
/// as every reader of it wants the direction in the world, and the model's
/// turn is the entry's `rot`, which merge_ce_scene.py gives the sky's mesh:
/// nothing that reads the lights may add `rot` to them.
fn sky_lighting(sky: &Tag<'_>, entry: &mut Value) {
    let s = sky.root;
    // A movement scale of zero anchors the mesh to the world. Keep the
    // render scale so nearby cliffs retain their distance and parallax.
    // Moving skies still use the viewer-centred dome in merge_ce_scene.
    let scale = s.f32(0x14);
    if s.f32(0x18) == 0.0 && scale.is_finite() && scale > 0.0 {
        entry["world_scale"] = json!(scale);
        // Draw behind the level even where clouds and cliffs overlap.
        entry["sky_backdrop"] = json!(true);
    }
    let turn = s.f32(0x80);
    entry["rot"] = json!([turn, 0.0, 0.0]);
    let lights: Vec<Value> = s
        .block(0x78, 0x34)
        .iter()
        .map(|l| {
            let r = l.block(0x2C, 0x28).get(0);
            let flags = r.map(|r| r.u32(0)).unwrap_or(0);
            json!({
                "yaw": l.f32(0x0C) + turn, "pitch": l.f32(0x10),
                "color": r.map(|r| r.vec3(0x04)).unwrap_or([1.0, 1.0, 1.0]),
                "power": r.map(|r| r.f32(0x10)).unwrap_or(0.0),
                "diameter": r.map(|r| r.f32(0x24)).unwrap_or(0.0),
                "affects_exteriors": flags & 1 != 0 && flags & 4 != 0,
                "affects_interiors": flags & 2 != 0,
                "h2_radiosity_flags": flags,
            })
        })
        .collect();
    entry["lights"] = json!(lights);
    sky_atmosphere(s, entry);
    if let Some(f) = s.block(0x58, 0x10).get(0) {
        entry["sky_fog"] = json!({"color": f.vec3(0x00), "density": f.f32(0x0C)});
    }
}

fn sky_atmosphere(s: Struct<'_>, entry: &mut Value) {
    // Halo 2 stores the ambient as a colour alone; CE pairs its colour with
    // a power, about 0.2 on its maps (Blood Gulch's 0.2 is the level
    // generator's reference). Given as power 1, Ascension's (0.62, 0.64,
    // 0.71) lit the player 3.8 times too bright (sun 30, sky light 11).
    let ambient = s.vec3(0x34);
    if ambient.iter().any(|&c| c > 0.0) {
        entry["outdoor_ambient"] = json!({"color": ambient, "power": 0.2});
    }
    if let Some(f) = s.block(0x48, 0x18).get(0) {
        entry["outdoor_fog"] = json!({
            "color": f.vec3(0x00), "max_density": f.f32(0x0C),
            "start_distance": f.f32(0x10), "opaque_distance": f.f32(0x14),
        });
    }
}

fn rotate_quat(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let n2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if !n2.is_finite() || n2 < 1e-12 {
        return v;
    }
    let s = 1.0 / n2.sqrt();
    let (qx, qy, qz, qw) = (q[0] * s, q[1] * s, q[2] * s, q[3] * s);
    let (tx, ty, tz) = (
        2.0 * (qy * v[2] - qz * v[1]),
        2.0 * (qz * v[0] - qx * v[2]),
        2.0 * (qx * v[1] - qy * v[0]),
    );
    [
        v[0] + qw * tx + (qy * tz - qz * ty),
        v[1] + qw * ty + (qz * tx - qx * tz),
        v[2] + qw * tz + (qx * ty - qy * tx),
    ]
}

fn norm_dir(v: [f32; 3]) -> [f32; 3] {
    let n2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if n2.is_finite() && n2 > 1e-12 {
        let s = 1.0 / n2.sqrt();
        [v[0] * s, v[1] * s, v[2] * s]
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// Positions in world units and Niagara rotations in degrees for one
/// looping effect. Its particle system chooses the socket, even on an
/// attachment whose own marker is empty or names a different socket.
fn placed_emission(
    cache: &Cache,
    object: &Tag<'_>,
    scale: f32,
    pos: [f32; 3],
    rot: [f32; 3],
    source: Emission<'_>,
) -> Vec<([f32; 3], [f32; 3])> {
    if !pos.iter().chain(&rot).all(|v| v.is_finite()) {
        return Vec::new();
    }
    let object_up = rotate_euler(rot, [0.0, 0.0, 1.0]);
    let rotation = |dir: [f32; 3]| {
        // Preserve the system's roll about its axis when the object
        // already points Niagara's +Z along the emission direction.
        if dir.iter().zip(object_up).all(|(a, b)| (a - b).abs() < 1e-5) {
            crate::h4::stage::halo_euler_to_ue_frotator(rot)
        } else {
            crate::h4::stage::halo_dir_to_ue_z_rot_deg(dir)
        }
    };
    let Emission { marker, offset, direction } = source;
    if matches!(marker, "up" | "gravity") {
        // These vectors start at the object origin in world space. Forward
        // is vertical, left is +X, and the third axis follows their sign.
        let sign = if marker == "up" { 1.0 } else { -1.0 };
        let world = |[x, y, z]: [f32; 3]| [y, sign * z, sign * x];
        let delta = world(offset);
        return vec![(std::array::from_fn(|i| pos[i] + delta[i]), rotation(world(direction)))];
    }
    let mut markers = marker_points(cache, object, marker, scale, offset, direction);
    if markers.is_empty() && marker == "root" {
        markers.push((offset, direction, None));
    }
    markers.into_iter().map(|(p, d, _)| {
        (crate::h1::cinematic::halo_offset_to_world(pos, rot, p), rotation(rotate_euler(rot, d)))
    }).collect()
}

pub(super) type MarkerInstance<'c> = ([f32; 3], [f32; 3], Option<&'c str>);

pub(super) fn marker_instances<'c>(
    cache: &'c Cache,
    object: &Tag<'c>,
    marker: &str,
    scale: f32,
) -> Vec<MarkerInstance<'c>> {
    marker_points(cache, object, marker, scale, [0.0; 3], [1.0, 0.0, 0.0])
}

/// Transform a point and direction from each named marker's frame into
/// object space. The placement scales the marker's position on the model.
/// An emitter's translation from that marker is already in world units.
/// A marker group (`mode +0x58`, stride 0x0C) holds its name and instances
/// (stride 0x24, node +0x02, position +0x04, quaternion +0x10).
fn marker_points<'c>(
    cache: &'c Cache,
    object: &Tag<'c>,
    marker: &str,
    scale: f32,
    offset: [f32; 3],
    direction: [f32; 3],
) -> Vec<MarkerInstance<'c>> {
    let mut out = Vec::new();
    if marker.is_empty() {
        return out;
    }
    let Some(hlmt) = object.root.tagref(0x34).and_then(|r| cache.follow(r)) else { return out };
    let Some(mode) = hlmt.root.tagref(0x00).and_then(|r| cache.follow(r)) else { return out };
    let poses = rest_pose(&mode);
    for mg in mode.root.block(0x58, 0x0C).iter() {
        if mg.sid(0x00) != marker {
            continue;
        }
        for inst in mg.block(0x04, 0x24).iter() {
            let node = inst.u8(0x02) as i8;
            let pose = usize::try_from(node).ok().and_then(|i| poses.get(i));
            let rotate = |v: [f32; 3]| {
                pose.map_or(v, |(r, _)| std::array::from_fn(|i| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2]))
            };
            let q = [inst.f32(0x10), inst.f32(0x14), inst.f32(0x18), inst.f32(0x1C)];
            let local = rotate(inst.vec3(0x04));
            let mut p: [f32; 3] = std::array::from_fn(|i| pose.map_or(local[i], |(_, t)| local[i] + t[i]) * scale);
            if offset != [0.0; 3] {
                let delta = rotate(rotate_quat(q, offset));
                p = std::array::from_fn(|i| p[i] + delta[i]);
            }
            let d = norm_dir(rotate(rotate_quat(q, direction)));
            if p.iter().all(|v| v.is_finite()) {
                let name = usize::try_from(node).ok().and_then(|i| mode.root.block(0x48, 0x60).get(i)).map(|n| n.sid(0));
                out.push((p, d, name));
            }
        }
    }
    out
}

/// CE/Halo 2 object Euler rotation (yaw Z, pitch Y, roll X).
pub(crate) fn rotate_euler(rot: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let (sy, cy) = rot[0].sin_cos();
    let (sp, cp) = rot[1].sin_cos();
    let (sr, cr) = rot[2].sin_cos();
    let (x1, y1, z1) = (cy * v[0] - sy * v[1], sy * v[0] + cy * v[1], v[2]);
    let (x2, y2, z2) = (cp * x1 - sp * z1, y1, sp * x1 + cp * z1);
    [x2, cr * y2 - sr * z2, sr * y2 + cr * z2]
}

/// Only the first reflection uses the lens aspect. Keep its ordinal even
/// when a preceding picture could not be staged.
fn flare_parts(root: Struct<'_>, mut picture: impl FnMut(usize) -> Option<String>) -> Option<Value> {
    let nonnegative = |v: f32, fallback| if v.is_finite() && v >= 0.0 { v } else { fallback };
    let scale = |v: f32| if v.is_finite() && v > 0.0 { v } else { 1.0 };
    let mut reflections = Vec::new();
    for (ordinal, rf) in root.block(0x40, 0x30).iter().enumerate() {
        let Ok(index) = usize::try_from(rf.i16(0x04)) else { continue };
        let Some(bitmap) = picture(index) else { continue };
        let flags = rf.u16(0);
        let pos = rf.f32(0x08);
        reflections.push(json!({
            "bitmap": bitmap, "bitmap_index": index, "corona": ordinal == 0,
            "position": if pos.is_finite() { pos } else { 0.0 },
            "scale_by_distance": flags & 2 != 0,
            "ignore_light_color": flags & 16 != 0,
            "radius": [nonnegative(rf.f32(0x10), 0.0), nonnegative(rf.f32(0x14), 0.0)],
            "brightness": [nonnegative(rf.f32(0x18), 1.0), nonnegative(rf.f32(0x1C), 1.0)],
            "tint_argb": [1.0, nonnegative(rf.f32(0x24), 1.0), nonnegative(rf.f32(0x28), 1.0),
                           nonnegative(rf.f32(0x2C), 1.0)],
        }));
    }
    if reflections.is_empty() {
        return None;
    }
    Some(json!({
        "horizontal_scale": scale(root.f32(0x34)),
        "vertical_scale": scale(root.f32(0x38)),
        "fade_distance": [nonnegative(root.f32(0x18), 0.0), nonnegative(root.f32(0x1C), 0.0)],
        "reflections": reflections,
    }))
}

fn stage_h2_lens_flare<'c>(cache: &'c Cache, lens: &Tag<'c>, render: &mut Renderer<'c>) -> Option<Value> {
    let bitm = lens.root.tagref(0x20).filter(|r| r.group == Group::new(b"bitm")).and_then(|r| cache.follow(r))?;
    let mut flare = flare_parts(lens.root, |index| render.stage_bitmap_submap(&bitm, index))?;
    flare["tag_path"] = json!(lens.name());
    Some(flare)
}

fn build_h2_light_json<'c>(
    cache: &'c Cache,
    ligh: &Tag<'c>,
    offset: [f32; 3],
    direction: [f32; 3],
    marker: &str,
    render: &mut Renderer<'c>,
) -> Option<Value> {
    let r = ligh.root;
    let ltype = r.u16(0x04);
    let rad = r.f32(0x18).max(r.f32(0x1C));
    let cutoff = r.f32(0x30);
    let radius = if ltype == 2 && cutoff.is_finite() && cutoff > 0.0 {
        cutoff
    } else if rad.is_finite() && rad > 0.0 {
        rad
    } else if cutoff.is_finite() && cutoff > 0.0 {
        cutoff
    } else {
        4.0
    };
    let lens_flare = r
        .tagref(0x90)
        .filter(|r| r.group == Group::new(b"lens"))
        .and_then(|r| cache.follow(r))
        .and_then(|lens| stage_h2_lens_flare(cache, &lens, render));
    let color = r.vec3(0x64);
    let color = if color.iter().all(|v| v.is_finite()) && color.iter().any(|&v| v > 0.0) {
        color
    } else {
        r.vec3(0x4C)
    };
    let has_valid_color = color.iter().all(|v| v.is_finite()) && color.iter().any(|&v| v > 0.0);
    if !has_valid_color && lens_flare.is_none() {
        return None;
    }
    let color = if has_valid_color { color } else { [1.0, 1.0, 1.0] };
    let b_lo = r.f32(0x70);
    let b_hi = r.f32(0x74);
    let brightness = if !has_valid_color {
        0.0
    } else if b_hi.is_finite() && b_hi > 0.0 {
        if b_lo.is_finite() && b_lo > 0.0 { 0.5 * (b_lo + b_hi) } else { b_hi }
    } else if b_lo.is_finite() && b_lo > 0.0 {
        b_lo
    } else {
        1.0
    };
    let mut obj = json!({
        "tag_path": ligh.name(),
        "marker": marker,
        "offset": offset,
        "direction": direction,
        "radius": radius,
        "cutoff_distance": if cutoff.is_finite() && cutoff > 0.0 { cutoff } else { radius },
        "color_rgb": color,
        "intensity": brightness,
        "h2": {
            "flags": r.u32(0x00),
            "type": ltype,
            "fov_rad": r.f32(0x28),
            "falloff_distance": r.f32(0x2C),
        },
    });
    if let Some(lf) = lens_flare {
        obj["lens_flare"] = lf;
    }
    Some(obj)
}

/// Static `ligh` and standalone `lens` attachments on a Halo 2 object (`obje +0x94`, stride `0x18`:
/// tagref at `+0x00`, marker sid at `+0x08`). Binary-verified on `zanzibar.map`
/// (`hinge_spot`, `sphere_white`): `ligh` flags u32 `+0x00`, type u16 `+0x04`
/// (0 sphere, 1 orthogonal, 2 project spot, 3 pyramid), radius bounds f32x2
/// `+0x18..+0x20`, fov f32 `+0x28`, falloff/cutoff `+0x2C/+0x30`, diffuse
/// colour `+0x64..+0x70`, brightness bounds `+0x70..+0x78`.
fn object_lights<'c>(cache: &'c Cache, object: &Tag<'c>, scale: f32, render: &mut Renderer<'c>) -> Vec<Value> {
    let mut out = Vec::new();
    for a in object.root.block(0x94, 0x18).iter() {
        let Some(attachment) = a.tagref(0x00).filter(|r| r.group == Group::new(b"ligh") || r.group == Group::new(b"lens")) else {
            continue;
        };
        let Some(tag) = cache.follow(attachment) else { continue };
        let marker = a.sid(0x08);
        let transforms = {
            let v = marker_instances(cache, object, marker, scale);
            if v.is_empty() { vec![([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], None)] } else { v }
        };
        if attachment.group == Group::new(b"lens") {
            // An independent picture at each marker. Zero intensity keeps
            // these out of the light bake and the point light list.
            if let Some(flare) = stage_h2_lens_flare(cache, &tag, render) {
                for (offset, dir, node) in transforms {
                    out.push(json!({
                        "tag_path": tag.name(), "marker": marker, "node": node, "offset": offset, "direction": dir,
                        "color_rgb": [1.0, 1.0, 1.0], "intensity": 0.0, "lens_flare": flare,
                    }));
                }
            }
        } else {
            for (offset, dir, _) in transforms {
                if let Some(lj) = build_h2_light_json(cache, &tag, offset, dir, marker, render) {
                    out.push(lj);
                }
            }
        }
    }
    out
}

/// A placed object's animation graph: object +0x34 (`hlmt`), whose `jmad` ref
/// sits at +0x10.
fn object_jmad<'a>(cache: &'a Cache, object: &Tag<'a>) -> Option<Tag<'a>> {
    let hlmt = object.root.tagref(0x34).and_then(|r| cache.follow(r))?;
    hlmt.root.tagref(0x10).and_then(|r| cache.follow(r))
}

/// A placed object's render model: object +0x34 the model (`hlmt`), whose
/// +0x00 is the render model (`mode`).
fn object_model<'a>(cache: &'a Cache, object: &Tag<'a>, notes: &mut Vec<String>) -> Option<Tag<'a>> {
    let model = follow(cache, object.root, 0x34, notes)?;
    follow(cache, model.root, 0x00, notes)
}

/// The file-name suffix of a scaled copy of a model: `_x2`, `_x2_5`.
pub(crate) fn scale_suffix(scale: f32) -> String {
    if (scale - 1.0).abs() < 1e-4 {
        String::new()
    } else {
        format!("_x{}", format!("{scale}").replace('.', "_"))
    }
}

/// A node's rest-pose transform in object space: rotation (rows) and
/// translation, world units.
type Pose = ([[f32; 3]; 3], [f32; 3]);

/// The rest pose of a render model's nodes (mode +0x48, 0x60 bytes each:
/// name, i16 parent, first child, next sibling, import index; translation
/// in parent space at 0x0C; rotation quaternion (i, j, k, w) at 0x18, the
/// node's forward rotation). A node's object transform is its parent's
/// composed with its own (rotate, then translate); parents precede
/// children. Checked against the stored inverse transforms on 210 models
/// (every one within 1e-3) and against the render meshes of Zanzibar's crane
/// and hinged lights (collision lands on the mesh within 1 cm).
fn rest_pose(mode: &Tag<'_>) -> Vec<Pose> {
    let mut out: Vec<Pose> = Vec::new();
    for n in mode.root.block(0x48, 0x60).iter() {
        let q = [n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)];
        let parent = usize::try_from(n.i16(0x04)).ok().and_then(|p| out.get(p));
        out.push(quat_pose(q, n.vec3(0x0C), parent));
    }
    out
}

/// A node's object pose from its rotation (i, j, k, w), its translation in
/// its parent's space, and its parent's pose.
fn quat_pose([x, y, z, w]: [f32; 4], t: [f32; 3], parent: Option<&Pose>) -> Pose {
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    match parent {
        Some((pr, pt)) => {
            let rr: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| pr[i][k] * r[k][j]).sum()));
            let tt: [f32; 3] = std::array::from_fn(|i| (0..3).map(|k| pr[i][k] * t[k]).sum());
            (rr, [tt[0] + pt[0], tt[1] + pt[1], tt[2] + pt[2]])
        }
        None => (r, t),
    }
}

/// A placed object's change colours A-D in halo2ue's terms
/// (`[{permutations: [{weight, lower, upper}]}]`), each already chosen, as
/// Halo 2 chooses it when it makes the object (halo2.dll 0x8da380): not at
/// random but by the object's position, a draw of
/// fmod(|315.89313 x + 587.12946 y + 744.12415 z + 431.12894 k|, 1) against
/// the permutations' running cut-offs, and a blend of
/// fmod(|y + 0.71211 k|, 1) between the chosen one's lower and upper colour,
/// by hue ([`mix_by_hue`]).
/// The object's permutations (obje +0xAC, 0x10 each: permutations 0x00 of
/// 0x20: weight, lower RGB 0x04, upper RGB 0x10, variant string id 0x1C)
/// carry Halo 2's weights as shares (the panel truck: off-white 0.4, red
/// 0.2, tan 0.2), summed into cut-offs over their total: both of Turf's
/// trucks draw 0.96 and 0.83, tan, as MCC paints them every game. One that
/// names a variant is only for an object in that `variant`: Turf's bins have
/// a colour each for `blue`, `yellow` and `orange`, and all eight stand in
/// their model's first, blue. A slot with none left stays white. A
/// placement that sets a colour itself (`dressed`: a scenery, biped or crate
/// placement; its active change colours, bits at +0x38 after the 0x34-byte
/// header, ARGB at +0x3C) keeps it. Each slot goes out as one permutation of
/// weight 1, so tools/level/merge_ce_scene.py's own draw takes it as it is.
/// `None` when there is no colour.
fn change_colors(object: &Tag<'_>, placement: &Struct<'_>, variant: &str, dressed: bool) -> Option<Value> {
    let slots = object.root.block(0xAC, 0x10);
    let active = if dressed { placement.u32(0x38) } else { 0 };
    let [x, y, z] = placement.vec3(0x08);
    let fixed = |rgb: [f32; 3]| json!({"permutations": [{"weight": 1.0, "lower": rgb, "upper": rgb}]});
    let mut out = Vec::new();
    for k in 0..4usize {
        if active & (1 << k) != 0 {
            let at = 0x3C + 4 * k;
            out.push(fixed([placement.u8(at + 2), placement.u8(at + 1), placement.u8(at)].map(|c| c as f32 / 255.0)));
            continue;
        }
        let mut perms: Vec<Struct<'_>> = slots.get(k).map(|s| s.block(0x00, 0x20).iter().collect()).unwrap_or_default();
        perms.retain(|p| ["", variant].contains(&p.sid(0x1C)));
        let total: f32 = perms.iter().map(|p| p.f32(0)).sum();
        let draw = (x * 315.89313 + y * 587.12946 + z * 744.12415 + k as f32 * 431.12894).abs() % 1.0;
        let blend = (k as f32 * 0.71211 + y).abs() % 1.0;
        let mut running = 0.0;
        let reached = perms.iter().find(|p| {
            running += p.f32(0);
            draw * total <= running
        });
        match reached.or(perms.last()) {
            Some(p) if total > 0.0 => out.push(fixed(mix_by_hue(p.vec3(0x04), p.vec3(0x10), blend).map(|c| c.clamp(0.0, 1.0)))),
            _ => out.push(json!({"permutations": []})),
        }
    }
    while out.last().is_some_and(|s| s["permutations"].as_array().is_some_and(|a| a.is_empty())) {
        out.pop();
    }
    (!out.is_empty()).then(|| json!(out))
}

/// Two colours mixed as Halo 2 mixes a change colour's ends (halo2.dll
/// 0x69a410): hue, saturation and value each on a straight line, the hue the
/// short way round. The way from Headlong's yellow crates to the blue ones
/// leads through green, where a mix of red, green and blue gives grey. A
/// colour with no saturation counts as hue 0.
fn mix_by_hue(from: [f32; 3], to: [f32; 3], t: f32) -> [f32; 3] {
    // Hue in turns, saturation, value.
    let split = |[r, g, b]: [f32; 3]| {
        let value = r.max(g).max(b);
        let range = value - r.min(g).min(b);
        if range <= 0.0 || value <= 0.0 {
            return [0.0, 0.0, value];
        }
        let sixths = match value {
            v if v == r => (g - b) / range,
            v if v == g => (b - r) / range + 2.0,
            _ => (r - g) / range + 4.0,
        };
        [(sixths / 6.0).rem_euclid(1.0), range / value, value]
    };
    let (mut a, mut b) = (split(from), split(to));
    if (a[0] - b[0]).abs() > 0.5 {
        if a[0] < b[0] {
            a[0] += 1.0;
        } else {
            b[0] += 1.0;
        }
    }
    let [hue, saturation, value]: [f32; 3] = std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t);
    // Each channel is full within a sixth of a turn of its own hue, and falls
    // to its least over the next sixth on either side.
    [0.0, 2.0, 4.0].map(|own| {
        let away = (hue * 6.0 - own).rem_euclid(6.0);
        let lit = (away.min(6.0 - away) - 1.0).clamp(0.0, 1.0);
        value * (1.0 - saturation * lit)
    })
}

/// A model's material indices refer to the global palette. Retail multiplayer
/// maps keep it in the shared cache. A standalone map can carry its own.
fn global_materials(cache: &Cache) -> Option<Block<'_>> {
    cache.files().find_map(|file| {
        let entry = file.tags.iter().find(|e| e.group == Group::new(b"matg") && e.address.is_some())?;
        Some(cache.tag(file, entry.datum)?.root.block(0x150, 0xB4))
    })
}

/// A collision face indexes the model's materials in collision-model order.
/// The name at +0 may be local to the model and the one at +0x0C is often
/// empty. Use the resolved global index, including zero (default_material).
fn object_materials(model: Struct<'_>, globals: Option<Block<'_>>) -> Vec<Option<String>> {
    model
        .block(0x58, 0x14)
        .iter()
        .map(|row| {
            let index = usize::try_from(row.i16(0x10)).ok()?;
            let name = globals?.get(index)?.sid(0);
            (!name.is_empty()).then(|| game_material(name).0)
        })
        .collect()
}

/// A placed object's collision model as `collision/<name>.json`: every
/// region's permutation in `look`, each BSP's polygons placed by its node's
/// rest pose (the BSP's vertices are node-local) and fan-split into a flat
/// triangle list (9 floats each, object space, world units). A look whose
/// collision is not every region's first permutation is a file of its own,
/// `<name>__<variant>.json`.
fn stage_object_collision(
    cache: &Cache,
    object: &Tag<'_>,
    look: &Look,
    dir: &Path,
    notes: &mut Vec<String>,
    scale: f32,
    globals: Option<Block<'_>>,
) -> Result<Option<String>, Error> {
    let Some(model) = follow(cache, object.root, 0x34, notes) else { return Ok(None) };
    let Some(coll) = model.root.tagref(0x08).and_then(|r| cache.follow(r)) else {
        // No collision model: the physics model's solid shapes are what
        // Halo 2 collides with (crate::h2::phantom::solid_triangles). All
        // of them: no such prop on MCC's maps has a rigid body its variant
        // leaves out (hlmt region +0x05, permutation +0x06, phmo +0xC0).
        let solid = crate::h2::phantom::solid_triangles(cache, object);
        if solid.is_empty() {
            return Ok(None);
        }
        let tris: Vec<f32> = solid.iter().flat_map(|v| v.map(|x| x * scale)).collect();
        let rel = format!("collision/{}{}.json", sanitize(object.name()), scale_suffix(scale));
        // This geometry is absent from the projectile collision model.
        // An invisible surface alone can still be reached by a line test.
        write_json(&dir.join(&rel), &json!({
            "tag_path": object.name(), "units": "halo_wu", "triangles": tris,
            "source": "phmo", "collision_mode": "physics_only",
        }))?;
        return Ok(Some(rel));
    };
    let poses = follow(cache, model.root, 0x00, notes).map(|mode| rest_pose(&mode)).unwrap_or_default();
    // The collision model's own node list matches the render model's by
    // index (158 of 159 models with both; the odd one is single-node).
    let coll_nodes = coll.root.block(0x2C, 0x0C);
    let materials = object_materials(model.root, globals);
    let mut surface_materials = Vec::new();
    let mut tris = Vec::new();
    let mut unplaced = 0;
    for (r, region) in coll.root.block(0x1C, 0x0C).iter().enumerate() {
        let Some(perm) = look.collision(r).and_then(|p| region.block(0x04, 0x14).get(p)) else { continue };
        for bsp in perm.block(0x04, 0x44).iter() {
            let node = bsp.i16(0).max(0) as usize;
            let pose = poses.get(node).copied();
            if pose.is_none() && (node > 0 || coll_nodes.count > 1) {
                unplaced += 1;
            }
            let c = collision::read(bsp.at(0x04));
            for s in 0..c.surfaces.len() {
                let pts: Vec<[f32; 3]> = c
                    .polygon(s)
                    .into_iter()
                    .map(|v| match pose {
                        Some((r, t)) => std::array::from_fn(|i| (r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2] + t[i]) * scale),
                        None => [v[0] * scale, v[1] * scale, v[2] * scale],
                    })
                    .collect();
                let material = usize::try_from(c.surfaces[s].4).ok().and_then(|i| materials.get(i)).and_then(Option::as_deref);
                for k in 1..pts.len().saturating_sub(1) {
                    surface_materials.push(material);
                    for v in [pts[0], pts[k], pts[k + 1]] {
                        tris.extend_from_slice(&v);
                    }
                }
            }
        }
    }
    if unplaced > 0 {
        notes.push(format!("{}: {unplaced} collision BSP(s) on nodes the render model lacks, left in node space", coll.name()));
    }
    if tris.is_empty() {
        return Ok(None);
    }
    let rel = format!("collision/{}{}{}.json", sanitize(object.name()), scale_suffix(scale), look.collision_suffix());
    let mut data = json!({"tag_path": object.name(), "units": "halo_wu", "triangles": tris, "surface_materials": surface_materials});
    if model.root.tagref(0x20).and_then(|r| cache.follow(r)).is_some_and(super::phantom::only_phantoms) {
        data["collision_mode"] = json!("ray_only");
    }
    write_json(&dir.join(&rel), &data)?;
    Ok(Some(rel))
}

/// A cluster names a BSP plane (high bit set) or a fog in the scenario
/// palette (whole cluster). 0xFF is dry, even though its high bit is set.
fn fog_clusters(bytes: impl Iterator<Item = u8>) -> BTreeMap<u8, Vec<usize>> {
    let mut groups = BTreeMap::<u8, Vec<usize>>::new();
    for (cluster, code) in bytes.enumerate() {
        if code != 0xFF {
            groups.entry(code).or_default().push(cluster);
        }
    }
    groups
}

/// The root table follows the collision leaves in order. Keep empty slots
/// so a leaf index from the 3D tree still names the right cluster.
fn collision_leaf_clusters(sbsp: &Tag<'_>) -> Vec<i16> {
    sbsp.root.block(0x2C, 8).iter().map(|l| l.i16(0)).collect()
}

/// Planes are 24 bytes. A plane picks a palette index at +0, with its
/// equation at +4. A whole cluster has no plane, even when another cluster
/// uses the same fog on one side of a plane (Waterworks).
fn planar_fog_regions(
    cache: &Cache,
    scnr: &Tag<'_>,
    sbsp: &Tag<'_>,
    bsp_idx: usize,
    notes: &mut Vec<String>,
) -> (Vec<Value>, Vec<Value>) {
    let mut planes = Vec::new();
    let mut volumes = Vec::new();
    let all = sbsp.root.block(0x9C, 0xB0);
    let groups = fog_clusters(all.iter().map(|c| c.u8(0x70)));
    if groups.is_empty() {
        return (planes, volumes);
    }
    // Each collision leaf gives the containing cluster. Keep bounding
    // boxes as well for surfaces outside the collision tree.
    let leaf_clusters = collision_leaf_clusters(sbsp);
    for (code, clusters) in groups {
        let (index, equation) = if code & 0x80 != 0 {
            let slot = usize::from(code & 0x7F);
            let Some(p) = sbsp.root.block(0x64, 0x18).get(slot) else {
                notes.push(format!("BSP {bsp_idx} has no fog plane {slot}"));
                continue;
            };
            let [i, j, k] = p.vec3(4);
            (p.i16(0), Some([i, j, k, p.f32(0x10)]))
        } else {
            (i16::from(code), None)
        };
        let entry = usize::try_from(index).ok().and_then(|i| scnr.root.block(0x348, 0x10).get(i));
        let Some(fog) = entry.and_then(|e| e.tagref(0x04)).and_then(|r| cache.follow(r)) else {
            notes.push(format!("BSP {bsp_idx} names missing planar fog {index}"));
            continue;
        };
        let f = fog.root;
        let bounds: Vec<Vec<f32>> = clusters
            .iter()
            .filter_map(|&c| all.get(c))
            .map(|c| (0..6).map(|k| c.f32(0x54 + 4 * k)).collect())
            .collect();
        if clusters.len() < all.count {
            notes.push(format!("planar fog {}: {} of {} clusters are in it", fog.name(), clusters.len(), all.count));
        }
        let mut region = json!({
            "bsp_index": bsp_idx,
            "tag": fog.name(),
            "color": f.vec3(0x24),
            "max_density": f.f32(0x0C),
            "opaque_distance": f.f32(0x10),
            "opaque_depth": f.f32(0x14),
            "clusters": clusters,
            "cluster_bounds": bounds,
            "cluster_count": all.count,
            "leaf_clusters": leaf_clusters,
        });
        if let Some(plane) = equation {
            region["plane"] = json!(plane);
            planes.push(region);
        } else {
            volumes.push(region);
        }
    }
    (planes, volumes)
}

/// Extract one BSP's weather palette (`sbsp + 0x84`, stride `0x88`: `name[32]` @ `+0x00`,
/// `weat` TagRef @ `+0x20`), weather polyhedra (`sbsp + 0x8C`, stride `0x18`: `centre` @ `+0x00`,
/// `radius` @ `+0x0C`, `planes` block @ `+0x10` stride `16`), and cluster weather assignments
/// (`cluster + 0x76` i16).
fn bsp_weather(cache: &Cache, sbsp: &Tag<'_>, bsp_idx: usize) -> Option<Value> {
    let palette = sbsp.root.block(0x84, 0x88);
    let polys_blk = sbsp.root.block(0x8C, 0x18);
    if palette.count == 0 && polys_blk.count == 0 {
        return None;
    }
    let pal: Vec<Value> = palette
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let name = cstr_lossy(w.bytes(0x00, 32));
            let tag_path = w
                .tagref(0x20)
                .and_then(|r| cache.follow(r))
                .map(|t| t.name().to_string())
                .or_else(|| w.tagref(0x20).map(|r| r.name().to_string()).filter(|s| !s.is_empty()));
            json!({ "index": i, "name": name, "tag_path": tag_path })
        })
        .collect();
    let mut wx_uses: BTreeMap<usize, usize> = BTreeMap::new();
    let clusters: Vec<(usize, i16)> = sbsp
        .root
        .block(0x9C, 0xB0)
        .iter()
        .enumerate()
        .filter_map(|(ci, c)| {
            let wi = c.i16(0x76);
            if wi >= 0 {
                *wx_uses.entry(wi as usize).or_insert(0) += 1;
                Some((ci, wi))
            } else {
                None
            }
        })
        .collect();
    let polyhedra: Vec<Value> = polys_blk
        .iter()
        .enumerate()
        .map(|(pi, poly)| {
            let ctr = poly.vec3(0x00);
            let rad = poly.f32(0x0C).max(0.0);
            let planes: Vec<[f32; 4]> = poly
                .block(0x10, 16)
                .iter()
                .map(|pl| [pl.f32(0), pl.f32(4), pl.f32(8), pl.f32(12)])
                .collect();
            json!({
                "index": pi,
                "bsp_index": bsp_idx,
                "centre": ctr,
                "radius": rad,
                "bounds_min": [ctr[0] - rad, ctr[1] - rad, ctr[2] - rad],
                "bounds_max": [ctr[0] + rad, ctr[1] + rad, ctr[2] + rad],
                "planes": planes,
            })
        })
        .collect();
    let systems: Vec<Value> = palette
        .iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let clusters_n = wx_uses.get(&i).copied().unwrap_or(0);
            let name = cstr_lossy(w.bytes(0x00, 32));
            let tag = w.tagref(0x20).filter(|r| r.group == Group::new(b"weat")).and_then(|r| cache.follow(r));
            let tag_path = tag
                .as_ref()
                .map(|t| t.name().to_string())
                .or_else(|| w.tagref(0x20).map(|r| r.name().to_string()).filter(|s| !s.is_empty()));
            let sys = tag_path.clone().or_else(|| (!name.is_empty()).then_some(name.clone()))?;
            // A palette name labels the effect. The weat particle systems
            // decide what falls, even when the path is just the map name.
            let particles: Vec<_> = tag
                .iter()
                .flat_map(|t| t.root.block(0, 0x8C).iter())
                .map(|p| json!({ "type": p.i16(0x6C), "opacity": [p.f32(0x70), p.f32(0x74)] }))
                .collect();
            Some(json!({ "index": i, "name": name, "system": sys, "tag_path": tag_path, "clusters": clusters_n, "particles": particles }))
        })
        .collect();
    Some(json!({
        "bsp_index": bsp_idx,
        "palette": pal,
        "systems": systems,
        "polyhedra_count": polyhedra.len(),
        "polyhedra": polyhedra,
        "plane_convention": "dot_minus_d_le_0",
        "clusters": clusters.iter().map(|&(ci, wi)| json!({ "cluster": ci, "weather_index": wi })).collect::<Vec<_>>(),
    }))
}

/// The map can use one sky model under several lighting conditions.
/// Keep the palette positions, including missing references. Only a sky
/// sharing the first model can change the atmosphere without a mesh swap.
struct ClusterSky {
    direct_only: bool,
    atmosphere: Option<Value>,
}

fn cluster_skies<'a>(cache: &'a Cache, scnr: &Tag<'a>) -> Vec<Option<ClusterSky>> {
    let skies = scnr.root.block(0x08, 8);
    if skies.count < 2 {
        return Vec::new();
    }
    let lookup = |r: Struct<'a>| cache.follow(r.tagref(0)?);
    // Compare resolved entries, since separate cache files can reuse a datum.
    let model = |s: Tag<'a>| cache.follow(s.root.tagref(0)?).map(|m| m.entry);
    let Some(first) = skies.get(0).and_then(lookup).and_then(model) else {
        return Vec::new();
    };
    skies.iter().enumerate().map(|(index, r)| {
        let sky = lookup(r)?;
        let atmosphere = (index != 0 && model(sky).is_some_and(|m| std::ptr::eq(m, first))).then(|| {
            let mut settings = json!({"index": index});
            sky_atmosphere(sky.root, &mut settings);
            settings
        });
        Some(ClusterSky { direct_only: sky.root.u32(0x10) & (1 << 4) != 0, atmosphere })
    }).collect()
}

/// A sky seen through a portal supplies the atmosphere only in the
/// absence of a direct sky. A BSP default, when enabled, is last.
fn cluster_atmosphere(skies: &[Option<ClusterSky>], direct: i8, visible: i8, default: i16) -> Option<&Value> {
    let get = |i: i16| skies.get(usize::try_from(i).ok()?)?.as_ref();
    let chosen = if direct == -1 {
        get(i16::from(visible)).filter(|sky| !sky.direct_only)
    } else {
        get(i16::from(direct))
    };
    chosen.or_else(|| get(default))?.atmosphere.as_ref()
}

/// Build `bsp/clusters_{bsp_idx}.json` for a Halo 2 structure BSP:
/// clusters (`sbsp + 0x9C`, stride `0xB0`: bounds `+0x54..+0x6C`, direct sky
/// `i8 +0x6C`, visible sky `i8 +0x6E`, fog `u8 +0x70`,
/// background_sound `i16 +0x72`, sound_environment `i16 +0x74`, weather `i16 +0x76`,
/// portals block `+0x8C` stride `2`) and cluster portals (`sbsp + 0x5C`, stride `0x24`:
/// back `i16 +0`, front `i16 +2`, centroid `+8`, radius `+20`, flags `+24`, vertices `+0x1C`).
fn build_h2_clusters_json(cache: &Cache, scnr: &Tag<'_>, sbsp: &Tag<'_>, bsp_idx: usize) -> Value {
    let skies = cluster_skies(cache, scnr);
    let default_sky = scnr.root.block(0x210, 0x44).get(bsp_idx)
        .filter(|r| r.u16(0x3C) & 1 != 0)
        .map_or(-1, |r| r.i16(0x40));
    let wx_pal: Vec<Option<String>> = sbsp
        .root
        .block(0x84, 0x88)
        .iter()
        .map(|w| {
            w.tagref(0x20)
                .and_then(|r| cache.follow(r))
                .map(|t| t.name().to_string())
                .or_else(|| {
                    let s = cstr_lossy(w.bytes(0x00, 32));
                    (!s.is_empty()).then_some(s)
                })
        })
        .collect();
    let bg_pal: Vec<Option<String>> = sbsp
        .root
        .block(0xD4, 0x64)
        .iter()
        .map(|p| p.tagref(0x20).and_then(|r| cache.follow(r)).map(|t| t.name().to_string()))
        .collect();
    let env_pal: Vec<Option<String>> = sbsp
        .root
        .block(0xDC, 0x48)
        .iter()
        .map(|p| p.tagref(0x20).and_then(|r| cache.follow(r)).map(|t| t.name().to_string()))
        .collect();

    let portals: Vec<Value> = sbsp
        .root
        .block(0x5C, 0x24)
        .iter()
        .enumerate()
        .map(|(pi, pt)| {
            let back = pt.i16(0);
            let front = pt.i16(2);
            let centroid = pt.vec3(0x08);
            let rad = pt.f32(0x14).max(0.0);
            let mut pmin = [f32::INFINITY; 3];
            let mut pmax = [f32::NEG_INFINITY; 3];
            let mut any_v = false;
            for v in pt.block(0x1C, 12).iter() {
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
            json!({
                "index": pi,
                "bsp_index": bsp_idx,
                "cluster_a": back,
                "cluster_b": front,
                "plane_index": pt.u32(0x04) as i32,
                "centroid": centroid,
                "bounding_radius": rad,
                "flags": pt.u32(0x18),
                "bounds_min": pmin,
                "bounds_max": pmax,
            })
        })
        .collect();

    let clusters_blk = sbsp.root.block(0x9C, 0xB0);
    let clusters: Vec<Value> = clusters_blk
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            let b: Vec<f32> = (0..6).map(|k| c.f32(0x54 + 4 * k)).collect();
            let valid_b = b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6);
            let bg = usize::try_from(c.i16(0x72)).ok().and_then(|i| bg_pal.get(i).cloned()).flatten();
            let senv = usize::try_from(c.i16(0x74)).ok().and_then(|i| env_pal.get(i).cloned()).flatten();
            let wx = usize::try_from(c.i16(0x76)).ok().and_then(|i| wx_pal.get(i).cloned()).flatten();
            let c_portals: Vec<u16> = c.block(0x8C, 2).iter().map(|p| p.u16(0)).collect();
            let mut item = json!({
                "index": ci,
                "bsp_index": bsp_idx,
                "fog": c.u8(0x70),
                "portals": c_portals,
                "background_sound": bg,
                "sound_environment": senv,
                "weather": wx,
            });
            if let Some(sky) = cluster_atmosphere(&skies, c.u8(0x6C) as i8, c.u8(0x6E) as i8, default_sky) {
                item["sky_override"] = sky.clone();
            }
            if valid_b {
                item["bounds_min"] = json!([b[0], b[2], b[4]]);
                item["bounds_max"] = json!([b[1], b[3], b[5]]);
            }
            item
        })
        .collect();

    json!({
        "bsp_index": bsp_idx,
        "bsp": format!("bsp_{bsp_idx}"),
        "cluster_count": clusters.len(),
        "leaf_clusters": collision_leaf_clusters(sbsp),
        "clusters": clusters,
        "portals": portals,
    })
}

/// The BSP's model decorators as scenery entries (crate::h2::decorator): each
/// placement of a model class (`DECR` class type 0) is its set's model at
/// the placement's position, turned by its yaw (about its up vector when
/// the permutation aligns to the normal, as Halo 2 builds it: forward =
/// cos(yaw) p + sin(yaw) (up x p), p perpendicular to up), its scale across
/// the permutation's range times the class's. The entry carries its
/// rotation as `basis` (forward, left, up in world units, Halo axes) and
/// `scale`; tools/level/merge_ce_scene.py places it by those. The set
/// index is the scenario's decorator palette (+0x378, tag references).
fn decorator_entries<'c>(
    cache: &'c Cache,
    scnr: &Tag<'c>,
    sbsp: &Tag<'c>,
    render: &mut Renderer<'c>,
    summary: &mut Summary,
) -> Result<Vec<Value>, Error> {
    use crate::h2::decorator;
    let placements = decorator::placements(cache, sbsp.root)?;
    if placements.is_empty() {
        return Ok(Vec::new());
    }
    let palette: Vec<Option<Tag<'c>>> = scnr.root.block(0x378, 8).iter().map(|r| r.tagref(0).and_then(|r| cache.follow(r))).collect();
    let mut sets: BTreeMap<usize, Option<(Tag<'c>, decorator::Set)>> = BTreeMap::new();
    let mut entries = Vec::new();
    // The map's totals by class type, against what is placed below.
    let (mut models, mut map_models, mut quads) = (0usize, 0usize, 0usize);
    for p in &placements {
        let set = sets.entry(p.set).or_insert_with(|| {
            let tag = palette.get(p.set).cloned().flatten()?;
            let s = decorator::set(cache, tag.root).ok()?;
            Some((tag, s))
        });
        let Some((tag, set)) = set.as_ref() else { continue };
        let Some(class) = set.classes.get(p.class) else { continue };
        let Some(perm) = class.permutations.get(p.permutation) else { continue };
        if class.kind != 0 {
            quads += 1;
            continue;
        }
        map_models += 1;
        let shader = set.shaders.get(perm.shader).and_then(|&d| cache.tag(tag.file, d));
        let Some(model) = render.decorator_model(tag.name(), set, perm.index, shader)? else { continue };
        // Its colour and light as halo2.dll builds the vertex colour
        // (0x7fa1d0), doubled as the decorator shader doubles it: the light
        // merge_ce_scene.py gives it in place of the ground's.
        let (colour, light) = (perm.colour(p.tint, p.tint_blend), perm.light(p.lightmap));
        let light: [f32; 3] = [0, 1, 2].map(|k| 2.0 * colour[k] * light[k]);
        let (s, c) = p.yaw.sin_cos();
        let (up, p0) = if perm.flags & 1 != 0 {
            let u = p.up;
            // Halo 2's perpendicular (halo2.dll 0x6fcf30), which the yaw
            // turns from: zero the smallest component and swap the other
            // two, one negated. Any other perpendicular turns every aligned
            // decorator by a fixed angle (a hand-picked one put Turf's cans
            // 180 degrees round, 2026-11-11).
            let (ax, ay, az) = (u[0].abs(), u[1].abs(), u[2].abs());
            let mut q = if ax <= ay && ax <= az {
                [0.0, u[2], -u[1]]
            } else if ay <= az {
                [-u[2], 0.0, u[0]]
            } else {
                [u[1], -u[0], 0.0]
            };
            let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt().max(1e-9);
            q = q.map(|v| v / n);
            (u, q)
        } else {
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
        };
        let side = cross(up, p0);
        let forward = [0, 1, 2].map(|k| c * p0[k] + s * side[k]);
        let left = [0, 1, 2].map(|k| c * side[k] - s * p0[k]);
        let scale = class.scale * (perm.scale[0] + (perm.scale[1] - perm.scale[0]) * p.scale);
        entries.push(json!({
            "kind": "scenery", "asset": format!("{}:{}", tag.name(), perm.name), "tag_class": "DECR",
            "model": model, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
            "pos": p.position, "rot": [p.yaw, 0.0, 0.0],
            "basis": [forward, left, up], "scale": if scale > 0.0 { scale } else { 1.0 },
            "decorator": true, "light": light,
        }));
        models += 1;
    }
    // The decals: the map's own quads (decorator::decals), one mesh a group
    // and shader, placed at its quads' centre.
    let decals = decorator::decals(cache, sbsp.root)?;
    let mut runs: BTreeMap<(usize, usize, u32), Vec<&decorator::Decal>> = BTreeMap::new();
    for d in &decals {
        let Some(Some((tag, set))) = sets.get(&d.set).map(|s| s.as_ref()).or_else(|| None) else {
            // A set no model placement opened yet.
            continue;
        };
        let _ = tag;
        let Some(perm) = set.classes.get(d.class).and_then(|c| c.permutations.get(d.permutation)) else { continue };
        let Some(&shader) = set.shaders.get(perm.shader) else { continue };
        runs.entry((d.group, d.set, shader)).or_default().push(d);
    }
    let mut placed_decals = 0usize;
    for ((group, set_index, shader), list) in &runs {
        let Some(Some((tag, _))) = sets.get(set_index) else { continue };
        let n = list.iter().map(|d| d.positions.len()).sum::<usize>().max(1) as f32;
        let mut origin = [0.0f32; 3];
        for d in list {
            for p in &d.positions {
                for k in 0..3 {
                    origin[k] += p[k] / n;
                }
            }
        }
        let shader_tag = cache.tag(tag.file, *shader);
        let name = format!("{}__decals{group}_{shader:08x}", tag.name());
        let Some(model) = render.decal_mesh(&name, list, origin, shader_tag)? else { continue };
        entries.push(json!({
            "kind": "scenery", "asset": format!("{}:decals", tag.name()), "tag_class": "DECR",
            "model": model, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
            "pos": origin, "rot": [0.0, 0.0, 0.0],
            "basis": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], "scale": 1.0,
            "decorator": true,
        }));
        placed_decals += list.len();
    }
    summary.notes.push(format!(
        "{} decorator placement(s): {models} of {map_models} model(s) placed as scenery; {placed_decals} of {quads} decal quad(s) and sprite card(s) as meshes; {} skipped",
        placements.len(),
        placements.len().saturating_sub(models + placed_decals),
    ));
    Ok(entries)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn stage(cache: &Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();
    let scnr = cache.scenario()?;
    let bsps = scnr.root.block(0x210, 0x44);
    if bsps.count == 0 {
        return Err(Error::Format("the scenario has no structure BSP".into()));
    }

    let mut renderer = Renderer::new(cache, dir);
    let mut bsp_entries = Vec::with_capacity(bsps.count);
    let mut all_sbsps = Vec::with_capacity(bsps.count);
    for bsp_idx in 0..bsps.count {
        let entry = bsps.get(bsp_idx).ok_or_else(|| Error::Format("missing BSP entry".into()))?;
        let sbsp = entry
            .tagref(0x10)
            .and_then(|r| cache.follow(r))
            .ok_or_else(|| Error::Format(format!("structure BSP {bsp_idx} has no sbsp data")))?;
        let mut notes = Vec::new();
        let materials = collision_materials(cache, &sbsp, &mut notes);
        summary.notes.extend(notes);
        let mut col = sbsp
            .root
            .block(0x14, 0x40)
            .get(0)
            .map(collision::read)
            .unwrap_or_default();
        summary.bsp_surfaces += col.surfaces.len();
        let mut bsp_summary = Summary::default();
        add_instances(&sbsp, &mut col, &mut bsp_summary);
        summary.instances += bsp_summary.instances;
        summary.instance_surfaces += bsp_summary.instance_surfaces;
        let collision_info = write_collision(dir, bsp_idx, &sbsp, &col, materials, &bsp_summary)?;
        let render = renderer.bsp_indexed(bsp_idx, &sbsp, entry)?;
        let mut bsp = json!({
            "index": bsp_idx,
            "tag_path": sbsp.name(),
            "gltf": format!("bsp/bsp_{bsp_idx}.gltf"),
        });
        if let Some(limits) = flight_limits(&sbsp) {
            bsp["flight_limits"] = limits;
        }
        let seas = super::water::open_seas(cache, &sbsp);
        if !seas.is_empty() {
            bsp["open_seas"] = Value::Array(seas);
        }
        for (k, v) in render.as_object().into_iter().flatten().chain(collision_info.as_object().into_iter().flatten()) {
            bsp[k] = v.clone();
        }
        bsp_entries.push(bsp);
        all_sbsps.push(sbsp);
    }

    let mut sounds = Sounds::new(cache, &dir.join("sounds_out"));
    let (mut placement, anim_graphs) = placements(cache, &scnr, &all_sbsps, dir, &mut summary, &mut renderer, &mut sounds)?;
    sounds.scenario_scenery(&scnr);
    let mut weather_entries = Vec::new();
    let mut weather_systems = Vec::new();
    let mut weather_polyhedra = Vec::new();
    let mut fog_planes = Vec::new();
    let mut fog_volumes = Vec::new();
    for (bsp_idx, sbsp) in all_sbsps.iter().enumerate() {
        let decorators = decorator_entries(cache, &scnr, sbsp, &mut renderer, &mut summary)?;
        if let Some(list) = placement["entries"].as_array_mut() {
            list.extend(decorators);
        }
        sounds.bsp(sbsp, bsp_idx);
        let clusters_doc = build_h2_clusters_json(cache, &scnr, sbsp, bsp_idx);
        write_json(&dir.join("bsp").join(format!("clusters_{bsp_idx}.json")), &clusters_doc)?;
        if let Some(wx) = bsp_weather(cache, sbsp, bsp_idx) {
            if let Some(sys) = wx["systems"].as_array() {
                weather_systems.extend(sys.iter().cloned());
            }
            if let Some(polys) = wx["polyhedra"].as_array() {
                weather_polyhedra.extend(polys.iter().cloned());
            }
            weather_entries.push(wx);
        }
        let (planes, volumes) = planar_fog_regions(cache, &scnr, sbsp, bsp_idx, &mut summary.notes);
        fog_planes.extend(planes);
        fog_volumes.extend(volumes);
    }
    placement["weather"] = json!(weather_entries);
    let (staged, notes) = sounds.finish()?;
    summary.notes.extend(notes);
    if staged > 0 {
        summary.notes.push(format!("{staged} sound(s) -> sounds_out/sounds.json"));
    }
    write_json(&dir.join("placement.json"), &placement)?;
    if !fog_planes.is_empty() || !fog_volumes.is_empty() || !weather_systems.is_empty() || !weather_polyhedra.is_empty() {
        let mut fog_doc = json!({ "planes": fog_planes });
        if !fog_volumes.is_empty() {
            fog_doc["volumes"] = json!(fog_volumes);
        }
        if !weather_systems.is_empty() || !weather_polyhedra.is_empty() {
            fog_doc["weather"] = json!({
                "systems": weather_systems,
                "polyhedra": weather_polyhedra,
                "plane_convention": "dot_minus_d_le_0",
            });
        }
        write_json(&dir.join("fog.json"), &fog_doc)?;
    }
    let models = renderer.finish(&mut summary)?;
    // One note per fact, not per placement of the same prop.
    let mut seen = std::collections::BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));

    let decoded_sets = if bsps.count > 1 {
        let sets: Vec<Value> = (0..bsps.count)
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
        // `structure_bsp_switch_trigger_volumes` (`scnr + 0x130`, stride `0x0E`:
        // `trigger_volume i16 +0x00`, `source_bsp i16 +0x02`, `dest_bsp i16 +0x04`).
        let bsp_switches: Vec<(i16, i16, i16)> = scnr
            .root
            .block(0x130, 0x0E)
            .iter()
            .map(|s| (s.i16(0x00), s.i16(0x02), s.i16(0x04)))
            .collect();
        let tvs = placement["trigger_volumes"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
        let seams = crate::ir::legacy::build_bsp_switch_seams(&bsp_switches, tvs, bsps.count);
        Some((sets, 0usize, seams))
    } else {
        None
    };
    let (zone_sets, world_bounds) = crate::ir::legacy::build_zone_sets_and_world_bounds(&bsp_entries, decoded_sets);
    let counts: serde_json::Map<String, Value> = summary.placements.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let vfx_hints = crate::h2::effect::collect_vfx_hints(cache);
    let mut manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": "halo2_mcc",
        "game": "halo2",
        "map_name": cache.map.header.name,
        "scenario": cache.map.header.scenario,
        "map_type": match scnr.root.i16(0x10) { 0 => "Campaign", 1 => "Multiplayer", 2 => "UI", _ => "Unknown" },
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
        "bsps": bsp_entries,
        "models": models,
        "animation_graphs": anim_graphs,
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    if !vfx_hints.is_empty() {
        manifest["vfx_emitters"] = json!(vfx_hints);
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    crate::ir::legacy::write_wave3_sidecars(
        dir,
        crate::h2::script::extract(cache).as_ref(),
        crate::h2::scenario_ai::extract(cache).as_ref(),
        crate::h2::cinematic::extract(cache).as_ref(),
        Some(&zone_sets),
    )?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::CacheFile;

    #[test]
    fn dynamic_spawn_overrides_ignore_padding_and_keep_unknown_roles_in_order() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (_, root) = map.tag(b"scnr", "test", 0x320);
        let data = map.block(root + 0x318, 1, 0x60);
        map.u32s(data, &[0.0f32, 1.5, -12.0].map(f32::to_bits));
        let at = map.block(data + 0x48, 3, 0x10);
        for (i, (kind, values)) in [
            (0xABCD_0001, [1.0f32, 4.0, 0.25]),
            (0xFFFF, [0.0, 0.0, 0.0]),
            (1, [2.0, 3.0, -0.5]),
        ]
        .into_iter()
        .enumerate()
        {
            map.u32s(at + i * 0x10, &[kind]);
            map.u32s(at + i * 0x10 + 4, &values.map(f32::to_bits));
        }
        let zone = map.block(data + 0x50, 1, 0x30);
        map.u32s(zone + 0x2C, &[1.0f32.to_bits()]);
        let cache = map.open();
        let zones = spawn_zones(cache.scenario().unwrap().root).unwrap();
        assert_eq!(
            zones["dynamic"],
            json!({
                "upper": 1.5,
                "overrides": [
                    {"type": "Teammate", "h2_type": 1, "inner": 1.0, "outer": 4.0, "weight": 0.25},
                    {"type": "Unknown", "h2_type": -1, "inner": 0.0, "outer": 0.0, "weight": 0.0},
                    {"type": "Teammate", "h2_type": 1, "inner": 2.0, "outer": 3.0, "weight": -0.5},
                ],
            })
        );
        assert_eq!(zones["objective_reset_z"], -12.0);
        assert_eq!(zones["respawn"][0]["lower"], 3.0);
        assert_eq!(zones["respawn"][0]["upper"], 1.5);
        assert_eq!(zones["respawn"][0]["weight"], 1.0);
    }

    #[test]
    fn dynamic_spawn_overrides_skip_bad_rows_and_truncated_blocks() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (_, root) = map.tag(b"scnr", "test", 0x320);
        let data = map.block(root + 0x318, 1, 0x60);
        map.u32s(data, &[f32::NAN.to_bits(), f32::INFINITY.to_bits()]);
        let rows = [
            [0.0, 2.0, f32::NAN],
            [1.0, 0.5, -1.0],
            [-1.0, 3.0, 1.0],
            [0.0, f32::INFINITY, 1.0],
            [4.0, 6.0, -0.75],
        ];
        let at = map.block(data + 0x48, rows.len(), 0x10);
        for (i, values) in rows.into_iter().enumerate() {
            map.u32s(at + i * 0x10 + 4, &values.map(f32::to_bits));
        }
        let mut cache = map.open();
        let read = |cache: &Cache| spawn_zones(cache.scenario().unwrap().root).unwrap();
        assert_eq!(
            read(&cache)["dynamic"],
            json!({"overrides": [
                {"type": "Opponent", "h2_type": 0, "inner": 4.0, "outer": 6.0, "weight": -0.75},
            ]})
        );
        for count in [6u32, u32::MAX, 0] {
            cache.map.data[data + 0x48..data + 0x4C].copy_from_slice(&count.to_le_bytes());
            assert_eq!(read(&cache), json!({"respawn": [], "initial": []}));
        }
    }

    #[test]
    fn optional_live_h2_dynamic_spawn_overrides() {
        let Some(dir) = std::env::var_os("MCC_DIR") else {
            return;
        };
        let dir = Path::new(&dir).join("halo2/h2_maps_win64_dx11");
        for (name, lower, upper, roles) in [
            ("lockout", Some(3.0), Some(1.0), vec![0, 1]),
            ("midship", Some(1.0), Some(1.0), vec![0, 1]),
            ("containment", None, None, vec![0, 4, 3, 1, 5, 7]),
            ("headlong", None, None, vec![5, 6]),
            ("warlock", Some(1.0), Some(1.0), vec![0, 1, 11]),
            ("backwash", Some(10.0), Some(10.0), vec![]),
            ("ascension", None, None, vec![]),
        ] {
            let path = dir.join(format!("{name}.map"));
            if !path.is_file() {
                continue;
            }
            let cache = Cache::open(&path, None).unwrap();
            let zones = spawn_zones(cache.scenario().unwrap().root).unwrap();
            let dynamic = &zones["dynamic"];
            assert_eq!(dynamic["lower"].as_f64(), lower, "{name}");
            assert_eq!(dynamic["upper"].as_f64(), upper, "{name}");
            let has_overrides = lower.is_some() || upper.is_some() || !roles.is_empty();
            assert_eq!(zones.get("dynamic").is_some(), has_overrides, "{name}");
            let rows = dynamic["overrides"].as_array();
            assert_eq!(rows.is_some(), !roles.is_empty(), "{name}");
            let ids: Vec<_> = rows.into_iter().flatten().map(|row| row["h2_type"].as_i64().unwrap()).collect();
            assert_eq!(ids, roles, "{name}");
        }
    }

    #[test]
    fn flight_limits_preserve_source_coordinates_per_bsp() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (a, first) = map.tag(b"sbsp", "first", 0x240);
        let (b, second) = map.tag(b"sbsp", "second", 0x240);
        let (c, third) = map.tag(b"sbsp", "third", 0x240);
        map.u32s(first + 0x1C, &[-5.0f32, 11.0].map(f32::to_bits));
        map.u32s(first + 0x1C0, &[40.0f32, 2.0, -4.0, 6.0].map(f32::to_bits));
        map.u32s(second + 0x20, &[15.0f32.to_bits()]);
        map.u32s(third + 0x1C0, &[100.0f32.to_bits()]);
        let mut cache = map.open();
        for tag in &mut cache.map.tags {
            tag.size = 0x240;
        }
        let limits = |datum| flight_limits(&cache.tag(&cache.map, datum).unwrap()).unwrap();
        assert_eq!(
            limits(a),
            json!({"floor": -5.0, "ceiling": 11.0, "radius": 40.0, "center": [2.0, -4.0, 6.0], "units": "halo_wu"})
        );
        assert_eq!(limits(b), json!({"ceiling": 15.0, "units": "halo_wu"}));
        assert_eq!(
            limits(c),
            json!({"radius": 100.0, "center": [0.0, 0.0, 0.0], "units": "halo_wu"})
        );
    }

    #[test]
    fn flight_limits_skip_unset_non_finite_or_truncated_fields() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (id, at) = map.tag(b"sbsp", "test", 0x240);
        map.u32s(at + 0x1C, &[f32::NAN.to_bits(), f32::INFINITY.to_bits()]);
        map.u32s(at + 0x1C0, &[40.0f32, 0.0, f32::NAN, 0.0].map(f32::to_bits));
        let mut cache = map.open();
        cache.map.tags[0].size = 0x240;
        assert_eq!(flight_limits(&cache.tag(&cache.map, id).unwrap()), None);
        cache.map.data[at..at + 0x240].fill(0);
        assert_eq!(flight_limits(&cache.tag(&cache.map, id).unwrap()), None);
        cache.map.data[at + 0x20..at + 0x24].copy_from_slice(&15.0f32.to_le_bytes());
        cache.map.tags[0].size = 0x20;
        assert_eq!(flight_limits(&cache.tag(&cache.map, id).unwrap()), None);
    }

    #[test]
    fn optional_live_h2_flight_limits() {
        let Some(dir) = std::env::var_os("MCC_DIR") else {
            return;
        };
        let dir = Path::new(&dir).join("halo2/h2_maps_win64_dx11");
        for (name, floor, ceiling, radius) in [
            ("ascension", Some(-5.0), 11.0, Some(40.0)),
            ("coagulation", None, 15.0, None),
            ("containment", None, 8.0, None),
            ("headlong", None, 19.5, Some(59.0)),
            ("waterworks", Some(-30.0), 23.0, None),
        ] {
            let path = dir.join(format!("{name}.map"));
            if !path.is_file() {
                continue;
            }
            let cache = Cache::open(&path, None).unwrap();
            let scenario = cache.scenario().unwrap();
            let bsp = scenario.root.block(0x210, 0x44).get(0).unwrap();
            let structure = cache.follow(bsp.tagref(0x10).unwrap()).unwrap();
            let limits = flight_limits(&structure).unwrap();
            assert_eq!(limits["ceiling"], ceiling, "{name}");
            assert_eq!(limits["floor"].as_f64(), floor, "{name}");
            assert_eq!(limits["radius"].as_f64(), radius, "{name}");
        }
    }

    #[test]
    fn cluster_graph_keeps_leaf_indices_even_without_planar_fog() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (scenario, _) = map.tag(b"scnr", "scenario", 0x3E0);
        let (structure, bsp) = map.tag(b"sbsp", "structure", 0xF0);
        map.block(bsp + 0x9C, 2, 0xB0);
        let leaves = map.block(bsp + 0x2C, 4, 8);
        for (i, cluster) in [1i16, -1, 0, 1].into_iter().enumerate() {
            map.put(leaves + 8 * i, &cluster.to_le_bytes());
        }
        let cache = map.open();
        let scnr = cache.tag(&cache.map, scenario).unwrap();
        let sbsp = cache.tag(&cache.map, structure).unwrap();
        let graph = build_h2_clusters_json(&cache, &scnr, &sbsp, 0);
        assert_eq!(graph["leaf_clusters"], json!([1, -1, 0, 1]));
    }

    #[test]
    fn planar_fog_uses_the_plane_stride_or_the_whole_cluster_palette_index() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (scenario, root) = map.tag(b"scnr", "scenario", 0x3E0);
        let (structure, bsp) = map.tag(b"sbsp", "structure", 0xC0);
        let palette = map.block(root + 0x348, 2, 0x10);
        for (i, name) in ["shallow", "deep"].iter().enumerate() {
            let (fog, _) = map.tag(b"fog ", name, 0x60);
            map.tagref(palette + i * 0x10 + 4, b"fog ", fog);
        }
        let planes = map.block(bsp + 0x64, 2, 0x18);
        for (i, index) in [1, 0].into_iter().enumerate() {
            map.u32s(planes + i * 0x18, &[index, 0, 0, 1f32.to_bits(), ((i + 2) as f32).to_bits()]);
        }
        let codes = [0x81, 1, 0xFF, 0x80, 0, 1];
        let clusters = map.block(bsp + 0x9C, codes.len(), 0xB0);
        for (i, code) in codes.into_iter().enumerate() {
            map.put(clusters + i * 0xB0 + 0x70, &[code]);
        }
        let cache = map.open();
        let scnr = cache.tag(&cache.map, scenario).unwrap();
        let sbsp = cache.tag(&cache.map, structure).unwrap();
        let (p, v) = planar_fog_regions(&cache, &scnr, &sbsp, 0, &mut Vec::new());
        assert_eq!((p.len(), v.len()), (2, 2));
        assert_eq!(p[0]["tag"], "deep");
        assert_eq!(p[0]["clusters"], json!([3]));
        assert_eq!(p[1]["tag"], "shallow");
        assert_eq!(p[1]["plane"], json!([0.0, 0.0, 1.0, 3.0]));
        assert_eq!(p[1]["clusters"], json!([0]));
        assert_eq!(v[0]["tag"], "shallow");
        assert_eq!(v[0]["clusters"], json!([4]));
        assert_eq!(v[1]["tag"], "deep");
        assert_eq!(v[1]["clusters"], json!([1, 5]));
        assert!(v[1].get("plane").is_none());
    }

    #[test]
    fn starting_kit_uses_five_slots_and_both_non_ctf_values_include_race() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (scenario, root) = map.tag(b"scnr", "scenario", 0x3E0);
        let kit = map.block(root + 0x128, 1, 0x9C);
        map.u32s(kit + 4, &[13 | (14 << 16)]);
        for slot in 0..6 {
            let (item, _) = map.tag(b"itmc", &format!("kit_{slot}"), 0x10);
            map.tagref(kit + 0x3C + slot * 8, b"itmc", item);
        }
        let cache = map.open();
        let tag = cache.tag(&cache.map, scenario).unwrap();
        let kits = starting_equipment(&cache, tag.root, &mut Vec::new());
        let items = kits[0]["item_collections"].as_array().unwrap();
        assert_eq!(items.len(), 5);
        assert_eq!(items[4]["item_collection"], "kit_4");
        assert_eq!(kits[0]["game_types"], json!(["AllGamesExceptCtf", "AllGamesExceptCtf", "None", "None"]));
    }

    /// Halo 2's names reach the game's: exact, shortened, aliased, or the
    /// default; never a name the game does not ship.
    #[test]
    fn halo_2_materials_map_onto_shipped_ones() {
        assert_eq!(game_material("hard_metal_thick_for"), ("hard_metal_thick_for".into(), true));
        assert_eq!(game_material("hard_metal_solid_for").0, "hard_metal_solid");
        assert_eq!(game_material("hard_metal_thin_hum_grating").0, "hard_metal_thin");
        assert_eq!(game_material("brittle_glass_for_unbreakable").0, "brittle_glass_reinforced");
        assert_eq!(game_material("hard_terrain_concrete").0, "hard_terrain_stone");
        assert_eq!(game_material("energy").0, "energy_hologram");
        assert_eq!(game_material("").0, "default_material");
        assert_eq!(game_material("plasma_goo").0, "default_material");
        for name in ["soft_terrain_snow", "hard_metal_thin_cov", "tough_terrain_grass_tall"] {
            assert!(GAME_MATERIALS.contains(&game_material(name).0.as_str()));
        }
    }

    #[test]
    fn object_materials_follow_the_global_index_even_when_the_model_names_differ() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (_, globals) = map.tag(b"matg", "globals", 0x158);
        let names = map.block(globals + 0x150, 3, 0xB4);
        map.string_id(names, "default_material");
        map.string_id(names + 0xB4, "hard_metal_thin_hum");
        let (id, model) = map.tag(b"hlmt", "panel", 0x60);
        let rows = map.block(model + 0x58, 5, 0x14);
        map.string_id(rows, "brittle_glass");
        for (i, index) in [1i16, 0, -1, 2, 3].into_iter().enumerate() {
            map.put(rows + i * 0x14 + 0x10, &index.to_le_bytes());
        }
        let cache = map.open();
        let model = cache.tag(&cache.map, id).unwrap().root;
        assert_eq!(
            object_materials(model, global_materials(&cache)),
            [Some("hard_metal_thin".into()), Some("default_material".into()), None, None, None]
        );
        assert_eq!(object_materials(model, None), [None, None, None, None, None]);
    }

    /// Zanzibar's crane: the link node under the arm (rotated -75 degrees
    /// about Y) at (1.5, 0, 0.05) sits at (0.3399, 0, 1.4618) in the
    /// object, as its stored inverse transform has it.
    #[test]
    fn child_nodes_compose_onto_their_parents() {
        let arm = quat_pose([0.0, 0.60876, 0.0, -0.79335], [0.0, 0.0, 0.0], None);
        let link = quat_pose([0.0, -0.32144, 0.0, -0.94693], [1.5, 0.0, 0.05], Some(&arm));
        let t = link.1;
        assert!((t[0] - 0.3399).abs() < 1e-3 && t[1].abs() < 1e-6 && (t[2] - 1.4618).abs() < 1e-3, "{t:?}");
        // The composed rotation is R_y(-37.5 degrees): forward tilts up.
        let f = link.0;
        assert!((f[0][0] - (-37.5f32).to_radians().cos()).abs() < 1e-3, "{f:?}");
    }

    #[test]
    fn names_sanitize_as_halo2ue_does() {
        assert_eq!(sanitize("scenarios\\multi\\lockout\\Lift Tube"), "scenarios_multi_lockout_lift_tube");
        assert_eq!(sanitize("__a__b__"), "a_b");
    }

    #[test]
    fn cluster_sky_keeps_palette_slots_and_respects_visibility_and_bsp_fallback() {
        let slot = |index, direct_only| Some(ClusterSky {
            direct_only,
            atmosphere: (index != 0).then(|| json!({"index": index})),
        });
        let skies = [slot(0, false), None, slot(2, true), slot(3, false)];
        let pick = |here, seen, default| {
            cluster_atmosphere(&skies, here, seen, default).map(|v| v["index"].as_i64().unwrap())
        };
        assert_eq!(pick(0, 3, 3), None);
        assert_eq!(pick(2, 3, -1), Some(2));
        assert_eq!(pick(-1, 2, -1), None);
        assert_eq!(pick(-1, 2, 3), Some(3));
        assert_eq!(pick(-1, 3, 2), Some(3));
        assert_eq!(pick(-1, -1, 2), Some(2));
        assert_eq!(pick(1, 3, -1), None);
        assert_eq!(pick(13, 3, 2), Some(2));
        assert_eq!(pick(-1, -1, -1), None);
    }

    /// A cache image holding one `sky` tag: its root (0xAC bytes) with one
    /// light at `light` (yaw, pitch) under the tag's `rotation`, and its
    /// atmospheric and sky fog blocks, a row of floats each.
    fn sky_cache(rotation: f32, light: (f32, f32), fog: Option<[f32; 6]>, sky_fog: Option<[f32; 4]>) -> CacheFile {
        const BASE: u32 = 0x1000_0000;
        let mut d = vec![0u8; 0x800];
        let at = |a: usize| (a as u32 - 0x400 + BASE).to_le_bytes();
        let mut put = |o: usize, v: [u8; 4]| d[o..o + 4].copy_from_slice(&v);
        // The header, the index at 0x400 (its one tag at 0x420), the data from 0x440.
        for (o, v) in [(0x10, 0x400), (0x2D0, BASE), (0x2D4, 0x40), (0x2D8, 0x3C0), (0x408, 0x20), (0x418, 1)] {
            put(o, v.to_le_bytes());
        }
        put(0x41C, *b"sgat");
        put(0x420, *b" yks");
        put(0x428, at(0x440));
        // The root at 0x440, a light at 0x500, its radiosity at 0x540.
        put(0x440 + 0x78, 1u32.to_le_bytes());
        put(0x440 + 0x7C, at(0x500));
        put(0x440 + 0x80, rotation.to_le_bytes());
        put(0x500 + 0x0C, light.0.to_le_bytes());
        put(0x500 + 0x10, light.1.to_le_bytes());
        put(0x500 + 0x2C, 1u32.to_le_bytes());
        put(0x500 + 0x30, at(0x540));
        put(0x540, 15u32.to_le_bytes());
        for (field, to, row) in [
            (0x48, 0x580, fog.as_ref().map(|f| f.as_slice())),
            (0x58, 0x5A0, sky_fog.as_ref().map(|f| f.as_slice())),
        ] {
            let Some(row) = row else { continue };
            put(0x440 + field, 1u32.to_le_bytes());
            put(0x444 + field, at(to));
            for (i, v) in row.iter().enumerate() {
                put(to + 4 * i, v.to_le_bytes());
            }
        }
        CacheFile::from_image("sky.map".into(), d).unwrap()
    }

    #[test]
    fn halo2_flare_pictures_are_independent_of_flags_and_missing_parts() {
        let mut file = sky_cache(0.0, (0.0, 0.0), None, None);
        let root = 0x600;
        let mut put = |o: usize, v: [u8; 4]| file.data[root + o..root + o + 4].copy_from_slice(&v);
        put(0x40, 3u32.to_le_bytes());
        put(0x44, 0x1000_0280u32.to_le_bytes()); // first part at 0x680
        for (offset, value) in [(0x18, 2.0f32), (0x1C, 4.0), (0x34, 1.25), (0x38, 0.5)] {
            put(offset, value.to_le_bytes());
        }
        for (offset, flags, index) in [(0x80, 2u32, 1i32), (0xB0, 16, 4), (0xE0, 0, -1)] {
            put(offset, flags.to_le_bytes());
            put(offset + 4, index.to_le_bytes());
        }
        let lens = Struct { file: &file, at: root };
        let mut requested = Vec::new();
        let parts = flare_parts(lens, |index| {
            requested.push(index);
            Some(format!("texture_{index}"))
        })
        .unwrap();
        assert_eq!(requested, [1, 4]);
        assert_eq!(parts["fade_distance"], json!([2.0, 4.0]));
        assert_eq!(parts["horizontal_scale"], 1.25);
        assert_eq!(parts["vertical_scale"], 0.5);
        assert_eq!(parts["reflections"][0]["bitmap"], "texture_1");
        assert_eq!(parts["reflections"][0]["scale_by_distance"], true);
        assert_eq!(parts["reflections"][0]["corona"], true);
        let rest = flare_parts(lens, |i| (i == 4).then(|| "other".into())).unwrap();
        assert_eq!(rest["reflections"][0]["ignore_light_color"], true);
        assert_eq!(rest["reflections"][0]["corona"], false);
        assert!(flare_parts(lens, |_| None).is_none());
    }

    fn sky_entry(file: &CacheFile) -> Value {
        let mut entry = json!({"kind": "sky", "rot": [0.0, 0.0, 0.0]});
        sky_lighting(&Tag { file, entry: &file.tags[0], root: Struct { file, at: 0x440 } }, &mut entry);
        entry
    }

    #[test]
    fn only_stationary_skies_with_a_usable_render_scale_stay_in_the_world() {
        for (scale, movement, expected) in [
            (1.0f32, 0.0f32, Some(json!(1.0))),
            (2.5, 0.0, Some(json!(2.5))),
            (50.0, 1.0, None),
            (120.0, -1.0, None),
            (50.0, -0.05, None),
            (1.0, f32::NAN, None),
            (0.0, 0.0, None),
            (-1.0, 0.0, None),
            (f32::NAN, 0.0, None),
            (f32::INFINITY, 0.0, None),
        ] {
            let mut file = sky_cache(0.0, (0.0, 0.0), None, None);
            file.data[0x454..0x458].copy_from_slice(&scale.to_le_bytes());
            file.data[0x458..0x45C].copy_from_slice(&movement.to_le_bytes());
            let entry = sky_entry(&file);
            assert_eq!(entry.get("world_scale"), expected.as_ref(), "{scale}, {movement}");
            assert_eq!(entry.get("sky_backdrop").and_then(Value::as_bool), expected.map(|_| true));
        }
    }

    /// The sky tag's rotation turns its light and its model alike. Headlong:
    /// a light at 115 degrees under 190 of rotation shines from 305;
    /// District: 345 under 90, from 75; Zanzibar's has no rotation.
    #[test]
    fn a_skys_rotation_turns_its_lights_and_its_model() {
        for (rotation, light, world) in [
            (3.316_125_6f32, (2.007_128_7f32, 1.047_197_6f32), 305.0f32),
            (1.570_796_4, (6.021_385_7, 1.134_464), 75.0),
            (0.0, (2.932_153_2, 0.628_318_55), 168.0),
        ] {
            let entry = sky_entry(&sky_cache(rotation, light, None, None));
            let sun = &entry["lights"][0];
            let yaw = (sun["yaw"].as_f64().unwrap() as f32).to_degrees().rem_euclid(360.0);
            assert!((yaw - world).abs() < 0.1, "{yaw} for {world}");
            assert_eq!(sun["pitch"].as_f64().unwrap() as f32, light.1);
            assert_eq!(sun["affects_exteriors"], json!(true));
            assert_eq!(entry["rot"], json!([rotation, 0.0, 0.0]));
        }
    }

    /// The fog that covers the sky is a block of its own. Tombstone's sky
    /// has one at 0.15; Headlong's atmospheric fog has density 1 and its sky
    /// none, so nothing is staged for it.
    #[test]
    fn the_sky_fog_is_staged_apart_from_the_atmospheric_fog() {
        let tan = [0.968_628, 0.854_902, 0.615_686];
        let entry = sky_entry(&sky_cache(
            0.0,
            (1.919_862_2, 0.698_131_7),
            Some([tan[0], tan[1], tan[2], 0.15, 25.0, 50.0]),
            Some([tan[0], tan[1], tan[2], 0.15]),
        ));
        assert_eq!(entry["sky_fog"], json!({"color": tan, "density": 0.15f32}));
        assert_eq!(entry["outdoor_fog"]["opaque_distance"], json!(50.0f32));
        let entry = sky_entry(&sky_cache(
            3.316_125_6,
            (2.007_128_7, 1.047_197_6),
            Some([0.396_078, 0.262_745, 0.180_392, 1.0, 40.0, 130.0]),
            None,
        ));
        assert_eq!(entry["outdoor_fog"]["max_density"], json!(1.0f32));
        assert!(entry.get("sky_fog").is_none());
    }

    #[test]
    fn rotate_quat_and_norm_dir_match_marker_conventions() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        // +90 deg about +Z rotates +X to +Y.
        let rotated = rotate_quat([0.0, 0.0, s, s], [1.0, 0.0, 0.0]);
        assert!(rotated[0].abs() < 1e-5 && (rotated[1] - 1.0).abs() < 1e-5 && rotated[2].abs() < 1e-5, "{rotated:?}");
        // Zero quaternion falls back cleanly to input direction.
        assert_eq!(rotate_quat([0.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        // Zero vector normalizes to default forward +X.
        assert_eq!(norm_dir([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn an_emitter_follows_each_socket_through_its_node_and_object() {
        let mut m = crate::h2::testmap::TestMap::new();
        let (object, bloc) = m.tag(b"bloc", "lift", 0xC0);
        let (model, hlmt) = m.tag(b"hlmt", "model", 0x10);
        let (render, mode) = m.tag(b"mode", "render", 0x60);
        m.tagref(bloc + 0x34, b"hlmt", model);
        m.tagref(hlmt, b"mode", render);
        let node = m.block(mode + 0x48, 1, 0x60);
        m.u32s(node + 4, &[0xFFFF]);
        // The node turns +X to +Y. Each socket turns +X to +Z.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        m.u32s(node + 0x0C, &[1.0, 0.0, 0.0, 0.0, 0.0, s, s].map(f32::to_bits));
        let group = m.block(mode + 0x58, 1, 0x0C);
        m.string_id(group, "vent");
        let markers = m.block(group + 4, 2, 0x24);
        for (at, x) in [(markers, 1.0), (markers + 0x24, 2.0)] {
            m.u32s(at + 4, &[x, 0.0, 0.0, 0.0, -s, 0.0, s].map(f32::to_bits));
        }
        let cache = m.open();
        let object = cache.tag(&cache.map, object).unwrap();
        let (sin, cos) = 10_f32.to_radians().sin_cos();
        let source = Emission { marker: "vent", offset: [0.25, -0.1, 0.0], direction: [cos, 0.0, -sin] };
        let rot = [std::f32::consts::FRAC_PI_2, 0.0, 0.0];
        let points = placed_emission(&cache, &object, 2.0, [10.0, 20.0, 30.0], rot, source);
        assert_eq!(points.len(), 2);
        for (([x, y, z], [pitch, yaw, roll]), expected_x) in points.into_iter().zip([8.0, 6.0]) {
            // Scale the socket, then add the emitter offset in the socket
            // frame. Its own pitch turns the spray without moving its base.
            assert!((x - expected_x).abs() < 1e-5 && (y - 22.1).abs() < 1e-5 && (z - 30.25).abs() < 1e-5);
            assert!((pitch + 10.0).abs() < 1e-4 && (yaw.abs() - 180.0).abs() < 1e-4 && roll == 0.0);
        }
    }

    #[test]
    fn vertical_effect_locations_are_world_vectors_and_missing_sockets_stay_missing() {
        let mut m = crate::h2::testmap::TestMap::new();
        let (object, _) = m.tag(b"scen", "spray", 0xC0);
        let cache = m.open();
        let object = cache.tag(&cache.map, object).unwrap();
        let rot = [0.0, 0.0, std::f32::consts::FRAC_PI_2];
        let place = |marker| {
            let source = Emission { marker, offset: [0.25, 0.0, 0.0], direction: [1.0, 0.0, 0.0] };
            placed_emission(&cache, &object, 1.0, [1.0, 2.0, 3.0], rot, source)
        };
        assert_eq!(place("up"), [([1.0, 2.0, 3.25], [0.0; 3])]);
        assert_eq!(place("gravity"), [([1.0, 2.0, 2.75], [180.0, 0.0, 0.0])]);
        assert_eq!(place("root")[0].0, [1.25, 2.0, 3.0]);
        assert!(place("vent").is_empty());
    }

    /// Zanzibar's one group and Gemini's, as their scenarios have them.
    #[test]
    fn placed_devices_carry_their_groups_start_and_flags() {
        let zanzibar = [json!({"name": "gate", "initial_value": 0.0, "flags": 1})];
        assert_eq!(
            placed_device_groups(&zanzibar, -1, 0),
            Some(json!({"position": {"name": "gate", "initial": 0.0, "initial_value": 0.0, "flags": 1}}))
        );
        // Gemini's high lift takes its power and its position from one group.
        let gemini = [json!({"name": "lift_power", "initial_value": 1.0, "flags": 0})];
        let g = placed_device_groups(&gemini, 0, 0).unwrap();
        assert_eq!((&g["power"]["initial"], &g["position"]["initial"]), (&json!(1.0), &json!(1.0)));
        // A machine of no group (Zanzibar's wheel) gets none.
        assert_eq!(placed_device_groups(&zanzibar, -1, -1), None);
    }

    #[test]
    fn optional_live_h2_zanzibar_lockout_containment_headlong_parity() {
        let dir = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11");
        if !dir.join("zanzibar.map").exists() {
            return;
        }
        let stage_tmp = |name: &str, tag: &str| -> (std::path::PathBuf, Value, Value) {
            let tmp = std::env::temp_dir().join(format!("blam_cache_test_h2_{tag}"));
            let _ = std::fs::remove_dir_all(&tmp);
            let cache = Cache::open(&dir.join(name), None).expect("open h2 map");
            stage(&cache, &tmp).expect("stage h2 map");
            let placement: Value = serde_json::from_slice(&std::fs::read(tmp.join("placement.json")).unwrap()).unwrap();
            let sounds: Value = serde_json::from_slice(&std::fs::read(tmp.join("sounds_out/sounds.json")).unwrap()).unwrap_or(Value::Null);
            (tmp, placement, sounds)
        };
        let check_sky = |placement: &Value, fixed: bool| {
            let sky = placement["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "sky").unwrap();
            assert_eq!(sky.get("world_scale").and_then(Value::as_f64), fixed.then_some(1.0));
            assert_eq!(sky.get("sky_backdrop").and_then(Value::as_bool), fixed.then_some(true));
        };

        // 1. Zanzibar: object_names ('bob'), device_groups ('gate'), trigger_volumes ('kill_sharks'), and no
        // bipeds: its Elite and Master Chief wait for a script that never comes.
        let (t1, zan_p, _) = stage_tmp("zanzibar.map", "zan_parity");
        check_sky(&zan_p, true);
        let flags = zan_p["netgame_flags"].as_array().unwrap();
        for team in 0..=1 {
            for kind in [2, 3] {
                assert!(flags.iter().any(|f| f["h2_type"] == kind && f["team"] == team
                    && f["identifier"] == 0 && f["variant_mask"].as_u64().unwrap() & 2 != 0));
            }
        }
        assert!(flags.iter().any(|f| f["h2_type"] == 2 && f["team"] == 8
            && f["variant_mask"].as_u64().unwrap() & 4 != 0));
        let zones = &zan_p["spawn_zones"];
        assert!(zones["objective_reset_z"].as_f64().unwrap() < 0.0);
        assert_eq!(zones["initial"].as_array().unwrap().len(), 7);
        assert_eq!(zones["respawn"].as_array().unwrap().len(), 13);
        let zone = &zones["respawn"][0];
        assert_eq!(zone["team_mask"], 1);
        assert_eq!(zone["game_mask"], 8);
        assert_eq!(zone["flags"], 2);
        assert_eq!(zone["lower"], 3.0);
        assert_eq!(zone["upper"], 3.0);
        assert_eq!(zone["weight"], 0.5);
        assert!(zan_p["object_names"].as_array().unwrap().iter().any(|o| o["name"].as_str() == Some("bob")));
        assert!(zan_p["device_groups"].as_array().unwrap().iter().any(|g| g["name"].as_str() == Some("gate")));
        assert!(zan_p["trigger_volumes"].as_array().unwrap().iter().any(|v| v["name"].as_str() == Some("kill_sharks")));
        let bipeds = zan_p["entries"].as_array().unwrap().iter().filter(|e| e["kind"].as_str() == Some("biped")).count();
        assert_eq!(bipeds, 0);
        // The house gate and its keypad share a group that changes only once.
        for class in ["mach", "ctrl"] {
            let e = zan_p["entries"].as_array().unwrap().iter().find(|e| e["tag_class"] == class && e["h2_device"]["position_group"] == 0);
            assert_eq!(e.unwrap()["device_groups"]["position"]["flags"], 1, "{class}");
        }
        // Each of the gate's parts moves from the rest pose its mesh is drawn in.
        assert!(zan_p["entries"].as_array().unwrap().iter().filter_map(|e| e.get("h2_door")).all(|d| d["anchor"] == "rest"));
        // The keypad is a toggle; Containment's two switches (below) only turn on.
        let presses = |p: &Value| -> Vec<u64> {
            p["entries"].as_array().unwrap().iter().filter_map(|e| e["h2_device"]["control"]["type"].as_u64()).collect()
        };
        assert_eq!(presses(&zan_p), [0]);
        let _ = std::fs::remove_dir_all(&t1);

        // 2. Containment: starting_profiles with primary/secondary weapon + object_name/device_group links.
        if dir.join("containment.map").exists() {
            let (t2, cnt_p, _) = stage_tmp("containment.map", "cnt_parity");
            check_sky(&cnt_p, false);
            let profs = cnt_p["starting_profiles"].as_array().unwrap();
            assert!(!profs.is_empty());
            assert!(profs[0]["primary_weapon"].as_str().is_some());
            assert!(cnt_p["entries"].as_array().unwrap().iter().any(|e| e["object_name"].as_str().is_some()));
            assert!(cnt_p["entries"].as_array().unwrap().iter().any(|e| e["h2_device"]["position_group_name"].as_str().is_some()));
            assert_eq!(presses(&cnt_p), [1, 1]);
            let doors: Vec<_> = cnt_p["entries"].as_array().unwrap().iter()
                .filter_map(|e| e.get("h2_door")).collect();
            assert_eq!(doors.len(), 4);
            assert!(doors.iter().all(|d| d["machine"]["position_acceleration"] == 1.0
                && d["machine"]["delay_seconds"] == 0.0));
            let _ = std::fs::remove_dir_all(&t2);
        }

        if dir.join("gemini.map").exists() {
            let (tmp, p, _) = stage_tmp("gemini.map", "gem_doors");
            let graph: Value = serde_json::from_slice(&std::fs::read(tmp.join("bsp/clusters_0.json")).unwrap()).unwrap();
            let clusters = graph["clusters"].as_array().unwrap();
            assert_eq!(clusters.len(), 25);
            assert_eq!(graph["leaf_clusters"].as_array().unwrap().len(), 6909);
            let mut changed = Vec::new();
            for (i, c) in clusters.iter().enumerate() {
                if let Some(sky) = c.get("sky_override") {
                    changed.push(i);
                    assert_eq!(sky["index"], 1);
                    for (j, expected) in [0.14902, 0.14902, 0.2].iter().enumerate() {
                        assert!((sky["outdoor_ambient"]["color"][j].as_f64().unwrap() - expected).abs() < 1e-5);
                    }
                    for (j, expected) in [0.0823529, 0.145098, 0.168627].iter().enumerate() {
                        assert!((sky["outdoor_fog"]["color"][j].as_f64().unwrap() - expected).abs() < 1e-5);
                    }
                    assert_eq!(sky["outdoor_fog"]["start_distance"], 0.0);
                    assert!((sky["outdoor_fog"]["max_density"].as_f64().unwrap() - 0.2).abs() < 1e-5);
                    assert_eq!(sky["outdoor_fog"]["opaque_distance"], 200.0);
                }
            }
            assert_eq!(changed, [1, 2, 10, 14, 15, 18]);
            assert_eq!(p["entries"].as_array().unwrap().iter().filter(|e| e["kind"] == "sky").count(), 1);
            let mut count = 0;
            for d in p["entries"].as_array().unwrap().iter().filter_map(|e| e.get("h2_door")) {
                let machine = &d["machine"];
                if machine["type"] == 0 {
                    assert_eq!(d["seconds"], 0.25);
                    assert_eq!(machine["position_acceleration"], 4.0);
                    assert_eq!(machine["depowered_speed"], 0.0);
                    assert_eq!(machine["depowered_acceleration"], 900.0);
                    assert_eq!(machine["delay_seconds"], 0.5);
                    count += 1;
                } else {
                    assert!(machine.get("position_acceleration").is_none());
                }
            }
            assert_eq!(count, 6);
            let _ = std::fs::remove_dir_all(&tmp);
        }

        // 3. Lockout: weather ('snow_fallling', 5 outdoor clusters), 10 weather polyhedra, portals, and snde.
        if dir.join("lockout.map").exists() {
            let (t3, lck_p, lck_s) = stage_tmp("lockout.map", "lck_parity");
            check_sky(&lck_p, true);
            let w = lck_p["weather"].as_array().unwrap();
            assert_eq!(w.len(), 1);
            assert_eq!(w[0]["palette"][0]["name"].as_str(), Some("snow_fallling"));
            assert_eq!(w[0]["systems"][0]["system"], r"scenarios\multi\lockout\lockout");
            assert_eq!(w[0]["systems"][0]["particles"][0]["type"], 1);
            assert_eq!(w[0]["systems"][0]["clusters"], 5);
            let fog: Value = serde_json::from_slice(&std::fs::read(t3.join("fog.json")).unwrap()).unwrap();
            assert_eq!(fog["weather"]["systems"], w[0]["systems"]);
            assert_eq!(w[0]["clusters"].as_array().unwrap().len(), 5);
            assert_eq!(w[0]["polyhedra"].as_array().unwrap().len(), 10);
            let lck_c: Value = serde_json::from_slice(&std::fs::read(t3.join("bsp/clusters_0.json")).unwrap()).unwrap();
            assert_eq!(lck_c["cluster_count"].as_u64(), Some(16));
            assert_eq!(lck_c["portals"].as_array().unwrap().len(), 41);
            assert_eq!(lck_s["sound_environments"].as_object().unwrap().len(), 3);
            assert_eq!(lck_s["background_zones"].as_array().unwrap().len(), 16);
            let _ = std::fs::remove_dir_all(&t3);
        }

        for (map, count) in [("backwash.map", 12), ("warlock.map", 34)] {
            if dir.join(map).exists() {
                let (tmp, rain, _) = stage_tmp(map, &format!("rain_{count}"));
                let system = &rain["weather"][0]["systems"][0];
                assert_eq!(system["particles"][0]["type"], 2);
                assert_eq!(system["clusters"], count);
                let _ = std::fs::remove_dir_all(&tmp);
            }
        }

        for (map, count) in [("backwash.map", 4), ("triplicate.map", 2)] {
            if dir.join(map).exists() {
                let (tmp, placement, manifest) = stage_tmp(map, &format!("moving_sounds_{count}"));
                let attached: Vec<_> =
                    manifest["emitters"].as_array().unwrap().iter().filter(|e| e["machine_entry"].is_number()).collect();
                assert_eq!(attached.len(), count, "{map}");
                for sound in attached {
                    let index = sound["machine_entry"].as_u64().unwrap() as usize;
                    let owner = &placement["entries"][index];
                    assert!(owner["h2_door"].is_object());
                    assert_eq!(owner["asset"], sound["attached_to"]);
                    assert!(sound["node"].as_str().is_some_and(|s| !s.is_empty()));
                }
                let _ = std::fs::remove_dir_all(&tmp);
            }
        }

        // 4. Headlong: 9 trigger volumes.
        if dir.join("headlong.map").exists() {
            let (t4, hdl_p, _) = stage_tmp("headlong.map", "hdl_parity");
            check_sky(&hdl_p, false);
            assert_eq!(hdl_p["trigger_volumes"].as_array().unwrap().len(), 9);
            let _ = std::fs::remove_dir_all(&t4);
        }
    }

    /// One of MCC's maps staged for a test: its placement.json and its
    /// manifest.json. `None` where MCC is not installed.
    fn live_stage(map: &str, tag: &str) -> Option<(Value, Value)> {
        let dir = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11");
        let path = dir.join(map);
        if !path.exists() {
            return None;
        }
        let tmp = std::env::temp_dir().join(format!("blam_cache_test_h2_{tag}"));
        let _ = std::fs::remove_dir_all(&tmp);
        let cache = Cache::open(&path, None).expect("open h2 map");
        stage(&cache, &tmp).expect("stage h2 map");
        let [placement, manifest] = ["placement.json", "manifest.json"].map(|f| serde_json::from_slice(&std::fs::read(tmp.join(f)).unwrap()).unwrap());
        let _ = std::fs::remove_dir_all(&tmp);
        Some((placement, manifest))
    }

    #[test]
    fn optional_live_h2_lift_steam_starts_at_the_vent() {
        // The attachments use an empty marker or direction_in. The particle
        // system itself asks for direction_up on all four maps.
        for (map, count, height) in [
            ("foundation.map", 4, 0.30),
            ("headlong.map", 2, 0.0155),
            ("cyclotron.map", 3, 0.0155),
            ("highplains.map", 1, 0.0155),
        ] {
            let Some((p, _)) = live_stage(map, &format!("steam_{map}")) else { continue };
            let vents: Vec<_> = p["vfx_descriptors"].as_array().unwrap().iter()
                .filter(|v| v["world_placed"] == true && v["marker"] == "direction_up")
                .collect();
            assert_eq!(vents.len(), count, "{map}");
            for v in vents {
                assert_eq!(v["suggested_niagara"], "NS_CE_Steam", "{map}");
                assert!((v["rotation_deg"][0].as_f64().unwrap() + 10.0).abs() < 0.001, "{map}");
                let pos = &v["pos"];
                assert!(p["lifts"].as_array().unwrap().iter().any(|lift| {
                    let delta = |i: usize| pos[i].as_f64().unwrap() - lift["pos"][i].as_f64().unwrap();
                    delta(0).hypot(delta(1)) < 0.001 && (delta(2) - height).abs() < 0.001
                }), "{map} at {pos}");
            }
        }
    }

    #[test]
    fn optional_live_h2_flares_without_lights_expand_each_marker() {
        // On Terminal a single headlight attachment names two positions
        // on each train. The monitor's glow on Backwash names four.
        for (map, count, distances) in [
            ("street_sweeper.map", 10, [16, 200]),
            ("needle.map", 7, [16, 40]),
            ("triplicate.map", 6, [90, 100]),
            ("backwash.map", 6, [0, 0]),
            ("headlong.map", 3, [0, 0]),
            ("elongation.map", 1, [0, 5]),
            ("lockout.map", 0, [0, 0]),
        ] {
            let Some((placement, _)) = live_stage(map, &format!("flare_{map}")) else { continue };
            let mut positions = std::collections::HashSet::new();
            for entry in placement["entries"].as_array().unwrap() {
                for light in entry["lights"].as_array().into_iter().flatten() {
                    let flare = &light["lens_flare"];
                    if flare.is_null() || light["tag_path"] != flare["tag_path"] {
                        continue;
                    }
                    assert_eq!(light["intensity"], 0.0);
                    if map == "triplicate.map" {
                        assert_eq!(light["node"], "one");
                    } else if map == "backwash.map" {
                        assert_eq!(light["node"], "monitor_root");
                    }
                    assert_eq!(flare["fade_distance"], json!(distances.map(f64::from)), "{map}");
                    assert!(flare["reflections"][0]["bitmap"].is_string());
                    assert!(positions.insert((entry["pos"].to_string(), light["offset"].to_string())), "{map}");
                }
            }
            assert_eq!(positions.len(), count, "{map}");
        }
    }

    #[test]
    fn optional_live_h2_sun_flares_keep_the_turned_light_and_picture_order() {
        for (map, yaw, frames) in [
            ("headlong.map", 305.0, vec![0, 1, 2, 2, 1, 4, 1, 1, 2, 5, 6]),
            ("street_sweeper.map", 75.0, vec![0, 1, 2, 2, 1, 4, 1, 1, 2, 5, 6]),
            ("gemini.map", 270.0, vec![2]),
        ] {
            let Some((placement, _)) = live_stage(map, &format!("sky_lens_{map}")) else { continue };
            let sky = placement["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "sky").unwrap();
            let sun = &sky["lights"][0];
            let actual = sun["yaw"].as_f64().unwrap().to_degrees().rem_euclid(360.0);
            assert!((actual - yaw).abs() < 0.01, "{map}: {actual}");
            let sprites = sun["lens_flare"]["reflections"].as_array().unwrap();
            assert_eq!(sprites.iter().map(|r| r["bitmap_index"].as_u64().unwrap()).collect::<Vec<_>>(), frames, "{map}");
            assert!(sprites.iter().all(|r| r["scale_by_distance"] == true));
        }
        if let Some((placement, _)) = live_stage("lockout.map", "sky_lens_no_flare") {
            let sky = placement["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "sky").unwrap();
            assert!(sky["lights"][0].get("lens_flare").is_none());
        }
    }

    /// The staged entries of the object tag whose path ends in `leaf`.
    fn placed<'a>(placement: &'a Value, class: &str, leaf: &str) -> Vec<&'a Value> {
        let entries = placement["entries"].as_array().unwrap().iter();
        entries.filter(|e| e["tag_class"] == class && e["asset"].as_str().is_some_and(|a| a.rsplit('\\').next() == Some(leaf))).collect()
    }

    /// Placements with flag bit 0 wait for a script: Zanzibar's three E3
    /// coils (its other 22 stand), Backwash's two short vents with their
    /// lifts (its four real ones stay). Terminal's trains, which its script
    /// also names, are not flagged and stay.
    #[test]
    fn optional_live_h2_objects_only_a_script_creates_are_left_out() {
        if let Some((zan, manifest)) = live_stage("zanzibar.map", "zan_script") {
            assert_eq!(placed(&zan, "bloc", "fusion_coil").len(), 22);
            assert_eq!(placed(&zan, "scen", "battle_rifle").len() + placed(&zan, "scen", "energy_blade").len(), 0);
            let note = "3 x objects\\gear\\human\\military\\fusion_coil\\fusion_coil (created only by a script) not placed";
            assert!(manifest["notes"].as_array().unwrap().iter().any(|n| n == note), "{}", manifest["notes"]);
        }
        if let Some((bws, _)) = live_stage("backwash.map", "bws_script") {
            let lifts: Vec<&str> = bws["lifts"].as_array().unwrap().iter().map(|l| l["asset"].as_str().unwrap()).collect();
            assert_eq!(lifts.len(), 4, "{lifts:?}");
            assert!(lifts.iter().all(|a| a.ends_with("backwash_lift")), "{lifts:?}");
            assert_eq!(placed(&bws, "bloc", "hvac_lift_short").len() + placed(&bws, "scen", "resupply_capsule_crate").len(), 0);
        }
        if let Some((trm, _)) = live_stage("triplicate.map", "trm_script") {
            for train in ["ze_train", "ze_train_west", "ze_train_deathball", "ze_train_west_deathball"] {
                assert_eq!(placed(&trm, "mach", train).len(), 1, "{train}");
            }
        }
    }

    /// A prop is drawn in its variant: a teleporter placed as a `receiver`
    /// has 174 triangles of rings where the sender has 348 (Coagulation, and
    /// Gemini's own teleporter), and Colossus's empty gas container, whose
    /// default variant hides the gas, loses its 176. Turf's white trucks name
    /// a variant too, but the parts are the first ones: same file as ever.
    #[test]
    fn optional_live_h2_props_wear_their_variant() {
        let triangles = |manifest: &Value, gltf: &Value| -> u64 {
            let models = manifest["models"].as_array().unwrap();
            models.iter().find(|m| m["gltf"] == *gltf).unwrap_or_else(|| panic!("{gltf} is not staged"))["triangles"].as_u64().unwrap()
        };
        for (map, tag, leaf) in [("coagulation.map", "coa_look", "2way_teleporter"), ("gemini.map", "gmn_look", "2way_teleporter_variant")] {
            let Some((placement, manifest)) = live_stage(map, tag) else { continue };
            let (receivers, senders): (Vec<&Value>, Vec<&Value>) = placed(&placement, "scen", leaf)
                .into_iter()
                .map(|e| &e["model"])
                .partition(|m| m.as_str().unwrap().ends_with("__receiver__scen.gltf"));
            assert_eq!(receivers.len(), 2, "{map}");
            assert!(!senders.is_empty() && senders.iter().all(|m| m.as_str().unwrap().ends_with(&format!("_{leaf}__scen.gltf"))), "{senders:?}");
            // The rings, and a plasma sheet of its own (16 and 24).
            assert_eq!(triangles(&manifest, senders[0]), 348 + 16, "{map}");
            assert_eq!(triangles(&manifest, receivers[0]), 174 + 24, "{map}");
        }
        if let Some((placement, manifest)) = live_stage("colossus.map", "col_look") {
            let cans = placed(&placement, "bloc", "gas_container");
            assert_eq!(cans.len(), 4);
            for can in cans {
                assert!(can["model"].as_str().unwrap().ends_with("gas_container__default__bloc.gltf"), "{}", can["model"]);
                assert!(can["collision"].as_str().unwrap().ends_with("gas_container.json"), "{}", can["collision"]);
                assert_eq!(triangles(&manifest, &can["model"]), 712 - 176);
            }
        }
        if let Some((placement, _)) = live_stage("turf.map", "trf_look") {
            let trucks = placed(&placement, "bloc", "panel_truck");
            assert_eq!(trucks.len(), 2);
            assert!(trucks.iter().all(|t| t["model"].as_str().unwrap().ends_with("panel_truck__bloc.gltf")), "{trucks:?}");
        }
    }

    /// What `change_colors` settles on: an object whose slots hold `slots`
    /// (weight, lower, upper, variant), in `variant`, placed at `at` with
    /// `active` at +0x38 and `own` at +0x3C.
    #[allow(clippy::type_complexity)]
    fn painted(slots: &[&[(f32, [f32; 3], [f32; 3], &str)]], variant: &str, at: [f32; 3], own: (u32, [u8; 4]), dressed: bool) -> Vec<Option<[f64; 3]>> {
        use crate::h2::variant::testing::{at as struct_at, tag, Image};
        let mut m = Image::new();
        let obje = m.tag(b"bloc", 0xC0);
        let list = m.block(obje + 0xAC, slots.len(), 0x10);
        for (k, permutations) in slots.iter().enumerate() {
            let p = m.block(list + 0x10 * k, permutations.len(), 0x20);
            for (j, (weight, lower, upper, name)) in permutations.iter().enumerate() {
                m.floats(p + 0x20 * j, &[*weight, lower[0], lower[1], lower[2], upper[0], upper[1], upper[2]]);
                m.sid(p + 0x20 * j + 0x1C, name);
            }
        }
        let placement = m.alloc(0x4C);
        m.floats(placement + 0x08, &at);
        m.put(placement + 0x38, &own.0.to_le_bytes());
        m.put(placement + 0x3C, &own.1);
        let cache = m.cache();
        let cc = change_colors(&tag(&cache, 0), &struct_at(&cache, placement), variant, dressed);
        let slots = cc.map(|v| v.as_array().unwrap().clone()).unwrap_or_default();
        slots
            .iter()
            .map(|s| {
                let p = s["permutations"].get(0)?;
                assert!(p["weight"] == 1.0 && p["lower"] == p["upper"], "{p}");
                Some(std::array::from_fn(|i| p["lower"][i].as_f64().unwrap()))
            })
            .collect()
    }

    fn near(got: &[Option<[f64; 3]>], want: &[Option<[f64; 3]>]) {
        let close = |a: &Option<[f64; 3]>, b: &Option<[f64; 3]>| match (a, b) {
            (Some(a), Some(b)) => (0..3).all(|i| (a[i] - b[i]).abs() < 2e-3),
            _ => a.is_none() && b.is_none(),
        };
        assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| close(a, b)), "{got:?} is not {want:?}");
    }

    /// Turf's `res_container` has a colour for each of its variants, and all
    /// eight stand in the model's first, `blue`. Drawn from all three, the
    /// last three of these places give yellow, yellow and orange. A variant
    /// none of them names leaves a bin white.
    #[test]
    fn a_change_colour_of_another_variant_is_not_drawn() {
        let [blue, yellow, orange] = [[0.1333, 0.1333, 0.8667], [1.0, 0.251, 0.0], [1.0, 0.8627, 0.0]];
        let bin: &[(f32, [f32; 3], [f32; 3], &str)] = &[(1.0, blue, blue, "blue"), (1.0, yellow, yellow, "yellow"), (1.0, orange, orange, "orange")];
        for at in [[-8.46909, -10.74709, 2.90951], [-7.40259, 1.92698, 2.00024], [-6.8342, -7.89168, 1.95096], [-9.60418, -0.63916, 2.00695]] {
            near(&painted(&[bin], "blue", at, (0, [0; 4]), true), &[Some([0.1333, 0.1333, 0.8667])]);
            near(&painted(&[bin], "", at, (0, [0; 4]), true), &[]);
        }
        // The panel truck's name no variant: 0.4, 0.2, 0.2 shares whatever
        // it wears, and Turf's two are tan.
        let truck: &[(f32, [f32; 3], [f32; 3], &str)] = &[
            (0.4, [0.8118, 0.8078, 0.7804], [0.7686, 0.7529, 0.6667], ""),
            (0.2, [0.7725, 0.0549, 0.251], [0.6274, 0.0274, 0.0471], ""),
            (0.2, [0.502, 0.4, 0.2902], [0.4157, 0.3333, 0.2431], ""),
        ];
        near(&painted(&[truck], "white_panel_truck", [12.96765, 8.17643, -0.0498], (0, [0; 4]), true), &[Some([0.4868, 0.3882, 0.2819])]);
    }

    /// Headlong's crates, slot by slot: the ends mixed by hue, by a share
    /// that takes its absolute value after the slot's offset (this `crate_multi`
    /// stands at a negative y, so slots 1 to 3 differ from |y| + the offset).
    #[test]
    fn change_colours_mix_by_hue() {
        let single: &[(f32, [f32; 3], [f32; 3], &str)] = &[(1.0, [0.8235, 0.7608, 0.3098], [0.3137, 0.4863, 0.7451], "")];
        near(&painted(&[single], "", [-13.26789, -11.42596, 5.40965], (0, [0; 4]), true), &[Some([0.312, 0.790, 0.330])]);
        let multi: [&[(f32, [f32; 3], [f32; 3], &str)]; 4] = [
            &[(1.0, [0.7372, 0.2863, 0.2863], [0.6588, 0.651, 0.2667], "")],
            &[(1.0, [0.3137, 0.3451, 0.5726], [0.2627, 0.5726, 0.5333], "")],
            &[(1.0, [0.502, 0.3333, 0.5177], [0.6588, 0.3922, 0.4], "")],
            &[(1.0, [0.4157, 0.5216, 0.4039], [0.4471, 0.6039, 0.6118], "")],
        ];
        near(
            &painted(&multi, "", [-23.53825, -6.84564, 7.60836], (0, [0; 4]), true),
            &[Some([0.671, 0.602, 0.270]), Some([0.307, 0.375, 0.573]), Some([0.577, 0.360, 0.499]), Some([0.435, 0.586, 0.543])],
        );
        // The short way round passes through red: the panel truck's crimson
        // and the tech crate's yellow lie either side of it.
        for (got, want) in [
            (mix_by_hue([0.7725, 0.0549, 0.251], [0.7177, 0.6549, 0.302], 0.5), [0.7451, 0.3450, 0.1832]),
            (mix_by_hue([0.7177, 0.6549, 0.302], [0.7725, 0.0549, 0.251], 0.25), [0.7314, 0.5209, 0.2438]),
        ] {
            assert!((0..3).all(|i| (got[i] - want[i]).abs() < 1e-3), "{got:?} is not {want:?}");
        }
    }

    /// A placement's own colour wins over its object's, by slot. A control's
    /// placement has device flags at the same place (Relic's teleporter
    /// switch: 1) and no colours.
    #[test]
    fn only_a_dressed_placement_sets_a_colour() {
        let single: &[(f32, [f32; 3], [f32; 3], &str)] = &[(1.0, [0.8235, 0.7608, 0.3098], [0.3137, 0.4863, 0.7451], "")];
        let red = (1, [0x00, 0x33, 0xFF, 0x00]);
        near(&painted(&[single], "", [1.0, 2.0, 3.0], red, true), &[Some([1.0, 0.2, 0.0])]);
        near(&painted(&[], "", [1.0, 2.0, 3.0], (1, [0; 4]), false), &[]);
    }
}
