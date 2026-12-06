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
    pub notes: Vec<String>,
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
    let meshes = geometry::meshes(root.at(0x64), &view, &mut notes)?;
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
    Ok(Model { meshes, materials, pieces, nodes, notes })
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
}
