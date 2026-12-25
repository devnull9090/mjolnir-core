//! A Halo 2 / Halo 3 animation codec decoder (`jmad` codecs 0–8) and door
//! opening reader (machine type 1: Zanzibar's house gate, whose bars, locks,
//! doors and ramps swing and slide apart as its keypad is pressed).
//!
//! Binary-proven against `halo2.dll` (`0x180e12f60` codec table, `0x1807d9e10`
//! evaluator) and `halo3.dll` (`0x18094dcf0` codec table, `0x18023ff04`
//! evaluator, `0x18023339c..0x18023e32c` per-codec decoders):
//!
//! | codec | engine name | layout |
//! |---|---|---|
//! | 0 | `_no_compression_codec` | no-op (rest pose) |
//! | 1 | `_uncompressed_static_data_codec` | static across all frames: rot `0x20` (4×i16/32767), trans `+0x0C` (3×f32), scale `+0x10` (f32) |
//! | 2 | `_uncompressed_animated_data_codec` | per-frame: rot `0x20` stride `+0x14` (4×f32), trans `+0x0C` stride `+0x18` (3×f32), scale `+0x10` stride `+0x1C` (f32) |
//! | 3 | `_8byte_quantized_rotation_only_codec` | per-frame: rot `0x20` stride `+0x14` (4×i16/32767), trans `+0x0C` stride `+0x18` (3×f32), scale `+0x10` stride `+0x1C` (f32) |
//! | 4, 6 | `[reverse_]byte_keyframe_lightly_quantized` | `u8` keyframes; rot info `0x30` kf `+0x14` data `+0x20` (4×i16/32767), trans info `+0x0C` kf `+0x18` data `+0x24` (3×f32), scale info `+0x10` kf `+0x1C` data `+0x28` (f32) |
//! | 5, 7 | `[reverse_]word_keyframe_lightly_quantized` | same as 4/6 with `u16` keyframe indices |
//! | 8 | `_blend_screen_codec` | same uncompressed per-frame layout as codec 2 (4×f32 rot, 3×f32 trans, f32 scale) |
//!
//! Member data layout (`halo2.dll 0x1807d9e10`, `halo3.dll 0x18023ff04`):
//! `[static codec][animated codec][static node flags][animated node flags]`.
//! Each node-flag group holds 3 bitfields (rot, trans, scale), each
//! `node_count.div_ceil(32)` `u32` words. Base animations (`type == 0`) apply
//! the static codec block first (when `static_data_size > 0`), then the
//! animated block; overlay animations (`type == 1`) skip the static block and
//! compose onto the rest pose (`t = rest.t + key.t`, `r = rest.r * key.r`,
//! `s = rest.s * key.s`).
use super::{Cache, Tag};

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub parent: i16,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

/// One node's local transform: translation (Halo wu), unit quaternion
/// `(x, y, z, w)`, and uniform scale (1.0 default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodePose {
    pub t: [f32; 3],
    pub r: [f32; 4],
    pub s: f32,
}

impl NodePose {
    pub fn new(t: [f32; 3], r: [f32; 4]) -> Self {
        Self { t, r, s: 1.0 }
    }
}

/// Sizes from `s_animation_frame_data_sizes` (Halo 2 `anim + 0x30`, Halo 3
/// resource member `+ 0x0C`), proving the exact split between static codec,
/// animated codec, static node flags, and animated node flags.
#[derive(Debug, Clone, Copy)]
pub struct MemberLayout {
    pub anim_type: i8,
    pub frames: usize,
    pub node_count: usize,
    pub static_flags_size: usize,
    pub animated_flags_size: usize,
    pub movement_data_size: usize,
    pub pill_offset_data_size: usize,
    pub static_data_size: usize,
    pub animated_data_size: usize,
}

#[derive(Debug, Clone)]
pub struct Opening {
    pub nodes: Vec<Node>,
    pub frames: usize,
    /// Local (translation, rotation) of every node at every frame.
    pub poses: Vec<Vec<([f32; 3], [f32; 4])>>,
    /// Seconds the opening takes (the machine's position transition time).
    pub seconds: f32,
}

pub(crate) fn norm(q: [f32; 4]) -> [f32; 4] {
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !n.is_finite() || n < 1e-9 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    q.map(|c| c / n)
}

/// Quaternion product `a * b` (`(x, y, z, w)`): `b`'s turn, then `a`'s.
pub(crate) fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by + ay * bw + az * bx - ax * bz,
        aw * bz + az * bw + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub(crate) fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let b = if dot < 0.0 { b.map(|c| -c) } else { b };
    norm([0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t))
}

/// The keys of one node track as (frame, value), sampled at every frame.
/// Clamps before the first key (`f <= fa`) and after the last (`f >= fb`) so
/// tracks starting past frame 0 never underflow `f - fa`.
fn sample<T: Copy>(keys: &[(usize, T)], frames: usize, lerp: impl Fn(T, T, f32) -> T) -> Vec<T> {
    (0..frames)
        .map(|f| {
            let i = keys.iter().rposition(|&(k, _)| k <= f).unwrap_or(0);
            let (fa, a) = keys[i];
            if f <= fa {
                return a;
            }
            match keys.get(i + 1) {
                Some(&(fb, b)) if fb > fa => {
                    if f >= fb {
                        b
                    } else {
                        let t = ((f - fa) as f32 / (fb - fa) as f32).clamp(0.0, 1.0);
                        lerp(a, b, t)
                    }
                }
                _ => a,
            }
        })
        .collect()
}

/// The door's opening, or the reason it cannot be read.
pub fn opening(cache: &Cache, machine: &Tag<'_>) -> Result<Opening, String> {
    let hlmt = machine.root.tagref(0x34).and_then(|r| cache.follow(r)).ok_or("no model")?;
    let mode = hlmt.root.tagref(0x00).and_then(|r| cache.follow(r)).ok_or("no render model")?;
    let graph = hlmt.root.tagref(0x10).and_then(|r| cache.follow(r)).ok_or("no animation graph")?;
    let nodes: Vec<Node> = mode
        .root
        .block(0x48, 0x60)
        .iter()
        .map(|n| Node {
            name: n.sid(0x00).to_string(),
            parent: n.i16(0x04),
            translation: n.vec3(0x0C),
            rotation: norm([n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)]),
        })
        .collect();
    let count = nodes.len();
    let anim = graph
        .root
        .block(0x2C, 0x60)
        .iter()
        .find(|a| a.sid(0x00) == "device:position")
        .ok_or("no device:position animation")?;
    let frames = anim.i16(0x14).max(1) as usize;
    let size = anim.u32(0x28) as usize;
    let at = graph.file.offset(anim.u32(0x2C)).ok_or("no animation data")?;
    let end = at.checked_add(size).ok_or("animation data offset overflow")?;
    let data = graph.file.data.get(at..end).ok_or("animation data runs past the file")?;
    let static_size = anim.i16(0x36).max(0) as usize;
    let compressed = anim.u32(0x3C) as usize;
    let uncompressed = anim.u32(0x38) as usize;
    let static_flags_size = anim.u8(0x30) as usize;
    let animated_flags_size = anim.u8(0x31) as usize;
    let movement_data_size = anim.i16(0x32).max(0) as usize;
    let pill_offset_data_size = anim.i16(0x34).max(0) as usize;
    let graph_nodes: Vec<String> = graph.root.block(0x0C, 0x20).iter().map(|n| n.sid(0x00).to_string()).collect();
    // Serialized bitfield width comes from `anim.node_count` (+0x13), falling
    // back to graph nodes then model nodes ONLY when zero (never `.max(mode)`).
    let node_count = match anim.u8(0x13) as usize {
        n if n > 0 => n,
        _ if !graph_nodes.is_empty() => graph_nodes.len(),
        _ => count,
    };
    let flags_bytes = 12 * node_count.div_ceil(32);
    let trailing = static_flags_size
        .saturating_add(animated_flags_size.max(flags_bytes))
        .saturating_add(movement_data_size)
        .saturating_add(pill_offset_data_size);
    let animated_size = if compressed > 0 {
        compressed
    } else if uncompressed > 0 {
        uncompressed
    } else {
        data.len().saturating_sub(static_size.saturating_add(trailing))
    };
    let graph_to_model: Vec<Option<usize>> = if !graph_nodes.is_empty() {
        graph_nodes.iter().map(|g| nodes.iter().position(|n| n.name == *g)).collect()
    } else {
        (0..count).map(Some).collect()
    };
    let rest: Vec<NodePose> = nodes.iter().map(|n| NodePose::new(n.translation, n.rotation)).collect();
    let anim_type = anim.u8(0x10) as i8;
    let layout = MemberLayout {
        anim_type,
        frames,
        node_count,
        static_flags_size,
        animated_flags_size,
        movement_data_size,
        pill_offset_data_size,
        static_data_size: static_size,
        animated_data_size: animated_size,
    };
    let poses = opening_poses(data, layout, &graph_to_model, &rest)?;
    let rate = machine.root.f32(0xC8);
    let seconds = if rate > 0.0 && rate < 900.0 { 1.0 / rate } else { 1.0 };
    Ok(Opening { nodes, frames, poses, seconds })
}

/// Every node's (translation, rotation) at every frame, in the pose
/// vocabulary `tools/level/h2_door_machines.py` (`node_matrices`) reads: a
/// turning node carries its whole rotation; a sliding node its offset from
/// rest `t`, while a node not sliding keeps rest `t`.
fn opening_poses(
    data: &[u8],
    layout: MemberLayout,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<Vec<Vec<([f32; 3], [f32; 4])>>, String> {
    // An overlay (`anim_type == 1`: every `device:position` in MCC's maps)
    // adds its rotation keys to the rest pose: rest * key. Gemini's door
    // leaves rest turned 120 degrees and their first key is no turn at all;
    // read as the whole rotation it laid the shut door flat. Only a node
    // with keys is turned: the others start from no turn, and take their
    // rest rotation back untouched.
    const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    let overlay = layout.anim_type == 1;
    let start: Vec<NodePose> =
        rest.iter().map(|p| NodePose { r: if overlay { NO_TURN } else { p.r }, ..*p }).collect();
    let (mut decoded, touched_trans) = decode_member_poses_raw(data, layout, graph_to_model, &start)?;
    if overlay {
        for frame in decoded.iter_mut() {
            for (p, r0) in frame.iter_mut().zip(rest) {
                p.r = if p.r == NO_TURN { r0.r } else { norm(qmul(r0.r, p.r)) };
            }
        }
    }
    // For base animations (`anim_type == 0`), decoded translations (static or
    // animated) are absolute local positions, so subtract `rest[n].t` once.
    if layout.anim_type == 0 {
        for frame in decoded.iter_mut() {
            for (n, &moved) in touched_trans.iter().enumerate() {
                if moved {
                    let r = rest[n].t;
                    frame[n].t = [frame[n].t[0] - r[0], frame[n].t[1] - r[1], frame[n].t[2] - r[2]];
                }
            }
        }
    }
    Ok(decoded
        .into_iter()
        .map(|frame| frame.into_iter().map(|p| (p.t, p.r)).collect())
        .collect())
}

/// Read the 3 channel bitfields (`rot`, `trans`, `scale`) at `flags_at` for
/// `node_count` graph nodes (`words = node_count.div_ceil(32)`, 4 bytes/word).
pub(crate) fn decode_node_flags(data: &[u8], flags_at: usize, node_count: usize) -> Option<(Vec<usize>, Vec<usize>, Vec<usize>)> {
    let words = node_count.div_ceil(32);
    let need = flags_at.checked_add(12 * words)?;
    if need > data.len() {
        return None;
    }
    let read = |which: usize| -> Vec<usize> {
        (0..node_count)
            .filter(|&n| {
                let o = flags_at + 4 * (which * words + n / 32);
                let w = u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
                (w >> (n % 32)) & 1 == 1
            })
            .collect()
    };
    Some((read(0), read(1), read(2)))
}

/// Decode a single codec block (`0..=8`) into `poses` (seeded with rest or
/// static poses). Accepts `&[Option<usize>]` node maps so unmapped graph helper
/// bones still advance the codec channel index `i` without aborting the clip.
pub(crate) fn decode_codec_block(
    d: &[u8],
    rot_nodes: &[Option<usize>],
    slide_nodes: &[Option<usize>],
    scale_nodes: &[Option<usize>],
    poses: &mut [Vec<NodePose>],
) -> Result<(), String> {
    let frames = poses.len();
    if frames == 0 {
        return Ok(());
    }
    let u32_at = |o: usize| -> Result<u32, String> {
        let end = o.checked_add(4).ok_or("offset overflow")?;
        d.get(o..end).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("short at {o:#x}"))
    };
    let f32_at = |o: usize| -> Result<f32, String> {
        let end = o.checked_add(4).ok_or("offset overflow")?;
        let v = d.get(o..end).map(|b| f32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("short at {o:#x}"))?;
        if !v.is_finite() {
            return Err(format!("non-finite float at {o:#x}"));
        }
        Ok(v)
    };
    let quat_i16 = |o: usize| -> Result<[f32; 4], String> {
        let end = o.checked_add(8).ok_or("offset overflow")?;
        let q = d.get(o..end).ok_or("rotation key past the block")?;
        let c = |k: usize| i16::from_le_bytes([q[2 * k], q[2 * k + 1]]) as f32 / 32767.0;
        Ok(norm([c(0), c(1), c(2), c(3)]))
    };
    let quat_f32 = |o: usize| -> Result<[f32; 4], String> {
        Ok(norm([f32_at(o)?, f32_at(o + 4)?, f32_at(o + 8)?, f32_at(o + 12)?]))
    };
    let vec3_f32 = |o: usize| -> Result<[f32; 3], String> {
        Ok([f32_at(o)?, f32_at(o + 4)?, f32_at(o + 8)?])
    };

    let codec = *d.first().ok_or("empty codec block")?;
    if codec == 0 {
        // `_no_compression_codec`: no-op.
        return Ok(());
    }
    if codec > 8 {
        return Err(format!("unsupported jmad codec {codec} (expected 0..=8)"));
    }
    let rotating = *d.get(1).ok_or("short")? as usize;
    let sliding = *d.get(2).ok_or("short")? as usize;
    let scaling = *d.get(3).ok_or("short")? as usize;
    if rot_nodes.len() != rotating || slide_nodes.len() != sliding || scale_nodes.len() != scaling {
        return Err(format!(
            "codec {codec}: node flags name ({}, {}, {}) rot/trans/scale nodes, header says ({rotating}, {sliding}, {scaling})",
            rot_nodes.len(),
            slide_nodes.len(),
            scale_nodes.len()
        ));
    }

    match codec {
        // Codec 1: `_uncompressed_static_data_codec` (`halo3.dll 0x18023339c`, `0x180234f24`).
        // One static pose per flagged node, broadcast across all frames.
        1 => {
            let trans_off = if sliding > 0 { u32_at(0x0C)? as usize } else { 0 };
            let scale_off = if scaling > 0 { u32_at(0x10)? as usize } else { 0 };
            for (i, &node) in rot_nodes.iter().enumerate() {
                let q = quat_i16(0x20 + 8 * i)?;
                if let Some(node) = node {
                    for pose in poses.iter_mut() {
                        if let Some(p) = pose.get_mut(node) {
                            p.r = q;
                        }
                    }
                }
            }
            for (i, &node) in slide_nodes.iter().enumerate() {
                let t = vec3_f32(trans_off + 12 * i)?;
                if let Some(node) = node {
                    for pose in poses.iter_mut() {
                        if let Some(p) = pose.get_mut(node) {
                            p.t = t;
                        }
                    }
                }
            }
            for (i, &node) in scale_nodes.iter().enumerate() {
                let s = f32_at(scale_off + 4 * i)?;
                if let Some(node) = node {
                    for pose in poses.iter_mut() {
                        if let Some(p) = pose.get_mut(node) {
                            p.s = s;
                        }
                    }
                }
            }
            Ok(())
        }
        // Codec 2 (`_uncompressed_animated_data_codec`), Codec 8 (`_blend_screen_codec`),
        // and Codec 3 (`_8byte_quantized_rotation_only_codec`):
        // per-frame dense arrays with per-node byte strides at +0x14 / +0x18 / +0x1C.
        2 | 3 | 8 => {
            let rot_elem = if codec == 3 { 8usize } else { 16usize };
            let rot_stride = {
                let s = u32_at(0x14).unwrap_or(0) as usize;
                if s > 0 { s } else { frames * rot_elem }
            };
            let trans_off = if sliding > 0 { u32_at(0x0C)? as usize } else { 0 };
            let trans_stride = {
                let s = u32_at(0x18).unwrap_or(0) as usize;
                if s > 0 { s } else { frames * 12 }
            };
            let scale_off = if scaling > 0 { u32_at(0x10)? as usize } else { 0 };
            let scale_stride = {
                let s = u32_at(0x1C).unwrap_or(0) as usize;
                if s > 0 { s } else { frames * 4 }
            };
            for (i, &node) in rot_nodes.iter().enumerate() {
                let base = 0x20usize.checked_add(i.checked_mul(rot_stride).ok_or("stride overflow")?).ok_or("offset overflow")?;
                for (f, pose) in poses.iter_mut().enumerate() {
                    let q = if codec == 3 { quat_i16(base + 8 * f)? } else { quat_f32(base + 16 * f)? };
                    if let Some(node) = node {
                        if let Some(p) = pose.get_mut(node) {
                            p.r = q;
                        }
                    }
                }
            }
            for (i, &node) in slide_nodes.iter().enumerate() {
                let base = trans_off.checked_add(i.checked_mul(trans_stride).ok_or("stride overflow")?).ok_or("offset overflow")?;
                for (f, pose) in poses.iter_mut().enumerate() {
                    let t = vec3_f32(base + 12 * f)?;
                    if let Some(node) = node {
                        if let Some(p) = pose.get_mut(node) {
                            p.t = t;
                        }
                    }
                }
            }
            for (i, &node) in scale_nodes.iter().enumerate() {
                let base = scale_off.checked_add(i.checked_mul(scale_stride).ok_or("stride overflow")?).ok_or("offset overflow")?;
                for (f, pose) in poses.iter_mut().enumerate() {
                    let s = f32_at(base + 4 * f)?;
                    if let Some(node) = node {
                        if let Some(p) = pose.get_mut(node) {
                            p.s = s;
                        }
                    }
                }
            }
            Ok(())
        }
        // Codecs 4..=7: `[reverse_]{byte,word}_keyframe_lightly_quantized`.
        4..=7 => {
            let wide = codec == 5 || codec == 7;
            let frame_of = |base: usize, k: usize| -> Result<usize, String> {
                if wide {
                    let o = base.checked_add(2 * k).ok_or("offset overflow")?;
                    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
                } else {
                    d.get(base.checked_add(k).ok_or("offset overflow")?).map(|&b| b as usize)
                }
                .ok_or_else(|| "keyframe index past the block".into())
            };
            let infos = |base: usize, n: usize| -> Result<Vec<(usize, usize)>, String> {
                (0..n)
                    .map(|i| u32_at(base + 4 * i).map(|w| ((w >> 12) as usize, (w & 0xFFF) as usize)))
                    .collect::<Result<Vec<_>, _>>()
            };
            if rotating > 0 {
                let (rot_kf, rot_data) = (u32_at(0x14)? as usize, u32_at(0x20)? as usize);
                for (&node, (first, n)) in rot_nodes.iter().zip(infos(0x30, rotating)?) {
                    if n == 0 {
                        continue;
                    }
                    let mut keys = Vec::with_capacity(n);
                    for k in first..first + n {
                        keys.push((frame_of(rot_kf, k)?, quat_i16(rot_data + 8 * k)?));
                    }
                    if let Some(node) = node {
                        for (f, q) in sample(&keys, frames, nlerp).into_iter().enumerate() {
                            if let Some(p) = poses[f].get_mut(node) {
                                p.r = q;
                            }
                        }
                    }
                }
            }
            if sliding > 0 {
                let (slide_kf, slide_data) = (u32_at(0x18)? as usize, u32_at(0x24)? as usize);
                let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
                for (&node, (first, n)) in slide_nodes.iter().zip(infos(u32_at(0x0C)? as usize, sliding)?) {
                    if n == 0 {
                        continue;
                    }
                    let mut keys = Vec::with_capacity(n);
                    for k in first..first + n {
                        keys.push((frame_of(slide_kf, k)?, vec3_f32(slide_data + 12 * k)?));
                    }
                    if let Some(node) = node {
                        for (f, t) in sample(&keys, frames, lerp3).into_iter().enumerate() {
                            if let Some(p) = poses[f].get_mut(node) {
                                p.t = t;
                            }
                        }
                    }
                }
            }
            if scaling > 0 {
                let (scale_kf, scale_data) = (u32_at(0x1C)? as usize, u32_at(0x28)? as usize);
                let lerp1 = |a: f32, b: f32, t: f32| a + (b - a) * t;
                for (&node, (first, n)) in scale_nodes.iter().zip(infos(u32_at(0x10)? as usize, scaling)?) {
                    if n == 0 {
                        continue;
                    }
                    let mut keys = Vec::with_capacity(n);
                    for k in first..first + n {
                        keys.push((frame_of(scale_kf, k)?, f32_at(scale_data + 4 * k)?));
                    }
                    if let Some(node) = node {
                        for (f, s) in sample(&keys, frames, lerp1).into_iter().enumerate() {
                            if let Some(p) = poses[f].get_mut(node) {
                                p.s = s;
                            }
                        }
                    }
                }
            }
            Ok(())
        }
        _ => unreachable!(),
    }
}

/// Two-pass `jmad` member decoder matching `halo2.dll 0x1807d9e10` (L151) and
/// `halo3.dll 0x18023ff04` (L117), writing raw decoded channel values and
/// returning `(poses, touched_translation_mask)` per model node.
pub(crate) fn decode_member_poses_raw(
    data: &[u8],
    layout: MemberLayout,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<(Vec<Vec<NodePose>>, Vec<bool>), String> {
    let mut poses = vec![rest.to_vec(); layout.frames.max(1)];
    let mut touched_trans = vec![false; rest.len()];
    let words = layout.node_count.div_ceil(32);
    let flags_bytes = 12 * words;
    let map_nodes = |list: &[usize]| -> Vec<Option<usize>> {
        list.iter().map(|&g| graph_to_model.get(g).copied().flatten()).collect()
    };
    let flags_base = layout
        .static_data_size
        .checked_add(layout.animated_data_size)
        .ok_or("member layout overflow")?;
    // Pass 1: static codec block (base animations `anim_type == 0` only, per
    // `halo2.dll 0x1807d9e10` L151 and `halo3.dll 0x18023ff04` L117).
    if layout.anim_type == 0 && layout.static_data_size > 0 && layout.static_flags_size >= flags_bytes {
        if let Some(static_block) = data.get(..layout.static_data_size) {
            if let Some((sr, st, ss)) = decode_node_flags(data, flags_base, layout.node_count) {
                let (sr, st, ss) = (map_nodes(&sr), map_nodes(&st), map_nodes(&ss));
                decode_codec_block(static_block, &sr, &st, &ss, &mut poses)?;
                for n in st.into_iter().flatten() {
                    if let Some(slot) = touched_trans.get_mut(n) {
                        *slot = true;
                    }
                }
            }
        }
    }
    // Pass 2: animated codec block.
    if layout.animated_data_size > 0 {
        let anim_end = layout
            .static_data_size
            .checked_add(layout.animated_data_size)
            .ok_or("animated block overflow")?;
        let anim_block = data.get(layout.static_data_size..anim_end).ok_or("no animated codec block")?;
        let anim_flags_at = flags_base
            .checked_add(layout.static_flags_size)
            .ok_or("animated flags overflow")?;
        let anim_flags_at = if anim_flags_at.checked_add(flags_bytes).is_some_and(|e| e <= data.len()) {
            anim_flags_at
        } else {
            // Fallback excluding trailing `movement` and `pill` data sections.
            let tail_extra = layout.movement_data_size.saturating_add(layout.pill_offset_data_size);
            data.len()
                .checked_sub(flags_bytes.saturating_add(tail_extra))
                .ok_or("no animated node flags")?
        };
        let (ar, at, as_) = decode_node_flags(data, anim_flags_at, layout.node_count).ok_or("no animated node flags")?;
        let (ar, at, as_) = (map_nodes(&ar), map_nodes(&at), map_nodes(&as_));
        decode_codec_block(anim_block, &ar, &at, &as_, &mut poses)?;
        for n in at.into_iter().flatten() {
            if let Some(slot) = touched_trans.get_mut(n) {
                *slot = true;
            }
        }
    }
    Ok((poses, touched_trans))
}

/// Two-pass `jmad` member decoder producing final local model-node poses for
/// every frame, composing overlay animations (`anim_type == 1`) onto `rest`
/// (`t = rest.t + key.t`, `r = rest.r * key.r`, `s = rest.s * key.s`).
pub(crate) fn decode_member_poses(
    data: &[u8],
    layout: MemberLayout,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<Vec<Vec<NodePose>>, String> {
    if layout.anim_type != 1 {
        return decode_member_poses_raw(data, layout, graph_to_model, rest).map(|(p, _)| p);
    }
    let identity = vec![NodePose { t: [0.0; 3], r: [0.0, 0.0, 0.0, 1.0], s: 1.0 }; rest.len()];
    let (mut poses, _) = decode_member_poses_raw(data, layout, graph_to_model, &identity)?;
    for frame in poses.iter_mut() {
        for (p, r0) in frame.iter_mut().zip(rest.iter()) {
            p.t = [r0.t[0] + p.t[0], r0.t[1] + p.t[1], r0.t[2] + p.t[2]];
            p.r = norm(qmul(r0.r, p.r));
            p.s *= r0.s;
        }
    }
    Ok(poses)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_q16(q: [f32; 4]) -> [u8; 8] {
        let mut b = [0u8; 8];
        for (i, c) in q.iter().enumerate() {
            let v = (c * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
            b[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    #[test]
    fn decode_all_9_jmad_codecs_0_through_8() {
        let q90z = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
        let q45z = [0.0, 0.0, (std::f32::consts::FRAC_PI_8).sin(), (std::f32::consts::FRAC_PI_8).cos()];
        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0])];

        // Codec 0: no-op
        let mut p0 = vec![rest.clone(); 3];
        decode_codec_block(&[0u8; 0x20], &[], &[], &[], &mut p0).unwrap();
        assert_eq!(p0[1][0].r, [0.0, 0.0, 0.0, 1.0]);

        // Codec 1: static rot + trans + scale broadcast across all frames
        let mut c1 = vec![0u8; 0x20];
        c1[0] = 1;
        c1[1] = 1;
        c1[2] = 1;
        c1[3] = 1;
        c1[0x0C..0x10].copy_from_slice(&0x28u32.to_le_bytes()); // trans off
        c1[0x10..0x14].copy_from_slice(&0x34u32.to_le_bytes()); // scale off
        c1.extend_from_slice(&pack_q16(q90z));
        for v in [1.5f32, -2.0, 3.25] {
            c1.extend_from_slice(&v.to_le_bytes());
        }
        c1.extend_from_slice(&2.5f32.to_le_bytes());
        let mut p1 = vec![rest.clone(); 4];
        decode_codec_block(&c1, &[Some(0)], &[Some(0)], &[Some(0)], &mut p1).unwrap();
        for f in 0..4 {
            assert!((p1[f][0].r[2] - q90z[2]).abs() < 1e-3);
            assert_eq!(p1[f][0].t, [1.5, -2.0, 3.25]);
            assert!((p1[f][0].s - 2.5).abs() < 1e-6);
        }

        // Codecs 2 & 8: uncompressed animated / blend_screen (4xf32 rot + trans + scale)
        for codec in [2u8, 8u8] {
            let mut c2 = vec![0u8; 0x20];
            c2[0] = codec;
            c2[1] = 1;
            c2[2] = 1;
            c2[3] = 1;
            // 2 frames: rot 32 bytes @ 0x20, trans 24 bytes @ 0x40, scale 8 bytes @ 0x58
            c2[0x0C..0x10].copy_from_slice(&0x40u32.to_le_bytes());
            c2[0x10..0x14].copy_from_slice(&0x58u32.to_le_bytes());
            c2[0x14..0x18].copy_from_slice(&32u32.to_le_bytes());
            c2[0x18..0x1C].copy_from_slice(&24u32.to_le_bytes());
            c2[0x1C..0x20].copy_from_slice(&8u32.to_le_bytes());
            for q in [[0.0f32, 0.0, 0.0, 1.0], q90z] {
                for x in q {
                    c2.extend_from_slice(&x.to_le_bytes());
                }
            }
            for t in [[0.0f32, 0.0, 0.0], [4.0, 5.0, 6.0]] {
                for x in t {
                    c2.extend_from_slice(&x.to_le_bytes());
                }
            }
            for s in [1.0f32, 0.5] {
                c2.extend_from_slice(&s.to_le_bytes());
            }
            let mut p2 = vec![rest.clone(); 2];
            decode_codec_block(&c2, &[Some(0)], &[Some(0)], &[Some(0)], &mut p2).unwrap();
            assert!((p2[1][0].r[2] - q90z[2]).abs() < 1e-5);
            assert_eq!(p2[1][0].t, [4.0, 5.0, 6.0]);
            assert!((p2[1][0].s - 0.5).abs() < 1e-6);
        }

        // Codec 3: 8-byte quantized rot + trans + scale
        let mut c3 = vec![0u8; 0x20];
        c3[0] = 3;
        c3[1] = 1;
        c3[2] = 1;
        c3[3] = 1;
        c3[0x0C..0x10].copy_from_slice(&0x30u32.to_le_bytes());
        c3[0x10..0x14].copy_from_slice(&0x48u32.to_le_bytes());
        c3[0x14..0x18].copy_from_slice(&16u32.to_le_bytes());
        c3[0x18..0x1C].copy_from_slice(&24u32.to_le_bytes());
        c3[0x1C..0x20].copy_from_slice(&8u32.to_le_bytes());
        c3.extend_from_slice(&pack_q16([0.0, 0.0, 0.0, 1.0]));
        c3.extend_from_slice(&pack_q16(q90z));
        for v in [0.0f32, 0.0, 0.0, 2.0, 3.0, 4.0, 1.0, 3.0] {
            c3.extend_from_slice(&v.to_le_bytes());
        }
        let mut p3 = vec![rest.clone(); 2];
        decode_codec_block(&c3, &[Some(0)], &[Some(0)], &[Some(0)], &mut p3).unwrap();
        assert!((p3[1][0].r[2] - q90z[2]).abs() < 1e-3);
        assert_eq!(p3[1][0].t, [2.0, 3.0, 4.0]);
        assert!((p3[1][0].s - 3.0).abs() < 1e-6);

        // Codecs 4, 5, 6, 7: byte/word keyframe rot + trans + scale (frames 0 and 2 -> frame 1 interpolates!)
        for codec in [4u8, 5, 6, 7] {
            let wide = codec == 5 || codec == 7;
            let mut ck = vec![0u8; 0x34];
            ck[0] = codec;
            ck[1] = 1;
            ck[2] = 1;
            ck[3] = 1;
            let t_info = ck.len() as u32;
            ck.extend_from_slice(&2u32.to_le_bytes());
            let s_info = ck.len() as u32;
            ck.extend_from_slice(&2u32.to_le_bytes());
            let r_kf = ck.len() as u32;
            if wide {
                ck.extend_from_slice(&0u16.to_le_bytes());
                ck.extend_from_slice(&2u16.to_le_bytes());
            } else {
                ck.extend_from_slice(&[0u8, 2]);
            }
            let t_kf = ck.len() as u32;
            if wide {
                ck.extend_from_slice(&0u16.to_le_bytes());
                ck.extend_from_slice(&2u16.to_le_bytes());
            } else {
                ck.extend_from_slice(&[0u8, 2]);
            }
            let s_kf = ck.len() as u32;
            if wide {
                ck.extend_from_slice(&0u16.to_le_bytes());
                ck.extend_from_slice(&2u16.to_le_bytes());
            } else {
                ck.extend_from_slice(&[0u8, 2]);
            }
            let r_data = ck.len() as u32;
            ck.extend_from_slice(&pack_q16([0.0, 0.0, 0.0, 1.0]));
            ck.extend_from_slice(&pack_q16(q90z));
            let t_data = ck.len() as u32;
            for v in [0.0f32, 0.0, 0.0, 2.0, 4.0, 6.0] {
                ck.extend_from_slice(&v.to_le_bytes());
            }
            let s_data = ck.len() as u32;
            for v in [1.0f32, 3.0] {
                ck.extend_from_slice(&v.to_le_bytes());
            }
            ck[0x0C..0x10].copy_from_slice(&t_info.to_le_bytes());
            ck[0x10..0x14].copy_from_slice(&s_info.to_le_bytes());
            ck[0x14..0x18].copy_from_slice(&r_kf.to_le_bytes());
            ck[0x18..0x1C].copy_from_slice(&t_kf.to_le_bytes());
            ck[0x1C..0x20].copy_from_slice(&s_kf.to_le_bytes());
            ck[0x20..0x24].copy_from_slice(&r_data.to_le_bytes());
            ck[0x24..0x28].copy_from_slice(&t_data.to_le_bytes());
            ck[0x28..0x2C].copy_from_slice(&s_data.to_le_bytes());
            ck[0x30..0x34].copy_from_slice(&2u32.to_le_bytes());

            let mut pk = vec![rest.clone(); 3];
            decode_codec_block(&ck, &[Some(0)], &[Some(0)], &[Some(0)], &mut pk).unwrap();
            assert!((pk[1][0].r[2] - q45z[2]).abs() < 1e-3, "codec {codec} midpoint rot");
            assert_eq!(pk[1][0].t, [1.0, 2.0, 3.0], "codec {codec} midpoint trans");
            assert!((pk[1][0].s - 2.0).abs() < 1e-5, "codec {codec} midpoint scale");
        }
    }

    #[test]
    fn keyframe_sampler_clamps_before_first_key_without_underflow() {
        let keys = [(2usize, 10.0f32), (4usize, 20.0f32)];
        let out = sample(&keys, 6, |a, b, t| a + (b - a) * t);
        assert_eq!(out, vec![10.0, 10.0, 10.0, 15.0, 20.0, 20.0]);
    }

    #[test]
    fn two_pass_static_plus_animated_and_overlay_composition() {
        // 2 nodes: node 0 statically translated to [10, 0, 0], node 1 animated rot 0->90deg Z.
        let mut static_blk = vec![0u8; 0x20];
        static_blk[0] = 1;
        static_blk[2] = 1; // 1 static trans
        static_blk[0x0C..0x10].copy_from_slice(&0x20u32.to_le_bytes());
        for v in [10.0f32, 0.0, 0.0] {
            static_blk.extend_from_slice(&v.to_le_bytes());
        }
        let mut anim_blk = vec![0u8; 0x20];
        anim_blk[0] = 3;
        anim_blk[1] = 1;
        anim_blk[0x14..0x18].copy_from_slice(&16u32.to_le_bytes());
        let q90z = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
        anim_blk.extend_from_slice(&pack_q16([0.0, 0.0, 0.0, 1.0]));
        anim_blk.extend_from_slice(&pack_q16(q90z));

        let mut data = Vec::new();
        data.extend_from_slice(&static_blk);
        data.extend_from_slice(&anim_blk);
        // static flags: rot=0, trans=bit0 (1), scale=0
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        // animated flags: rot=bit1 (2), trans=0, scale=0
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());

        let rest = vec![
            NodePose::new([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]),
            NodePose::new([0.0, 0.0, 0.0], q90z),
        ];
        let layout = MemberLayout {
            anim_type: 0,
            frames: 2,
            node_count: 2,
            static_flags_size: 12,
            animated_flags_size: 12,
            movement_data_size: 0,
            pill_offset_data_size: 0,
            static_data_size: static_blk.len(),
            animated_data_size: anim_blk.len(),
        };
        let base = decode_member_poses(&data, layout, &[Some(0), Some(1)], &rest).unwrap();
        assert_eq!(base[0][0].t, [10.0, 0.0, 0.0]);
        assert_eq!(base[1][0].t, [10.0, 0.0, 0.0]);
        assert!((base[1][1].r[2] - q90z[2]).abs() < 1e-3);

        // Unmapped graph bone (`None` at index 0) skips write without failing clip!
        let partial = decode_member_poses(&data, layout, &[None, Some(1)], &rest).unwrap();
        assert_eq!(partial[0][0].t, [1.0, 2.0, 3.0]);
        assert!((partial[1][1].r[2] - q90z[2]).abs() < 1e-3);

        // Overlay (`anim_type == 1`): skips static pass, composes node 1 rot (90 + 90 = 180 deg Z)
        let ov_layout = MemberLayout { anim_type: 1, ..layout };
        let ov = decode_member_poses(&data, ov_layout, &[Some(0), Some(1)], &rest).unwrap();
        assert_eq!(ov[0][0].t, [1.0, 2.0, 3.0]); // static block skipped, rest preserved
        assert!(ov[1][1].r[2].abs() > 0.999 && ov[1][1].r[3].abs() < 1e-3); // 180 deg Z
    }

    /// Gemini's High Charity door (rest poses, first and last keys from its
    /// tags): a leaf's keys turn it from its rest pose, and the lift, which
    /// has no rotation key, keeps its own.
    #[test]
    fn an_opening_adds_its_rotation_keys_to_the_rest_pose() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let rest = vec![
            NodePose::new([0.0, 0.0, 1.9704], [-0.5, -0.5, -0.5, -0.5]), // lift
            NodePose::new([0.0, 1.2234, 0.1071], [-0.5, -0.5, -0.5, -0.5]), // rotatea01
            NodePose::new([0.0, -1.2234, 0.1071], [0.5, -0.5, -0.5, 0.5]), // rotatea02
        ];
        let mut data = vec![0u8; 0x20];
        (data[0], data[1]) = (3, 2);
        data[0x14..0x18].copy_from_slice(&16u32.to_le_bytes());
        for _ in 0..2 {
            data.extend_from_slice(&pack_q16([0.0, 0.0, 0.0, -1.0]));
            data.extend_from_slice(&pack_q16([0.0, 0.0, h, -h]));
        }
        let animated_data_size = data.len();
        for flags in [0b110u32, 0, 0] {
            data.extend_from_slice(&flags.to_le_bytes());
        }
        let layout = MemberLayout {
            anim_type: 1,
            frames: 2,
            node_count: 3,
            static_flags_size: 0,
            animated_flags_size: 12,
            movement_data_size: 0,
            pill_offset_data_size: 0,
            static_data_size: 0,
            animated_data_size,
        };
        let map = [Some(0), Some(1), Some(2)];
        // The angle between two rotations, whichever sign each is stored with.
        let apart = |a: [f32; 4], b: [f32; 4]| {
            2.0 * a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>().abs().min(1.0).acos().to_degrees()
        };
        let poses = opening_poses(&data, layout, &map, &rest).unwrap();
        for (n, r) in rest.iter().enumerate() {
            assert!(apart(poses[0][n].1, r.r) < 0.1, "node {n} starts at rest: {:?}", poses[0][n].1);
        }
        assert_eq!(poses[1][0], (rest[0].t, rest[0].r));
        for n in 1..3 {
            assert!((apart(poses[1][n].1, rest[n].r) - 90.0).abs() < 0.1, "node {n} opens a quarter turn");
            assert!(apart(poses[1][n].1, qmul(rest[n].r, [0.0, 0.0, h, -h])) < 0.1);
        }
        // A base animation's key replaces the rest rotation.
        let base = opening_poses(&data, MemberLayout { anim_type: 0, ..layout }, &map, &rest).unwrap();
        assert!(apart(base[0][1].1, [0.0, 0.0, 0.0, 1.0]) < 0.1);
        assert_eq!(base[1][0], (rest[0].t, rest[0].r));
    }
}
