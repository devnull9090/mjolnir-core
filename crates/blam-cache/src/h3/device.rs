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
use crate::h2::door::{decode_codec_block, decode_member_poses, decode_node_flags, MemberLayout, NodePose};
use crate::h2::render::{GltfClip, GltfJoint};
use crate::h2::stage::{sanitize, write_json};
use crate::h3::{collision, Cache, Group, Struct};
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
            json!({"name": name, "initial": g.f32(0x20), "initial_value": g.f32(0x20), "flags": g.u16(0x24)})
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

/// Read a Halo 3 `jmad` resource member: returns `(MemberLayout, data)` with
/// `anim_type` attached (matching `halo3.dll 0x18023ff04`).
fn member(cache: &mut Cache, handle: u32, index: usize, anim_type: i8) -> Result<(MemberLayout, Vec<u8>), String> {
    let view = cache.resource((handle & 0xFFFF) as usize).map_err(|e| format!("animation resource: {e}"))?;
    let root = view.root().ok_or("animation resource has no root")?;
    let m = root.block(0x00, 0x30).get(index).ok_or("no animation member")?;
    let frames = m.i16(0x08).max(1) as usize;
    let node_count = m.u8(0x0A) as usize;
    let data = m.data(0x1C).to_vec();
    let static_size = m.i16(0x12).max(0) as usize;
    let uncompressed = m.u32(0x14) as usize;
    let compressed = m.u32(0x18) as usize;
    let animated_size = if compressed > 0 { compressed } else { uncompressed };
    let static_flags = (m.u8(0x0C) as i8).max(0) as usize;
    let animated_flags = (m.u8(0x0D) as i8).max(0) as usize;
    let movement_size = m.i16(0x0E).max(0) as usize;
    let pill_size = m.i16(0x10).max(0) as usize;
    Ok((
        MemberLayout {
            anim_type,
            frames,
            node_count,
            static_flags_size: static_flags,
            animated_flags_size: animated_flags,
            movement_data_size: movement_size,
            pill_offset_data_size: pill_size,
            static_data_size: static_size,
            animated_data_size: animated_size,
        },
        data,
    ))
}

/// Decode primary animation clips from a Halo 3 placed object's `jmad`
/// (`object + 0x34 -> hlmt + 0x20 -> jmad`) for glTF 2.0 `animations` export,
/// using the full 0–8 codec + static/animated two-pass decoder.
pub(crate) fn decode_object_clips(
    cache: &mut Cache,
    object_name: &str,
    class: &str,
    mode_nodes: &[GltfJoint],
    max_clips: usize,
) -> Vec<GltfClip> {
    if mode_nodes.is_empty() || max_clips == 0 || class.len() != 4 {
        return Vec::new();
    }
    let group = Group::new(class.as_bytes().try_into().unwrap());
    let Some(obj_datum) = cache
        .map
        .tags
        .iter()
        .find(|t| t.group == group && t.name == object_name && t.offset.is_some())
        .map(|t| t.datum)
    else {
        return Vec::new();
    };
    let (graph_nodes, candidates): (Vec<String>, Vec<(u8, String, u32, usize, i8)>) = {
        let Some(tag) = cache.tag(obj_datum) else { return Vec::new() };
        let Some(hlmt) = tag.root.tagref(0x34) else { return Vec::new() };
        let Some(graph) = hlmt.root.tagref(0x20) else { return Vec::new() };
        let gnodes: Vec<String> = graph.root.block(0x14, 0x20).iter().map(|n| n.sid(0x00).to_string()).collect();
        let groups = graph.root.block(0xF8, 0x0C);
        let mut cands = Vec::new();
        for a in graph.root.block(0x50, 0x88).iter() {
            let name = a.sid(0x00);
            if a.i16(0x10) < 2 {
                continue;
            }
            let Some(gi) = usize::try_from(a.i16(0x28)).ok() else { continue };
            let Some(mi) = usize::try_from(a.i16(0x2A)).ok() else { continue };
            let Some(handle) = groups.get(gi).map(|g| g.u32(0x04)) else { continue };
            let anim_type = a.u8(0x12) as i8;
            let prio = if name == "device:position" {
                0
            } else if name.starts_with("device:") {
                1
            } else if name.contains("idle") {
                2
            } else if name.contains("move") || name.contains("stand") {
                3
            } else {
                4
            };
            cands.push((prio, name.to_string(), handle, mi, anim_type));
        }
        cands.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        (gnodes, cands)
    };
    if graph_nodes.is_empty() || candidates.is_empty() {
        return Vec::new();
    }
    let graph_to_model: Vec<Option<usize>> = graph_nodes
        .iter()
        .map(|g| mode_nodes.iter().position(|n| n.name == *g))
        .collect();
    let rest: Vec<NodePose> = mode_nodes.iter().map(|n| NodePose::new(n.t, n.r)).collect();
    let mut out = Vec::new();
    for (_, name, handle, mi, anim_type) in candidates {
        if out.len() >= max_clips {
            break;
        }
        let Ok((mut layout, data)) = member(cache, handle, mi, anim_type) else { continue };
        if layout.node_count == 0 {
            layout.node_count = graph_nodes.len();
        }
        if let Ok(frames) = decode_member_poses(&data, layout, &graph_to_model, &rest) {
            out.push(GltfClip { name, fps: 30.0, frames });
        }
    }
    out
}

/// Inspect a placed Halo 3 object's `jmad` metadata (tag path, node count,
/// animation count, and distinct codec IDs) without requiring render-model joints.
pub(crate) fn object_jmad_summary(
    cache: &mut Cache,
    object_name: &str,
    class: &str,
    has_rigid_node_skin: bool,
    has_per_mesh_node_map: bool,
) -> Option<Value> {
    if class.len() != 4 {
        return None;
    }
    let group = Group::new(class.as_bytes().try_into().ok()?);
    let obj_datum = cache
        .map
        .tags
        .iter()
        .find(|t| t.group == group && t.name == object_name && t.offset.is_some())
        .map(|t| t.datum)?;
    let (tag_path, node_count, animation_count, handles): (String, usize, usize, Vec<(u32, usize, i8)>) = {
        let tag = cache.tag(obj_datum)?;
        let hlmt = tag.root.tagref(0x34)?;
        let graph = hlmt.root.tagref(0x20)?;
        let nodes = graph.root.block(0x14, 0x20).count;
        let groups = graph.root.block(0xF8, 0x0C);
        let anims = graph.root.block(0x50, 0x88);
        let mut list = Vec::new();
        for a in anims.iter().take(64) {
            let (Some(gi), Some(mi)) = (usize::try_from(a.i16(0x28)).ok(), usize::try_from(a.i16(0x2A)).ok()) else {
                continue;
            };
            let Some(handle) = groups.get(gi).map(|g| g.u32(0x04)) else { continue };
            list.push((handle, mi, a.u8(0x12) as i8));
        }
        (graph.name().to_string(), nodes, anims.count, list)
    };
    let mut codecs = std::collections::BTreeSet::new();
    for (handle, mi, anim_type) in handles {
        if let Ok((layout, data)) = member(cache, handle, mi, anim_type) {
            if let Some(&sc) = data.first().filter(|_| layout.static_data_size > 0) {
                codecs.insert(sc);
            }
            if let Some(&ac) = data.get(layout.static_data_size).filter(|_| layout.animated_data_size > 0) {
                codecs.insert(ac);
            }
        }
    }
    Some(json!({
        "tag_path": tag_path,
        "engine": "halo3",
        "node_count": node_count,
        "animation_count": animation_count,
        "frame_event_count": 0,
        "codecs": codecs.into_iter().collect::<Vec<u8>>(),
        "has_rigid_node_skin": has_rigid_node_skin,
        "has_per_mesh_node_map": has_per_mesh_node_map,
    }))
}

fn motion(cache: &mut Cache, object: u32, dir: &Path, notes: &mut Vec<String>) -> Result<Motion, Error> {
    let s = match source(cache, object) {
        Ok(s) => s,
        Err(why) => return Ok(Motion::Unread(why)),
    };
    let Some((handle, index, kind)) = s.anim else { return Ok(Motion::Still) };
    let (layout, data) = match member(cache, handle, index, kind) {
        Ok(m) => m,
        Err(why) => return Ok(Motion::Unread(why)),
    };
    let frames = layout.frames;
    let codec_at = layout.static_data_size;
    let Some(flags_base) = layout.static_data_size.checked_add(layout.animated_data_size) else {
        return Ok(Motion::Unread("animation block offset overflow".into()));
    };
    let Some(flags_at) = flags_base.checked_add(layout.static_flags_size) else {
        return Ok(Motion::Unread("animation flags offset overflow".into()));
    };
    // Bound the animated codec slice strictly to `animated_data_size` so static-only
    // clips (`animated_data_size == 0`) never interpret trailing node flags as a codec ID.
    let anim_slice: &[u8] = if layout.animated_data_size > 0 {
        let Some(end) = codec_at.checked_add(layout.animated_data_size) else {
            return Ok(Motion::Unread("animated codec block offset overflow".into()));
        };
        let Some(slice) = data.get(codec_at..end) else {
            return Ok(Motion::Unread("animated codec block past data".into()));
        };
        slice
    } else {
        &[]
    };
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
    } else if anim_slice.is_empty() {
        "no animated codec block".into()
    } else if kind == 1 && s.nodes.iter().find(|n| n.name == s.graph_nodes[0]).is_some_and(|n| n.r[3].abs() < 0.9999) {
        // An overlay turns the node within its rest rotation; the turn is
        // read as about the object's own axes, so a node resting turned
        // takes the door path, which composes the two.
        "its node rests turned".into()
    } else {
        match turn_from_codec(anim_slice, frames as f32, seconds) {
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
    let count = if layout.node_count > 0 { layout.node_count } else { s.graph_nodes.len() };
    let flags_bytes = 12 * count.div_ceil(32);
    let model_node = |g: usize| s.graph_nodes.get(g).and_then(|gn| s.nodes.iter().position(|n| n.name == *gn));
    let map_opt = |list: &[usize]| -> Vec<Option<usize>> { list.iter().map(|&g| model_node(g)).collect() };
    let mut full_poses: Vec<Vec<NodePose>> = (0..frames).map(|_| s.nodes.iter().map(|n| NodePose::new(n.t, n.r)).collect()).collect();
    let mut touched_rot = vec![false; s.nodes.len()];
    let mut touched_trans = vec![false; s.nodes.len()];
    let mut static_decoded = false;
    // Pass 1 (base animations only, proven in halo3.dll 0x18023ff04 L117):
    // static codec block (`codec 1` etc.).
    if kind == 0 && layout.static_data_size > 0 && layout.static_flags_size >= flags_bytes {
        if let (Some(sb), Some((sr_g, st_g, ss_g))) = (data.get(..layout.static_data_size), decode_node_flags(&data, flags_base, count)) {
            let (sr, st, ss) = (map_opt(&sr_g), map_opt(&st_g), map_opt(&ss_g));
            if decode_codec_block(sb, &sr, &st, &ss, &mut full_poses).is_ok() {
                static_decoded = true;
                for n in st.into_iter().flatten() {
                    if n < touched_trans.len() {
                        touched_trans[n] = true;
                    }
                }
            }
        }
    }
    // Pass 2: animated codec block (skip cleanly when static-only).
    if !anim_slice.is_empty() {
        let Some((rot_g, slide_g, scale_g)) = decode_node_flags(&data, flags_at, count) else {
            return Ok(Motion::Unread("no node flags".into()));
        };
        let (rot, slide, scale_n) = (map_opt(&rot_g), map_opt(&slide_g), map_opt(&scale_g));
        let mapped_scales = scale_n.iter().filter(|n| n.is_some()).count();
        if mapped_scales > 0 {
            notes.push(format!("{}: {mapped_scales} scaling node(s) decoded (door physics stays rigid)", s.name));
        }
        if let Err(why) = decode_codec_block(anim_slice, &rot, &slide, &scale_n, &mut full_poses) {
            return Ok(Motion::Unread(format!("{gear_why}; {why}")));
        }
        for n in rot.into_iter().flatten() {
            if n < touched_rot.len() {
                touched_rot[n] = true;
            }
        }
        for n in slide.into_iter().flatten() {
            if n < touched_trans.len() {
                touched_trans[n] = true;
            }
        }
    } else if !static_decoded {
        return Ok(Motion::Unread(format!("{gear_why}; empty or corrupt static animation data")));
    }
    let mut poses: Vec<Vec<([f32; 3], [f32; 4])>> = full_poses
        .into_iter()
        .map(|f| f.into_iter().map(|p| (p.t, p.r)).collect())
        .collect();
    // What the keys are relative to. Every device animation seen is an
    // overlay (type 1): the game adds its translation to the node's default
    // and turns the default by its rotation (default * key, in the node's
    // own frame); a base animation's keys replace the default. The staging
    // carries each turning node's rotation whole and each sliding node's
    // translation as an offset from its default, as the Halo 2 stager's
    // keys are (tools/level/h2_door_machines.py `node_matrices`).
    // For base animations (`kind != 1`), subtract `rest.t` for EVERY node whose
    // translation was overwritten in either the static or animated pass.
    for pose in poses.iter_mut() {
        for (n, &turned) in touched_rot.iter().enumerate() {
            if turned && kind == 1 {
                pose[n].1 = norm(qmul(s.nodes[n].r, pose[n].1));
            }
        }
        for (n, &moved) in touched_trans.iter().enumerate() {
            if moved && kind != 1 {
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
    if !groups.is_empty() {
        placement["device_groups"] = json!(groups);
    }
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
