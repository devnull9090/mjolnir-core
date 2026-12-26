//! Convex physics for animated machine parts and damage-released crate hinges.
//! Keep body, node and edge indices distinct. The deck is body 0 on node 1
//! and the base is body 2 on node 0. The crane has a world anchor (-1).
//! All lengths here stay in Halo world units. MCC stores the limits in degrees.

use crate::h2::{Cache, Struct, Tag};
use serde_json::{json, Value};

fn vec4(s: Struct<'_>, at: usize) -> [f32; 4] {
    std::array::from_fn(|i| s.f32(at + 4 * i))
}

/// A model with no collision BSP can still block a player. Read one solid
/// convex body attached directly to an animated node. Reject compound or
/// constrained rigs, phantoms and missing node bindings. A model with its
/// own collision reference always uses that path, even if it cannot be read.
pub(super) fn machine_shape(
    cache: &Cache,
    object: &Tag<'_>,
    nodes: &[super::door::Node],
) -> Option<Value> {
    let model = cache.follow(object.root.tagref(0x34)?)?.root;
    if model.tagref(0x08).is_some() {
        return None;
    }
    let p = cache.follow(model.tagref(0x20)?)?.root;
    if p.u32(0x38) != 1
        || p.u32(0x70) != 1
        || [0x30, 0xB0, 0xB8, 0xE8, 0xF0, 0xF8, 0x100, 0x108]
            .iter()
            .any(|&o| p.u32(o) != 0)
    {
        return None;
    }
    let body = p.block(0x38, 0xA0).get(0)?;
    let node = body.u16(0) as usize;
    let name = p.block(0xC8, 0x0C).get(node)?.sid(0);
    if name.is_empty()
        || nodes.get(node)?.name != name
        || body.i16(0x38) != 4
        || body.i16(0x3A) != 0
    {
        return None;
    }
    let part = p.block(0x70, 0x120).get(0)?;
    // The collision BSP uses one node per plane. Only accept a bounded
    // convex hull with an exact vertex span and no leftover planes.
    let planes = part.u32(0x110);
    let vertices = part.u32(0x100);
    if !(4..=512).contains(&planes)
        || p.u32(0x80) != planes
        || !(4..=2 * planes - 4).contains(&vertices)
        || vertices.div_ceil(4) != part.u32(0x68)
    {
        return None;
    }
    let material = p.block(0x40, 0x0C).get(part.u16(4) as usize)?;
    if material.i16(8) != -1 {
        return None;
    }
    let surface = if material.sid(4).is_empty() {
        material.sid(0)
    } else {
        material.sid(4)
    };
    let mut shapes = convex_parts(p, true)?;
    Some(
        json!({"node": node, "name": name, "game_material": super::stage::game_material(surface).0, "shape": shapes.pop()?}),
    )
}

/// The constrained models' small convex parts keep up to three groups of
/// four vertices inline, with the four X, Y and Z coordinates side by side.
/// Their planes span a single array, in shape order.
fn convex_parts(p: Struct<'_>, single_body: bool) -> Option<Vec<Value>> {
    let planes = p.block(0x80, 0x10);
    let mut next = 0;
    let mut parts = Vec::new();
    for part in p.block(0x70, 0x120).iter() {
        let groups = part.u32(0x68) as usize;
        let count = part.u32(0x100) as usize;
        if !(1..=8192).contains(&groups) || !(4..=groups * 4).contains(&count) {
            return None;
        }
        // Large convex bodies keep all vertex groups out of line. Support
        // that layout only for one body with one unambiguous vector span.
        let vectors: Vec<_> = if groups <= 3 {
            (0..groups)
                .map(|i| [0x70, 0x80, 0x90].map(|at| vec4(part, at + i * 0x30)))
                .collect()
        } else {
            let data = p.block(0x78, 0x30);
            if !single_body || data.count != groups || data.get(groups - 1).is_none() {
                return None;
            }
            data.iter()
                .map(|group| [0, 0x10, 0x20].map(|at| vec4(group, at)))
                .collect()
        };
        let mut equations = Vec::new();
        for _ in 0..part.u32(0x110) {
            equations.push(vec4(planes.get(next)?, 0));
            next += 1;
        }
        let mut shape = primitive(part);
        shape["vectors"] = json!(vectors);
        shape["vertices"] = json!(count);
        shape["planes"] = json!(equations);
        shape["center"] = json!(part.vec3(0x50));
        parts.push(shape);
    }
    (next == planes.count).then_some(parts)
}

fn primitive(s: Struct<'_>) -> Value {
    json!({
        "material": s.i16(4), "friction": s.f32(0xC), "restitution": s.f32(0x10),
        "volume": s.f32(0x14), "mass": s.f32(0x18), "radius": s.f32(0x38), "half": s.vec3(0x40),
    })
}

/// The list's first four slots live in the record itself. A longer list
/// stores all its slots out of line. The crane's tree accelerates one list
/// of six parts. The new tag keeps all six without the compiled tree.
fn children(p: Struct<'_>) -> Option<Vec<[i16; 2]>> {
    let lists = p.block(0x90, 0x68);
    if lists.count == 0 {
        return Some(Vec::new());
    }
    if lists.count != 1 || p.u32(0xA0) > 1 {
        return None;
    }
    let list = lists.get(0)?;
    let count = list.u32(0x20) as usize;
    let extra = p.block(0x98, 0x10);
    (0..count)
        .map(|i| {
            let slot = if count <= 4 { list.at(0x28 + i * 0x10) } else { extra.get(i)? };
            Some([slot.i16(0), slot.i16(2)])
        })
        .collect()
}

/// A release loosens the group's joint. Destroying it would detach the
/// deck. Resolve the group here, without inferring a joint from node order.
fn release(info: Struct<'_>) -> Option<Value> {
    let sections = info.block(0xBC, 0x38);
    let mut result = None;
    for (i, section) in sections.iter().enumerate() {
        for r in section.block(0x0C, 0x50).iter() {
            if result.is_some() || r.i16(2) != 4 || r.f32(0x2C) != 0.0 || r.sid(0x3C).is_empty() {
                return None;
            }
            let mut matching = info.block(0xE0, 0x14).iter().filter(|c| c.sid(8) == r.sid(0x3C));
            let binding = matching.next()?;
            if matching.next().is_some() || binding.i16(0x10) != 1 {
                return None;
            }
            result = Some(json!({
                "section": i, "section_count": sections.count, "vitality": info.f32(0x28),
                "fraction": section.f32(8), "indirect": info.i16(8), "threshold": r.f32(8),
                "joint": binding.i16(0x12), "region": r.sid(0x1C), "state": r.i16(0x20),
            }));
        }
    }
    result
}

fn frame(s: Struct<'_>, base: usize) -> Value {
    json!({
        "scale": s.f32(base), "forward": s.vec3(base + 4), "left": s.vec3(base + 16),
        "up": s.vec3(base + 28), "position": s.vec3(base + 40),
    })
}

pub(super) fn read(cache: &Cache, object: &Tag<'_>) -> Option<Value> {
    let model = cache.follow(object.root.tagref(0x34)?)?.root;
    let p = cache.follow(model.tagref(0x20)?)?.root;
    if p.u32(0xE8) == 0 || [0xB0, 0xB8, 0xF0, 0xF8, 0x100].iter().any(|&off| p.u32(off) != 0) {
        return None;
    }
    let trigger = release(model.block(0x60, 0xF8).get(0)?)?;
    let mode = cache.follow(model.tagref(0)?)?.root;
    let nodes: Vec<_> = mode
        .block(0x48, 0x60)
        .iter()
        .map(|n| {
            json!({
                "name": n.sid(0), "parent": n.i16(4), "position": n.vec3(0xC), "rotation": vec4(n, 0x18),
            })
        })
        .collect();
    let materials: Vec<_> = model
        .block(0x58, 0x14)
        .iter()
        .map(|m| {
            let name = if m.sid(0xC).is_empty() { m.sid(0) } else { m.sid(0xC) };
            json!({"name": m.sid(0), "section": m.i16(6), "game_material": super::stage::game_material(name).0})
        })
        .collect();
    let bodies: Vec<_> = p
        .block(0x38, 0xA0)
        .iter()
        .map(|b| {
            json!({
                "node": b.i16(0), "offset": b.vec3(8), "radius": b.f32(0x14), "flags": b.u16(0x18),
                "motion": b.i16(0x1A), "size": b.i16(0x1E), "inertia_scale": b.f32(0x20),
                "linear_damping": b.f32(0x24), "angular_damping": b.f32(0x28), "center_offset": b.vec3(0x2C),
                "shape": [b.i16(0x38), b.i16(0x3A)], "mass": b.f32(0x40), "center": b.vec3(0x50),
                "inertia": [b.vec3(0x60), b.vec3(0x70), b.vec3(0x80)],
            })
        })
        .collect();
    let mut edges = Vec::new();
    for e in p.block(0x30, 0x18).iter() {
        let refs = e.block(8, 0xC);
        let mut edge = json!({"a": e.i16(4), "b": e.i16(6)});
        if refs.count != 0 {
            let link = refs.get(0)?;
            if refs.count != 1 || link.i16(0) != 1 {
                return None;
            }
            edge["joint"] = json!(link.i16(2));
            edge["rigid"] = json!(link.u32(4) & 1 != 0);
            edge["quiet"] = json!(link.u32(4) & 2 != 0);
            edge["friction"] = json!(link.f32(8));
        }
        edges.push(edge);
    }
    let joints: Vec<_> = p
        .block(0xE8, 0x84)
        .iter()
        .map(|j| {
            json!({
                "a": j.i16(4), "b": j.i16(6), "frame_a": frame(j, 8), "frame_b": frame(j, 0x3C),
                "edge": j.i16(0x70), "friction": j.f32(0x78), "min": j.f32(0x7C), "max": j.f32(0x80),
            })
        })
        .collect();
    let boxes: Vec<_> = p
        .block(0x60, 0xB0)
        .iter()
        .map(|b| {
            let mut shape = primitive(b);
            shape["center"] = json!(b.vec3(0xA0));
            shape["axes"] = json!([b.vec3(0x70), b.vec3(0x80), b.vec3(0x90)]);
            shape
        })
        .collect();
    Some(json!({
        "nodes": nodes, "bodies": bodies, "edges": edges, "joints": joints, "release": trigger,
        "materials": materials, "polyhedra": convex_parts(p, false)?, "boxes": boxes, "children": children(p)?,
        "mass": p.f32(4), "deactivation": [p.f32(8), p.f32(0xC)],
        "acceleration_scale": object.root.f32(0x14),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::testmap::TestMap;

    fn one_solid(change: impl FnOnce(&mut TestMap, usize, usize, usize)) -> Option<Value> {
        let mut m = TestMap::new();
        let (id, machine) = m.tag(b"mach", "moving", 0x40);
        let (hlmt, model) = m.tag(b"hlmt", "model", 0x30);
        let (phmo, p) = m.tag(b"phmo", "solid", 0x110);
        m.tagref(machine + 0x34, b"hlmt", hlmt);
        m.tagref(model + 8, b"coll", u32::MAX);
        m.tagref(model + 0x20, b"phmo", phmo);
        let body = m.block(p + 0x38, 1, 0xA0);
        m.u32s(body + 0x38, &[4]);
        let nodes = m.block(p + 0xC8, 1, 0x0C);
        m.string_id(nodes, "solid");
        let material = m.block(p + 0x40, 1, 0x0C);
        m.string_id(material, "hard_metal_thick");
        m.u32s(material + 8, &[0xffff]);
        let part = m.block(p + 0x70, 1, 0x120);
        m.u32s(part + 0x68, &[4]);
        m.u32s(part + 0x100, &[14]);
        m.u32s(part + 0x110, &[12]);
        let groups = m.block(p + 0x78, 4, 0x30);
        m.u32s(groups + 3 * 0x30 + 0x14, &[0.75f32.to_bits()]);
        let planes = m.block(p + 0x80, 12, 0x10);
        m.u32s(planes + 0xBC, &[(-0.75f32).to_bits()]);
        change(&mut m, model, p, material);
        let nodes = [super::super::door::Node {
            name: "solid".into(),
            parent: -1,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }];
        let cache = m.open();
        machine_shape(&cache, &cache.tag(&cache.map, id)?, &nodes)
    }

    #[test]
    fn a_solid_without_a_collision_model_keeps_its_out_of_line_vertices_and_planes() {
        let data = one_solid(|_, _, _, _| {}).unwrap();
        assert_eq!(data["game_material"], "hard_metal_thick");
        assert_eq!(data["node"], 0);
        assert_eq!(data["shape"]["vertices"], 14);
        assert_eq!(data["shape"]["vectors"][3][1][1], 0.75);
        assert_eq!(data["shape"]["planes"][11][3], -0.75);
    }

    #[test]
    fn reject_existing_collision_phantoms_and_ambiguous_machine_bodies() {
        assert!(one_solid(|m, model, _, _| m.tagref(model + 8, b"coll", 41)).is_none());
        assert!(one_solid(|m, _, _, material| m.u32s(material + 8, &[0])).is_none());
        for (offset, n) in [
            (0x38, 2),
            (0x70, 2),
            (0x78, 3),
            (0x80, 11),
            (0x80, 13),
            (0xC8, 0),
            (0xE8, 1),
            (0x108, 1),
        ] {
            assert!(one_solid(|m, _, p, _| m.u32s(p + offset, &[n])).is_none());
        }
    }

    #[test]
    fn optional_live_h2_teleporter_body_belongs_to_the_moving_node() {
        let Some(dir) = std::env::var_os("MCC_DIR") else {
            return;
        };
        let path = std::path::PathBuf::from(dir).join("halo2/h2_maps_win64_dx11/dune.map");
        if !path.is_file() {
            return;
        }
        let cache = Cache::open(&path, None).expect("read cache");
        let mut hits = 0;
        for e in cache
            .map
            .tags
            .iter()
            .filter(|e| e.group == crate::h2::Group::new(b"mach"))
        {
            let Some(tag) = cache.tag(&cache.map, e.datum) else {
                continue;
            };
            let Ok(animation) = crate::h2::door::opening(&cache, &tag) else {
                continue;
            };
            let Some(body) = machine_shape(&cache, &tag, &animation.nodes) else {
                continue;
            };
            assert_eq!(body["node"], 2);
            assert_eq!(body["name"], "physics");
            assert_eq!(body["shape"]["vertices"], 162);
            assert_eq!(body["shape"]["planes"].as_array().unwrap().len(), 320);
            assert_eq!(body["game_material"], "hard_metal_thick_for");
            assert_ne!(animation.poses[0][2], animation.poses.last().unwrap()[2]);
            hits += 1;
        }
        assert_eq!(hits, 1);
    }

    #[test]
    fn loose_group_resolves_the_named_binding_and_ignores_detach_actions() {
        let mut map = TestMap::new();
        let (id, root) = map.tag(b"hlmt", "model", 0x68);
        let infos = map.block(root + 0x60, 2, 0xF8);
        for (i, action) in [4u32, 2].into_iter().enumerate() {
            let info = infos + 0xF8 * i;
            map.u32s(info + 0x28, &[20f32.to_bits()]);
            let section = map.block(info + 0xBC, 1, 0x38);
            map.u32s(section + 8, &[1f32.to_bits()]);
            let response = map.block(section + 12, 1, 0x50);
            map.u32s(response, &[action << 16, 0, 0.2f32.to_bits()]);
            map.string_id(response + 0x3C, "release_group");
            let links = map.block(info + 0xE0, 2, 0x14);
            map.string_id(links + 8, "unused");
            map.string_id(links + 0x14 + 8, "release_group");
            map.u32s(links + 0x14 + 0x10, &[0x0002_0001]);
        }
        let cache = map.open();
        let infos = cache.tag(&cache.map, id).unwrap().root.block(0x60, 0xF8);
        let link = release(infos.get(0).unwrap()).unwrap();
        assert_eq!(link["joint"], 2);
        assert_eq!(link["threshold"], json!(0.2f32));
        assert!(release(infos.get(1).unwrap()).is_none());
    }

    #[test]
    fn optional_live_h2_held_assemblies_use_their_own_joint_and_threshold() {
        let mcc = std::env::var_os("MCC_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| {
            std::path::PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection")
        });
        for (map, asset, count, section, limit, hp, acceleration) in [
            ("turf", "brace_bridge", 1, -1, 120, 20.0, 1.0f32),
            ("zanzibar", "main_crane", 2, 0, 75, 16.0, 0.1f32),
            ("zanzibar", "awning_def", 1, 1, 80, 30.0, 0.8f32),
        ] {
            let path = mcc.join("halo2/h2_maps_win64_dx11").join(format!("{map}.map"));
            if !path.is_file() {
                continue;
            }
            let cache = Cache::open(&path, None).expect("read cache");
            let obj = cache
                .map
                .tags
                .iter()
                .find(|e| e.group == crate::h2::Group::new(b"bloc") && e.name.rsplit('\\').next() == Some(asset))
                .unwrap();
            let rig = read(&cache, &cache.tag(&cache.map, obj.datum).unwrap()).unwrap();
            assert_eq!(rig["joints"].as_array().unwrap().len(), count);
            assert_eq!(rig["materials"][0]["section"], section);
            assert_eq!(rig["acceleration_scale"], json!(acceleration));
            assert_eq!(rig["joints"][0]["max"].as_f64(), Some(f64::from(limit)));
            assert_eq!(rig["edges"][0]["rigid"], true);
            if count == 2 {
                assert_eq!(rig["edges"][1]["rigid"], false);
                assert_eq!(rig["children"].as_array().unwrap().len(), 6);
            }
            if asset == "awning_def" {
                assert_eq!(rig["bodies"][1]["center_offset"], json!([0.0, -0.2f32, 0.0]));
            }
            let d = &rig["release"];
            let damage =
                d["vitality"].as_f64().unwrap() * d["fraction"].as_f64().unwrap() * (1.0 - d["threshold"].as_f64().unwrap());
            assert!((damage - hp).abs() < 1.0e-5);
        }
    }
}
