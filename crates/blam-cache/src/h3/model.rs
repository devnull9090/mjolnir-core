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
        let raw_q = [n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)];
        let q = if raw_q.iter().all(|v| v.is_finite()) {
            let norm = (raw_q[0] * raw_q[0] + raw_q[1] * raw_q[1] + raw_q[2] * raw_q[2] + raw_q[3] * raw_q[3]).sqrt();
            if norm > 1e-6 {
                [raw_q[0] / norm, raw_q[1] / norm, raw_q[2] / norm, raw_q[3] / norm]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            }
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let raw_t = n.vec3(0x0C);
        let t = [
            if raw_t[0].is_finite() { raw_t[0] } else { 0.0 },
            if raw_t[1].is_finite() { raw_t[1] } else { 0.0 },
            if raw_t[2].is_finite() { raw_t[2] } else { 0.0 },
        ];
        let parent = usize::try_from(n.i16(0x04)).ok().and_then(|p| poses.get(p));
        let pose = compose(q, t, parent);
        poses.push(pose);
    }
    poses
}

/// A marker extracted from an H3 `mode` (render model) marker group.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectMarkerMeta {
    pub name: String,
    pub region_index: i8,
    pub permutation_index: i8,
    pub node_index: u8,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

/// Rig summary extracted from an H3 `mode` tag root struct without requiring
/// geometry buffer resources to be loaded.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ObjectRigMetadata {
    pub regions: Vec<String>,
    pub nodes: Vec<String>,
    pub markers: Vec<ObjectMarkerMeta>,
    pub mesh_count: usize,
}

fn sanitize_translation(v: [f32; 3]) -> [f32; 3] {
    v.map(|c| if c.is_finite() { c } else { 0.0 })
}

fn sanitize_rotation(q: [f32; 4]) -> [f32; 4] {
    if !q.iter().all(|c| c.is_finite()) {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let norm_sq = q.iter().map(|c| c * c).sum::<f32>();
    if !norm_sq.is_finite() || norm_sq <= 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = norm_sq.sqrt().recip();
    q.map(|c| c * inv)
}

/// Extract region names, skeleton node names, marker instances, and mesh count
/// from an H3 `mode` root struct (`+0x0C` regions, `+0x30` nodes, `+0x3C`
/// marker groups, `+0x64` render geometry).
pub fn extract_object_rig_metadata(_cache: &Cache, mode_root: Struct<'_>) -> ObjectRigMetadata {
    let region_block = mode_root.block(0x0C, 0x10);
    let mut regions = Vec::with_capacity(region_block.count);
    let mut perm_counts = Vec::with_capacity(region_block.count);
    for region in region_block.iter() {
        regions.push(region.sid(0x00).to_string());
        perm_counts.push(region.block(0x04, 0x10).count);
    }

    let nodes: Vec<String> = mode_root
        .block(0x30, 0x60)
        .iter()
        .map(|n| n.sid(0x00).to_string())
        .collect();

    let mut markers = Vec::new();
    for group in mode_root.block(0x3C, 0x10).iter() {
        let name = group.sid(0x00).to_string();
        for m in group.block(0x04, 0x24).iter() {
            let raw_region = m.u8(0x00) as i8;
            let region_index = if raw_region >= 0 && (raw_region as usize) < regions.len() {
                raw_region
            } else {
                -1
            };

            let raw_perm = m.u8(0x01) as i8;
            let permutation_index = if raw_perm >= 0 {
                if region_index >= 0 {
                    let count = perm_counts[region_index as usize];
                    if (raw_perm as usize) < count {
                        raw_perm
                    } else {
                        -1
                    }
                } else {
                    -1
                }
            } else {
                -1
            };

            let raw_node = m.u8(0x02);
            let node_index = if nodes.is_empty() || (raw_node as usize) >= nodes.len() {
                0
            } else {
                raw_node
            };

            let translation = sanitize_translation(m.vec3(0x04));
            let rotation = sanitize_rotation([m.f32(0x10), m.f32(0x14), m.f32(0x18), m.f32(0x1C)]);

            markers.push(ObjectMarkerMeta {
                name: name.clone(),
                region_index,
                permutation_index,
                node_index,
                translation,
                rotation,
            });
        }
    }

    let mesh_count = mode_root.at(0x64).block(0x04, 0x4C).count;
    ObjectRigMetadata {
        regions,
        nodes,
        markers,
        mesh_count,
    }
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

    #[test]
    fn extract_object_rig_metadata_parses_blocks_and_guards_bounds_and_finiteness() {
        use std::collections::HashMap;
        use std::path::PathBuf;
        use crate::h3::cache::{CacheFile, HEADER_SIZE};

        let mut data = vec![0u8; HEADER_SIZE + 0x900];
        data[0..4].copy_from_slice(b"daeh");
        data[4..8].copy_from_slice(&13u32.to_le_bytes());
        data[0x0C] = 2;

        // String id table: 1 set of 5 strings ("hull", "default", "chassis", "driver", "wheel")
        let sets_off = HEADER_SIZE + 0x460;
        let str_idx_off = HEADER_SIZE + 0x480;
        let str_buf_off = HEADER_SIZE + 0x500;
        let strings = ["hull", "default", "chassis", "driver", "wheel"];
        let mut s_off = 0u32;
        for (i, s) in strings.iter().enumerate() {
            data[str_idx_off + i * 4..str_idx_off + i * 4 + 4].copy_from_slice(&s_off.to_le_bytes());
            data[str_buf_off + s_off as usize..str_buf_off + s_off as usize + s.len()]
                .copy_from_slice(s.as_bytes());
            s_off += s.len() as u32 + 1;
        }
        data[sets_off..sets_off + 4].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        data[0x30..0x34].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        data[0x34..0x38].copy_from_slice(&(str_buf_off as u32).to_le_bytes());
        data[0x3C..0x40].copy_from_slice(&(str_idx_off as u32).to_le_bytes());
        data[0x40..0x44].copy_from_slice(&1u32.to_le_bytes());
        data[0x44..0x48].copy_from_slice(&(sets_off as u32).to_le_bytes());

        // mode root at HEADER_SIZE (all block offsets aligned by 4 so >> 2 is exact)
        let mode_off = HEADER_SIZE;
        let regions_off = HEADER_SIZE + 0x100; // 1 region * 0x10
        let perms_off = HEADER_SIZE + 0x140; // 1 perm * 0x10
        let nodes_off = HEADER_SIZE + 0x180; // 2 nodes * 0x60
        let m_groups_off = HEADER_SIZE + 0x280; // 1 group * 0x10
        let markers_off = HEADER_SIZE + 0x2C0; // 2 markers * 0x24
        let meshes_off = HEADER_SIZE + 0x380; // 3 meshes * 0x4C

        // mode +0x0C: regions (1, stride 0x10)
        data[mode_off + 0x0C..mode_off + 0x10].copy_from_slice(&1u32.to_le_bytes());
        data[mode_off + 0x10..mode_off + 0x14].copy_from_slice(&((regions_off >> 2) as u32).to_le_bytes());
        data[regions_off..regions_off + 4].copy_from_slice(&0u32.to_le_bytes()); // "hull"
        data[regions_off + 0x04..regions_off + 0x08].copy_from_slice(&1u32.to_le_bytes());
        data[regions_off + 0x08..regions_off + 0x0C].copy_from_slice(&((perms_off >> 2) as u32).to_le_bytes());
        data[perms_off..perms_off + 4].copy_from_slice(&1u32.to_le_bytes()); // "default"

        // mode +0x30: nodes (2, stride 0x60)
        data[mode_off + 0x30..mode_off + 0x34].copy_from_slice(&2u32.to_le_bytes());
        data[mode_off + 0x34..mode_off + 0x38].copy_from_slice(&((nodes_off >> 2) as u32).to_le_bytes());
        data[nodes_off..nodes_off + 4].copy_from_slice(&2u32.to_le_bytes()); // "chassis"
        data[nodes_off + 0x60..nodes_off + 0x64].copy_from_slice(&4u32.to_le_bytes()); // "wheel"

        // mode +0x3C: marker groups (1, stride 0x10) -> 2 markers (stride 0x24)
        data[mode_off + 0x3C..mode_off + 0x40].copy_from_slice(&1u32.to_le_bytes());
        data[mode_off + 0x40..mode_off + 0x44].copy_from_slice(&((m_groups_off >> 2) as u32).to_le_bytes());
        data[m_groups_off..m_groups_off + 4].copy_from_slice(&3u32.to_le_bytes()); // "driver"
        data[m_groups_off + 0x04..m_groups_off + 0x08].copy_from_slice(&2u32.to_le_bytes());
        data[m_groups_off + 0x08..m_groups_off + 0x0C].copy_from_slice(&((markers_off >> 2) as u32).to_le_bytes());

        // Marker 0: valid region=0, perm=0, node=1, t=[1,2,3], unnormalized q=[0,0,3,4]
        data[markers_off] = 0;
        data[markers_off + 1] = 0;
        data[markers_off + 2] = 1;
        for (k, v) in [1.0f32, 2.0, 3.0].into_iter().enumerate() {
            data[markers_off + 0x04 + k * 4..markers_off + 0x08 + k * 4].copy_from_slice(&v.to_le_bytes());
        }
        for (k, v) in [0.0f32, 0.0, 3.0, 4.0].into_iter().enumerate() {
            data[markers_off + 0x10 + k * 4..markers_off + 0x14 + k * 4].copy_from_slice(&v.to_le_bytes());
        }

        // Marker 1: out-of-range region=9, perm=5, node=77, NaN translation, zero quat
        let m1 = markers_off + 0x24;
        data[m1] = 9;
        data[m1 + 1] = 5;
        data[m1 + 2] = 77;
        for (k, v) in [f32::NAN, -0.5, f32::INFINITY].into_iter().enumerate() {
            data[m1 + 0x04 + k * 4..m1 + 0x08 + k * 4].copy_from_slice(&v.to_le_bytes());
        }

        // mode +0x64 (render_geometry) +0x04: meshes (3, stride 0x4C)
        data[mode_off + 0x64 + 0x04..mode_off + 0x64 + 0x08].copy_from_slice(&3u32.to_le_bytes());
        data[mode_off + 0x64 + 0x08..mode_off + 0x64 + 0x0C].copy_from_slice(&((meshes_off >> 2) as u32).to_le_bytes());

        let total_len = data.len() as u32;
        let mut file = CacheFile::from_image(PathBuf::from("test.map"), data).unwrap();
        file.tag_section = 0;
        file.tag_section_size = total_len;
        file.virtual_base = 0;

        let cache = Cache {
            map: file,
            dir: PathBuf::new(),
            shared: HashMap::new(),
            recent: Vec::new(),
        };
        let mode_root = Struct {
            file: &cache.map,
            at: mode_off,
        };
        let meta = extract_object_rig_metadata(&cache, mode_root);
        assert_eq!(meta.regions, vec!["hull"]);
        assert_eq!(meta.nodes, vec!["chassis", "wheel"]);
        assert_eq!(meta.mesh_count, 3);
        assert_eq!(meta.markers.len(), 2);

        assert_eq!(meta.markers[0].name, "driver");
        assert_eq!(meta.markers[0].region_index, 0);
        assert_eq!(meta.markers[0].permutation_index, 0);
        assert_eq!(meta.markers[0].node_index, 1);
        assert_eq!(meta.markers[0].translation, [1.0, 2.0, 3.0]);
        assert!((meta.markers[0].rotation[2] - 0.6).abs() < 1e-6);
        assert!((meta.markers[0].rotation[3] - 0.8).abs() < 1e-6);

        assert_eq!(meta.markers[1].region_index, -1);
        assert_eq!(meta.markers[1].permutation_index, -1);
        assert_eq!(meta.markers[1].node_index, 0);
        assert_eq!(meta.markers[1].translation, [0.0, -0.5, 0.0]);
        assert_eq!(meta.markers[1].rotation, [0.0, 0.0, 0.0, 1.0]);
    }
}
