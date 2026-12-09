//! Halo 1 (MCC v13 and Classic PC/CE) `antr` (`model_animations`) decoder.
//!
//! Layout verified against live MCC `bloodgulch.map` and all shipped H1 MCC maps:
//! - `+0x54`: `sound_references` block (stride `0x14`: `TagRef` at `+0x00`).
//! - `+0x68`: `nodes` block (stride `0x40`): `name` (`char[32]` @ `+0x00`),
//!   `next_sibling` (`i16` @ `+0x20`), `first_child` (`i16` @ `+0x22`),
//!   `parent` (`i16` @ `+0x24`), `node_joint_flags` (`u16` @ `+0x26`),
//!   `base_vector` (`[f32; 3]` @ `+0x28`), `vector_range` (`f32` @ `+0x34`),
//!   `z_position` (`f32` @ `+0x38`).
//! - `+0x74`: `animations` block (stride `0xB4`):
//!   - `+0x00`: `name` (`char[32]`)
//!   - `+0x20`: `type` (`i16`: `0` base, `1` overlay, `2` replacement)
//!   - `+0x22`: `frame_count` (`i16`), `+0x24`: `frame_size` (`i16`),
//!     `+0x26`: `frame_info_type` (`i16`), `+0x2C`: `node_count` (`i16`)
//!   - `+0x34`: `key_frame_index` (`i16`), `+0x36`: `second_key_frame_index` (`i16`),
//!     `+0x38`: `next_animation` (`i16`), `+0x3A`: `flags` (`u16`; bit `0` = compressed,
//!     bit `1` = world_relative)
//!   - `+0x3C`: `sound` (`i16`), `+0x3E`: `sound_frame_index` (`i16`),
//!     `+0x40`: `left_foot_frame_index` (`i8`), `+0x41`: `right_foot_frame_index` (`i8`)
//!   - `+0x5C`: `node_trans_flag_data` (`[u32; 2]`),
//!     `+0x6C`: `node_rotation_flag_data` (`[u32; 2]`),
//!     `+0x7C`: `node_scale_flag_data` (`[u32; 2]`),
//!     `+0x84`: `offset_to_compressed_data` (`u32`)
//!   - `+0x8C`: `default_data` (`DataRef`: `u32 size @ +0x8C`, `u32 va @ +0x98`)
//!   - `+0xA0`: `frame_data` (`DataRef`: `u32 size @ +0xA0`, `u32 va @ +0xAC`)
//!
//! `default_data` and each frame of `frame_data` store channels **node-interleaved**
//! in ascending node order `0..node_count`: `(rotation: 4×i16/32767, translation: 3×f32,
//! scale: f32)` where `default_data` holds the `!flagged` channels and `frame_data`
//! holds the `flagged` channels. High bits above `node_count` in the flag words
//! are masked off.

use crate::anim::{
    clip_priority, map_graph_nodes, rest_poses, CodecKind, DecodedClip, DecodedFrameEvent,
    DecodedGraphSummary, DecodedJoint, DecodedPose, FrameEventKind, DEFAULT_FPS,
};
use crate::h1::{CacheFile, Group, Struct};
use crate::h2::door::{nlerp, norm, qmul, NodePose};
use crate::h2::render::GltfJoint;
use crate::Error;

const STRIDE_SOUND_REF: usize = 0x14;
const STRIDE_NODE: usize = 0x40;
const STRIDE_ANIM: usize = 0xB4;

fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn read_i16_le(b: &[u8], o: usize) -> Option<i16> {
    let s = b.get(o..o.checked_add(2)?)?;
    Some(i16::from_le_bytes([s[0], s[1]]))
}

fn read_f32_le(b: &[u8], o: usize) -> Option<f32> {
    let s = b.get(o..o.checked_add(4)?)?;
    let v = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
    v.is_finite().then_some(v)
}

fn read_u32_le(b: &[u8], o: usize) -> Option<u32> {
    let s = b.get(o..o.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u16_le(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_quat_6byte(b: &[u8], o: usize) -> Option<[f32; 4]> {
    let w0 = read_u16_le(b, o)?;
    let w1 = read_u16_le(b, o + 2)?;
    let w2 = read_u16_le(b, o + 4)?;
    let i = ((w0 >> 12) | (w0 & 0xFFF0)) as i16;
    let j = (((w1 >> 4) & 0x0FF0) | (w0 & 0x000F) | (w0 << 12)) as i16;
    let k = (((((w2 >> 4) & 0x0F00) | (w1 & 0x00F0)) >> 4) | (w1 << 8)) as i16;
    let w = (((w2 >> 8) & 0x000F) | (w2 << 4)) as i16;
    Some(norm([
        i as f32 / 32767.0,
        j as f32 / 32767.0,
        k as f32 / 32767.0,
        w as f32 / 32767.0,
    ]))
}

/// Sample one Halo 1 compressed keyframe track at integer frame `f`, matching
/// `model_animations.c` `animation_get_keyframe_{rotation,translation,scale}`.
fn sample_compressed_track<T: Copy>(
    frame_idx: usize,
    default_val: T,
    first_kf: usize,
    kf_count: usize,
    indices_base: usize,
    values_base: usize,
    elem_size: usize,
    comp: &[u8],
    read_elem: impl Fn(&[u8], usize) -> Option<T>,
    interp: impl Fn(T, T, f32) -> T,
) -> Option<T> {
    if kf_count == 0 {
        return Some(default_val);
    }
    let idx_at = |k: usize| read_u16_le(comp, indices_base + (first_kf + k) * 2).map(usize::from);
    let val_at = |k: usize| read_elem(comp, values_base + (first_kf + k) * elem_size);
    let last_frame = idx_at(kf_count - 1)?;
    if frame_idx >= last_frame {
        return val_at(kf_count - 1);
    }
    let first_frame = idx_at(0)?;
    let (f0, v0, f1, v1) = if frame_idx < first_frame {
        (0usize, default_val, first_frame, val_at(0)?)
    } else {
        // Binary/reverse search for largest keyframe <= frame_idx.
        let mut lo = 0usize;
        for k in 1..kf_count {
            let fk = idx_at(k)?;
            if fk <= frame_idx {
                lo = k;
            } else {
                break;
            }
        }
        let hi = (lo + 1).min(kf_count - 1);
        (idx_at(lo)?, val_at(lo)?, idx_at(hi)?, val_at(hi)?)
    };
    if frame_idx <= f0 || f1 <= f0 {
        Some(v0)
    } else {
        let t = (frame_idx - f0) as f32 / (f1 - f0) as f32;
        Some(interp(v0, v1, t))
    }
}

/// Decode keyframe-compressed Halo 1 `antr` `frame_data` (`flags & 1` or
/// `offset_to_compressed_data` header at `frame_data[comp_offset..]`) into
/// per-frame, per-model-node poses.
#[allow(clippy::too_many_arguments)]
pub fn decode_compressed_frames(
    frame_data: &[u8],
    comp_offset: usize,
    frame_count: usize,
    node_count: usize,
    rot_flags: [u32; 2],
    trans_flags: [u32; 2],
    scale_flags: [u32; 2],
    anim_type: i8,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<Vec<Vec<DecodedPose>>, Error> {
    if frame_count == 0 || node_count == 0 {
        return Ok(Vec::new());
    }
    let comp = frame_data
        .get(comp_offset..)
        .filter(|b| b.len() >= 0x2C)
        .ok_or_else(|| {
            Error::Format(format!(
                "H1 compressed antr header out of bounds (comp_offset={comp_offset:#x}, len={})",
                frame_data.len()
            ))
        })?;

    let rot_idx_off = read_u32_le(comp, 0x00).unwrap_or(0) as usize;
    let def_rot_off = read_u32_le(comp, 0x04).unwrap_or(0) as usize;
    let rot_kf_off = read_u32_le(comp, 0x08).unwrap_or(0) as usize;
    let trans_hdr_off = read_u32_le(comp, 0x0C).unwrap_or(0) as usize;
    let trans_idx_off = read_u32_le(comp, 0x10).unwrap_or(0) as usize;
    let def_trans_off = read_u32_le(comp, 0x14).unwrap_or(0) as usize;
    let trans_kf_off = read_u32_le(comp, 0x18).unwrap_or(0) as usize;
    let scale_hdr_off = read_u32_le(comp, 0x1C).unwrap_or(0) as usize;
    let scale_idx_off = read_u32_le(comp, 0x20).unwrap_or(0) as usize;
    let def_scale_off = read_u32_le(comp, 0x24).unwrap_or(0) as usize;
    let scale_kf_off = read_u32_le(comp, 0x28).unwrap_or(0) as usize;

    let target_nodes = rest.len().max(node_count);
    let mut base_pose: Vec<NodePose> = if anim_type == 1 {
        vec![NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]); target_nodes]
    } else if !rest.is_empty() {
        let mut v = rest.to_vec();
        if v.len() < target_nodes {
            v.resize(
                target_nodes,
                NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
            );
        }
        v
    } else {
        vec![NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]); target_nodes]
    };

    let mut frames_out = Vec::with_capacity(frame_count);
    for f in 0..frame_count {
        let mut pose = base_pose.clone();
        let mut rot_adj = 0usize;
        let mut trans_adj = 0usize;
        let mut scale_adj = 0usize;

        for n in 0..node_count {
            let model_idx = graph_to_model.get(n).copied().flatten();
            let def_rot = read_quat_6byte(comp, def_rot_off + n * 6).unwrap_or([0.0, 0.0, 0.0, 1.0]);
            if node_bit(rot_flags, n) {
                let hdr = read_u32_le(comp, 0x2C + rot_adj * 4).ok_or_else(|| {
                    Error::Format(format!("H1 compressed rot header {rot_adj} out of bounds"))
                })?;
                rot_adj += 1;
                let first_kf = (hdr >> 12) as usize;
                let kf_count = (hdr & 0xFFF) as usize;
                let q = sample_compressed_track(
                    f,
                    def_rot,
                    first_kf,
                    kf_count,
                    rot_idx_off,
                    rot_kf_off,
                    6,
                    comp,
                    read_quat_6byte,
                    nlerp,
                )
                .ok_or_else(|| Error::Format(format!("H1 compressed rot track {n} truncated")))?;
                if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                    m.r = q;
                }
            } else if anim_type == 0 {
                if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                    m.r = def_rot;
                }
            }

            let def_trans = read_vec3_f32(comp, def_trans_off + n * 12).unwrap_or([0.0, 0.0, 0.0]);
            if node_bit(trans_flags, n) {
                let hdr = read_u32_le(comp, trans_hdr_off + trans_adj * 4).ok_or_else(|| {
                    Error::Format(format!("H1 compressed trans header {trans_adj} out of bounds"))
                })?;
                trans_adj += 1;
                let first_kf = (hdr >> 12) as usize;
                let kf_count = (hdr & 0xFFF) as usize;
                let t = sample_compressed_track(
                    f,
                    def_trans,
                    first_kf,
                    kf_count,
                    trans_idx_off,
                    trans_kf_off,
                    12,
                    comp,
                    read_vec3_f32,
                    |a, b, u| [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * u),
                )
                .ok_or_else(|| Error::Format(format!("H1 compressed trans track {n} truncated")))?;
                if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                    m.t = t;
                }
            } else if anim_type == 0 {
                if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                    m.t = def_trans;
                }
            }

            if node_bit(scale_flags, n) {
                let def_scale = read_f32_le(comp, def_scale_off + scale_adj * 4).unwrap_or(1.0);
                let hdr = read_u32_le(comp, scale_hdr_off + scale_adj * 4).ok_or_else(|| {
                    Error::Format(format!("H1 compressed scale header {scale_adj} out of bounds"))
                })?;
                scale_adj += 1;
                let first_kf = (hdr >> 12) as usize;
                let kf_count = (hdr & 0xFFF) as usize;
                let s = sample_compressed_track(
                    f,
                    def_scale,
                    first_kf,
                    kf_count,
                    scale_idx_off,
                    scale_kf_off,
                    4,
                    comp,
                    read_f32_le,
                    |a, b, u| a + (b - a) * u,
                )
                .ok_or_else(|| Error::Format(format!("H1 compressed scale track {n} truncated")))?;
                if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                    m.s = s;
                }
            }
        }

        if anim_type == 1 && !rest.is_empty() {
            for (p, r0) in pose.iter_mut().zip(rest.iter()) {
                p.t = [r0.t[0] + p.t[0], r0.t[1] + p.t[1], r0.t[2] + p.t[2]];
                p.r = norm(qmul(r0.r, p.r));
                p.s *= r0.s;
            }
        }
        frames_out.push(pose.into_iter().map(DecodedPose::from).collect());
    }
    let _ = &mut base_pose;
    Ok(frames_out)
}

fn read_quat_i16(b: &[u8], o: usize) -> Option<[f32; 4]> {
    let q = [
        read_i16_le(b, o)? as f32 / 32767.0,
        read_i16_le(b, o + 2)? as f32 / 32767.0,
        read_i16_le(b, o + 4)? as f32 / 32767.0,
        read_i16_le(b, o + 6)? as f32 / 32767.0,
    ];
    Some(norm(q))
}

fn read_vec3_f32(b: &[u8], o: usize) -> Option<[f32; 3]> {
    Some([
        read_f32_le(b, o)?,
        read_f32_le(b, o + 4)?,
        read_f32_le(b, o + 8)?,
    ])
}

#[inline]
fn node_bit(flags: [u32; 2], node: usize) -> bool {
    let word = node / 32;
    if word >= 2 {
        return false;
    }
    ((flags[word] >> (node % 32)) & 1) != 0
}

fn resolve_data_ref<'a>(s: &Struct<'a>, size_off: usize, va_off: usize) -> &'a [u8] {
    let size = s.u32(size_off) as usize;
    if size == 0 {
        return &[];
    }
    let Some(off) = s.resolve_va(s.u32(va_off)) else {
        return &[];
    };
    off.checked_add(size)
        .and_then(|end| s.data.get(off..end))
        .unwrap_or(&[])
}

/// Decode uncompressed Halo 1 `antr` `default_data` + `frame_data` into
/// per-frame, per-model-node poses.
#[allow(clippy::too_many_arguments)]
pub fn decode_uncompressed_frames(
    frame_data: &[u8],
    default_data: &[u8],
    frame_count: usize,
    frame_size: usize,
    node_count: usize,
    rot_flags: [u32; 2],
    trans_flags: [u32; 2],
    scale_flags: [u32; 2],
    anim_type: i8,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<Vec<Vec<DecodedPose>>, Error> {
    if frame_count == 0 || node_count == 0 {
        return Ok(Vec::new());
    }
    let expected_frame_bytes = frame_size
        .checked_mul(frame_count)
        .ok_or_else(|| Error::Format("H1 antr frame_data size overflow".into()))?;
    if frame_size > 0 && frame_data.len() < expected_frame_bytes {
        return Err(Error::Format(format!(
            "H1 antr frame_data truncated ({} bytes, expected at least {expected_frame_bytes})",
            frame_data.len()
        )));
    }

    let target_nodes = rest.len().max(node_count);
    let mut base_pose: Vec<NodePose> = if anim_type == 1 {
        vec![NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]); target_nodes]
    } else if !rest.is_empty() {
        let mut v = rest.to_vec();
        if v.len() < target_nodes {
            v.resize(
                target_nodes,
                NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
            );
        }
        v
    } else {
        vec![NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]); target_nodes]
    };

    // Parse default_data (node-interleaved `!flagged` channels).
    if !default_data.is_empty() {
        let mut cursor = 0usize;
        for n in 0..node_count {
            let model_idx = graph_to_model.get(n).copied().flatten();
            if !node_bit(rot_flags, n) {
                let Some(q) = read_quat_i16(default_data, cursor) else {
                    return Err(Error::Format(format!(
                        "H1 antr default_data rotation truncated at node {n}"
                    )));
                };
                cursor += 8;
                if let Some(m) = model_idx.and_then(|i| base_pose.get_mut(i)) {
                    m.r = q;
                }
            }
            if !node_bit(trans_flags, n) {
                let Some(t) = read_vec3_f32(default_data, cursor) else {
                    return Err(Error::Format(format!(
                        "H1 antr default_data translation truncated at node {n}"
                    )));
                };
                cursor += 12;
                if let Some(m) = model_idx.and_then(|i| base_pose.get_mut(i)) {
                    m.t = t;
                }
            }
            if !node_bit(scale_flags, n) {
                let Some(s) = read_f32_le(default_data, cursor) else {
                    return Err(Error::Format(format!(
                        "H1 antr default_data scale truncated at node {n}"
                    )));
                };
                cursor += 4;
                if let Some(m) = model_idx.and_then(|i| base_pose.get_mut(i)) {
                    m.s = s;
                }
            }
        }
    }

    let mut frames_out = Vec::with_capacity(frame_count);
    for f in 0..frame_count {
        let mut pose = base_pose.clone();
        if frame_size > 0 {
            let f_start = f * frame_size;
            let frame_slice = &frame_data[f_start..f_start + frame_size];
            let mut cursor = 0usize;
            for n in 0..node_count {
                let model_idx = graph_to_model.get(n).copied().flatten();
                if node_bit(rot_flags, n) {
                    let Some(q) = read_quat_i16(frame_slice, cursor) else {
                        return Err(Error::Format(format!(
                            "H1 antr frame {f} node {n} rotation truncated"
                        )));
                    };
                    cursor += 8;
                    if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                        m.r = q;
                    }
                }
                if node_bit(trans_flags, n) {
                    let Some(t) = read_vec3_f32(frame_slice, cursor) else {
                        return Err(Error::Format(format!(
                            "H1 antr frame {f} node {n} translation truncated"
                        )));
                    };
                    cursor += 12;
                    if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                        m.t = t;
                    }
                }
                if node_bit(scale_flags, n) {
                    let Some(s) = read_f32_le(frame_slice, cursor) else {
                        return Err(Error::Format(format!(
                            "H1 antr frame {f} node {n} scale truncated"
                        )));
                    };
                    cursor += 4;
                    if let Some(m) = model_idx.and_then(|i| pose.get_mut(i)) {
                        m.s = s;
                    }
                }
            }
        }

        if anim_type == 1 && !rest.is_empty() {
            for (p, r0) in pose.iter_mut().zip(rest.iter()) {
                p.t = [r0.t[0] + p.t[0], r0.t[1] + p.t[1], r0.t[2] + p.t[2]];
                p.r = norm(qmul(r0.r, p.r));
                p.s *= r0.s;
            }
        }
        frames_out.push(pose.into_iter().map(DecodedPose::from).collect());
    }
    Ok(frames_out)
}

/// Decode a Halo 1 `antr` tag (`nodes`, `sound_references`, clips, frame events,
/// and uncompressed pose frames) using its own node list as rest skeleton.
pub fn decode_graph(
    map: &CacheFile,
    antr_datum: u32,
    max_clips: usize,
) -> Result<DecodedGraphSummary, Error> {
    decode_graph_with_rest(map, antr_datum, &[], max_clips)
}

/// Decode a Halo 1 `antr` tag mapped onto `model_nodes` (or onto the graph's
/// own nodes when `model_nodes` is empty).
pub fn decode_graph_with_rest(
    map: &CacheFile,
    antr_datum: u32,
    model_nodes: &[GltfJoint],
    max_clips: usize,
) -> Result<DecodedGraphSummary, Error> {
    let (entry, root) = map
        .tag(antr_datum)
        .ok_or_else(|| Error::Format(format!("H1 antr datum {antr_datum:#010x} not found")))?;
    if entry.group != Group::new(b"antr") {
        return Err(Error::Format(format!(
            "tag {} is {}, expected antr",
            entry.name,
            entry.group.name()
        )));
    }

    let sound_references: Vec<Option<String>> = root
        .block(0x54, STRIDE_SOUND_REF)
        .iter()
        .map(|s| {
            s.tagref(0x00)
                .and_then(|r| map.entry(r.datum))
                .map(|e| e.name.clone())
        })
        .collect();

    let nodes: Vec<DecodedJoint> = root
        .block(0x68, STRIDE_NODE)
        .iter()
        .map(|n| DecodedJoint {
            name: cstr(n.slice(0x00, 32).unwrap_or(&[])),
            next_sibling: n.i16(0x20),
            first_child: n.i16(0x22),
            parent: n.i16(0x24),
            translation: n.vec3(0x28),
            rotation: [0.0, 0.0, 0.0, 1.0],
        })
        .collect();

    let graph_names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
    let fallback_joints: Vec<GltfJoint> = if model_nodes.is_empty() {
        nodes.iter().map(DecodedJoint::to_gltf_joint).collect()
    } else {
        model_nodes.to_vec()
    };
    let graph_to_model = map_graph_nodes(&graph_names, &fallback_joints);
    let rest = rest_poses(&fallback_joints, nodes.len());

    let anims = root.block(0x74, STRIDE_ANIM);
    let mut order: Vec<(u8, usize)> = (0..anims.count)
        .filter_map(|i| {
            let a = anims.get(i)?;
            let name = cstr(a.slice(0x00, 32).unwrap_or(&[]));
            Some((clip_priority(&name), i))
        })
        .collect();
    order.sort_by_key(|&(p, i)| (p, i));

    let mut clips = Vec::new();
    let mut notes = Vec::new();
    let mut saw_uncompressed = false;
    let mut saw_compressed = false;

    for (_, i) in order {
        if clips.len() >= max_clips {
            break;
        }
        let Some(a) = anims.get(i) else { continue };
        let name = cstr(a.slice(0x00, 32).unwrap_or(&[]));
        let anim_type = a.i16(0x20) as i8;
        let frame_count = a.i16(0x22).max(0) as usize;
        let frame_size = a.i16(0x24).max(0) as usize;
        let anim_node_count = match a.i16(0x2C).max(0) as usize {
            n if n > 0 => n,
            _ => nodes.len(),
        };

        let mut events = Vec::new();
        let key_frame = a.i16(0x34);
        let flags = a.u16(0x3A);
        let sound_idx = a.i16(0x3C);
        let sound_frame_raw = a.i16(0x3E);
        let sound_frame = if sound_frame_raw > 0 {
            sound_frame_raw
        } else {
            key_frame
        };
        let left_foot = (a.u8(0x40) as i8) as i16;
        let right_foot = (a.u8(0x41) as i8) as i16;
        if sound_idx >= 0 {
            let tag_path = usize::try_from(sound_idx)
                .ok()
                .and_then(|idx| sound_references.get(idx))
                .and_then(|opt| opt.clone());
            let f = sound_frame.max(0);
            events.push(DecodedFrameEvent {
                kind: FrameEventKind::Sound,
                frame: f,
                time_sec: f as f32 / DEFAULT_FPS,
                reference_index: sound_idx,
                tag_path,
                marker: None,
            });
        }
        if left_foot > 0 && (left_foot as usize) < frame_count {
            events.push(DecodedFrameEvent {
                kind: FrameEventKind::LeftFoot,
                frame: left_foot,
                time_sec: left_foot as f32 / DEFAULT_FPS,
                reference_index: -1,
                tag_path: None,
                marker: None,
            });
        }
        if right_foot > 0 && (right_foot as usize) < frame_count {
            events.push(DecodedFrameEvent {
                kind: FrameEventKind::RightFoot,
                frame: right_foot,
                time_sec: right_foot as f32 / DEFAULT_FPS,
                reference_index: -1,
                tag_path: None,
                marker: None,
            });
        }

        let trans_flags = [a.u32(0x5C), a.u32(0x60)];
        let rot_flags = [a.u32(0x6C), a.u32(0x70)];
        let scale_flags = [a.u32(0x7C), a.u32(0x80)];
        let comp_offset = a.u32(0x84);
        let default_data = resolve_data_ref(&a, 0x8C, 0x98);
        let frame_data = resolve_data_ref(&a, 0xA0, 0xAC);

        let expected = frame_size.saturating_mul(frame_count);
        let is_compressed = frame_count > 0
            && frame_size > 0
            && ((flags & 1) != 0
                || frame_data.len() < expected
                || (comp_offset > 0 && frame_data.len() != expected));

        let (codec, frames, decoded_poses) = if frame_count == 0 || anim_node_count == 0 {
            saw_uncompressed = true;
            (CodecKind::H1Uncompressed, Vec::new(), false)
        } else if is_compressed {
            saw_compressed = true;
            let map_for_clip: Vec<Option<usize>> = if graph_to_model.len() >= anim_node_count {
                graph_to_model.clone()
            } else {
                (0..anim_node_count).map(Some).collect()
            };
            match decode_compressed_frames(
                frame_data,
                comp_offset as usize,
                frame_count,
                anim_node_count,
                rot_flags,
                trans_flags,
                scale_flags,
                anim_type,
                &map_for_clip,
                &rest,
            ) {
                Ok(poses) => (CodecKind::H1Compressed, poses, true),
                Err(e) => {
                    notes.push(format!("antr clip '{name}' compressed decode: {e}"));
                    (CodecKind::H1Compressed, Vec::new(), false)
                }
            }
        } else {
            saw_uncompressed = true;
            let map_for_clip: Vec<Option<usize>> = if graph_to_model.len() >= anim_node_count {
                graph_to_model.clone()
            } else {
                (0..anim_node_count).map(Some).collect()
            };
            match decode_uncompressed_frames(
                frame_data,
                default_data,
                frame_count,
                frame_size,
                anim_node_count,
                rot_flags,
                trans_flags,
                scale_flags,
                anim_type,
                &map_for_clip,
                &rest,
            ) {
                Ok(poses) => (CodecKind::H1Uncompressed, poses, true),
                Err(e) => {
                    notes.push(format!("antr clip '{name}': {e}"));
                    (CodecKind::H1Uncompressed, Vec::new(), false)
                }
            }
        };

        clips.push(DecodedClip {
            name,
            anim_type,
            frame_count,
            fps: DEFAULT_FPS,
            codec,
            static_codec: None,
            frames,
            events,
            decoded_poses,
        });
    }

    let mut codecs_seen = Vec::new();
    if saw_uncompressed {
        codecs_seen.push(2);
    }
    if saw_compressed {
        codecs_seen.push(4);
    }

    Ok(DecodedGraphSummary {
        tag_path: entry.name.clone(),
        engine: if map.header.is_mcc {
            "halo1_mcc".to_string()
        } else {
            "halo1_classic".to_string()
        },
        node_count: nodes.len(),
        nodes,
        animation_count: anims.count,
        sound_references,
        effect_references: Vec::new(),
        codecs_seen,
        missing_resource_pages: 0,
        clips,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_uncompressed_node_interleaved_antr_frames() {
        // 2 nodes, 2 frames, base anim (type 0):
        // node 0 rotates (rot bit 0), node 1 translates (trans bit 1).
        // default_data: node 0 trans (12) + scale (4) + node 1 rot (8) + scale (4) = 28 bytes
        // frame_data per frame: node 0 rot (8) + node 1 trans (12) = 20 bytes
        let mut def = Vec::new();
        def.extend_from_slice(&[0.0f32, 0.0, 0.0].map(f32::to_le_bytes).concat()); // node 0 default trans
        def.extend_from_slice(&1.0f32.to_le_bytes()); // node 0 default scale
        for c in [0i16, 0, 0, 32767] {
            def.extend_from_slice(&c.to_le_bytes()); // node 1 default rot
        }
        def.extend_from_slice(&1.0f32.to_le_bytes()); // node 1 default scale

        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q90 = [0i16, 0, (s * 32767.0).round() as i16, (s * 32767.0).round() as i16];
        let mut frm = Vec::new();
        // Frame 0: node 0 identity rot, node 1 trans [1, 2, 3]
        for c in [0i16, 0, 0, 32767] {
            frm.extend_from_slice(&c.to_le_bytes());
        }
        for v in [1.0f32, 2.0, 3.0] {
            frm.extend_from_slice(&v.to_le_bytes());
        }
        // Frame 1: node 0 +90Z rot, node 1 trans [4, 5, 6]
        for c in q90 {
            frm.extend_from_slice(&c.to_le_bytes());
        }
        for v in [4.0f32, 5.0, 6.0] {
            frm.extend_from_slice(&v.to_le_bytes());
        }

        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0]); 2];
        let frames = decode_uncompressed_frames(
            &frm,
            &def,
            2,
            20,
            2,
            [0b01, 0],
            [0b10, 0],
            [0, 0],
            0,
            &[Some(0), Some(1)],
            &rest,
        )
        .unwrap();

        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0][1].t, [1.0, 2.0, 3.0]);
        assert_eq!(frames[1][1].t, [4.0, 5.0, 6.0]);
        assert!((frames[1][0].r[2] - s).abs() < 1e-3);
        assert!((frames[1][0].r[3] - s).abs() < 1e-3);
    }

    #[test]
    fn masks_unused_high_bits_above_node_count() {
        // node_count = 1, but rot_flags has bit 5 set (garbage bit above node_count)
        let mut def = Vec::new();
        def.extend_from_slice(&[0.0f32, 0.0, 0.0].map(f32::to_le_bytes).concat());
        def.extend_from_slice(&1.0f32.to_le_bytes());
        let mut frm = Vec::new();
        for c in [0i16, 0, 0, 32767] {
            frm.extend_from_slice(&c.to_le_bytes());
        }
        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0]); 1];
        let frames = decode_uncompressed_frames(
            &frm,
            &def,
            1,
            8,
            1,
            [0x21, 0],
            [0, 0],
            [0, 0],
            0,
            &[Some(0)],
            &rest,
        )
        .unwrap();
        assert_eq!(frames.len(), 1);
    }

    fn encode_quat_6byte(q: [f32; 4]) -> [u8; 6] {
        let i = (q[0] * 32767.0).round() as i32;
        let j = (q[1] * 32767.0).round() as i32;
        let k = (q[2] * 32767.0).round() as i32;
        let w = (q[3] * 32767.0).round() as i32;
        let w0 = ((i & 0xFFF0) | (((j as u16) >> 12) as i32)) as u16;
        let w1 = (((j & 0xFFF0) << 4) | ((((k as u16) >> 8) & 0x00FF) as i32)) as u16;
        let w2 = (((k & 0x00F0) << 8) | (((w as u16) >> 4) as i32)) as u16;
        let mut out = [0u8; 6];
        out[0..2].copy_from_slice(&w0.to_le_bytes());
        out[2..4].copy_from_slice(&w1.to_le_bytes());
        out[4..6].copy_from_slice(&w2.to_le_bytes());
        out
    }

    #[test]
    fn decodes_synthetic_compressed_antr_keyframe_clip() {
        // 2 nodes, 3 frames (0, 1, 2).
        // Node 0 rotates (default identity -> keyframe @ frame 2 = +90 deg Z);
        // Node 1 translates (default [0,0,0] -> keyframe @ frame 2 = [0, 4, 0]).
        let mut comp = vec![0u8; 0x30]; // 0x2C header + 1 u32 rot node header
        let push_u32_at = |buf: &mut Vec<u8>, at: usize, val: u32| {
            buf[at..at + 4].copy_from_slice(&val.to_le_bytes());
        };
        // rot node header[0]: first=0, count=1 -> 1
        push_u32_at(&mut comp, 0x2C, 1);

        let rot_idx_off = comp.len() as u32;
        comp.extend_from_slice(&2u16.to_le_bytes());
        let def_rot_off = comp.len() as u32;
        comp.extend_from_slice(&encode_quat_6byte([0.0, 0.0, 0.0, 1.0])); // node 0 default
        comp.extend_from_slice(&encode_quat_6byte([0.0, 0.0, 0.0, 1.0])); // node 1 default
        let rot_kf_off = comp.len() as u32;
        let s = std::f32::consts::FRAC_1_SQRT_2;
        comp.extend_from_slice(&encode_quat_6byte([0.0, 0.0, s, s]));

        let trans_hdr_off = comp.len() as u32;
        comp.extend_from_slice(&1u32.to_le_bytes()); // trans node header[0]: first=0, count=1
        let trans_idx_off = comp.len() as u32;
        comp.extend_from_slice(&2u16.to_le_bytes());
        let def_trans_off = comp.len() as u32;
        for _ in 0..2 {
            for v in [0.0f32, 0.0, 0.0] {
                comp.extend_from_slice(&v.to_le_bytes());
            }
        }
        let trans_kf_off = comp.len() as u32;
        for v in [0.0f32, 4.0, 0.0] {
            comp.extend_from_slice(&v.to_le_bytes());
        }

        push_u32_at(&mut comp, 0x00, rot_idx_off);
        push_u32_at(&mut comp, 0x04, def_rot_off);
        push_u32_at(&mut comp, 0x08, rot_kf_off);
        push_u32_at(&mut comp, 0x0C, trans_hdr_off);
        push_u32_at(&mut comp, 0x10, trans_idx_off);
        push_u32_at(&mut comp, 0x14, def_trans_off);
        push_u32_at(&mut comp, 0x18, trans_kf_off);

        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0]); 2];
        let frames = decode_compressed_frames(
            &comp,
            0,
            3,
            2,
            [0b01, 0],
            [0b10, 0],
            [0, 0],
            0,
            &[Some(0), Some(1)],
            &rest,
        )
        .unwrap();

        assert_eq!(frames.len(), 3);
        // Frame 1 interpolates halfway to [0, 2, 0] and ~45 deg Z
        assert!((frames[1][1].t[1] - 2.0).abs() < 1e-4, "{:?}", frames[1][1].t);
        assert!((frames[2][1].t[1] - 4.0).abs() < 1e-4);
        assert!((frames[2][0].r[2] - s).abs() < 2e-3);
        assert!((frames[2][0].r[3] - s).abs() < 2e-3);
    }
}
