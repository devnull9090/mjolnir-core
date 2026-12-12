//! Halo 1 structure BSP collision extraction (`ce_pc_v7` native layout) and
//! material-type mapping onto Campaign Evolved's 29 shipped `GAME_MATERIALS`.

use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Struct};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::Error;

/// Map Halo 1 numeric `material_type` onto CU4's 29 shipped `GAME_MATERIALS`,
/// matching `crates/blam-cli/src/level_collision.rs:game_material_for`.
pub fn h1_material_to_game(mtype: u16) -> &'static str {
    match mtype {
        0 => "tough_terrain_dirt",
        1 => "tough_terrain_sand",
        2 => "hard_terrain_stone",
        3 => "soft_terrain_snow",
        4 => "tough_organic_wood",
        5 | 6 => "hard_metal_thin",
        7 => "hard_metal_thick",
        8 => "tough_inorganic_rubber",
        9 => "brittle_glass",
        10 => "energy_hologram",
        28 => "liquid_thin_water",
        29 => "soft_organic_plant",
        31 => "hard_terrain_ice",
        _ => "default_material",
    }
}

/// Extracted native `ce_pc_v7` Halo 1 collision BSP ready for `collision_0.{bin,json}`.
pub struct H1Collision {
    pub bin: Vec<u8>,
    pub counts: [usize; 8],
    pub world_bounds: ([f32; 3], [f32; 3]),
    pub materials: Vec<Value>,
}

/// Extract Halo 1 `sbsp` collision BSP (`+0xB0`, element size `0x60`) and
/// collision materials (`+0xA4`, element size `0x14`).
///
/// Each of the 8 arrays in `collision_0.bin` is prefixed by its little-endian
/// `u32` element count, matching `blam_sbsp::ce::parse_bin` and `h2::collision::to_bin`.
pub fn read_bsp_collision(map: &CacheFile, sbsp: Struct<'_>) -> Result<H1Collision, Error> {
    let cb = sbsp
        .block(0xB0, 0x60)
        .get(0)
        .ok_or_else(|| Error::Format("Halo 1 sbsp has no collision_bsp".into()))?;

    let mut bin = Vec::new();
    let mut counts = [0usize; 8];
    for (i, &elem_sz) in CE_SIZES.iter().enumerate() {
        let blk = cb.block(i * 12, elem_sz);
        counts[i] = blk.count;
        bin.extend_from_slice(&(blk.count as u32).to_le_bytes());
        bin.extend_from_slice(blk.raw_bytes());
    }

    let world_bounds = (
        [sbsp.f32(0xC8), sbsp.f32(0xD0), sbsp.f32(0xD8)],
        [sbsp.f32(0xCC), sbsp.f32(0xD4), sbsp.f32(0xDC)],
    );

    let mut materials = Vec::new();
    for (i, cm) in sbsp.block(0xA4, 0x14).iter().enumerate() {
        let shader_ref = cm.tagref(0x00);
        let (shader_path, shader_class, shader_mtype) = match shader_ref.and_then(|r| map.tag(r.datum)) {
            Some((entry, root)) => (
                entry.name.clone(),
                entry.group.name(),
                Some(root.u16(0x22)),
            ),
            None => (String::new(), String::new(), None),
        };
        let mtype = shader_mtype.unwrap_or_else(|| cm.u16(0x12));
        let gm = h1_material_to_game(mtype);
        materials.push(json!({
            "index": i,
            "shader_path": shader_path,
            "shader_class": shader_class,
            "material_type": mtype,
            "game_material": gm,
        }));
    }

    Ok(H1Collision { bin, counts, world_bounds, materials })
}

/// Build the `bsp/collision_0.json` metadata document.
pub fn collision_meta_json(sbsp_name: &str, col: &H1Collision, is_mcc: bool) -> Value {
    let mut counts_map = serde_json::Map::new();
    let mut sizes_map = serde_json::Map::new();
    for ((&name, &cnt), &sz) in ARRAY_ORDER.iter().zip(&col.counts).zip(&CE_SIZES) {
        counts_map.insert(name.to_string(), json!(cnt));
        sizes_map.insert(name.to_string(), json!(sz));
    }
    json!({
        "layout": "ce_pc_v7",
        "source_layout": if is_mcc { "h1_mcc" } else { "h1_classic" },
        "coordinate_space": "halo_wu",
        "tag_path": sbsp_name,
        "bsp_index": 0,
        "bin": "bsp/collision_0.bin",
        "array_order": ARRAY_ORDER,
        "counts": counts_map,
        "element_sizes": sizes_map,
        "world_bounds": { "min": col.world_bounds.0, "max": col.world_bounds.1 },
        "child_encoding": { "none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000" },
        "plane_encoding": { "flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"] },
        "surface_flag_bits": { "two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8 },
        "materials": col.materials,
        "scenery_surfaces": { "objects": 0, "surfaces": 0 },
    })
}

/// Compose a Halo 1 `mod2` node rest-pose rotation from its stored quaternion
/// `(x, y, z, w)`. Live verification against `cyborg.mod2`'s stored inverse
/// node transforms (`+0x6C..+0x9C`) proves Halo 1 stores the conjugated
/// quaternion `q* = (-x, -y, -z, w)` (`max ||T_inv * t + inv_p|| = 0.000000`).
pub(crate) fn h1_quat_matrix([qx, qy, qz, qw]: [f32; 4]) -> [[f32; 3]; 3] {
    let n = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    let (x, y, z, w) = if n > 1e-6 && n.is_finite() {
        (-qx / n, -qy / n, -qz / n, qw / n)
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Rest-pose world transforms `(name, (rot3x3, pos))` of every node in a Halo 1
/// `mod2` tag (`+0xB8`, stride `0x9C`).
pub(crate) fn h1_mod2_node_poses(map: &CacheFile, mod_datum: u32) -> Vec<(String, ([[f32; 3]; 3], [f32; 3]))> {
    let Some((_, root)) = map.tag(mod_datum) else { return Vec::new() };
    let mut poses: Vec<(String, ([[f32; 3]; 3], [f32; 3]))> = Vec::new();
    for n in root.block(0xB8, 0x9C).iter() {
        let name = n
            .slice(0, 32)
            .map(|b| {
                let nul = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                String::from_utf8_lossy(&b[..nul]).into_owned()
            })
            .unwrap_or_default();
        let r = h1_quat_matrix([n.f32(0x34), n.f32(0x38), n.f32(0x3C), n.f32(0x40)]);
        let t = n.vec3(0x28);
        let parent = usize::try_from(n.i16(0x24)).ok().and_then(|p| poses.get(p).map(|(_, x)| *x));
        let pose = match parent {
            Some((pr, pt)) => {
                let rr = std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| pr[i][k] * r[k][j]).sum()));
                let tt: [f32; 3] = std::array::from_fn(|i| (0..3).map(|k| pr[i][k] * t[k]).sum());
                (rr, [tt[0] + pt[0], tt[1] + pt[1], tt[2] + pt[2]])
            }
            None => (r, t),
        };
        poses.push((name, pose));
    }
    poses
}

/// Extract triangulated collision geometry in object space (Halo world units,
/// flat `[x0, y0, z0, x1, y1, z1, x2, y2, z2, ...]`) from an object's `coll`
/// tag (`obje + 0x70` -> `coll + 0x28C` nodes, stride `0x40`, `bsps` at `+0x34`
/// stride `0x60`: surfaces `+0x3C`, edges `+0x48`, vertices `+0x54`).
/// Verified live against MCC `bloodgulch.map` (`boulder`, `tree_desert_dead`,
/// `a50_rock_large`, `boulder_large_grey`).
pub fn extract_object_collision_triangles(map: &CacheFile, obj_datum: u32) -> Option<Vec<f32>> {
    let (_, obj) = map.tag(obj_datum)?;
    let coll_datum = obj.tagref(0x70)?.datum;
    let (_, coll) = map.tag(coll_datum)?;
    let nodes = coll.block(0x28C, 0x40);
    if nodes.count == 0 {
        return None;
    }
    let rest = obj
        .tagref(0x28)
        .map(|r| h1_mod2_node_poses(map, r.datum))
        .unwrap_or_default();

    let mut flat = Vec::new();
    for (node_idx, node) in nodes.iter().enumerate() {
        let name = node
            .slice(0, 32)
            .map(|b| {
                let nul = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                String::from_utf8_lossy(&b[..nul]).into_owned()
            })
            .unwrap_or_default();
        let place = rest
            .iter()
            .find(|(n, _)| !name.is_empty() && n.eq_ignore_ascii_case(&name))
            .or_else(|| rest.get(node_idx))
            .map(|(_, p)| *p);

        for bsp in node.block(0x34, 0x60).iter() {
            let verts_blk = bsp.block(0x54, 16);
            let edges_blk = bsp.block(0x48, 24);
            let surfs_blk = bsp.block(0x3C, 12);
            if verts_blk.count == 0 || edges_blk.count == 0 || surfs_blk.count == 0 {
                continue;
            }
            let verts: Vec<[f32; 3]> = verts_blk
                .iter()
                .map(|v| {
                    let p = v.vec3(0);
                    match place {
                        Some((r, t)) => [
                            r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2] + t[0],
                            r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2] + t[1],
                            r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2] + t[2],
                        ],
                        None => p,
                    }
                })
                .collect();
            let edges: Vec<[i32; 6]> = edges_blk
                .iter()
                .map(|e| [e.i32(0), e.i32(4), e.i32(8), e.i32(12), e.i32(16), e.i32(20)])
                .collect();

            for (surf_idx, surf) in surfs_blk.iter().enumerate() {
                let flags = surf.u8(8);
                if (flags & 0x02) != 0 {
                    continue; // invisible
                }
                let first_edge = surf.i32(4);
                let s_i32 = surf_idx as i32;
                let mut poly: Vec<[f32; 3]> = Vec::new();
                let mut cur = first_edge;
                for _ in 0..100 {
                    let Ok(ei) = usize::try_from(cur) else { break };
                    let Some(&[sv, ev, fwd, rev, left, right]) = edges.get(ei) else { break };
                    let (vi, next) = if left == s_i32 {
                        (sv, fwd)
                    } else if right == s_i32 {
                        (ev, rev)
                    } else {
                        break;
                    };
                    if let Ok(vi) = usize::try_from(vi) {
                        if let Some(&pos) = verts.get(vi) {
                            if pos.iter().all(|c| c.is_finite()) {
                                poly.push(pos);
                            }
                        }
                    }
                    cur = next;
                    if cur == first_edge {
                        break;
                    }
                }
                if poly.len() < 3 {
                    continue;
                }
                for i in 1..(poly.len() - 1) {
                    flat.extend_from_slice(&poly[0]);
                    flat.extend_from_slice(&poly[i]);
                    flat.extend_from_slice(&poly[i + 1]);
                }
            }
        }
    }
    (!flat.is_empty()).then_some(flat)
}
