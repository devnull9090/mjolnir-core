//! Shared animation graph, keyframe codec, and frame-event decoders across
//! Halo 1 MCC (`antr`), Halo 2 MCC (`jmad`), Halo 3 MCC (`jmad`), Halo: Reach
//! MCC (`jmad`), and Gen 4 (`halo4` / `groundhog` `jmad`).

use serde::{Deserialize, Serialize};

use crate::h2::door::NodePose;
use crate::h2::render::{GltfClip, GltfJoint};
use crate::ir::AnimationNodeMapIr;

pub mod h1_antr;
pub mod h4_jmad;
pub mod reach_jmad;

/// Default Halo engine animation playback rate (frames per second).
pub const DEFAULT_FPS: f32 = 30.0;

/// One skeleton node decoded from an `antr` or `jmad` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedJoint {
    pub name: String,
    pub parent: i16,
    pub next_sibling: i16,
    pub first_child: i16,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

impl DecodedJoint {
    /// Convert to the glTF joint descriptor used by `h2::render::Gltf::write_skinned`.
    pub fn to_gltf_joint(&self) -> GltfJoint {
        GltfJoint {
            name: self.name.clone(),
            parent: self.parent,
            t: self.translation,
            r: self.rotation,
        }
    }
}

/// One node's local transform at a single decoded frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DecodedPose {
    pub t: [f32; 3],
    pub r: [f32; 4],
    pub s: f32,
}

impl DecodedPose {
    pub const IDENTITY: Self = Self {
        t: [0.0, 0.0, 0.0],
        r: [0.0, 0.0, 0.0, 1.0],
        s: 1.0,
    };
}

impl From<NodePose> for DecodedPose {
    fn from(p: NodePose) -> Self {
        Self {
            t: p.t,
            r: p.r,
            s: p.s,
        }
    }
}

impl From<DecodedPose> for NodePose {
    fn from(p: DecodedPose) -> Self {
        Self {
            t: p.t,
            r: p.r,
            s: p.s,
        }
    }
}

/// Kind of animation frame event emitted at a keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameEventKind {
    Sound,
    Effect,
    Dialogue,
    LeftFoot,
    RightFoot,
}

/// One sound, effect, dialogue, or footstep frame event attached to an animation clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedFrameEvent {
    pub kind: FrameEventKind,
    pub frame: i16,
    pub time_sec: f32,
    pub reference_index: i16,
    pub tag_path: Option<String>,
    pub marker: Option<String>,
}

/// Keyframe storage codec used by a clip or codec block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodecKind {
    NoCompression,
    UncompressedStatic,
    UncompressedAnimated,
    Quantized8Byte,
    ByteKeyframe,
    WordKeyframe,
    BlendScreen,
    WangCurve,
    RangCurve,
    H1Uncompressed,
    H1Compressed,
    Unknown(u8),
}

impl CodecKind {
    /// Numeric Blam codec ID when represented by a `jmad` byte ID.
    pub fn raw_id(self) -> Option<u8> {
        match self {
            Self::NoCompression => Some(0),
            Self::UncompressedStatic => Some(1),
            Self::UncompressedAnimated => Some(2),
            Self::Quantized8Byte => Some(3),
            Self::ByteKeyframe => Some(4),
            Self::WordKeyframe => Some(5),
            Self::BlendScreen => Some(8),
            Self::WangCurve => Some(9),
            Self::RangCurve => Some(10),
            Self::Unknown(id) => Some(id),
            Self::H1Uncompressed | Self::H1Compressed => None,
        }
    }
}

/// Map a raw `jmad` codec byte (`0..=10`) into [`CodecKind`].
pub fn classify_codec(id: u8) -> CodecKind {
    match id {
        0 => CodecKind::NoCompression,
        1 => CodecKind::UncompressedStatic,
        2 => CodecKind::UncompressedAnimated,
        3 => CodecKind::Quantized8Byte,
        4 | 6 => CodecKind::ByteKeyframe,
        5 | 7 => CodecKind::WordKeyframe,
        8 => CodecKind::BlendScreen,
        9 => CodecKind::WangCurve,
        10 => CodecKind::RangCurve,
        other => CodecKind::Unknown(other),
    }
}

/// Parsed `jmad` codec header (`0..=10`), including `WANG` / `RANG` curve tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecHeader {
    pub codec: u8,
    pub rot_nodes: u8,
    pub trans_nodes: u8,
    pub scale_nodes: u8,
    pub magic: Option<[u8; 4]>,
}

/// Parse a `jmad` codec block header without panicking on short buffers.
pub fn parse_codec_header(data: &[u8]) -> Option<CodecHeader> {
    let codec = *data.first()?;
    if codec == 0 {
        return Some(CodecHeader {
            codec,
            rot_nodes: 0,
            trans_nodes: 0,
            scale_nodes: 0,
            magic: None,
        });
    }
    if data.len() < 4 {
        return None;
    }
    let magic = match data.get(0x1C..0x20) {
        Some(b"WANG") => Some(*b"WANG"),
        Some(b"RANG") => Some(*b"RANG"),
        _ => None,
    };
    Some(CodecHeader {
        codec,
        rot_nodes: data[1],
        trans_nodes: data[2],
        scale_nodes: data[3],
        magic,
    })
}

/// One decoded animation clip (`antr` or `jmad`), with pose frames (when
/// decoded) and frame events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedClip {
    pub name: String,
    pub anim_type: i8,
    pub frame_count: usize,
    pub fps: f32,
    pub codec: CodecKind,
    pub static_codec: Option<CodecKind>,
    pub frames: Vec<Vec<DecodedPose>>,
    pub events: Vec<DecodedFrameEvent>,
    pub decoded_poses: bool,
}

impl DecodedClip {
    /// Convert decoded pose frames into a [`GltfClip`] when pose tracks exist.
    #[allow(dead_code)]
    pub(crate) fn to_gltf_clip(&self) -> Option<GltfClip> {
        if !self.decoded_poses || self.frames.is_empty() {
            return None;
        }
        Some(GltfClip {
            name: self.name.clone(),
            fps: if self.fps.is_finite() && self.fps > 0.0 {
                self.fps
            } else {
                DEFAULT_FPS
            },
            frames: self
                .frames
                .iter()
                .map(|f| f.iter().copied().map(NodePose::from).collect())
                .collect(),
        })
    }
}

/// Decoded animation graph summary reusable across all six MCC engines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedGraphSummary {
    pub tag_path: String,
    pub engine: String,
    pub node_count: usize,
    pub nodes: Vec<DecodedJoint>,
    pub animation_count: usize,
    pub sound_references: Vec<Option<String>>,
    pub effect_references: Vec<Option<String>>,
    pub codecs_seen: Vec<u8>,
    pub missing_resource_pages: usize,
    pub clips: Vec<DecodedClip>,
    pub notes: Vec<String>,
}

impl DecodedGraphSummary {
    /// Total frame events across all decoded clips.
    pub fn frame_event_count(&self) -> usize {
        self.clips.iter().map(|c| c.events.len()).sum()
    }

    /// Export decoded clips that hold pose tracks as glTF 2.0 animation clips.
    #[allow(dead_code)]
    pub(crate) fn gltf_clips(&self) -> Vec<GltfClip> {
        self.clips
            .iter()
            .filter_map(DecodedClip::to_gltf_clip)
            .collect()
    }

    /// Serialize this decoded animation graph summary for `manifest.json` / `placement.json`
    /// with explicit skinning mode indicators (`has_rigid_node_skin`, `has_per_mesh_node_map`).
    pub fn to_manifest_json_with_skin(
        &self,
        has_rigid_node_skin: bool,
        has_per_mesh_node_map: bool,
    ) -> serde_json::Value {
        serde_json::json!({
            "tag_path": self.tag_path,
            "engine": self.engine,
            "node_count": self.node_count,
            "animation_count": self.animation_count,
            "frame_event_count": self.frame_event_count(),
            "codecs": self.codecs_seen,
            "has_rigid_node_skin": has_rigid_node_skin,
            "has_per_mesh_node_map": has_per_mesh_node_map,
            "clips": self.clips.iter().map(|c| serde_json::json!({
                "name": c.name,
                "anim_type": c.anim_type,
                "frame_count": c.frame_count,
                "fps": c.fps,
                "decoded_poses": c.decoded_poses,
                "events": c.events,
            })).collect::<Vec<_>>(),
        })
    }

    /// Serialize this decoded animation graph summary for `manifest.json` / `placement.json`.
    pub fn to_manifest_json(&self) -> serde_json::Value {
        self.to_manifest_json_with_skin(false, false)
    }
}

/// Map graph skeleton node names to render-model joint indices.
pub fn map_graph_nodes(graph_names: &[String], model_nodes: &[GltfJoint]) -> Vec<Option<usize>> {
    if !graph_names.is_empty() {
        graph_names
            .iter()
            .map(|g| model_nodes.iter().position(|n| n.name == *g))
            .collect()
    } else {
        (0..model_nodes.len()).map(Some).collect()
    }
}

/// Prioritize animations for bounded glTF export (`device:*` first, then `idle`,
/// `move`/`stand`, and remaining clips).
pub fn clip_priority(name: &str) -> u8 {
    if name == "device:position" {
        0
    } else if name.starts_with("device:") {
        1
    } else if name.contains("idle") {
        2
    } else if name.contains("move") || name.contains("stand") {
        3
    } else {
        4
    }
}

/// Project a [`DecodedGraphSummary`] into the frozen Wave 0 [`AnimationNodeMapIr`].
pub fn summarize_to_node_map_ir(
    asset: &str,
    graph: &DecodedGraphSummary,
    has_rigid_node_skin: bool,
    has_per_mesh_node_map: bool,
) -> AnimationNodeMapIr {
    AnimationNodeMapIr {
        asset: asset.to_string(),
        codec_count: graph.codecs_seen.len(),
        frame_event_count: graph.frame_event_count(),
        has_rigid_node_skin,
        has_per_mesh_node_map,
    }
}

/// Build default rest poses from `model_nodes`, or identity poses for `fallback_len`
/// when no model nodes are provided.
pub(crate) fn rest_poses(model_nodes: &[GltfJoint], fallback_len: usize) -> Vec<NodePose> {
    if model_nodes.is_empty() {
        vec![NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]); fallback_len]
    } else {
        model_nodes
            .iter()
            .map(|n| NodePose::new(n.t, n.r))
            .collect()
    }
}

/// First 7 segment sizes (`seg[0..=6]`) of a Reach or Gen 4 `jmad` resource member.
#[derive(Debug, Clone, Copy)]
pub struct SegmentedMemberLayout {
    /// Canonical Blam anim type (`0` = base, `1` = overlay, `2` = replacement).
    pub anim_type: i8,
    pub frame_count: usize,
    pub node_count: usize,
    pub seg_sizes: [usize; 7],
}

/// Decoded pose + codec telemetry from a segmented Reach/Gen 4 `jmad` member.
#[derive(Debug, Clone)]
pub struct DecodedMemberOutput {
    pub codec: CodecKind,
    pub static_codec: Option<CodecKind>,
    pub raw_codecs: Vec<u8>,
    pub frames: Vec<Vec<DecodedPose>>,
    pub decoded_poses: bool,
    pub note: Option<String>,
}

/// Decode a Reach or Gen 4 `jmad` segmented member payload (`seg[0]` static,
/// `seg[1]` primary animated, `seg[2]` static flags, `seg[3]` animated flags,
/// `seg[4]` movement, `seg[5]` pill/extra, `seg[6]` optional uncompressed codec 2).
///
/// Decodes codecs `0..=8` via `h2::door::decode_member_poses`, falls back to
/// `seg[6]` when `seg[1]` is curve-compressed (`9`/`10`), and gracefully returns
/// static/empty metadata for `WANG` (9) / `RANG` (10) without panicking.
pub fn decode_segmented_member(
    data: &[u8],
    layout: SegmentedMemberLayout,
    graph_to_model: &[Option<usize>],
    rest: &[NodePose],
) -> DecodedMemberOutput {
    let s = layout.seg_sizes;
    let off1 = s[0];
    let off2 = off1.saturating_add(s[1]);
    let off3 = off2.saturating_add(s[2]);
    let off4 = off3.saturating_add(s[3]);
    let off5 = off4.saturating_add(s[4]);
    let off6 = off5.saturating_add(s[5]);
    let off7 = off6.saturating_add(s[6]);

    let mut raw_codecs = Vec::new();
    let static_codec = if s[0] > 0 {
        data.get(..off1.min(data.len()))
            .and_then(|sl| sl.first().copied())
            .map(|c| {
                raw_codecs.push(c);
                classify_codec(c)
            })
    } else {
        None
    };

    let primary_codec_id = if s[1] > 0 {
        data.get(off1..off2.min(data.len()))
            .and_then(|sl| sl.first().copied())
    } else {
        None
    };
    if let Some(c) = primary_codec_id {
        if !raw_codecs.contains(&c) {
            raw_codecs.push(c);
        }
    }
    let primary_codec = primary_codec_id
        .map(classify_codec)
        .unwrap_or(static_codec.unwrap_or(CodecKind::NoCompression));

    if layout.frame_count == 0 || layout.node_count == 0 || data.is_empty() {
        return DecodedMemberOutput {
            codec: primary_codec,
            static_codec,
            raw_codecs,
            frames: Vec::new(),
            decoded_poses: false,
            note: None,
        };
    }

    // Case A: primary animated codec is in `0..=8` (or static-only when s[1] == 0).
    let primary_decodable = primary_codec_id.is_none_or(|c| c <= 8);
    if primary_decodable && off4 <= data.len() {
        let member_layout = crate::h2::door::MemberLayout {
            anim_type: layout.anim_type,
            frames: layout.frame_count.max(1),
            node_count: layout.node_count,
            static_flags_size: s[2],
            animated_flags_size: s[3],
            movement_data_size: 0,
            pill_offset_data_size: 0,
            static_data_size: s[0],
            animated_data_size: s[1],
        };
        match crate::h2::door::decode_member_poses(
            &data[..off4],
            member_layout,
            graph_to_model,
            rest,
        ) {
            Ok(poses) => {
                return DecodedMemberOutput {
                    codec: primary_codec,
                    static_codec,
                    raw_codecs,
                    frames: poses
                        .into_iter()
                        .map(|fr| fr.into_iter().map(DecodedPose::from).collect())
                        .collect(),
                    decoded_poses: true,
                    note: None,
                };
            }
            Err(e) => {
                return DecodedMemberOutput {
                    codec: primary_codec,
                    static_codec,
                    raw_codecs,
                    frames: Vec::new(),
                    decoded_poses: false,
                    note: Some(e),
                };
            }
        }
    }

    // Case B: curve codec (9 WANG / 10 RANG) with uncompressed codec-2 segment 6 present.
    if s[6] > 0 && off7 <= data.len() && off4 <= data.len() {
        let mut stitched = Vec::with_capacity(s[0] + s[6] + s[2] + s[3]);
        stitched.extend_from_slice(&data[..off1.min(data.len())]);
        stitched.extend_from_slice(&data[off6..off7]);
        stitched.extend_from_slice(&data[off2..off4]);
        let seg6_codec = data.get(off6).copied().map(classify_codec);
        let member_layout = crate::h2::door::MemberLayout {
            anim_type: layout.anim_type,
            frames: layout.frame_count.max(1),
            node_count: layout.node_count,
            static_flags_size: s[2],
            animated_flags_size: s[3],
            movement_data_size: 0,
            pill_offset_data_size: 0,
            static_data_size: s[0],
            animated_data_size: s[6],
        };
        if let Ok(poses) =
            crate::h2::door::decode_member_poses(&stitched, member_layout, graph_to_model, rest)
        {
            return DecodedMemberOutput {
                codec: seg6_codec.unwrap_or(primary_codec),
                static_codec,
                raw_codecs,
                frames: poses
                    .into_iter()
                    .map(|fr| fr.into_iter().map(DecodedPose::from).collect())
                    .collect(),
                decoded_poses: true,
                note: None,
            };
        }
    }

    // Case C: curve-only codec 9 (WANG) or 10 (RANG) without segment 6 — still decode
    // static segment 0 when present and inspect header cleanly.
    let mut static_decoded = false;
    let mut frames = Vec::new();
    if s[0] > 0 && off3 <= data.len() {
        let mut static_only = Vec::with_capacity(s[0] + s[2]);
        static_only.extend_from_slice(&data[..off1]);
        static_only.extend_from_slice(&data[off2..off3]);
        let member_layout = crate::h2::door::MemberLayout {
            anim_type: layout.anim_type,
            frames: 1,
            node_count: layout.node_count,
            static_flags_size: s[2],
            animated_flags_size: 0,
            movement_data_size: 0,
            pill_offset_data_size: 0,
            static_data_size: s[0],
            animated_data_size: 0,
        };
        if let Ok(poses) =
            crate::h2::door::decode_member_poses(&static_only, member_layout, graph_to_model, rest)
        {
            frames = poses
                .into_iter()
                .map(|fr| fr.into_iter().map(DecodedPose::from).collect())
                .collect();
            static_decoded = true;
        }
    }
    let header_note = data
        .get(off1..off2.min(data.len()))
        .and_then(parse_codec_header)
        .map(|h| {
            format!(
                "curve codec {} ({:?}, {}r/{}t/{}s tracks)",
                h.codec,
                h.magic.as_ref().map(|m| std::str::from_utf8(m).unwrap_or("?")),
                h.rot_nodes,
                h.trans_nodes,
                h.scale_nodes
            )
        });
    DecodedMemberOutput {
        codec: primary_codec,
        static_codec,
        raw_codecs,
        frames,
        decoded_poses: static_decoded,
        note: header_note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_codec_header_handles_wang_rang_and_short_buffers() {
        assert!(parse_codec_header(&[]).is_none());
        assert!(parse_codec_header(&[3, 1]).is_none());

        let h0 = parse_codec_header(&[0]).unwrap();
        assert_eq!(h0.codec, 0);
        assert_eq!(h0.magic, None);

        let mut wang = vec![0u8; 0x24];
        wang[0] = 9;
        wang[1] = 6;
        wang[0x1C..0x20].copy_from_slice(b"WANG");
        let hw = parse_codec_header(&wang).unwrap();
        assert_eq!(hw.codec, 9);
        assert_eq!(hw.rot_nodes, 6);
        assert_eq!(hw.magic, Some(*b"WANG"));
        assert_eq!(classify_codec(9), CodecKind::WangCurve);

        let mut rang = vec![0u8; 0x20];
        rang[0] = 10;
        rang[1] = 3;
        rang[2] = 1;
        rang[0x1C..0x20].copy_from_slice(b"RANG");
        let hr = parse_codec_header(&rang).unwrap();
        assert_eq!(hr.codec, 10);
        assert_eq!(hr.rot_nodes, 3);
        assert_eq!(hr.trans_nodes, 1);
        assert_eq!(hr.magic, Some(*b"RANG"));
        assert_eq!(classify_codec(10), CodecKind::RangCurve);

        let summary = DecodedGraphSummary {
            tag_path: "unit".into(),
            engine: "reach".into(),
            node_count: 1,
            nodes: Vec::new(),
            animation_count: 1,
            sound_references: Vec::new(),
            effect_references: Vec::new(),
            codecs_seen: vec![3],
            missing_resource_pages: 0,
            clips: vec![DecodedClip {
                name: "any:idle".into(),
                anim_type: 0,
                frame_count: 1,
                fps: DEFAULT_FPS,
                codec: CodecKind::Quantized8Byte,
                static_codec: None,
                frames: vec![vec![DecodedPose::IDENTITY]],
                events: Vec::new(),
                decoded_poses: true,
            }],
            notes: Vec::new(),
        };
        let gltf = summary.gltf_clips();
        assert_eq!(gltf.len(), 1);
        assert_eq!(gltf[0].name, "any:idle");
    }
}
