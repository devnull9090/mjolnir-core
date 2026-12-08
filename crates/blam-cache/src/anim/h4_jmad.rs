//! Gen 4 (`Halo 4 MCC` and `H2A MP / groundhog`) `jmad` (`model_animation_graph`) decoder.
//!
//! Layout verified on live MCC `z11_valhalla.map` (Halo 4) and `ca_lockout.map` (H2A MP):
//! - `+0x60`: `skeleton_nodes` block (stride `0x2C`): `name` (`string_id` @ `+0x00`),
//!   `next_sibling` (`i16` @ `+0x04`), `first_child` (`i16` @ `+0x06`),
//!   `parent` (`i16` @ `+0x08`).
//! - `+0x6C`: `sound_references` block (stride `0x28`: `TagRef` @ `+0x00`).
//! - `+0x78`: `effect_references` block (stride `0x28`: `TagRef` @ `+0x00`).
//! - `+0x9C`: `animations` block (stride `0x40`): `name` (`string_id` @ `+0x00`),
//!   `shared_animation_data` block (`@ +0x34`):
//!   - `+0x00`: `frame_count: i16`, `+0x02`: `node_count: u8`,
//!     `+0x03`: `animation_type: u8` (`1` base -> `0`, `2` overlay -> `1`),
//!     `+0x18`: `resource_group_index: i16`, `+0x1A`: `resource_group_member: i16`,
//!     `+0x40`: `sound_events` (stride `8`), `+0x4C`: `effect_events` (stride `12`).
//! - `model_animation_tag_resource` (`zone` resource owned by `jmad`):
//!   - Root (`ro`): `u32 member_count @ ro + 0x00`, fixup pointer to member records `@ ro + 0x04`.
//!   - Member record (`0x68` bytes): `frame_count: i16 @ +0x08`, `node_count: u8 @ +0x0A`,
//!     `18 × u32` segment sizes `@ +0x0C..+0x54`, `tag_data @ +0x54` (`fixup @ +0x60`).

use std::collections::BTreeSet;

use crate::anim::{
    clip_priority, decode_segmented_member, map_graph_nodes, rest_poses, CodecKind, DecodedClip,
    DecodedFrameEvent, DecodedGraphSummary, DecodedJoint, DecodedMemberOutput, FrameEventKind,
    SegmentedMemberLayout, DEFAULT_FPS,
};
use crate::detect::Game;
use crate::h2::door::NodePose;
use crate::h2::render::GltfJoint;
use crate::h4::cache::{i16_at, u32_at};
use crate::h4::{Area, Cache, CacheFile, Group, Location};
use crate::Error;

const STRIDE_NODE: usize = 0x2C;
const STRIDE_REF: usize = 0x28;
const STRIDE_ANIM: usize = 0x40;
const STRIDE_SOUND_EVENT: usize = 8;
const STRIDE_EFFECT_EVENT: usize = 12;
const STRIDE_MEMBER: usize = 0x68;

fn map_h4_anim_type(raw: u8) -> i8 {
    match raw {
        1 => 0,
        2 => 1,
        other => other as i8,
    }
}

fn read_tag_refs(map: &CacheFile, block_off: usize) -> Vec<Option<String>> {
    let Some((count, ptr)) = map.block_checked(block_off, STRIDE_REF) else {
        return Vec::new();
    };
    (0..count)
        .map(|i| {
            map.tagref(ptr + i * STRIDE_REF)
                .map(|(_, d)| map.tag_name(d))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .collect()
}

fn read_events(
    map: &CacheFile,
    block_off: usize,
    stride: usize,
    kind: FrameEventKind,
    refs: &[Option<String>],
) -> Vec<DecodedFrameEvent> {
    let Some((count, ptr)) = map.block_checked(block_off, stride) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let eo = ptr + i * stride;
        let ref_idx = i16_at(&map.data, eo).unwrap_or(-1);
        let frame = i16_at(&map.data, eo + 2).unwrap_or(0).max(0);
        let marker = u32_at(&map.data, eo + 4).and_then(|id| map.string_id(id));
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

/// Decode a synthetic or extracted Gen 4 `0x68`-byte member header + payload.
pub fn decode_h4_member_slice(
    member_header: &[u8],
    payload: &[u8],
    anim_type: i8,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> Result<DecodedMemberOutput, Error> {
    if member_header.len() < 0x54 {
        return Err(Error::Format(format!(
            "Gen 4 animation member header too short ({} bytes < 0x54)",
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

/// Decode a Halo 4 / H2A MP (`groundhog`) `jmad` tag (`nodes`, sound/effect
/// events, and 3-tier resource-paged animation clips up to `max_clips`).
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
        .ok_or_else(|| Error::Format(format!("Gen 4 jmad datum {jmad_datum:#010x} not found")))?;
    if entry.group != Group::new(b"jmad") {
        return Err(Error::Format(format!(
            "tag {} is {}, expected jmad",
            entry.name,
            entry.group.name()
        )));
    }
    let root_off = entry
        .offset
        .ok_or_else(|| Error::Format(format!("Gen 4 jmad {} has no tag body", entry.name)))?;

    let sound_references = read_tag_refs(&cache.map, root_off + 0x6C);
    let effect_references = read_tag_refs(&cache.map, root_off + 0x78);

    let mut nodes = Vec::new();
    if let Some((nc, np)) = cache.map.block_checked(root_off + 0x60, STRIDE_NODE) {
        nodes.reserve(nc);
        for i in 0..nc {
            let no = np + i * STRIDE_NODE;
            let name = u32_at(&cache.map.data, no)
                .and_then(|id| cache.map.string_id(id))
                .unwrap_or_else(|| format!("node_{i}"));
            nodes.push(DecodedJoint {
                name,
                next_sibling: i16_at(&cache.map.data, no + 4).unwrap_or(-1),
                first_child: i16_at(&cache.map.data, no + 6).unwrap_or(-1),
                parent: i16_at(&cache.map.data, no + 8).unwrap_or(-1),
                translation: [0.0, 0.0, 0.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
            });
        }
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

    let mut anim_metas = Vec::new();
    if let Some((ac, ap)) = cache.map.block_checked(root_off + 0x9C, STRIDE_ANIM) {
        anim_metas.reserve(ac);
        for i in 0..ac {
            let ao = ap + i * STRIDE_ANIM;
            let name = u32_at(&cache.map.data, ao)
                .and_then(|id| cache.map.string_id(id))
                .unwrap_or_default();
            let Some((sc, sp)) = cache.map.block_checked(ao + 0x34, 0x58) else {
                continue;
            };
            if sc == 0 {
                continue;
            }
            let frame_count = i16_at(&cache.map.data, sp).unwrap_or(0).max(0) as usize;
            let node_count = cache.map.data.get(sp + 0x02).copied().unwrap_or(0) as usize;
            let raw_type = cache.map.data.get(sp + 0x03).copied().unwrap_or(1);
            let anim_type = map_h4_anim_type(raw_type);
            let rg_idx = i16_at(&cache.map.data, sp + 0x18).unwrap_or(-1);
            let member_idx = i16_at(&cache.map.data, sp + 0x1A).unwrap_or(-1);

            let mut events = read_events(
                &cache.map,
                sp + 0x40,
                STRIDE_SOUND_EVENT,
                FrameEventKind::Sound,
                &sound_references,
            );
            events.extend(read_events(
                &cache.map,
                sp + 0x4C,
                STRIDE_EFFECT_EVENT,
                FrameEventKind::Effect,
                &effect_references,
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

    // Extract member descriptors from control data up front so we don't hold
    // an immutable borrow on `cache` while calling `cache.read_location`.
    struct MemberDesc {
        frame_count: usize,
        node_count: usize,
        seg_sizes: [usize; 7],
        data_ref: Option<(usize, Location)>,
    }

    let mut member_tables: Vec<Result<Vec<MemberDesc>, String>> = Vec::with_capacity(owned_res.len());
    for &ri in &owned_res {
        let parsed = (|| -> Result<Vec<MemberDesc>, String> {
            let meta = cache.resource_meta(ri).map_err(|e| e.to_string())?;
            let ro = meta
                .root_offset()
                .ok_or_else(|| format!("resource {ri} has no root"))?;
            let cnt = meta.u32(ro).unwrap_or(0) as usize;
            let arr = meta
                .fixup_at(ro + 4)
                .filter(|l| l.area == Area::Control)
                .ok_or_else(|| format!("resource {ri} missing control member array"))?;
            let max_elems = meta.control.len().saturating_sub(arr.offset) / STRIDE_MEMBER;
            let count = cnt.min(max_elems);
            let mut list = Vec::with_capacity(count);
            for mi in 0..count {
                let mo = arr.offset + mi * STRIDE_MEMBER;
                let frame_count = i16_at(meta.control, mo + 0x08).unwrap_or(0).max(0) as usize;
                let node_count = meta.control.get(mo + 0x0A).copied().unwrap_or(0) as usize;
                let mut seg_sizes = [0usize; 7];
                for (k, slot) in seg_sizes.iter_mut().enumerate() {
                    *slot = meta.u32(mo + 0x0C + k * 4).unwrap_or(0) as usize;
                }
                let data_ref = meta.data_ref(mo + 0x54);
                list.push(MemberDesc {
                    frame_count,
                    node_count,
                    seg_sizes,
                    data_ref,
                });
            }
            Ok(list)
        })();
        member_tables.push(parsed);
    }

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

        let rg_opt = usize::try_from(meta.rg_idx).ok();
        let mi_opt = usize::try_from(meta.member_idx).ok();

        if let (Some(g), Some(mi)) = (rg_opt, mi_opt) {
            if let (Some(&ri), Some(table_res)) = (owned_res.get(g), member_tables.get(g)) {
                match table_res {
                    Ok(members) => {
                        if let Some(m) = members.get(mi) {
                            if let Some((sz, loc)) = m.data_ref {
                                match cache.read_location(ri, loc, sz) {
                                    Ok(payload) => {
                                        let frame_count = m.frame_count.max(meta.frame_count);
                                        let node_count = if m.node_count > 0 {
                                            m.node_count
                                        } else if meta.node_count > 0 {
                                            meta.node_count
                                        } else {
                                            nodes.len()
                                        };
                                        let layout = SegmentedMemberLayout {
                                            anim_type: meta.anim_type,
                                            frame_count,
                                            node_count,
                                            seg_sizes: m.seg_sizes,
                                        };
                                        let dec = decode_segmented_member(
                                            &payload,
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
                                    Err(err) => {
                                        missing_resource_pages += 1;
                                        notes.push(format!(
                                            "{}: resource {ri} page unavailable ({err}); retaining clip metadata",
                                            meta.name
                                        ));
                                    }
                                }
                            }
                        } else {
                            notes.push(format!(
                                "{}: member {mi} out of range (resource {ri} has {})",
                                meta.name,
                                members.len()
                            ));
                        }
                    }
                    Err(err) => {
                        missing_resource_pages += 1;
                        notes.push(format!("{}: {err}", meta.name));
                    }
                }
            }
        }

        clips.push(out_clip);
    }

    let engine = match cache.map.game {
        Game::Halo2Anniversary => "groundhog",
        _ => "halo4",
    };

    Ok(DecodedGraphSummary {
        tag_path: entry.name,
        engine: engine.to_string(),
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
    fn decodes_synthetic_h4_member_codec3_and_handles_rang() {
        let mut hdr = vec![0u8; STRIDE_MEMBER];
        hdr[0x08..0x0A].copy_from_slice(&2i16.to_le_bytes());
        hdr[0x0A] = 1;
        hdr[0x10..0x14].copy_from_slice(&0x30u32.to_le_bytes()); // seg[1]
        hdr[0x18..0x1C].copy_from_slice(&12u32.to_le_bytes()); // seg[3]

        let mut payload = vec![0u8; 0x30 + 12];
        payload[0] = 3;
        payload[1] = 1;
        payload[0x14..0x18].copy_from_slice(&8u32.to_le_bytes());
        for (i, c) in [0i16, 0, 0, 32767].iter().enumerate() {
            payload[0x20 + i * 2..0x20 + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q90 = [0i16, 0, (s * 32767.0).round() as i16, (s * 32767.0).round() as i16];
        for (i, c) in q90.iter().enumerate() {
            payload[0x28 + i * 2..0x28 + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        payload[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());

        let rest = vec![NodePose::new([0.0; 3], [0.0, 0.0, 0.0, 1.0])];
        let out = decode_h4_member_slice(&hdr, &payload, 0, &[Some(0)], &rest).unwrap();
        assert_eq!(out.codec, CodecKind::Quantized8Byte);
        assert!(out.decoded_poses);
        assert_eq!(out.frames.len(), 2);

        // RANG curve codec (10) parses cleanly without panicking.
        let mut rang_hdr = vec![0u8; STRIDE_MEMBER];
        rang_hdr[0x08..0x0A].copy_from_slice(&30i16.to_le_bytes());
        rang_hdr[0x0A] = 2;
        rang_hdr[0x10..0x14].copy_from_slice(&0x20u32.to_le_bytes());
        let mut rang_payload = vec![0u8; 0x20];
        rang_payload[0] = 10;
        rang_payload[0x1C..0x20].copy_from_slice(b"RANG");
        let rang_out = decode_h4_member_slice(&rang_hdr, &rang_payload, 0, &[Some(0)], &rest).unwrap();
        assert_eq!(rang_out.codec, CodecKind::RangCurve);
        assert!(!rang_out.decoded_poses);
    }
}
