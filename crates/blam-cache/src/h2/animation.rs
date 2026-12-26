//! A machine's device animation, as far as a gear turning about one axis of
//! its own needs it (Ascension's antennas, Zanzibar's wheels, Foundation's
//! fans).
//!
//! A `mach` tag's device part holds its position transition at +0xC8,
//! stored as a rate (1 / seconds; a time of 0 is stored as 900), and its
//! machine type at +0x11C (0 door, 1 platform, 2 gear). A gear's position
//! runs from 0 to 1 over that time and starts again, from the map's load,
//! for ever; the animation called `device:position` is sampled at position
//! x (frame count - 1).
//!
//! The animation graph (`jmad`, the model's +0x10): animations at +0x2C,
//! 0x60 bytes each: name (string id) 0x00, node count u8 0x13, frame count
//! i16 0x14, the frame data as a dataref {size, address} at 0x28 (in the
//! tag, not a raw resource), the static data's size i16 at 0x36. The data
//! is the static codec block, then the animated one. The keyframe codecs
//! (4 byte, 5 word, 6 reverse byte, 7 reverse word frame indices) start
//! u8 codec, u8 rotation / translation / scale node counts, two floats,
//! eight u32 offsets from 0x0C (translation and scale frame info, rotation /
//! translation / scale keyframe indices, rotation / translation / scale
//! data), then one u32 per rotating node at 0x30 (count in the low 12
//! bits, the node's first key in the high 20). A rotation key is i16
//! (i, j, k, w) / 32767, the node's turn from its default pose. Checked on
//! the 34 machines of the 24 maps (every run tiles its arrays, every key is
//! unit length) and against Ascension's antenna sounds, whose lengths fit
//! frames 2 s apart over its 40 s.
//!
//! The graph's sound references sit at +0x14 (0x0C each, the `snd!` at
//! 0x00), and an animation's sound events at +0x48 (8 bytes: i16 sound
//! reference, i16 frame, marker string id); the game plays one as the
//! animation passes its frame. Effect references start at +0x1C. An
//! effect event (+0x50) is just the two indices, without a marker.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::anim::{
    clip_priority, map_graph_nodes, rest_poses, CodecKind, DecodedClip, DecodedFrameEvent,
    DecodedGraphSummary, DecodedJoint, DecodedPose, FrameEventKind, DEFAULT_FPS,
};
use crate::h2::door::{decode_member_poses, MemberLayout, NodePose};
use crate::h2::render::{GltfClip, GltfJoint};
use crate::h2::{Cache, Struct, Tag};

/// Decode primary animations from a Halo 2 `jmad` tag for glTF 2.0 export
/// (`device:*` animations first, then `idle` / `stand` / remaining clips up to
/// `max_clips`), using the full 0–8 codec + two-pass static/animated decoder.
pub(crate) fn decode_graph_clips(
    graph: &Tag<'_>,
    mode_nodes: &[GltfJoint],
    max_clips: usize,
) -> Vec<GltfClip> {
    if mode_nodes.is_empty() || max_clips == 0 {
        return Vec::new();
    }
    let graph_nodes: Vec<String> = graph.root.block(0x0C, 0x20).iter().map(|n| n.sid(0x00).to_string()).collect();
    let graph_to_model: Vec<Option<usize>> = if !graph_nodes.is_empty() {
        graph_nodes.iter().map(|g| mode_nodes.iter().position(|n| n.name == *g)).collect()
    } else {
        (0..mode_nodes.len()).map(Some).collect()
    };
    let rest: Vec<NodePose> = mode_nodes.iter().map(|n| NodePose::new(n.t, n.r)).collect();
    let anims = graph.root.block(0x2C, 0x60);
    // Prioritize device animations, then idle/move/stand clips, then others.
    let mut order: Vec<(u8, usize)> = (0..anims.count)
        .filter_map(|i| {
            let a = anims.get(i)?;
            let name = a.sid(0x00);
            if a.i16(0x14) < 2 || a.u32(0x28) == 0 {
                return None;
            }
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
            Some((prio, i))
        })
        .collect();
    order.sort_by_key(|&(p, i)| (p, i));

    let mut out = Vec::new();
    for (_, i) in order {
        if out.len() >= max_clips {
            break;
        }
        let Some(a) = anims.get(i) else { continue };
        let name = a.sid(0x00).to_string();
        let frames = a.i16(0x14).max(1) as usize;
        let size = a.u32(0x28) as usize;
        let Some(at) = graph.file.offset(a.u32(0x2C)) else { continue };
        let Some(end) = at.checked_add(size) else { continue };
        let Some(data) = graph.file.data.get(at..end) else { continue };
        let static_size = a.i16(0x36).max(0) as usize;
        let compressed = a.u32(0x3C) as usize;
        let uncompressed = a.u32(0x38) as usize;
        let static_flags_size = a.u8(0x30) as usize;
        let animated_flags_size = a.u8(0x31) as usize;
        let movement_data_size = a.i16(0x32).max(0) as usize;
        let pill_offset_data_size = a.i16(0x34).max(0) as usize;
        // Serialized bitfield width comes from `anim.node_count` (+0x13), falling
        // back to graph nodes then model nodes ONLY when zero (never `.max(mode)`).
        let node_count = match a.u8(0x13) as usize {
            n if n > 0 => n,
            _ if !graph_nodes.is_empty() => graph_nodes.len(),
            _ => mode_nodes.len(),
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
        let layout = MemberLayout {
            anim_type: a.u8(0x10) as i8,
            frames,
            node_count,
            static_flags_size,
            animated_flags_size,
            movement_data_size,
            pill_offset_data_size,
            static_data_size: static_size,
            animated_data_size: animated_size,
        };
        if let Ok(poses) = decode_member_poses(data, layout, &graph_to_model, &rest) {
            out.push(GltfClip { name, fps: 30.0, frames: poses });
        }
    }
    out
}

/// A sound an animation raises: seconds into the turn, and the `snd!`.
pub struct Event<'a> {
    pub t: f32,
    pub sound: Tag<'a>,
    pub marker: &'a str,
}

/// A gear's turn about one axis of its object (a unit vector; +Z for
/// Ascension's antennas, +Y for Zanzibar's wheels): its period in seconds
/// and its keys, (seconds, degrees counter-clockwise about the axis),
/// linear between them.
#[derive(Debug, PartialEq)]
pub struct Turn {
    pub period: f32,
    pub axis: [f32; 3],
    pub keys: Vec<(f32, f32)>,
}

impl Turn {
    pub fn to_json(&self) -> Value {
        json!({
            "period": self.period,
            "axis": self.axis.map(|c| round3(c) as f32),
            "keys": self.keys.iter().map(|&(t, a)| json!([round3(t), round3(a)])).collect::<Vec<_>>(),
        })
    }
}

fn round3(x: f32) -> f64 {
    (x as f64 * 1000.0).round() / 1000.0
}

/// The turn of a machine whose device animation rotates its one node about
/// +Z, or `None` with the reason (a door, a platform, a part that slides,
/// several nodes).
pub fn gear_turn(cache: &Cache, machine: &Tag<'_>) -> Result<Turn, String> {
    let root = machine.root;
    let kind = root.u16(0x11C);
    if kind != 2 {
        return Err(format!("machine type {kind} (only gears turn by themselves)"));
    }
    let rate = root.f32(0xC8);
    if !(rate > 0.0 && rate < 900.0) {
        return Err("no position transition time".into());
    }
    let period = 1.0 / rate;
    let model = root.tagref(0x34).and_then(|r| cache.follow(r)).ok_or("no model")?;
    let graph = model.root.tagref(0x10).and_then(|r| cache.follow(r)).ok_or("no animation graph")?;
    let anim = graph
        .root
        .block(0x2C, 0x60)
        .iter()
        .find(|a| a.sid(0x00) == "device:position")
        .ok_or("no device:position animation")?;
    if graph.root.block(0x0C, 0x20).count != 1 {
        return Err(format!("{} animated nodes (one rigid node only)", graph.root.block(0x0C, 0x20).count));
    }
    let frames = anim.i16(0x14).max(1) as f32;
    let size = anim.u32(0x28) as usize;
    let at = graph.file.offset(anim.u32(0x2C)).ok_or("no animation data")?;
    let end = at.checked_add(size).ok_or("animation data offset overflow")?;
    let data = graph.file.data.get(at..end).ok_or("animation data runs past the file")?;
    let d = data.get(anim.i16(0x36).max(0) as usize..).ok_or("no animated codec block")?;
    turn_from_codec(d, frames, period)
}

/// The sounds a gear's `device:position` animation raises, at their
/// seconds into its turn (frame / (frames - 1) of the period, as the
/// turn's keys).
pub fn gear_events<'a>(cache: &'a Cache, machine: &Tag<'a>, period: f32) -> Vec<Event<'a>> {
    let mut out = Vec::new();
    let graph = machine
        .root
        .tagref(0x34)
        .and_then(|r| cache.follow(r))
        .and_then(|m| m.root.tagref(0x10))
        .and_then(|r| cache.follow(r));
    let Some(graph) = graph else { return out };
    let Some(anim) = graph.root.block(0x2C, 0x60).iter().find(|a| a.sid(0x00) == "device:position") else { return out };
    let frames = (anim.i16(0x14).max(2) - 1) as f32;
    let refs = graph.root.block(0x14, 0x0C);
    for e in anim.block(0x48, 8).iter() {
        let sound = usize::try_from(e.i16(0x00)).ok().and_then(|i| refs.get(i)).and_then(|r| r.tagref(0x00)).and_then(|r| cache.follow(r));
        if let Some(sound) = sound {
            out.push(Event { t: e.i16(0x02).max(0) as f32 / frames * period, sound, marker: e.sid(0x04) });
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

fn event_paths(graph: &Tag<'_>, offset: usize) -> Vec<Option<String>> {
    graph.root.block(offset, 0x0C).iter()
        .map(|r| r.tagref(0).map(|tr| tr.name().to_string()).filter(|s| !s.is_empty()))
        .collect()
}

/// The sound and effect events in one Halo 2 animation.
pub fn extract_animation_events(graph: &Tag<'_>, anim: &Struct<'_>, fps: f32) -> Vec<DecodedFrameEvent> {
    let sound_refs = event_paths(graph, 0x14);
    let effect_refs = event_paths(graph, 0x1C);
    extract_events_with_refs(anim, &sound_refs, &effect_refs, fps)
}

fn extract_events_with_refs(
    anim: &Struct<'_>,
    sound_refs: &[Option<String>],
    effect_refs: &[Option<String>],
    fps: f32,
) -> Vec<DecodedFrameEvent> {
    let safe_fps = if fps.is_finite() && fps > 0.0 { fps } else { DEFAULT_FPS };
    let mut events = Vec::new();
    for (block_off, stride, kind, refs) in [
        (0x48, 8, FrameEventKind::Sound, sound_refs),
        (0x50, 4, FrameEventKind::Effect, effect_refs),
    ] {
        for e in anim.block(block_off, stride).iter() {
            let ref_idx = e.i16(0x00);
            let frame = e.i16(0x02).max(0);
            let marker = (kind == FrameEventKind::Sound).then(|| e.sid(4)).filter(|s| !s.is_empty()).map(str::to_owned);
            let tag_path = usize::try_from(ref_idx)
                .ok()
                .and_then(|idx| refs.get(idx))
                .and_then(|opt| opt.clone());
            events.push(DecodedFrameEvent {
                kind,
                frame,
                time_sec: frame as f32 / safe_fps,
                reference_index: ref_idx,
                tag_path,
                marker,
            });
        }
    }
    events.sort_by_key(|e| e.frame);
    events
}

/// Decode a Halo 2 `jmad` tag into [`DecodedGraphSummary`] (skeleton nodes,
/// sound/effect references, frame events, codec telemetry, and pose clips).
pub fn decode_graph_summary(
    graph: &Tag<'_>,
    mode_nodes: &[GltfJoint],
    max_clips: usize,
) -> DecodedGraphSummary {
    let sound_references = event_paths(graph, 0x14);
    let effect_references = event_paths(graph, 0x1C);

    let nodes: Vec<DecodedJoint> = graph
        .root
        .block(0x0C, 0x20)
        .iter()
        .map(|n| DecodedJoint {
            name: n.sid(0x00).to_string(),
            next_sibling: n.i16(0x04),
            first_child: n.i16(0x06),
            parent: n.i16(0x08),
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        })
        .collect();
    let graph_names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
    let fallback_joints: Vec<GltfJoint> = if mode_nodes.is_empty() {
        nodes.iter().map(DecodedJoint::to_gltf_joint).collect()
    } else {
        mode_nodes.to_vec()
    };
    let graph_to_model = map_graph_nodes(&graph_names, &fallback_joints);
    let rest = rest_poses(&fallback_joints, nodes.len());

    let anims = graph.root.block(0x2C, 0x60);
    let mut order: Vec<(u8, usize)> = (0..anims.count)
        .filter_map(|i| {
            let a = anims.get(i)?;
            Some((clip_priority(a.sid(0x00)), i))
        })
        .collect();
    order.sort_by_key(|&(p, i)| (p, i));

    let mut codecs_seen = BTreeSet::new();
    let mut clips = Vec::new();
    let mut notes = Vec::new();

    for (_, i) in order {
        if clips.len() >= max_clips {
            break;
        }
        let Some(a) = anims.get(i) else { continue };
        let name = a.sid(0x00).to_string();
        let anim_type = a.u8(0x10) as i8;
        let frames = a.i16(0x14).max(1) as usize;
        let events = extract_events_with_refs(&a, &sound_references, &effect_references, DEFAULT_FPS);

        let size = a.u32(0x28) as usize;
        let Some(at) = graph.file.offset(a.u32(0x2C)) else {
            clips.push(DecodedClip {
                name,
                anim_type,
                frame_count: frames,
                fps: DEFAULT_FPS,
                codec: CodecKind::NoCompression,
                static_codec: None,
                frames: Vec::new(),
                events,
                decoded_poses: false,
            });
            continue;
        };
        let Some(end) = at.checked_add(size) else { continue };
        let Some(data) = graph.file.data.get(at..end) else { continue };

        let static_size = a.i16(0x36).max(0) as usize;
        let compressed = a.u32(0x3C) as usize;
        let uncompressed = a.u32(0x38) as usize;
        let static_flags_size = a.u8(0x30) as usize;
        let animated_flags_size = a.u8(0x31) as usize;
        let movement_data_size = a.i16(0x32).max(0) as usize;
        let pill_offset_data_size = a.i16(0x34).max(0) as usize;
        let node_count = match a.u8(0x13) as usize {
            n if n > 0 => n,
            _ if !graph_names.is_empty() => graph_names.len(),
            _ => fallback_joints.len(),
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

        let static_codec = if static_size > 0 {
            data.first().copied().map(|c| {
                codecs_seen.insert(c);
                crate::anim::classify_codec(c)
            })
        } else {
            None
        };
        let codec_id = if animated_size > 0 {
            data.get(static_size).copied()
        } else {
            None
        };
        if let Some(c) = codec_id {
            codecs_seen.insert(c);
        }
        let codec = codec_id
            .map(crate::anim::classify_codec)
            .unwrap_or(static_codec.unwrap_or(CodecKind::NoCompression));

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
        let (decoded_frames, decoded_poses) = match decode_member_poses(data, layout, &graph_to_model, &rest) {
            Ok(poses) => (
                poses
                    .into_iter()
                    .map(|fr| fr.into_iter().map(DecodedPose::from).collect())
                    .collect(),
                true,
            ),
            Err(e) => {
                notes.push(format!("{name}: {e}"));
                (Vec::new(), false)
            }
        };

        clips.push(DecodedClip {
            name,
            anim_type,
            frame_count: frames,
            fps: DEFAULT_FPS,
            codec,
            static_codec,
            frames: decoded_frames,
            events,
            decoded_poses,
        });
    }

    DecodedGraphSummary {
        tag_path: graph.name().to_string(),
        engine: "halo2_mcc".to_string(),
        node_count: nodes.len(),
        nodes,
        animation_count: anims.count,
        sound_references,
        effect_references,
        codecs_seen: codecs_seen.into_iter().collect(),
        missing_resource_pages: 0,
        clips,
        notes,
    }
}

/// The keys of a codec block whose one rotating node turns about one fixed
/// axis, at `frames` frames over `period` seconds. Codec 3 stores every
/// frame (rotation data at 0x20, the node's frame f at 0x20 + 8 f); the
/// keyframe codecs 4-7 their keys and the frame each falls on.
pub(crate) fn turn_from_codec(d: &[u8], frames: f32, period: f32) -> Result<Turn, String> {
    let u32_at = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    if d.len() < 4 {
        return Err("short codec header".into());
    }
    let codec = d[0];
    if !(2..=8).contains(&codec) {
        return Err(format!("codec {codec} (codecs 2-8 only)"));
    }
    let (rotating, sliding, scaling) = (d[1], d[2], d[3]);
    if rotating != 1 || sliding != 0 || scaling != 0 {
        return Err(format!("{rotating} turning, {sliding} sliding, {scaling} scaling node(s)"));
    }
    let quat = |at: usize| -> Option<[f32; 4]> {
        let c = |k: usize| d.get(at + 2 * k..at + 2 * k + 2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0);
        Some([c(0)?, c(1)?, c(2)?, c(3)?])
    };
    let quat_f32 = |at: usize| -> Option<[f32; 4]> {
        let c = |k: usize| {
            let v = d.get(at + 4 * k..at + 4 * k + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))?;
            v.is_finite().then_some(v)
        };
        Some([c(0)?, c(1)?, c(2)?, c(3)?])
    };
    let mut keys: Vec<(f32, [f32; 4])> = Vec::new();
    if codec == 2 || codec == 8 {
        for f in 0..frames as usize {
            keys.push((f as f32, quat_f32(0x20 + 16 * f).ok_or("frame past the block")?));
        }
    } else if codec == 3 {
        for f in 0..frames as usize {
            keys.push((f as f32, quat(0x20 + 8 * f).ok_or("frame past the block")?));
        }
    } else {
        let (keyframes, data) = (u32_at(0x14).ok_or("short")? as usize, u32_at(0x20).ok_or("short")? as usize);
        let info = u32_at(0x30).ok_or("short")?;
        let (count, first) = ((info & 0xFFF) as usize, (info >> 12) as usize);
        let wide = codec == 5 || codec == 7;
        for k in first..first + count {
            let frame = if wide {
                d.get(keyframes + 2 * k..keyframes + 2 * k + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as f32)
            } else {
                d.get(keyframes + k).map(|&b| b as f32)
            }
            .ok_or("keyframe index past the block")?;
            keys.push((frame, quat(data + 8 * k).ok_or("key past the block")?));
        }
    }
    if keys.len() < 2 {
        return Err("fewer than two keys".into());
    }
    // q and -q are the same turn (Halo writes the identity as w = -1): each
    // key with w >= 0, its vector part along the turn's axis.
    let unit: Vec<(f32, [f32; 4])> = keys
        .iter()
        .map(|&(f, q)| {
            let n = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            let s = if q[3] < 0.0 { -1.0 } else { 1.0 } / n;
            (f, q.map(|c| c * s))
        })
        .collect();
    // The axis: the first key that turns, pointing along its largest
    // component's positive direction (+Z for Ascension's antennas).
    let v = unit
        .iter()
        .map(|(_, q)| [q[0], q[1], q[2]])
        .find(|v| v.iter().map(|x| x * x).sum::<f32>() > 1e-4)
        .ok_or("the node does not turn")?;
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    let big = (0..3).max_by(|&a, &b| v[a].abs().total_cmp(&v[b].abs())).unwrap();
    let axis = v.map(|x| x / n * v[big].signum());
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (frame, q) in unit {
        let along = q[0] * axis[0] + q[1] * axis[1] + q[2] * axis[2];
        let off = (0..3).map(|c| (q[c] - along * axis[c]).powi(2)).sum::<f32>().sqrt();
        if !off.is_finite() || off > 0.02 {
            return Err("the node tilts as well as turning".into());
        }
        let mut angle = (2.0 * along.atan2(q[3])).to_degrees();
        // Continuous with the key before.
        if let Some(&(_, prev)) = out.last() {
            while angle - prev > 180.0 {
                angle -= 360.0;
            }
            while angle - prev < -180.0 {
                angle += 360.0;
            }
        }
        out.push((frame / (frames - 1.0).max(1.0) * period, angle));
    }
    Ok(Turn { period, axis, keys: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_byte_effects_and_marked_sounds_share_the_timeline() {
        let mut m = crate::h2::testmap::TestMap::new();
        let (id, root) = m.tag(b"jmad", "gear", 0x80);
        let (audio, _) = m.tag(b"snd!", "click", 8);
        let (effect, _) = m.tag(b"effe", "impact", 8);
        let s = m.block(root + 0x14, 1, 12);
        m.tagref(s, b"snd!", audio);
        let f = m.block(root + 0x1C, 1, 12);
        m.tagref(f, b"effe", effect);
        let anim = m.block(root + 0x2C, 1, 0x60);
        m.string_id(anim, "motion");
        m.put(anim + 0x14, &[35, 0]);
        let sounds = m.block(anim + 0x48, 1, 8);
        m.put(sounds, &[0, 0, 4, 0]);
        m.string_id(sounds + 4, "tip");
        let effects = m.block(anim + 0x50, 3, 4);
        m.put(effects, &[0, 0, 2, 0, 0, 0, 8, 0, 255, 255, 9, 0]);
        let cache = m.open();
        let g = cache.tag(&cache.map, id).unwrap();
        let a = g.root.block(0x2C, 0x60).get(0).unwrap();
        let events = extract_animation_events(&g, &a, DEFAULT_FPS);
        assert_eq!(events.iter().map(|e| e.frame).collect::<Vec<_>>(), [2, 4, 8, 9]);
        assert_eq!(events[0].kind, FrameEventKind::Effect);
        assert_eq!(events[0].time_sec, 2.0 / DEFAULT_FPS);
        assert_eq!(events[0].tag_path.as_deref(), Some("impact"));
        assert_eq!(events[1].tag_path.as_deref(), Some("click"));
        assert_eq!(events[1].marker.as_deref(), Some("tip"));
        assert_eq!(events[2].tag_path, events[0].tag_path);
        assert!(events[3].tag_path.is_none());
        assert!(events.iter().filter(|e| e.kind == FrameEventKind::Effect).all(|e| e.marker.is_none()));
        let summary = decode_graph_summary(&g, &[], 1);
        assert_eq!(summary.clips[0].events, events);
    }

    /// A codec 6 block with one node's keys at frames 0, 3 and 20 of 21:
    /// 0, +20 and 0 degrees about +Z over 40 s.
    #[test]
    fn a_turn_reads_its_keys_and_times() {
        let mut d = vec![0u8; 0x48];
        d[0] = 6;
        d[1] = 1;
        let key = |deg: f32| {
            let h = (deg.to_radians() / 2.0) as f32;
            [0.0f32, 0.0, h.sin(), h.cos()]
        };
        // Offsets: keyframe indices at 0x40, keys at 0x48.
        d[0x14..0x18].copy_from_slice(&0x40u32.to_le_bytes());
        d[0x20..0x24].copy_from_slice(&0x48u32.to_le_bytes());
        d[0x30..0x34].copy_from_slice(&3u32.to_le_bytes());
        d[0x40] = 0;
        d[0x41] = 3;
        d[0x42] = 20;
        for (n, deg) in [0.0, 20.0, 0.0].into_iter().enumerate() {
            // The first as Halo writes the identity, (0, 0, 0, -1).
            let sign = if n == 0 { -1.0 } else { 1.0 };
            for c in key(deg).map(|c| c * sign) {
                d.extend_from_slice(&((c * 32767.0).round() as i16).to_le_bytes());
            }
        }
        let t = turn_from_codec(&d, 21.0, 40.0).unwrap();
        assert_eq!(t.keys.len(), 3);
        assert!(t.keys[0].1.abs() < 0.01, "{:?}", t.keys);
        assert!((t.keys[1].0 - 6.0).abs() < 1e-4 && (t.keys[1].1 - 20.0).abs() < 0.01, "{:?}", t.keys);
        assert!((t.keys[2].0 - 40.0).abs() < 1e-4);
        assert_eq!(t.axis, [0.0, 0.0, 1.0]);
        d[2] = 1;
        assert!(turn_from_codec(&d, 21.0, 40.0).is_err(), "a sliding node is refused");
    }

    /// Zanzibar's big wheel (codec 3, five frames over 30 s): (0, 0, 0, -1),
    /// then 90 degrees a frame about +Y as the tag stores them, written
    /// about -Y with w < 0. One full turn about +Y.
    #[test]
    fn a_codec_3_wheel_turns_about_its_axis() {
        let mut d = vec![0u8; 0x20];
        d[0] = 3;
        d[1] = 1;
        for q in [[0, 0, 0, -32767], [0, -23169, 0, -23169], [0, -32767, 0, 0], [0, -23169, 0, 23169], [0, 0, 0, 32767]] {
            for c in q {
                d.extend_from_slice(&(c as i16).to_le_bytes());
            }
        }
        let t = turn_from_codec(&d, 5.0, 30.0).unwrap();
        assert_eq!(t.axis, [0.0, 1.0, 0.0]);
        let angles: Vec<f32> = t.keys.iter().map(|k| k.1).collect();
        assert!(angles.windows(2).all(|w| (w[1] - w[0] - 90.0).abs() < 0.1), "{angles:?}");
        assert!((t.keys[4].0 - 30.0).abs() < 1e-4);
    }
}
