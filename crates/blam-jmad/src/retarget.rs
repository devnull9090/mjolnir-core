//! Automated `blam-jmad` retargeting bridge (Wave 3 Track C, G4.3).
//!
//! Translates staged skeleton/animation exports (such as decoded `blam-cache::anim`
//! or glTF-staged clips) into a [`Spec`] targeting a donor [`Graph`], resolves
//! it against the donor, rewrites the tag bytes, and verifies round-trip parsing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::clip::Pose;
use crate::codec::{Quat, Vec3};
use crate::graph::Graph;
use crate::spec::{Spec, SpecAnimation, SpecNode, SpecTrack, Values};
use crate::Error;

fn default_true() -> bool {
    true
}

/// One joint from a staged skeleton export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagedJoint {
    pub name: String,
    pub parent: Option<String>,
    #[serde(default)]
    pub translation: Option<[f32; 3]>,
    #[serde(default)]
    pub rotation: Option<[f32; 4]>,
    #[serde(default)]
    pub scale: Option<f32>,
}

/// One staged frame event (sound, effect, dialogue, footstep).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagedFrameEvent {
    pub kind: String,
    pub frame: i16,
    #[serde(default)]
    pub marker: Option<String>,
    #[serde(default)]
    pub tag_path: Option<String>,
}

/// Per-node channels in a staged clip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StagedTrack {
    #[serde(default)]
    pub rotation: Option<Vec<[f32; 4]>>,
    #[serde(default)]
    pub translation: Option<Vec<[f32; 3]>>,
    #[serde(default)]
    pub scale: Option<Vec<f32>>,
}

/// One staged animation clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagedClip {
    pub name: String,
    pub frames: usize,
    #[serde(default)]
    pub nodes: BTreeMap<String, StagedTrack>,
    #[serde(default)]
    pub frame_events: Vec<StagedFrameEvent>,
}

/// Complete staged skeleton + clip payload accepted by the retargeter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StagedAnimationInput {
    #[serde(default)]
    pub source_game: Option<String>,
    pub skeleton: Vec<StagedJoint>,
    pub clips: Vec<StagedClip>,
}

/// Controls how source joints and clips map onto a donor graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetargetOptions {
    #[serde(default)]
    pub rename_map: BTreeMap<String, String>,
    #[serde(default)]
    pub clip_map: BTreeMap<String, String>,
    #[serde(default)]
    pub reencode_all: bool,
    #[serde(default = "default_true")]
    pub keep_unmatched_donor_nodes: bool,
    #[serde(default)]
    pub add_missing_source_nodes: bool,
}

impl Default for RetargetOptions {
    fn default() -> Self {
        Self {
            rename_map: BTreeMap::new(),
            clip_map: BTreeMap::new(),
            reencode_all: false,
            keep_unmatched_donor_nodes: true,
            add_missing_source_nodes: false,
        }
    }
}

/// Summary of node and clip mappings produced by a retarget pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetargetReport {
    pub matched_nodes: BTreeMap<String, String>,
    pub added_nodes: Vec<String>,
    pub unmatched_source_nodes: Vec<String>,
    pub retargeted_clips: Vec<String>,
    pub skipped_source_clips: Vec<String>,
    pub roundtrip_verified: bool,
}

/// Strip engine prefixes (`frame `, `b_`, `bip01_`/`bip01 `) and normalize
/// separators/case without applying cross-name aliases.
fn normalize_raw_name(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    let mut prev_sep = false;
    for ch in name.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if matches!(lower, ' ' | '-' | ':' | '.' | '_') {
            if !prev_sep && !s.is_empty() {
                s.push('_');
                prev_sep = true;
            }
        } else {
            s.push(lower);
            prev_sep = false;
        }
    }
    while s.ends_with('_') {
        s.pop();
    }
    loop {
        if let Some(rest) = s.strip_prefix("frame_") {
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix("bip01_") {
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix("b_") {
            s = rest.to_string();
        } else {
            break;
        }
    }
    s
}

/// Canonicalize a bone/node name across Halo games and DCC rigs.
///
/// Strips `frame `, `b_`, and `bip01_`/`bip01 ` prefixes, normalizes to lowercase
/// underscores, and maps common vehicle/weapon/biped aliases (`hull`/`chassis`,
/// `lf_tire`/`wheel_front_left`, `rf_tire`/`wheel_front_right`,
/// `lb_tire`/`wheel_back_left`, `rb_tire`/`wheel_back_right`, `turret`/`gun`,
/// `pelvis`/`root`).
pub fn canonicalize_node_name(name: &str) -> String {
    let norm = normalize_raw_name(name);
    match norm.as_str() {
        "hull" => "chassis".to_string(),
        "lf_tire" | "fl_tire" | "lf_wheel" | "fl_wheel" | "front_left_tire"
        | "front_left_wheel" | "wheel_fl" => "wheel_front_left".to_string(),
        "rf_tire" | "fr_tire" | "rf_wheel" | "fr_wheel" | "front_right_tire"
        | "front_right_wheel" | "wheel_fr" => "wheel_front_right".to_string(),
        "lb_tire" | "bl_tire" | "rl_tire" | "lb_wheel" | "bl_wheel" | "rl_wheel"
        | "back_left_tire" | "back_left_wheel" | "rear_left_tire" | "rear_left_wheel"
        | "wheel_bl" | "wheel_rl" => "wheel_back_left".to_string(),
        "rb_tire" | "br_tire" | "rr_tire" | "rb_wheel" | "br_wheel" | "rr_wheel"
        | "back_right_tire" | "back_right_wheel" | "rear_right_tire" | "rear_right_wheel"
        | "wheel_br" | "wheel_rr" => "wheel_back_right".to_string(),
        "turret" => "gun".to_string(),
        "pelvis" | "bip01" | "root_m" => "root".to_string(),
        _ => norm,
    }
}

fn sanitize_quat(q: Quat) -> Quat {
    if !q.iter().all(|c| c.is_finite()) {
        return Pose::IDENTITY.rotation;
    }
    let norm_sq = q.iter().map(|c| c * c).sum::<f32>();
    if !norm_sq.is_finite() || norm_sq <= 1e-12 {
        return Pose::IDENTITY.rotation;
    }
    let inv = norm_sq.sqrt().recip();
    q.map(|c| c * inv)
}

fn sanitize_vec3(v: Vec3) -> Vec3 {
    v.map(|c| if c.is_finite() { c } else { 0.0 })
}

fn sanitize_scale(s: f32) -> f32 {
    if s.is_finite() && s > 0.0 {
        s
    } else {
        1.0
    }
}

fn quat_close(a: Quat, b: Quat) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (x - y).abs() <= 1e-5)
}

fn vec3_close(a: Vec3, b: Vec3) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (x - y).abs() <= 1e-5)
}

fn collapse_channel<T: Copy>(
    mut samples: Vec<T>,
    frames: usize,
    is_close: impl Fn(T, T) -> bool,
) -> Option<Values<T>> {
    if samples.is_empty() {
        return None;
    }
    if samples.len() == 1 {
        return Some(Values::One(samples[0]));
    }
    if samples.len() < frames {
        let last = *samples.last().unwrap();
        samples.resize(frames, last);
    } else if samples.len() > frames {
        samples.truncate(frames);
    }
    let first = samples[0];
    if samples.iter().all(|&x| is_close(x, first)) {
        Some(Values::One(first))
    } else {
        Some(Values::Each(samples))
    }
}

fn normalize_clip_token(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_sep = false;
    for ch in name.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if matches!(lower, ' ' | '-' | '_') {
            if !prev_sep && !out.is_empty() {
                out.push('_');
                prev_sep = true;
            }
        } else {
            out.push(lower);
            prev_sep = false;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

fn clip_leaf(name: &str) -> String {
    let norm = normalize_clip_token(name);
    if let Some((_, leaf)) = norm.rsplit_once(':') {
        return leaf.to_string();
    }
    for prefix in ["any_", "stand_", "combat_", "crouch_"] {
        if let Some(rest) = norm.strip_prefix(prefix) {
            return rest.to_string();
        }
    }
    norm
}

fn match_donor_nodes(
    donor: &Graph,
    skeleton: &[StagedJoint],
    rename_map: &BTreeMap<String, String>,
) -> Vec<Option<usize>> {
    let mut assignments = vec![None; skeleton.len()];
    let mut claimed = vec![false; donor.nodes.len()];

    // Tier 1: explicit rename_map.
    for (si, joint) in skeleton.iter().enumerate() {
        if let Some(target_name) = rename_map.get(&joint.name) {
            if let Some(di) = donor
                .nodes
                .iter()
                .position(|n| n.name == *target_name)
                .filter(|&di| !claimed[di])
            {
                assignments[si] = Some(di);
                claimed[di] = true;
            }
        }
    }

    // Tier 2: exact name (case-sensitive, then case-insensitive).
    for (si, joint) in skeleton.iter().enumerate() {
        if assignments[si].is_some() {
            continue;
        }
        let found = donor
            .nodes
            .iter()
            .enumerate()
            .find(|(di, n)| !claimed[*di] && n.name == joint.name)
            .or_else(|| {
                donor
                    .nodes
                    .iter()
                    .enumerate()
                    .find(|(di, n)| !claimed[*di] && n.name.eq_ignore_ascii_case(&joint.name))
            })
            .map(|(di, _)| di);
        if let Some(di) = found {
            assignments[si] = Some(di);
            claimed[di] = true;
        }
    }

    // Tier 3: prefix-stripped normalized name (without alias substitution).
    for (si, joint) in skeleton.iter().enumerate() {
        if assignments[si].is_some() {
            continue;
        }
        let src_norm = normalize_raw_name(&joint.name);
        if src_norm.is_empty() {
            continue;
        }
        if let Some((di, _)) = donor
            .nodes
            .iter()
            .enumerate()
            .find(|(di, n)| !claimed[*di] && normalize_raw_name(&n.name) == src_norm)
        {
            assignments[si] = Some(di);
            claimed[di] = true;
        }
    }

    // Tier 4: canonical alias match.
    for (si, joint) in skeleton.iter().enumerate() {
        if assignments[si].is_some() {
            continue;
        }
        let src_canon = canonicalize_node_name(&joint.name);
        if src_canon.is_empty() {
            continue;
        }
        if let Some((di, _)) = donor
            .nodes
            .iter()
            .enumerate()
            .find(|(di, n)| !claimed[*di] && canonicalize_node_name(&n.name) == src_canon)
        {
            assignments[si] = Some(di);
            claimed[di] = true;
        }
    }

    assignments
}

fn match_donor_clips(
    donor: &Graph,
    clips: &[StagedClip],
    clip_map: &BTreeMap<String, String>,
) -> Vec<Option<usize>> {
    let mut assignments = vec![None; clips.len()];
    let mut claimed = vec![false; donor.animations.len()];

    // Pass 1: explicit clip_map -> exact match (case-sensitive then insensitive).
    for (ci, clip) in clips.iter().enumerate() {
        if let Some(target_name) = clip_map.get(&clip.name) {
            if let Some(di) = donor
                .animations
                .iter()
                .enumerate()
                .find(|(di, a)| !claimed[*di] && a.data.is_some() && a.name == *target_name)
                .map(|(di, _)| di)
            {
                assignments[ci] = Some(di);
                claimed[di] = true;
                continue;
            }
        }
        let exact = donor
            .animations
            .iter()
            .enumerate()
            .find(|(di, a)| !claimed[*di] && a.data.is_some() && a.name == clip.name)
            .or_else(|| {
                donor.animations.iter().enumerate().find(|(di, a)| {
                    !claimed[*di] && a.data.is_some() && a.name.eq_ignore_ascii_case(&clip.name)
                })
            })
            .map(|(di, _)| di);
        if let Some(di) = exact {
            assignments[ci] = Some(di);
            claimed[di] = true;
        }
    }

    // Pass 2: canonical suffix match (`stand:idle`, `any:idle`, etc.).
    for (ci, clip) in clips.iter().enumerate() {
        if assignments[ci].is_some() {
            continue;
        }
        let src_norm = normalize_clip_token(&clip.name);
        let src_leaf = clip_leaf(&clip.name);
        if src_leaf.is_empty() {
            continue;
        }
        let mut best: Option<(u8, usize, usize)> = None;
        for (di, anim) in donor.animations.iter().enumerate() {
            if claimed[di] || anim.data.is_none() {
                continue;
            }
            let dst_norm = normalize_clip_token(&anim.name);
            let dst_leaf = clip_leaf(&anim.name);
            let rank = if dst_norm == src_norm {
                Some(0u8)
            } else if dst_norm == format!("any:{src_leaf}") {
                Some(1u8)
            } else if dst_norm == format!("stand:{src_leaf}") {
                Some(2u8)
            } else if dst_norm.ends_with(&format!(":{src_leaf}")) || dst_leaf == src_leaf {
                Some(3u8)
            } else {
                None
            };
            if let Some(r) = rank {
                let key = (r, anim.name.len(), di);
                if best.is_none_or(|b| key < b) {
                    best = Some(key);
                }
            }
        }
        if let Some((_, _, di)) = best {
            assignments[ci] = Some(di);
            claimed[di] = true;
        }
    }

    assignments
}

/// Build a [`Spec`] and [`RetargetReport`] mapping `input` onto `donor`.
pub fn build_retarget_spec(
    donor: &Graph,
    input: &StagedAnimationInput,
    opts: &RetargetOptions,
) -> Result<(Spec, RetargetReport), Error> {
    if donor.nodes.is_empty() {
        return Err(Error::Format("donor graph has no skeleton nodes".into()));
    }

    let node_matches = match_donor_nodes(donor, &input.skeleton, &opts.rename_map);
    let mut report = RetargetReport::default();
    let mut matched_donor_indices = BTreeSet::new();
    let mut source_to_target: BTreeMap<String, String> = BTreeMap::new();
    let mut joint_index_by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for (si, joint) in input.skeleton.iter().enumerate() {
        joint_index_by_name.entry(&joint.name).or_insert(si);
        if let Some(di) = node_matches[si] {
            let donor_name = donor.nodes[di].name.clone();
            matched_donor_indices.insert(di);
            report
                .matched_nodes
                .insert(joint.name.clone(), donor_name.clone());
            source_to_target.insert(joint.name.clone(), donor_name);
        }
    }

    let keep: Vec<String> = if opts.keep_unmatched_donor_nodes {
        donor.nodes.iter().map(|n| n.name.clone()).collect()
    } else {
        donor
            .nodes
            .iter()
            .enumerate()
            .filter(|(di, _)| matched_donor_indices.contains(di))
            .map(|(_, n)| n.name.clone())
            .collect()
    };
    let mut target_names: BTreeSet<String> = keep.iter().cloned().collect();

    let mut spec_nodes = Vec::new();
    if opts.add_missing_source_nodes {
        // Reserve target names for all added joints first so forward/unordered parent refs resolve.
        let mut will_add = BTreeSet::new();
        for (si, joint) in input.skeleton.iter().enumerate() {
            if node_matches[si].is_none() && !target_names.contains(&joint.name) {
                will_add.insert(joint.name.clone());
                target_names.insert(joint.name.clone());
            }
        }
        for (si, joint) in input.skeleton.iter().enumerate() {
            if node_matches[si].is_some() {
                continue;
            }
            if !will_add.contains(&joint.name) {
                report.unmatched_source_nodes.push(joint.name.clone());
                continue;
            }
            let mut parent_name = None;
            let mut cur = joint.parent.as_deref();
            let mut visited = BTreeSet::new();
            while let Some(p) = cur {
                if !visited.insert(p) {
                    break;
                }
                if let Some(mapped) = source_to_target.get(p) {
                    parent_name = Some(mapped.clone());
                    break;
                }
                if will_add.contains(p) {
                    parent_name = Some(p.to_string());
                    break;
                }
                cur = joint_index_by_name
                    .get(p)
                    .and_then(|&idx| input.skeleton[idx].parent.as_deref());
            }
            spec_nodes.push(SpecNode {
                name: joint.name.clone(),
                parent: parent_name,
                from: None,
                rotation: joint.rotation.map(sanitize_quat),
                translation: joint.translation.map(sanitize_vec3),
                scale: joint.scale.map(sanitize_scale),
            });
            source_to_target.insert(joint.name.clone(), joint.name.clone());
            report.added_nodes.push(joint.name.clone());
        }
    } else {
        for (si, joint) in input.skeleton.iter().enumerate() {
            if node_matches[si].is_none() {
                report.unmatched_source_nodes.push(joint.name.clone());
            }
        }
    }

    if keep.is_empty() && spec_nodes.is_empty() {
        return Err(Error::Unsupported(
            "no source nodes matched donor and no nodes were added".into(),
        ));
    }

    let clip_matches = match_donor_clips(donor, &input.clips, &opts.clip_map);
    let mut animations = Vec::new();
    for (ci, clip) in input.clips.iter().enumerate() {
        let Some(di) = clip_matches[ci] else {
            report.skipped_source_clips.push(clip.name.clone());
            continue;
        };
        let inferred_frames = if clip.frames > 0 {
            clip.frames
        } else {
            clip.nodes
                .values()
                .map(|t| {
                    t.rotation
                        .as_ref()
                        .map_or(0, Vec::len)
                        .max(t.translation.as_ref().map_or(0, Vec::len))
                        .max(t.scale.as_ref().map_or(0, Vec::len))
                })
                .max()
                .unwrap_or(0)
        };
        if inferred_frames == 0 || inferred_frames > i16::MAX as usize {
            report.skipped_source_clips.push(clip.name.clone());
            continue;
        }
        let donor_anim_name = donor.animations[di].name.clone();
        let mut nodes_map: BTreeMap<String, SpecTrack> = BTreeMap::new();
        for (src_name, track) in &clip.nodes {
            let target_name = if let Some(mapped) = source_to_target.get(src_name) {
                mapped.clone()
            } else if let Some(explicit) = opts.rename_map.get(src_name) {
                if target_names.contains(explicit) {
                    explicit.clone()
                } else {
                    continue;
                }
            } else if target_names.contains(src_name) {
                src_name.clone()
            } else {
                let canon = canonicalize_node_name(src_name);
                match donor
                    .nodes
                    .iter()
                    .find(|n| canonicalize_node_name(&n.name) == canon && target_names.contains(&n.name))
                {
                    Some(n) => n.name.clone(),
                    None => continue,
                }
            };
            if !target_names.contains(&target_name) {
                continue;
            }

            let rotation = track.rotation.as_ref().and_then(|v| {
                let clean: Vec<Quat> = v.iter().copied().map(sanitize_quat).collect();
                collapse_channel(clean, inferred_frames, quat_close)
            });
            let translation = track.translation.as_ref().and_then(|v| {
                let clean: Vec<Vec3> = v.iter().copied().map(sanitize_vec3).collect();
                collapse_channel(clean, inferred_frames, vec3_close)
            });
            let scale = track.scale.as_ref().and_then(|v| {
                let clean: Vec<f32> = v.iter().copied().map(sanitize_scale).collect();
                collapse_channel(clean, inferred_frames, |a, b| (a - b).abs() <= 1e-5)
            });

            if rotation.is_some() || translation.is_some() || scale.is_some() {
                nodes_map.insert(
                    target_name,
                    SpecTrack {
                        rotation,
                        translation,
                        scale,
                    },
                );
            }
        }
        animations.push(SpecAnimation {
            name: donor_anim_name.clone(),
            frames: inferred_frames,
            nodes: nodes_map,
        });
        report.retargeted_clips.push(donor_anim_name);
    }

    let spec = Spec {
        keep,
        nodes: spec_nodes,
        animations,
        reencode: opts.reencode_all,
    };
    Ok((spec, report))
}

/// Retarget staged animation data into a donor `model_animation_graph` payload
/// and verify that the rewritten bytes parse cleanly with [`Graph::read`].
pub fn retarget_into_graph(
    donor_bytes: &[u8],
    input: &StagedAnimationInput,
    opts: &RetargetOptions,
) -> Result<(Vec<u8>, RetargetReport), Error> {
    let donor = Graph::read(donor_bytes)?;
    let (spec, mut report) = build_retarget_spec(&donor, input, opts)?;
    let plan = spec.resolve(&donor)?;
    let out = crate::rewrite(donor_bytes, &plan)?;
    let verified = Graph::read(&out)?;
    if verified.nodes.len() != plan.nodes.len() {
        return Err(Error::Format(format!(
            "roundtrip node count mismatch: expected {}, got {}",
            plan.nodes.len(),
            verified.nodes.len()
        )));
    }
    report.roundtrip_verified = true;
    Ok((out, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_strips_prefixes_and_maps_aliases() {
        assert_eq!(canonicalize_node_name("frame hull"), "chassis");
        assert_eq!(canonicalize_node_name("B_Chassis"), "chassis");
        assert_eq!(canonicalize_node_name("frame lf_tire"), "wheel_front_left");
        assert_eq!(canonicalize_node_name("rf_tire"), "wheel_front_right");
        assert_eq!(canonicalize_node_name("lb_tire"), "wheel_back_left");
        assert_eq!(canonicalize_node_name("rb_tire"), "wheel_back_right");
        assert_eq!(canonicalize_node_name("Bip01 Pelvis"), "root");
        assert_eq!(canonicalize_node_name("bip01_l_thigh"), "l_thigh");
        assert_eq!(canonicalize_node_name("frame turret"), "gun");
    }

    #[test]
    fn sanitize_guards_nan_and_zero_quaternions() {
        assert_eq!(sanitize_quat([0.0, 0.0, 0.0, 0.0]), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            sanitize_quat([f32::NAN, 0.0, 0.0, 1.0]),
            [0.0, 0.0, 0.0, 1.0]
        );
        let q = sanitize_quat([0.0, 0.0, 3.0, 4.0]);
        assert!((q[2] - 0.6).abs() < 1e-6 && (q[3] - 0.8).abs() < 1e-6);
        assert_eq!(sanitize_vec3([1.0, f32::INFINITY, -2.0]), [1.0, 0.0, -2.0]);
        assert_eq!(sanitize_scale(f32::NAN), 1.0);
        assert_eq!(sanitize_scale(-0.5), 1.0);
    }

    #[test]
    fn default_options_match_serde_defaults() {
        let from_json: RetargetOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(from_json, RetargetOptions::default());
        assert!(from_json.keep_unmatched_donor_nodes);
    }
}
