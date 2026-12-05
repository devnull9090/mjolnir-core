//! Devices: machines (doors, platforms, gears) and controls (switches),
//! staged in the vocabulary the Halo 2 stager writes (`crate::h2::stage`),
//! so tools/level/h2_machines.py and h2_door_machines.py build the
//! simulation's machines for them as they do for Halo 2's:
//!
//! - every machine and control carries `h2_device` (its power and position
//!   groups, and a machine's own device and machine flags); a control and
//!   the machines of its position group work together;
//! - a gear (machine type 2) whose one node turns about one axis carries
//!   `h2_motion` (its turn, and its collision BSP in its node's space);
//! - any other machine whose `device:position` animation decodes carries
//!   `h2_door`: its render model's nodes and rest pose, every node's pose
//!   at every frame, its machine fields and one collision BSP per node.
//!
//! Measured on the MCC maps (Dec 2023 build): zanzibar, deadlock,
//! bunkerworld, cyberdyne, isolation, spacecamp and the rest.
//!
//! Scenario (from the tag's start): device groups +0x12C (0x28 each: name
//! char[32], initial value f32 +0x20, flags u16 +0x24); machines +0x138
//! (0x88 each) with their palette at +0x144; controls +0x168 (0x78 each)
//! with their palette at +0x174. A placement starts as every object's
//! (palette index i16, name index i16, flags u32, position +0x08, rotation
//! +0x14, scale +0x20); its device part has the power group i16 +0x6C, the
//! position group i16 +0x6E, device flags u32 +0x70 and the machine's or
//! control's own flags u32 +0x74 (machine bit 0: does not operate
//! automatically; set on doors only a switch opens).
//!
//! Device tag (after the object part): device flags +0xF8, power
//! transition +0xFC and acceleration +0x100, position transition +0x104
//! (a rate, 1 / seconds; 900 when the time is 0) and acceleration +0x108,
//! sound references (0x10 each) open +0x118, close +0x128, opened +0x138,
//! closed +0x148, depowered +0x158, repowered +0x168, automatic activation
//! radius +0x18C. Machine: type i16 +0x190 (0 door, 1 platform, 2 gear),
//! flags u16 +0x192, door open time f32 +0x194. Control: type i16 +0x190,
//! triggers i16 +0x192, call value f32 +0x194, on +0x19C, off +0x1AC and
//! deny +0x1BC sounds. The object's model (`hlmt`, +0x34) names the render
//! model +0x00, the collision model +0x10, the animation graph +0x20.
//!
//! Animation graph (`jmad`): nodes +0x14 (0x20 each, name string id
//! first); animations +0x50 (0x88 each: name string id, frame count i16
//! +0x10, type i8 +0x12 (0 base, 1 overlay: every device animation seen
//! is an overlay, whose translation keys add to the node's default and
//! whose rotation keys turn it, default * key), resource group i16 +0x28
//! and member i16 +0x2A); resource groups
//! +0xF8 (0x0C each: member count, then the resource handle u32 at +0x04).
//! The resource's root block (+0x00) holds the members, 0x30 each: frame
//! count i16 +0x08, node count u8 +0x0A, the sizes of the static node
//! flags i8 +0x0C, animated node flags i8 +0x0D, movement i16 +0x0E, pill
//! i16 +0x10 and static data i16 +0x12, the compressed (animated) data's
//! size u32 +0x18 and the data itself at +0x1C. The data is the static
//! codec block, the animated codec block, the static node flags and the
//! animated node flags (rotation, translation and scale bit fields, one
//! bit a graph node, each a whole number of u32s). The codecs are Halo 2's
//! (crate::h2::door::animate); device animations use codecs 3, 4 and 6.
//!
//! Collision model (`coll`): regions +0x20 (0x10: name, permutations at
//! +0x04), permutations 0x28 (name, BSPs at +0x04), BSPs 0x64 (node i16,
//! then the collision BSP's eight blocks from +0x04 in the structure BSP's
//! layout, crate::h3::collision::read_tag_bsp).
//!
//! Skinned meshes (vertex declaration 3) name each vertex's node, which the
//! model staging writes as `_NODE` so a door's parts can be cut apart
//! (crate::h3::geometry, `Mesh::skin`).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::animation::{turn_from_codec, Turn};
use crate::h2::collision::ARRAY_ORDER;
use crate::h2::door::animate;
use crate::h2::stage::{sanitize, write_json};
use crate::h3::{collision, Cache, Struct};
use crate::Error;

/// A machine or control placement: what `h2_device` carries.
#[derive(Debug, Clone)]
struct Device {
    group: &'static str,
    object: u32,
    asset: String,
    pos: [f32; 3],
    power_group: i16,
    position_group: i16,
    device_flags: u32,
    own_flags: u32,
}

/// The scenario's machines and controls, in block order.
fn devices(cache: &Cache) -> (Vec<Device>, Vec<Value>) {
    let mut out = Vec::new();
    let Some(scnr) = cache.first(crate::h3::Group::new(b"scnr")) else { return (out, Vec::new()) };
    let root = scnr.root;
    let groups: Vec<Value> = root
        .block(0x12C, 0x28)
        .iter()
        .map(|g| {
            let b = g.bytes(0, 32);
            let name = String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned();
            json!({"name": name, "initial": g.f32(0x20), "flags": g.u16(0x24)})
        })
        .collect();
    for (group, at, size, palette_at) in [("mach", 0x138usize, 0x88usize, 0x144usize), ("ctrl", 0x168, 0x78, 0x174)] {
        let palette = root.block(palette_at, 0x10);
        for e in root.block(at, size).iter() {
            let Ok(index) = usize::try_from(e.i16(0x00)) else { continue };
            let Some(object) = palette.get(index).and_then(|p| p.tagref(0x00)) else { continue };
            out.push(Device {
                group,
                object: object.datum(),
                asset: object.name().to_string(),
                pos: e.vec3(0x08),
                power_group: e.i16(0x6C),
                position_group: e.i16(0x6E),
                device_flags: e.u32(0x70),
                own_flags: e.u32(0x74),
            });
        }
    }
    (out, groups)
}

/// What a machine does, worked out once per machine tag.
enum Motion {
    Gear(Value),
    Door(Value),
    /// It never moves (no graph, or no `device:position` animation).
    Still,
    Unread(String),
}

/// A render model node: name, parent, rest translation and rotation.
struct Node {
    name: String,
    parent: i16,
    t: [f32; 3],
    r: [f32; 4],
}

fn norm(q: [f32; 4]) -> [f32; 4] {
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    q.map(|c| c / n)
}

/// The quaternion product a * b ((i, j, k, w)): b's turn, then a's.
fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by + ay * bw + az * bx - ax * bz,
        aw * bz + az * bw + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Everything a machine's motion needs from its tags, read before the
/// animation resource is (which needs the cache mutably).
struct Source {
    name: String,
    kind: u16,
    flags: u16,
    door_open_time: f32,
    radius: f32,
    rate: f32,
    nodes: Vec<Node>,
    graph_nodes: Vec<String>,
    /// The `device:position` animation's resource handle and member, and
    /// its type (0 base, 1 overlay).
    anim: Option<(u32, usize, i8)>,
    coll: Option<u32>,
    sounds: Value,
}

fn source(cache: &Cache, object: u32) -> Result<Source, String> {
    let tag = cache.tag(object).ok_or("no tag data")?;
    let r = tag.root;
    let hlmt = r.tagref(0x34).ok_or("no model")?;
    let mode = hlmt.root.tagref(0x00);
    let graph = hlmt.root.tagref(0x20);
    let nodes = mode
        .map(|m| {
            m.root
                .block(0x30, 0x60)
                .iter()
                .map(|n| Node {
                    name: n.sid(0x00).to_string(),
                    parent: n.i16(0x04),
                    t: n.vec3(0x0C),
                    r: norm([n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)]),
                })
                .collect()
        })
        .unwrap_or_default();
    let (graph_nodes, anim) = match graph {
        Some(g) => {
            let names: Vec<String> = g.root.block(0x14, 0x20).iter().map(|n| n.sid(0x00).to_string()).collect();
            let groups = g.root.block(0xF8, 0x0C);
            let anim = g.root.block(0x50, 0x88).iter().find(|a| a.sid(0x00) == "device:position").and_then(|a| {
                let handle = usize::try_from(a.i16(0x28)).ok().and_then(|i| groups.get(i))?.u32(0x04);
                Some((handle, usize::try_from(a.i16(0x2A)).ok()?, a.u8(0x12) as i8))
            });
            (names, anim)
        }
        None => (Vec::new(), None),
    };
    let mut sounds = json!({});
    for (key, off) in [("open", 0x118usize), ("close", 0x128), ("opened", 0x138), ("closed", 0x148)] {
        if let Some(s) = r.tagref(off) {
            sounds[key] = json!(s.name());
        }
    }
    Ok(Source {
        name: tag.name().to_string(),
        kind: r.u16(0x190),
        flags: r.u16(0x192),
        door_open_time: r.f32(0x194),
        radius: r.f32(0x18C),
        rate: r.f32(0x104),
        nodes,
        graph_nodes,
        anim: if graph.is_some() { anim } else { None },
        coll: hlmt.root.tagref(0x10).map(|c| c.datum()),
        sounds,
    })
}

/// The collision model's BSPs (each region's first permutation), as
/// (node, BSP).
fn coll_bsps<'a>(cache: &'a Cache, coll: u32) -> Vec<(i16, Struct<'a>)> {
    let Some(tag) = cache.tag(coll) else { return Vec::new() };
    let mut out = Vec::new();
    for region in tag.root.block(0x20, 0x10).iter() {
        let Some(perm) = region.block(0x04, 0x28).get(0) else { continue };
        for b in perm.block(0x04, 0x64).iter() {
            out.push((b.i16(0x00), b.at(0x04)));
        }
    }
    out
}

/// Write one collision BSP, node-local, as `<stem>.json` and `.bin` (the
/// layout `bsp/collision_0` has).
fn write_bsp(cache: &Cache, coll: u32, bsp: Struct<'_>, node: Option<i16>, stem: &str, dir: &Path) -> Result<String, Error> {
    let col = collision::read_tag_bsp(bsp);
    let bin = dir.join(format!("{stem}.bin"));
    std::fs::write(&bin, col.to_bin()).map_err(|e| Error::Io(bin.clone(), e))?;
    let (lo, hi) = col.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let counts: serde_json::Map<String, Value> = ARRAY_ORDER.iter().zip(col.counts()).map(|(n, c)| (n.to_string(), json!(c))).collect();
    let mut meta = json!({
        "layout": "ce_pc_v7", "source_layout": "h3_mcc", "coordinate_space": "halo_wu_node_local",
        "tag_path": cache.tag(coll).map(|t| t.name()).unwrap_or(""), "bin": format!("{stem}.bin"),
        "array_order": ARRAY_ORDER, "counts": counts,
        "world_bounds": {"min": lo, "max": hi},
    });
    if let Some(n) = node {
        meta["node"] = json!(n);
    }
    write_json(&dir.join(format!("{stem}.json")), &meta)?;
    Ok(format!("{stem}.json"))
}

/// The `device:position` animation's member: (frames, data, start of the
/// animated codec block, start of the animated node flags).
fn member(cache: &mut Cache, handle: u32, index: usize) -> Result<(usize, Vec<u8>, usize, usize), String> {
    let view = cache.resource((handle & 0xFFFF) as usize).map_err(|e| format!("animation resource: {e}"))?;
    let root = view.root().ok_or("animation resource has no root")?;
    let m = root.block(0x00, 0x30).get(index).ok_or("no animation member")?;
    let frames = m.i16(0x08).max(1) as usize;
    let data = m.data(0x1C).to_vec();
    let static_size = m.i16(0x12).max(0) as usize;
    let compressed = m.u32(0x18) as usize;
    let static_flags = (m.u8(0x0C) as i8).max(0) as usize;
    Ok((frames, data, static_size, static_size + compressed + static_flags))
}

fn motion(cache: &mut Cache, object: u32, dir: &Path, notes: &mut Vec<String>) -> Result<Motion, Error> {
    let s = match source(cache, object) {
        Ok(s) => s,
        Err(why) => return Ok(Motion::Unread(why)),
    };
    let Some((handle, index, kind)) = s.anim else { return Ok(Motion::Still) };
    let (frames, data, codec_at, flags_at) = match member(cache, handle, index) {
        Ok(m) => m,
        Err(why) => return Ok(Motion::Unread(why)),
    };
    let Some(d) = data.get(codec_at..) else { return Ok(Motion::Unread("no animated codec block".into())) };
    let seconds = if s.rate > 0.0 && s.rate < 900.0 { 1.0 / s.rate } else { 1.0 };
    let bsps = s.coll.map(|c| coll_bsps(cache, c)).unwrap_or_default();
    let stem = sanitize(&s.name);
    // A gear of one node turning about one axis of its own (Halo 2's
    // gear test: crate::h2::animation).
    let gear_why = if s.kind != 2 {
        format!("machine type {}", s.kind)
    } else if s.graph_nodes.len() != 1 {
        format!("{} animated nodes", s.graph_nodes.len())
    } else if !(s.rate > 0.0 && s.rate < 900.0) {
        "no position transition time".into()
    } else if kind == 1 && s.nodes.iter().find(|n| n.name == s.graph_nodes[0]).is_some_and(|n| n.r[3].abs() < 0.9999) {
        // An overlay turns the node within its rest rotation; the turn is
        // read as about the object's own axes, so a node resting turned
        // takes the door path, which composes the two.
        "its node rests turned".into()
    } else {
        match turn_from_codec(d, frames as f32, seconds) {
            Ok(turn) => {
                let turn: Turn = turn;
                let mut v = turn.to_json();
                if bsps.len() == 1 && bsps[0].0 <= 0 {
                    v["bsp"] = json!(write_bsp(cache, s.coll.unwrap(), bsps[0].1, None, &format!("collision/{stem}.bsp"), dir)?);
                    // Its triangles in object space (the node rests at the
                    // origin, unturned), the placement's `collision` as the
                    // Halo 2 stager writes a prop's: h2_machines.py builds
                    // the gear's physics from them, and merge_ce_collision.py
                    // keeps them out of the BSP once the machine has them.
                    let col = collision::read_tag_bsp(bsps[0].1);
                    let mut tris: Vec<f32> = Vec::new();
                    for k in 0..col.surfaces.len() {
                        let pts = col.polygon(k);
                        for j in 1..pts.len().saturating_sub(1) {
                            for p in [pts[0], pts[j], pts[j + 1]] {
                                tris.extend_from_slice(&p);
                            }
                        }
                    }
                    let rel = format!("collision/{stem}.json");
                    write_json(&dir.join(&rel), &json!({"tag_path": s.name, "units": "halo_wu", "triangles": tris, "source": "coll"}))?;
                    v["h3_collision"] = json!(rel);
                } else {
                    notes.push(format!("{}: {} collision BSP(s); its collision stays at rest", s.name, bsps.len()));
                }
                if s.sounds.as_object().is_some_and(|o| !o.is_empty()) {
                    v["h3_sounds"] = s.sounds.clone();
                }
                return Ok(Motion::Gear(v));
            }
            Err(why) => why,
        }
    };
    // Any other: a door, a platform, a gear of several parts.
    let count = s.graph_nodes.len();
    let words = count.div_ceil(32);
    let flag = |which: usize| -> Option<Vec<usize>> {
        let mut on = Vec::new();
        for n in 0..count {
            let o = flags_at + 4 * (which * words + n / 32);
            let w = u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?);
            if w >> (n % 32) & 1 == 1 {
                on.push(n);
            }
        }
        Some(on)
    };
    let (Some(rot), Some(slide)) = (flag(0), flag(1)) else { return Ok(Motion::Unread("no node flags".into())) };
    // Graph nodes are found in the render model by name.
    let model_node = |g: usize| s.nodes.iter().position(|n| n.name == s.graph_nodes[g]);
    let map = |list: &[usize]| -> Result<Vec<usize>, String> {
        list.iter()
            .map(|&g| model_node(g).ok_or_else(|| format!("graph node {} is not in the render model", s.graph_nodes[g])))
            .collect()
    };
    let (rot, slide) = match (map(&rot), map(&slide)) {
        (Ok(r), Ok(sl)) => (r, sl),
        (Err(why), _) | (_, Err(why)) => return Ok(Motion::Unread(format!("{gear_why}; {why}"))),
    };
    if d.get(3).copied().unwrap_or(0) != 0 {
        notes.push(format!("{}: {} scaling node(s) in its opening, drawn unscaled", s.name, d[3]));
    }
    let mut poses: Vec<Vec<([f32; 3], [f32; 4])>> = (0..frames).map(|_| s.nodes.iter().map(|n| (n.t, n.r)).collect()).collect();
    if let Err(why) = animate(d, &rot, &slide, &mut poses) {
        return Ok(Motion::Unread(format!("{gear_why}; {why}")));
    }
    // What the keys are relative to. Every device animation seen is an
    // overlay (type 1): the game adds its translation to the node's default
    // and turns the default by its rotation (default * key, in the node's
    // own frame); a base animation's keys replace the default. The staging
    // carries each turning node's rotation whole and each sliding node's
    // translation as an offset from its default, as the Halo 2 stager's
    // keys are (tools/level/h2_door_machines.py `node_matrices`).
    for pose in poses.iter_mut() {
        for &n in &rot {
            if kind == 1 {
                pose[n].1 = norm(qmul(s.nodes[n].r, pose[n].1));
            }
        }
        for &n in &slide {
            if kind != 1 {
                let r = s.nodes[n].t;
                pose[n].0 = [pose[n].0[0] - r[0], pose[n].0[1] - r[1], pose[n].0[2] - r[2]];
            }
        }
    }
    let nodes: Vec<Value> = s.nodes.iter().map(|n| json!({"name": n.name, "parent": n.parent, "t": n.t, "r": n.r})).collect();
    let poses: Vec<Value> = poses.iter().map(|f| json!(f.iter().map(|(t, r)| json!([t, r])).collect::<Vec<_>>())).collect();
    let mut collision = Vec::new();
    for (k, (node, bsp)) in bsps.iter().enumerate() {
        let path = write_bsp(cache, s.coll.unwrap(), *bsp, Some(*node), &format!("collision/{stem}.node{node}_{k}.bsp"), dir)?;
        collision.push(json!({"node": node, "bsp": path}));
    }
    // `anchor`: each part moves from its rest pose, where its mesh is
    // drawn, not from frame 0 (an overlay's frame 0 need not be the rest
    // pose: bunkerworld's tunnel doors are modelled open).
    let mut door = json!({
        "anchor": "rest",
        "frames": frames, "seconds": seconds, "nodes": nodes, "poses": poses,
        "machine": {"type": s.kind, "flags": s.flags, "door_open_time": s.door_open_time, "automatic_radius": s.radius},
        "collision": collision,
    });
    // Its sound tags, by path: Halo 3's sounds are not staged yet, so the
    // Halo 2 `sounds` (staged one-shot ids) is left out.
    if s.sounds.as_object().is_some_and(|o| !o.is_empty()) {
        door["h3_sounds"] = s.sounds;
    }
    Ok(Motion::Door(door))
}

/// Give the placement's machine and control entries (`tag_class` `mach`,
/// `ctrl`) their device fields and motion. Returns (machines that move,
/// doors among them).
pub fn stage(cache: &mut Cache, placement: &mut Value, dir: &Path, notes: &mut Vec<String>) -> Result<(usize, usize), Error> {
    let (devices, groups) = devices(cache);
    let mut motions: BTreeMap<u32, Motion> = BTreeMap::new();
    for d in devices.iter().filter(|d| d.group == "mach") {
        if let std::collections::btree_map::Entry::Vacant(slot) = motions.entry(d.object) {
            let m = motion(cache, d.object, dir, notes)?;
            if let Motion::Unread(why) = &m {
                notes.push(format!("{}: a machine whose motion is not drawn: {why}", d.asset));
            }
            slot.insert(m);
        }
    }
    let (mut moving, mut doors) = (0, 0);
    let Some(entries) = placement["entries"].as_array_mut() else { return Ok((0, 0)) };
    let mut used = vec![false; devices.len()];
    for e in entries.iter_mut() {
        let class = e["tag_class"].as_str().unwrap_or("").to_string();
        if class != "mach" && class != "ctrl" {
            continue;
        }
        let pos: Vec<f32> = e["pos"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
        let asset = e["asset"].as_str().unwrap_or("").to_string();
        let Some(i) = (0..devices.len()).find(|&i| {
            let d = &devices[i];
            !used[i] && d.group == class && d.asset == asset && pos.len() == 3 && (0..3).all(|k| (d.pos[k] - pos[k]).abs() < 1e-4)
        }) else {
            continue;
        };
        used[i] = true;
        let d = &devices[i];
        // A device of some game types only (Deadlock's gate and its
        // switch, placed for the objective games) is left still and
        // unconnected, as its model is left out (crate::h3::stage,
        // `stage_models`): the level holds one set of machines and
        // switches for every game, and an unseen gate would close a way
        // the other games leave open.
        let every_game = e["game_types"].as_array().is_none_or(|g| g.is_empty() || g.iter().any(|t| t == "AllGames"));
        if !every_game {
            if class == "ctrl" || matches!(motions.get(&d.object), Some(Motion::Gear(_) | Motion::Door(_))) {
                notes.push(format!("{}: a device of some game types only ({}); not staged as one", d.asset, e["game_types"]));
            }
            continue;
        }
        e["h2_device"] = json!({"power_group": d.power_group, "position_group": d.position_group});
        if class == "mach" {
            e["h2_device"]["device_flags"] = json!(d.device_flags);
            e["h2_device"]["machine_flags"] = json!(d.own_flags);
        } else {
            e["h2_device"]["control_flags"] = json!(d.own_flags);
        }
        // The device groups by name, as the scenario has them (what a
        // switch sets and the machine follows).
        for (key, g) in [("power", d.power_group), ("position", d.position_group)] {
            if let Some(v) = usize::try_from(g).ok().and_then(|g| groups.get(g)) {
                e["h3_device_groups"][key] = v.clone();
            }
        }
        match motions.get(&d.object) {
            Some(Motion::Gear(v)) => {
                let mut v = v.clone();
                // The object-space triangles stand for the placement's own
                // collision only at its tag's size.
                let scale = e["scale"].as_f64().unwrap_or(1.0);
                if let Some(c) = v.as_object_mut().and_then(|o| o.remove("h3_collision")) {
                    if (scale - 1.0).abs() < 1e-4 {
                        e["collision"] = c;
                    } else {
                        notes.push(format!("{}: a gear placed at scale {scale}; its collision is not staged", d.asset));
                        v.as_object_mut().map(|o| o.remove("bsp"));
                    }
                }
                e["h2_motion"] = v;
                moving += 1;
            }
            Some(Motion::Door(v)) => {
                e["h2_door"] = v.clone();
                moving += 1;
                doors += 1;
            }
            _ => {}
        }
    }
    Ok((moving, doors))
}
