//! Executable clean-room `jmad` skeleton pose evaluator, Codec 1/2/3 frame
//! decoder, unit-quaternion SLERP/blend math, hierarchical bone composition,
//! and `FrameInfoType` root-motion extractor (`docs/engine_animation.md`).

use crate::animation::{decode_quantized_quaternion_i16, FrameInfoType};

/// Local or object-space skeletal node transform (`rotation` is `[x, y, z, w]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoneTransform {
    pub rotation: [f32; 4],
    pub translation: [f32; 3],
    pub scale: f32,
}

impl Default for BoneTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl BoneTransform {
    pub const IDENTITY: Self = Self {
        rotation: [0.0, 0.0, 0.0, 1.0],
        translation: [0.0, 0.0, 0.0],
        scale: 1.0,
    };
}

/// Normalizes a quaternion `[x, y, z, w]`, falling back to identity `[0, 0, 0, 1]`
/// on zero/non-finite inputs so node matrices can never become `NaN`.
#[inline]
pub fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let n2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if !n2.is_finite() || n2 <= 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / n2.sqrt();
    [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv]
}

/// Hamilton quaternion product `a * b` (`[x, y, z, w]`).
#[inline]
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// Rotates a 3D vector `v` by unit quaternion `q` (`[x, y, z, w]`).
#[inline]
pub fn quat_rotate_vec3(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let w = q[3];
    // t = 2 * cross(u, v)
    let tx = 2.0 * (u[1] * v[2] - u[2] * v[1]);
    let ty = 2.0 * (u[2] * v[0] - u[0] * v[2]);
    let tz = 2.0 * (u[0] * v[1] - u[1] * v[0]);
    // v + w * t + cross(u, t)
    let cx = u[1] * tz - u[2] * ty;
    let cy = u[2] * tx - u[0] * tz;
    let cz = u[0] * ty - u[1] * tx;
    [v[0] + w * tx + cx, v[1] + w * ty + cy, v[2] + w * tz + cz]
}

/// Shortest-arc spherical linear interpolation (`SLERP`) between unit quaternions
/// `a` and `b` for `t in [0.0, 1.0]`, with NLERP fallback when nearly parallel.
pub fn quat_slerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let qa = quat_normalize(a);
    let mut qb = quat_normalize(b);
    let mut dot = qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3];
    if dot < 0.0 {
        dot = -dot;
        qb = [-qb[0], -qb[1], -qb[2], -qb[3]];
    }
    if dot > 0.9995 {
        return quat_normalize([
            qa[0] + (qb[0] - qa[0]) * t,
            qa[1] + (qb[1] - qa[1]) * t,
            qa[2] + (qb[2] - qa[2]) * t,
            qa[3] + (qb[3] - qa[3]) * t,
        ]);
    }
    let theta_0 = dot.clamp(-1.0, 1.0).acos();
    let theta = theta_0 * t;
    let sin_theta_0 = theta_0.sin();
    let s1 = theta.sin() / sin_theta_0;
    let s0 = theta.cos() - dot * s1;
    quat_normalize([
        s0 * qa[0] + s1 * qb[0],
        s0 * qa[1] + s1 * qb[1],
        s0 * qa[2] + s1 * qb[2],
        s0 * qa[3] + s1 * qb[3],
    ])
}

/// Composes `parent * child` skeletal transforms (normalizes `parent.rotation` first).
#[inline]
pub fn compose_bone_transform(parent: BoneTransform, child: BoneTransform) -> BoneTransform {
    let p_rot = quat_normalize(parent.rotation);
    let scaled_child_t = [
        child.translation[0] * parent.scale,
        child.translation[1] * parent.scale,
        child.translation[2] * parent.scale,
    ];
    let rotated = quat_rotate_vec3(p_rot, scaled_child_t);
    BoneTransform {
        rotation: quat_normalize(quat_mul(p_rot, child.rotation)),
        translation: [
            parent.translation[0] + rotated[0],
            parent.translation[1] + rotated[1],
            parent.translation[2] + rotated[2],
        ],
        scale: parent.scale * child.scale,
    }
}

/// Hierarchical skeleton topology (`parent_indices[i] < Some(i)` in topological order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonDef {
    pub parent_indices: Vec<Option<usize>>,
}

impl SkeletonDef {
    /// Evaluates object-space bone transforms for all nodes from local-space poses.
    /// Returns `None` if `local_pose.len() != self.parent_indices.len()` or if any
    /// parent index is out of range or creates a non-topological/cyclic dependency.
    pub fn evaluate_object_pose(&self, local_pose: &[BoneTransform]) -> Option<Vec<BoneTransform>> {
        if local_pose.len() != self.parent_indices.len() {
            return None;
        }
        let mut world = Vec::with_capacity(local_pose.len());
        for (i, &local) in local_pose.iter().enumerate() {
            let xform = match self.parent_indices[i] {
                None => BoneTransform {
                    rotation: quat_normalize(local.rotation),
                    ..local
                },
                Some(p) if p < i => compose_bone_transform(world[p], local),
                Some(_) => return None,
            };
            world.push(xform);
        }
        Some(world)
    }
}

/// Blends `base` and `target` local poses by weight `alpha in [0.0, 1.0]`.
pub fn blend_poses(
    base: &[BoneTransform],
    target: &[BoneTransform],
    alpha: f32,
) -> Option<Vec<BoneTransform>> {
    if base.len() != target.len() {
        return None;
    }
    let w = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(
        base.iter()
            .zip(target.iter())
            .map(|(a, b)| BoneTransform {
                rotation: quat_slerp(a.rotation, b.rotation, w),
                translation: [
                    a.translation[0] + (b.translation[0] - a.translation[0]) * w,
                    a.translation[1] + (b.translation[1] - a.translation[1]) * w,
                    a.translation[2] + (b.translation[2] - a.translation[2]) * w,
                ],
                scale: a.scale + (b.scale - a.scale) * w,
            })
            .collect(),
    )
}

/// Decodes a single node rotation from a CU4 **Codec 1** (`_uncompressed_static_data_codec`,
/// `0x3d74d0`) block at `0x20 + node_idx * 8`.
pub fn decode_codec1_static_rotation(block: &[u8], node_idx: usize) -> Option<[f32; 4]> {
    let off = 0x20usize.checked_add(node_idx.checked_mul(8)?)?;
    let end = off.checked_add(8)?;
    if end > block.len() {
        return None;
    }
    let raw = [
        i16::from_le_bytes([block[off], block[off + 1]]),
        i16::from_le_bytes([block[off + 2], block[off + 3]]),
        i16::from_le_bytes([block[off + 4], block[off + 5]]),
        i16::from_le_bytes([block[off + 6], block[off + 7]]),
    ];
    if raw == [0, 0, 0, 0] {
        return Some([0.0, 0.0, 0.0, 1.0]);
    }
    Some(decode_quantized_quaternion_i16(raw))
}

/// Decodes a single node/frame rotation from a CU4 **Codec 3**
/// (`_8byte_quantized_rotation_only_codec`, `0x3dca50`) block using
/// `rot_stride = *(u32*)(block + 0x14)` at `0x20 + node_idx * rot_stride + frame_idx * 8`.
pub fn decode_codec3_quantized_rotation(
    block: &[u8],
    node_idx: usize,
    frame_idx: usize,
) -> Option<[f32; 4]> {
    if block.len() < 0x20 {
        return None;
    }
    let rot_stride = u32::from_le_bytes([block[0x14], block[0x15], block[0x16], block[0x17]]) as usize;
    let frame_end_in_node = frame_idx.checked_mul(8)?.checked_add(8)?;
    if rot_stride < 8 || frame_end_in_node > rot_stride {
        return None;
    }
    let off = 0x20usize
        .checked_add(node_idx.checked_mul(rot_stride)?)?
        .checked_add(frame_idx.checked_mul(8)?)?;
    let end = off.checked_add(8)?;
    if end > block.len() {
        return None;
    }
    let raw = [
        i16::from_le_bytes([block[off], block[off + 1]]),
        i16::from_le_bytes([block[off + 2], block[off + 3]]),
        i16::from_le_bytes([block[off + 4], block[off + 5]]),
        i16::from_le_bytes([block[off + 6], block[off + 7]]),
    ];
    if raw == [0, 0, 0, 0] {
        return Some([0.0, 0.0, 0.0, 1.0]);
    }
    Some(decode_quantized_quaternion_i16(raw))
}

/// Decodes an uncompressed **Codec 2** (`_uncompressed_animated_data_codec`)
/// rotation (`4 × f32`) and optional translation (`3 × f32`) from raw buffers.
pub fn decode_codec2_uncompressed_frame(
    rot_bytes: &[u8],
    trans_bytes: Option<&[u8]>,
    frame_idx: usize,
) -> Option<BoneTransform> {
    let roff = frame_idx.checked_mul(16)?;
    let rend = roff.checked_add(16)?;
    if rend > rot_bytes.len() {
        return None;
    }
    let rot = quat_normalize([
        f32::from_le_bytes(rot_bytes[roff..roff + 4].try_into().ok()?),
        f32::from_le_bytes(rot_bytes[roff + 4..roff + 8].try_into().ok()?),
        f32::from_le_bytes(rot_bytes[roff + 8..roff + 12].try_into().ok()?),
        f32::from_le_bytes(rot_bytes[roff + 12..roff + 16].try_into().ok()?),
    ]);
    let translation = if let Some(tb) = trans_bytes {
        let toff = frame_idx.checked_mul(12)?;
        let tend = toff.checked_add(12)?;
        if tend > tb.len() {
            return None;
        }
        [
            f32::from_le_bytes(tb[toff..toff + 4].try_into().ok()?),
            f32::from_le_bytes(tb[toff + 4..toff + 8].try_into().ok()?),
            f32::from_le_bytes(tb[toff + 8..toff + 12].try_into().ok()?),
        ]
    } else {
        [0.0; 3]
    };
    Some(BoneTransform {
        rotation: rot,
        translation,
        scale: 1.0,
    })
}

/// Extracted root motion delta for one frame across all 5 `FrameInfoType` modes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RootMotionDelta {
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
    pub dyaw: f32,
    /// Axis-angle vector `(ax, ay, az)` when `FrameInfoType::DxDyDzDangleAxis`.
    pub dangle_axis: [f32; 3],
}

/// Decodes one root-motion record from a `jmad` frame-info buffer for `kind`.
pub fn decode_frame_info_delta(
    kind: FrameInfoType,
    data: &[u8],
    frame_idx: usize,
) -> Option<RootMotionDelta> {
    let stride = kind.bytes_per_frame();
    if stride == 0 {
        return Some(RootMotionDelta::default());
    }
    let off = frame_idx.checked_mul(stride)?;
    let end = off.checked_add(stride)?;
    if end > data.len() {
        return None;
    }
    let rf = |i: usize| -> f32 {
        let b = off + i * 4;
        f32::from_le_bytes([data[b], data[b + 1], data[b + 2], data[b + 3]])
    };
    Some(match kind {
        FrameInfoType::None => RootMotionDelta::default(),
        FrameInfoType::DxDy => RootMotionDelta {
            dx: rf(0),
            dy: rf(1),
            ..Default::default()
        },
        FrameInfoType::DxDyDyaw => RootMotionDelta {
            dx: rf(0),
            dy: rf(1),
            dyaw: rf(2),
            ..Default::default()
        },
        FrameInfoType::DxDyDzDyaw => RootMotionDelta {
            dx: rf(0),
            dy: rf(1),
            dz: rf(2),
            dyaw: rf(3),
            ..Default::default()
        },
        FrameInfoType::DxDyDzDangleAxis => RootMotionDelta {
            dx: rf(0),
            dy: rf(1),
            dz: rf(2),
            dyaw: 0.0,
            dangle_axis: [rf(3), rf(4), rf(5)],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::encode_quantized_quaternion_i16;

    #[test]
    fn codec1_codec3_slerp_and_skeleton_hierarchy_compose_cleanly() {
        // 90-degree Z rotation encoded as Codec 3 (2 nodes x 2 frames, rot_stride = 16)
        let q90 = [0.0f32, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
        let enc_id = encode_quantized_quaternion_i16([0.0, 0.0, 0.0, 1.0]);
        let enc_90 = encode_quantized_quaternion_i16(q90);

        let mut block = vec![0u8; 0x20 + 2 * 16];
        block[0x14..0x18].copy_from_slice(&16u32.to_le_bytes());
        // Node 0: frame 0 = id, frame 1 = 90 deg Z
        for (i, w) in enc_id.iter().enumerate() {
            block[0x20 + i * 2..0x20 + i * 2 + 2].copy_from_slice(&w.to_le_bytes());
        }
        for (i, w) in enc_90.iter().enumerate() {
            block[0x28 + i * 2..0x28 + i * 2 + 2].copy_from_slice(&w.to_le_bytes());
        }

        let r0 = decode_codec1_static_rotation(&block, 0).unwrap();
        let r1 = decode_codec3_quantized_rotation(&block, 0, 1).unwrap();
        assert!((r0[3] - 1.0).abs() < 1e-4);
        assert!((r1[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);

        // 2-bone chain: root rotates 90 deg around Z; child offset (1, 0, 0) becomes (0, 1, 0)
        let skel = SkeletonDef {
            parent_indices: vec![None, Some(0)],
        };
        let pose = skel
            .evaluate_object_pose(&[
                BoneTransform {
                    rotation: r1,
                    translation: [10.0, 0.0, 0.0],
                    scale: 1.0,
                },
                BoneTransform {
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    translation: [1.0, 0.0, 0.0],
                    scale: 1.0,
                },
            ])
            .unwrap();
        assert!((pose[1].translation[0] - 10.0).abs() < 1e-3);
        assert!((pose[1].translation[1] - 1.0).abs() < 1e-3);

        // SLERP halfway between 0 deg and 90 deg -> 45 deg around Z
        let half = quat_slerp([0.0, 0.0, 0.0, 1.0], q90, 0.5);
        let expected_z = (std::f32::consts::FRAC_PI_8).sin();
        assert!((half[2] - expected_z).abs() < 1e-3);

        // FrameInfoType::DxDyDyaw root motion decode
        let mut fi = Vec::new();
        for f in [1.25f32, -0.5, 0.25] {
            fi.extend_from_slice(&f.to_le_bytes());
        }
        let delta = decode_frame_info_delta(FrameInfoType::DxDyDyaw, &fi, 0).unwrap();
        assert_eq!(delta.dx, 1.25);
        assert_eq!(delta.dy, -0.5);
        assert_eq!(delta.dyaw, 0.25);
    }
}
