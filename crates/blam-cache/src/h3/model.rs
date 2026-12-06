//! Render models (`mode`): the sky and placed objects' meshes, in their
//! rest pose.
//!
//! Measured on guardian, zanzibar and sandbox (MCC, Dec 2023 build). From
//! the tag's start:
//!
//! | offset | field |
//! |---|---|
//! | +0x0C | regions, 0x10 each: string id name, permutations block at +0x04 |
//! | +0x1C | first instanced mesh (i32) |
//! | +0x20 | instance placements, 0x3C each: name, i32 node, 4x3 matrix |
//! | +0x30 | nodes, 0x60 each |
//! | +0x48 | materials, 0x24 each, shader reference first |
//! | +0x64 | render geometry ([`super::geometry`]) |
//!
//! Permutation (0x10): string id name, i16 first mesh at +0x04, u16 mesh
//! count at +0x06. Node (0x60): name, i16 parent at +0x04, translation in
//! the parent's space at +0x0C, rotation quaternion (i, j, k, w) at +0x18.
//! The buffers are the tag's own `render_geometry_api_resource_definition`
//! resource; a model keeps one compression bounds element for every mesh.
//!
//! A rigid mesh (vertex type 1) stores its vertices in its node's space
//! (mesh +0x2D); a skinned one (type 2, node 255) in the model's, at the
//! rest pose, so it is drawn as it is.

use crate::h3::geometry::{self, Mesh};
use crate::h3::{Cache, Struct};
use crate::Error;

/// A node's transform in model space: rotation (rows) and translation.
pub type Pose = ([[f32; 3]; 3], [f32; 3]);

/// A mesh drawn in a model, by its place in [`Model::meshes`], and where.
#[derive(Debug, Clone)]
pub struct Piece {
    pub mesh: usize,
    pub pose: Pose,
}

pub struct Model {
    pub meshes: Vec<Mesh>,
    /// Each material's shader tag (a datum), by material index.
    pub materials: Vec<Option<u32>>,
    pub pieces: Vec<Piece>,
    /// Render model skeleton nodes (`mode + 0x30`, stride `0x60`) in Halo local space.
    pub nodes: Vec<crate::h2::render::GltfJoint>,
    /// Optional per-mesh local bone -> skeleton node map (`render_geometry + 0x4C`).
    pub per_mesh_node_map: Vec<Vec<u8>>,
    pub notes: Vec<String>,
}

/// Remap per-mesh local bone indices (`mesh.skin` and rigid `mesh.node`) through
/// `per_mesh_node_map` to canonical skeleton node indices, clamping out-of-range
/// indices cleanly so glTF `JOINTS_0` exports never reference invalid joints.
pub fn apply_per_mesh_node_map(
    meshes: &mut [Mesh],
    per_mesh_node_map: &[Vec<u8>],
    node_count: usize,
    notes: &mut Vec<String>,
) {
    let mut clamped = 0usize;
    let max_node = node_count.saturating_sub(1).min(255) as u8;
    for (mi, mesh) in meshes.iter_mut().enumerate() {
        let map = per_mesh_node_map
            .get(mi)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut remap = |local: u8| -> u8 {
            let mapped = if !map.is_empty() {
                match map.get(local as usize).copied() {
                    Some(g) => g,
                    None => {
                        clamped += 1;
                        0
                    }
                }
            } else {
                local
            };
            if node_count > 0 && (mapped as usize) >= node_count {
                clamped += 1;
                max_node
            } else {
                mapped
            }
        };
        if mesh.vertex_type == 1 && mesh.node != 255 {
            mesh.node = remap(mesh.node);
        }
        for (joints, weights) in &mut mesh.skin {
            for k in 0..4 {
                if weights[k] > 0 {
                    joints[k] = remap(joints[k]);
                } else {
                    joints[k] = 0;
                }
            }
        }
    }
    if clamped > 0 {
        notes.push(format!(
            "clamped {clamped} out-of-range H3 per_mesh_node_map / skin joint index(es) to < {node_count}"
        ));
    }
}

const IDENTITY: Pose = ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3]);

/// A node's model-space pose from its rotation, its translation in its
/// parent's space and its parent's pose (rotate, then translate).
fn compose([x, y, z, w]: [f32; 4], t: [f32; 3], parent: Option<&Pose>) -> Pose {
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

/// Each node's rest pose in model space, by node index, from a render
/// model's root.
pub fn node_poses(root: Struct<'_>) -> Vec<Pose> {
    let mut poses: Vec<Pose> = Vec::new();
    for n in root.block(0x30, 0x60).iter() {
        let q = [n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)];
        let parent = usize::try_from(n.i16(0x04)).ok().and_then(|p| poses.get(p));
        let pose = compose(q, n.vec3(0x0C), parent);
        poses.push(pose);
    }
    poses
}

/// Read a render model: every region's first permutation, each mesh placed
/// by its node's rest pose.
pub fn read(cache: &mut Cache, mode: u32) -> Result<Model, Error> {
    const KIND: &str = "render_geometry_api_resource_definition";
    let view = cache.resource_of(mode, KIND)?.ok_or_else(|| Error::Format("the render model has no geometry resource".into()))?;
    let tag = cache.tag(mode).ok_or_else(|| Error::Format(format!("tag {mode:08x} has no data")))?;
    let root = tag.root;
    let mut notes = Vec::new();
    let rg = root.at(0x64);
    let mut meshes = geometry::meshes(rg, &view, &mut notes)?;
    let per_mesh_node_map: Vec<Vec<u8>> = rg
        .block(0x4C, 12)
        .iter()
        .map(|el| el.block(0, 1).iter().map(|b| b.u8(0)).collect())
        .collect();
    let materials = root.block(0x48, 0x24).iter().map(|m| m.tagref(0).map(|t| t.datum())).collect();
    let nodes: Vec<crate::h2::render::GltfJoint> = root
        .block(0x30, 0x60)
        .iter()
        .map(|n| crate::h2::render::GltfJoint {
            name: n.sid(0x00).to_string(),
            parent: n.i16(0x04),
            t: n.vec3(0x0C),
            r: crate::h2::door::norm([n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)]),
        })
        .collect();
    apply_per_mesh_node_map(&mut meshes, &per_mesh_node_map, nodes.len(), &mut notes);
    let poses = node_poses(root);
    let mut pieces = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for region in root.block(0x0C, 0x10).iter() {
        let Some(perm) = region.block(0x04, 0x10).get(0) else { continue };
        let (first, count) = (perm.i16(0x04), perm.u16(0x06) as usize);
        let Ok(first) = usize::try_from(first) else { continue };
        for mesh in first..first + count {
            let Some(m) = meshes.get(mesh) else {
                notes.push(format!("region {} names mesh {mesh} of {}", region.sid(0), meshes.len()));
                continue;
            };
            if !seen.insert(mesh) {
                continue;
            }
            let pose = match m.vertex_type {
                1 => poses.get(m.node as usize).copied().unwrap_or(IDENTITY),
                _ => IDENTITY,
            };
            pieces.push(Piece { mesh, pose });
        }
    }
    // Instanced meshes (from +0x1C on), each drawn where its placements
    // put it relative to their node.
    let instanced = root.u32(0x1C) as usize;
    let placements = root.block(0x20, 0x3C);
    if placements.count > 0 && instanced < meshes.len() {
        notes.push(format!("{} instance placement(s) on meshes from {instanced} not drawn", placements.count));
    }
    Ok(Model { meshes, materials, pieces, nodes, per_mesh_node_map, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn child_pose_turns_with_its_parent() {
        // Parent: a quarter turn about z, 1 unit along x.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let parent = compose([0.0, 0.0, h, h], [1.0, 0.0, 0.0], None);
        assert!(close(parent.0[0], [0.0, -1.0, 0.0]));
        // Child: no turn of its own, 2 units along its parent's x, which
        // the parent's turn points along world y.
        let (r, t) = compose([0.0, 0.0, 0.0, 1.0], [2.0, 0.0, 0.0], Some(&parent));
        assert!(close(t, [1.0, 2.0, 0.0]));
        assert!(close(r[1], [1.0, 0.0, 0.0]));
    }

    #[test]
    fn per_mesh_node_map_remaps_multi_part_skinned_and_rigid_meshes() {
        let mut meshes = vec![
            Mesh {
                vertex_type: 2,
                node: 255,
                skin: vec![([0, 1, 2, 0], [200, 55, 0, 0])],
                ..Default::default()
            },
            Mesh {
                vertex_type: 1,
                node: 0,
                ..Default::default()
            },
        ];
        // Mesh 0 local bones [0, 1] -> global skeleton nodes [7, 11]; mesh 1 local rigid 0 -> global 9.
        let maps = vec![vec![7, 11], vec![9]];
        let mut notes = Vec::new();
        apply_per_mesh_node_map(&mut meshes, &maps, 12, &mut notes);
        assert_eq!(meshes[0].skin, vec![([7, 11, 0, 0], [200, 55, 0, 0])]);
        assert_eq!(meshes[1].node, 9);
        assert!(notes.is_empty());

        // Out-of-range local or mapped indices clamp safely with a note.
        let mut bad = vec![Mesh {
            vertex_type: 2,
            node: 255,
            skin: vec![([5, 0, 0, 0], [255, 0, 0, 0])],
            ..Default::default()
        }];
        let mut bad_notes = Vec::new();
        apply_per_mesh_node_map(&mut bad, &[vec![99]], 4, &mut bad_notes);
        assert_eq!(bad[0].skin[0].0, [0, 0, 0, 0]);
        assert!(!bad_notes.is_empty());
    }
}
