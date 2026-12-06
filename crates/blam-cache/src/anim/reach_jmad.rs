//! Halo: Reach MCC `jmad` (`model_animation_graph`) decoder.
//!
//! Layout verified on live MCC `20_sword_slayer.map`:
//! - `+0x48`: `skeleton_nodes` block (stride `0x2C`): `name` (`string_id` @ `+0x00`),
//!   `next_sibling` (`i16` @ `+0x04`), `first_child` (`i16` @ `+0x06`),
//!   `parent` (`i16` @ `+0x08`).
//! - `+0x54`: `sound_references` block (stride `0x14`: `TagRef` @ `+0x00`).
//! - `+0x60`: `effect_references` block (stride `0x14`: `TagRef` @ `+0x00`).
//! - `+0x94`: `animations` block (stride `0x3C`): `name` (`string_id` @ `+0x00`),
//!   `shared_animation_data` block (`@ +0x30`):
//!   - `+0x00`: `node_count: u8`, `+0x02`: `frame_count: i16`,
//!     `+0x04`: `animation_type: u8` (`1` base -> `0`, `2` overlay -> `1`),
//!     `+0x20`: `resource_group_index: i16`, `+0x22`: `resource_group_member: i16`,
//!     `+0x44`: `sound_events` (stride `8`), `+0x50`: `effect_events` (stride `8`),
//!     `+0x5C`: `dialogue_events` (stride `8`).
//! - `model_animation_tag_resource` (`zone` resource owned by `jmad`):
//!   - Root: `u32 member_count @ +0x00`, fixup pointer to member records `@ +0x04`.
//!   - Member record (`0x64` bytes): `frame_count: i16 @ +0x08`, `node_count: u8 @ +0x0A`,
//!     `17 × u32` segment sizes `@ +0x0C..+0x50`, `tag_data @ +0x50`.

use std::collections::{BTreeMap, BTreeSet};

use crate::anim::{
    clip_priority, decode_segmented_member, map_graph_nodes, rest_poses, CodecKind, DecodedClip,
    DecodedFrameEvent, DecodedGraphSummary, DecodedJoint, DecodedMemberOutput, FrameEventKind,
    SegmentedMemberLayout, DEFAULT_FPS,
};
use crate::h2::door::NodePose;
use crate::h2::render::GltfJoint;
use crate::reach::cache::{i16_at, u32_at};
use crate::reach::{Cache, CacheFile, Group};
use crate::Error;

const STRIDE_NODE: usize = 0x2C;
const STRIDE_REF: usize = 0x14;
const STRIDE_ANIM: usize = 0x3C;
const STRIDE_EVENT: usize = 8;
const STRIDE_MEMBER: usize = 0x64;

fn map_reach_anim_type(raw: u8) -> i8 {
    match raw {
        1 => 0,
        2 => 1,
        other => other as i8,
    }
}

fn read_tag_refs(map: &CacheFile, block_off: usize) -> Vec<Option<String>> {
    let (count, ptr) = map.block(block_off, STRIDE_REF);
    (0..count)
        .map(|i| {
            map.tagref(ptr + i * STRIDE_REF)
                .and_then(|(_, d)| map.entry(d))
                .map(|e| e.name.clone())
        })
        .collect()
}

fn read_events(
    map: &CacheFile,
    block_off: usize,
    kind: FrameEventKind,
    refs: &[Option<String>],
) -> Vec<DecodedFrameEvent> {
    let (count, ptr) = map.block(block_off, STRIDE_EVENT);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let eo = ptr + i * STRIDE_EVENT;
        let ref_idx = i16_at(&map.data, eo).unwrap_or(-1);
        let frame = i16_at(&map.data, eo + 2).unwrap_or(0).max(0);
        let marker_id = u32_at(&map.data, eo + 4).unwrap_or(0);
        let marker_str = map.string(marker_id);
        let marker = (!marker_str.is_empty()).then(|| marker_str.to_string());
        let tag_path = usize::try_from(ref_idx)
            .ok()
            .and_then(|idx| refs.get(idx))
            .and_then(|opt| opt.clone());
        out.push(DecodedFrameEvent {
            kind,
            frame,
            time_sec: frame as f32 / DEFAULT_FPS,
            reference_index: ref_idx,
            tag_path,
            marker,
        });
    }
    out
}

/// Decode a synthetic or extracted Reach `0x64`-byte member header + payload.
pub fn decode_reach_member_slice(
    member_header: &[u8],
    payload: &[u8],
    anim_type: i8,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<DecodedMemberOutput, Error> {
    if member_header.len() < 0x50 {
        return Err(Error::Format(format!(
            "Reach animation member header too short ({} bytes < 0x50)",
            member_header.len()
        )));
    }
    let frame_count = i16_at(member_header, 0x08).unwrap_or(1).max(0) as usize;
    let node_count = member_header[0x0A] as usize;
    let mut seg_sizes = [0usize; 7];
    for (k, slot) in seg_sizes.iter_mut().enumerate() {
        *slot = u32_at(member_header, 0x0C + k * 4).unwrap_or(0) as usize;
    }
    let layout = SegmentedMemberLayout {
        anim_type,
        frame_count,
        node_count,
        seg_sizes,
    };
    Ok(decode_segmented_member(payload, layout, graph_to_model, rest))
}

/// Decode a Halo: Reach MCC `jmad` tag (`nodes`, sound/effect/dialogue events,
/// and resource-paged animation clips up to `max_clips`).
pub fn decode_graph(
    cache: &mut Cache,
    jmad_datum: u32,
    model_nodes: &[GltfJoint],
    max_clips: usize,
) -> Result<DecodedGraphSummary, Error> {
    let entry = cache
        .map
        .entry(jmad_datum)
        .cloned()
        .ok_or_else(|| Error::Format(format!("Reach jmad datum {jmad_datum:#010x} not found")))?;
    if entry.group != Group::new(b"jmad") {
        return Err(Error::Format(format!(
            "tag {} is {}, expected jmad",
            entry.name,
            entry.group.name()
        )));
    }
    let root_off = entry
        .offset
        .ok_or_else(|| Error::Format(format!("Reach jmad {} has no tag body", entry.name)))?;

    let sound_references = read_tag_refs(&cache.map, root_off + 0x54);
    let effect_references = read_tag_refs(&cache.map, root_off + 0x60);

    let (nc, np) = cache.map.block(root_off + 0x48, STRIDE_NODE);
    let mut nodes = Vec::with_capacity(nc);
    for i in 0..nc {
        let no = np + i * STRIDE_NODE;
        let name = u32_at(&cache.map.data, no)
            .map(|id| cache.map.string(id).to_string())
            .unwrap_or_default();
        nodes.push(DecodedJoint {
            name: if name.is_empty() {
                format!("node_{i}")
            } else {
                name
            },
            next_sibling: i16_at(&cache.map.data, no + 4).unwrap_or(-1),
            first_child: i16_at(&cache.map.data, no + 6).unwrap_or(-1),
            parent: i16_at(&cache.map.data, no + 8).unwrap_or(-1),
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        });
    }

    let graph_names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
    let fallback_joints: Vec<GltfJoint> = if model_nodes.is_empty() {
        nodes.iter().map(DecodedJoint::to_gltf_joint).collect()
    } else {
        model_nodes.to_vec()
    };
    let graph_to_model = map_graph_nodes(&graph_names, &fallback_joints);
    let rest = rest_poses(&fallback_joints, nodes.len());

    struct AnimMeta {
        name: String,
        anim_type: i8,
        frame_count: usize,
        node_count: usize,
        rg_idx: i16,
        member_idx: i16,
        events: Vec<DecodedFrameEvent>,
    }

    let (ac, ap) = cache.map.block(root_off + 0x94, STRIDE_ANIM);
    let mut anim_metas = Vec::with_capacity(ac);
    for i in 0..ac {
        let ao = ap + i * STRIDE_ANIM;
        let name = u32_at(&cache.map.data, ao)
            .map(|id| cache.map.string(id).to_string())
            .unwrap_or_default();
        let (sc, sp) = cache.map.block(ao + 0x30, 4);
        if sc == 0 {
            continue;
        }
        let node_count = cache.map.data.get(sp).copied().unwrap_or(0) as usize;
        let frame_count = i16_at(&cache.map.data, sp + 0x02).unwrap_or(0).max(0) as usize;
        let raw_type = cache.map.data.get(sp + 0x04).copied().unwrap_or(1);
        let anim_type = map_reach_anim_type(raw_type);
        let rg_idx = i16_at(&cache.map.data, sp + 0x20).unwrap_or(-1);
        let member_idx = i16_at(&cache.map.data, sp + 0x22).unwrap_or(-1);
        let mut events = read_events(&cache.map, sp + 0x44, FrameEventKind::Sound, &sound_references);
        events.extend(read_events(
            &cache.map,
            sp + 0x50,
            FrameEventKind::Effect,
            &effect_references,
        ));
        events.extend(read_events(
            &cache.map,
            sp + 0x5C,
            FrameEventKind::Dialogue,
            &[],
        ));
        events.sort_by_key(|e| e.frame);
        anim_metas.push(AnimMeta {
            name,
            anim_type,
            frame_count,
            node_count,
            rg_idx,
            member_idx,
            events,
        });
    }

    let mut order: Vec<(u8, usize)> = anim_metas
        .iter()
        .enumerate()
        .map(|(i, a)| (clip_priority(&a.name), i))
        .collect();
    order.sort_by_key(|&(p, i)| (p, i));

    let owned_res: Vec<usize> = {
        let all = cache.map.resources_of(jmad_datum);
        let typed: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&ri| {
                cache
                    .map
                    .resources
                    .get(ri)
                    .and_then(|r| r.kind)
                    .and_then(|k| cache.map.resource_types.get(k))
                    .is_some_and(|t| t == "model_animation_tag_resource")
            })
            .collect();
        if typed.is_empty() {
            all.to_vec()
        } else {
            typed
        }
    };

    let mut loaded_resources: BTreeMap<usize, Result<crate::reach::ResourceView, String>> =
        BTreeMap::new();
    let mut missing_resource_pages = 0usize;
    let mut codecs_seen = BTreeSet::new();
    let mut clips = Vec::new();
    let mut notes = Vec::new();

    for (_, idx) in order {
        if clips.len() >= max_clips {
            break;
        }
        let meta = &anim_metas[idx];
        let mut out_clip = DecodedClip {
            name: meta.name.clone(),
            anim_type: meta.anim_type,
            frame_count: meta.frame_count,
            fps: DEFAULT_FPS,
            codec: CodecKind::NoCompression,
            static_codec: None,
            frames: Vec::new(),
            events: meta.events.clone(),
            decoded_poses: false,
        };

        let rg_opt = usize::try_from(meta.rg_idx)
            .ok()
            .and_then(|g| owned_res.get(g).copied());
        let mi_opt = usize::try_from(meta.member_idx).ok();

        if let (Some(ri), Some(mi)) = (rg_opt, mi_opt) {
            let view_res = loaded_resources.entry(ri).or_insert_with(|| {
                cache.resource(ri).map_err(|e| e.to_string())
            });
            match view_res {
                Ok(view) => {
                    if let Some(root) = view.root() {
                        let cnt = root.u32(0) as usize;
                        if mi < cnt {
                            if let Some(arr) = root.pointer(4) {
                                let m = arr.at(mi * STRIDE_MEMBER);
                                let mut seg_sizes = [0usize; 7];
                                for (k, slot) in seg_sizes.iter_mut().enumerate() {
                                    *slot = m.u32(0x0C + k * 4) as usize;
                                }
                                let frame_count = (m.i16(0x08).max(0) as usize).max(meta.frame_count);
                                let node_count = match m.u8(0x0A) as usize {
                                    n if n > 0 => n,
                                    _ if meta.node_count > 0 => meta.node_count,
                                    _ => nodes.len(),
                                };
                                let payload = m.data(0x50);
                                let layout = SegmentedMemberLayout {
                                    anim_type: meta.anim_type,
                                    frame_count,
                                    node_count,
                                    seg_sizes,
                                };
                                let dec = decode_segmented_member(
                                    payload,
                                    layout,
                                    &graph_to_model,
                                    &rest,
                                );
                                for c in dec.raw_codecs {
                                    codecs_seen.insert(c);
                                }
                                out_clip.codec = dec.codec;
                                out_clip.static_codec = dec.static_codec;
                                out_clip.frames = dec.frames;
                                out_clip.decoded_poses = dec.decoded_poses;
                                if let Some(n) = dec.note {
                                    notes.push(format!("{}: {n}", meta.name));
                                }
                            }
                        } else {
                            notes.push(format!(
                                "{}: member {mi} out of range (resource {ri} has {cnt})",
                                meta.name
                            ));
                        }
                    }
                }
                Err(err) => {
                    missing_resource_pages += 1;
                    notes.push(format!(
                        "{}: resource {ri} unavailable ({err}); retaining clip metadata",
                        meta.name
                    ));
                }
            }
        }

        clips.push(out_clip);
    }

    Ok(DecodedGraphSummary {
        tag_path: entry.name,
        engine: "reach".to_string(),
        node_count: nodes.len(),
        nodes,
        animation_count: anim_metas.len(),
        sound_references,
        effect_references,
        codecs_seen: codecs_seen.into_iter().collect(),
        missing_resource_pages,
        clips,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_synthetic_reach_member_codec3_and_handles_wang() {
        // Synthetic Reach member header (0x64 bytes) with 1 frame, 1 node, codec 3 (0x28 bytes) + flags (12 bytes)
        let mut hdr = vec![0u8; STRIDE_MEMBER];
        hdr[0x08..0x0A].copy_from_slice(&2i16.to_le_bytes()); // 2 frames
        hdr[0x0A] = 1; // 1 node
        hdr[0x10..0x14].copy_from_slice(&0x30u32.to_le_bytes()); // seg[1] = 0x30 (header 0x20 + 2*8 rot)
        hdr[0x18..0x1C].copy_from_slice(&12u32.to_le_bytes()); // seg[3] = 12 bytes flags

        let mut payload = vec![0u8; 0x30 + 12];
        payload[0] = 3; // codec 3
        payload[1] = 1; // 1 rotating node
        payload[0x14..0x18].copy_from_slice(&8u32.to_le_bytes()); // rot stride = 8 bytes
        // frame 0 identity quat, frame 1 90deg Z
        for (i, c) in [0i16, 0, 0, 32767].iter().enumerate() {
            payload[0x20 + i * 2..0x20 + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q90 = [0i16, 0, (s * 32767.0).round() as i16, (s * 32767.0).round() as i16];
        for (i, c) in q90.iter().enumerate() {
            payload[0x28 + i * 2..0x28 + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        payload[0x30..0x34].copy_from_slice(&1u32.to_le_bytes()); // rot bit 0

        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0])];
        let out = decode_reach_member_slice(&hdr, &payload, 0, &[Some(0)], &rest).unwrap();
        assert_eq!(out.codec, CodecKind::Quantized8Byte);
        assert!(out.decoded_poses);
        assert_eq!(out.frames.len(), 2);
        assert!((out.frames[1][0].r[2] - s).abs() < 1e-3);

        // WANG curve codec (9) should parse cleanly without panicking.
        let mut wang_hdr = vec![0u8; STRIDE_MEMBER];
        wang_hdr[0x08..0x0A].copy_from_slice(&10i16.to_le_bytes());
        wang_hdr[0x0A] = 1;
        wang_hdr[0x10..0x14].copy_from_slice(&0x24u32.to_le_bytes());
        let mut wang_payload = vec![0u8; 0x24];
        wang_payload[0] = 9;
        wang_payload[1] = 1;
        wang_payload[0x1C..0x20].copy_from_slice(b"WANG");
        let wang_out = decode_reach_member_slice(&wang_hdr, &wang_payload, 0, &[Some(0)], &rest).unwrap();
        assert_eq!(wang_out.codec, CodecKind::WangCurve);
        assert!(!wang_out.decoded_poses);
    }
}
