//! Halo: Reach MCC `mach`, `ctrl`, and `device_groups` extraction (`G3.2`).
//!
//! Extracts scenario `device_groups`, placed `mach`/`ctrl` instances, machine
//! and control tag tuning parameters, and decodes `device:position` animation
//! clips via [`crate::anim::reach_jmad`] into `h2_device` / `h2_motion` /
//! `h2_door`-compatible JSON and typed structs.
//!
//! Verified on live MCC `20_sword_slayer.map`:
//! - `scnr + 0x174`: `device_groups` (stride `0x2C`: `name[32] @ 0x00`,
//!   `initial: f32 @ 0x20`, `flags: u16 @ 0x24`).
//! - `scnr + 0x180`: `machines` (stride `0xE4`, palette `+0x18C` stride `0x20`);
//!   `scnr + 0x1B0`: `controls` (stride `0xDC`, palette `+0x1BC` stride `0x20`).
//! - Placement offsets: `palette_index: i16 @ +0x00`, `pos: [f32; 3] @ +0x08`,
//!   `rot: [f32; 3] @ +0x14`, `scale: f32 @ +0x20`, `power_group: i16 @ +0x70`,
//!   `position_group: i16 @ +0x72`, `device_flags: u32 @ +0x74`, `own_flags: u32 @ +0x78`.
//! - `mach`/`ctrl` tag: `hlmt @ +0x64`, `power_transition @ +0x16C`,
//!   `power_accel @ +0x170`, `position_transition @ +0x174`, `position_accel @ +0x178`,
//!   `depower_transition @ +0x17C`, `depower_accel @ +0x180`,
//!   `mach` `activation_radius: f32 @ +0x1FC`, `door_open_time: f32 @ +0x204`,
//!   `type: u16 @ +0x210`, `flags: u16 @ +0x212`, `ctrl` `snd! @ +0x20C`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim::{reach_jmad, DecodedClip, DecodedGraphSummary, DEFAULT_FPS};
use crate::reach::cache::{i16_at, u16_at, u32_at, CacheFile};
use crate::reach::{geometry, Cache, Group};
use crate::Error;

fn read_cstr(data: &[u8], off: usize, max: usize) -> String {
    let end = off.saturating_add(max).min(data.len());
    let slice = data.get(off..end).unwrap_or(&[]);
    let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..nul]).into_owned()
}

const STRIDE_DEVICE_GROUP: usize = 0x2C;
const STRIDE_PALETTE: usize = 0x20;
const STRIDE_MACHINE_PLACEMENT: usize = 0xE4;
const STRIDE_CONTROL_PLACEMENT: usize = 0xDC;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

/// One scenario `device_groups` entry (`power` / `position` driver).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceGroup {
    pub index: usize,
    pub name: String,
    pub initial_value: f32,
    pub flags: u16,
}

impl DeviceGroup {
    /// Emit JSON matching `h3_device_groups` entries.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "initial": self.initial_value,
            "flags": self.flags,
        })
    }
}

/// Tag-level tuning extracted from a Reach `mach` or `ctrl` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceTagSpec {
    pub tag_path: String,
    pub group: String,
    pub power_transition_time: f32,
    pub power_acceleration_time: f32,
    pub position_transition_time: f32,
    pub position_acceleration_time: f32,
    pub depower_transition_time: f32,
    pub depower_acceleration_time: f32,
    pub machine_type: u16,
    pub machine_flags: u16,
    pub activation_radius: f32,
    pub door_open_time: f32,
    pub control_type: u16,
    pub control_flags: u16,
    pub press_sound: Option<String>,
    pub jmad_datum: Option<u32>,
    pub mode_datum: Option<u32>,
}

/// Placed machine (`mach`) or control (`ctrl`) instance in `scnr`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicePlacement {
    pub group: String,
    pub asset: String,
    pub object_datum: u32,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: f32,
    pub power_group: i16,
    pub position_group: i16,
    pub device_flags: u32,
    pub own_flags: u32,
}

impl DevicePlacement {
    /// Emit `h2_device` and `device_groups` JSON matching `h3/device.rs`.
    pub fn to_h2_device_json(&self, groups: &[DeviceGroup]) -> Value {
        let mut h2_device = json!({
            "power_group": self.power_group,
            "position_group": self.position_group,
            "device_flags": self.device_flags,
        });
        if self.group == "mach" {
            h2_device["machine_flags"] = json!(self.own_flags);
        } else {
            h2_device["control_flags"] = json!(self.own_flags);
        }
        let mut grp_map = serde_json::Map::new();
        if let Some(g) = usize::try_from(self.power_group).ok().and_then(|i| groups.get(i)) {
            grp_map.insert("power".into(), g.to_json());
        }
        if let Some(g) = usize::try_from(self.position_group).ok().and_then(|i| groups.get(i)) {
            grp_map.insert("position".into(), g.to_json());
        }
        let mut out = json!({
            "h2_device": h2_device,
        });
        if !grp_map.is_empty() {
            out["device_groups"] = Value::Object(grp_map);
        }
        out
    }
}

/// Decoded motion payload for a Reach `mach` tag (`Gear` or `Door`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DeviceMotion {
    Gear(Value),
    Door(Value),
    Static,
}

/// Extract all `device_groups` and `mach`/`ctrl` placements from Reach `scnr`.
pub fn devices(map: &CacheFile) -> (Vec<DevicePlacement>, Vec<DeviceGroup>) {
    let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return (Vec::new(), Vec::new());
    };

    let (gc, gp) = map.block(scnr.saturating_add(0x174), STRIDE_DEVICE_GROUP);
    let mut groups = Vec::with_capacity(gc);
    for i in 0..gc {
        let off = gp + i * STRIDE_DEVICE_GROUP;
        groups.push(DeviceGroup {
            index: i,
            name: read_cstr(&map.data, off, 32),
            initial_value: clean_f32(f32_at(&map.data, off + 0x20).unwrap_or(0.0), 0.0),
            flags: u16_at(&map.data, off + 0x24).unwrap_or(0),
        });
    }

    let mut placements = Vec::new();
    for &(group, list_rel, stride, pal_rel) in &[
        ("mach", 0x180usize, STRIDE_MACHINE_PLACEMENT, 0x18Cusize),
        ("ctrl", 0x1B0usize, STRIDE_CONTROL_PLACEMENT, 0x1BCusize),
    ] {
        let (pc, pp) = map.block(scnr.saturating_add(pal_rel), STRIDE_PALETTE);
        let palette: Vec<Option<(u32, String)>> = (0..pc)
            .map(|i| {
                let (_, datum) = map.tagref(pp + i * STRIDE_PALETTE)?;
                let entry = map.entry(datum)?;
                Some((datum, entry.name.clone()))
            })
            .collect();

        let (nc, np) = map.block(scnr.saturating_add(list_rel), stride);
        for i in 0..nc {
            let e = np + i * stride;
            let Ok(pi) = usize::try_from(i16_at(&map.data, e).unwrap_or(-1)) else {
                continue;
            };
            let Some(Some((object_datum, asset))) = palette.get(pi).cloned() else {
                continue;
            };
            let pos = [
                clean_f32(f32_at(&map.data, e + 0x08).unwrap_or(0.0), 0.0),
                clean_f32(f32_at(&map.data, e + 0x0C).unwrap_or(0.0), 0.0),
                clean_f32(f32_at(&map.data, e + 0x10).unwrap_or(0.0), 0.0),
            ];
            let rot = [
                clean_f32(f32_at(&map.data, e + 0x14).unwrap_or(0.0), 0.0),
                clean_f32(f32_at(&map.data, e + 0x18).unwrap_or(0.0), 0.0),
                clean_f32(f32_at(&map.data, e + 0x1C).unwrap_or(0.0), 0.0),
            ];
            let raw_scale = f32_at(&map.data, e + 0x20).unwrap_or(1.0);
            let scale = if raw_scale.is_finite() && raw_scale > 0.01 && raw_scale < 100.0 {
                raw_scale
            } else {
                1.0
            };
            placements.push(DevicePlacement {
                group: group.to_string(),
                asset,
                object_datum,
                pos,
                rot,
                scale,
                power_group: i16_at(&map.data, e + 0x70).unwrap_or(-1),
                position_group: i16_at(&map.data, e + 0x72).unwrap_or(-1),
                device_flags: u32_at(&map.data, e + 0x74).unwrap_or(0),
                own_flags: if group == "ctrl" {
                    u16_at(&map.data, e + 0x7E).map(u32::from).unwrap_or_else(|| u32_at(&map.data, e + 0x78).unwrap_or(0))
                } else {
                    u32_at(&map.data, e + 0x78).unwrap_or(0)
                },
            });
        }
    }

    (placements, groups)
}

/// Extract tag-level `mach` or `ctrl` parameters plus linked `hlmt`/`mode`/`jmad`.
pub fn inspect_device_tag(map: &CacheFile, object_datum: u32) -> Option<DeviceTagSpec> {
    let entry = map.entry(object_datum)?;
    let root = entry.offset?;
    let group = entry.group.name().to_string();

    let mut mode_datum = None;
    let mut jmad_datum = None;
    if let Some((g, hlmt_d)) = root.checked_add(0x64).and_then(|o| map.tagref(o)) {
        if g == Group::new(b"hlmt") {
            if let Some(ho) = map.entry(hlmt_d).and_then(|e| e.offset) {
                if let Some((mg, md)) = map.tagref(ho) {
                    if mg == Group::new(b"mode") {
                        mode_datum = Some(md);
                    }
                }
                if let Some((jg, jd)) = ho.checked_add(0x20).and_then(|o| map.tagref(o)) {
                    if jg == Group::new(b"jmad") {
                        jmad_datum = Some(jd);
                    }
                }
            }
        }
    }

    let press_sound = if group == "ctrl" {
        root.checked_add(0x20C)
            .and_then(|o| map.tagref(o))
            .and_then(|(g, d)| (g == Group::new(b"snd!")).then(|| map.entry(d).map(|e| e.name.clone())).flatten())
    } else {
        None
    };

    Some(DeviceTagSpec {
        tag_path: entry.name.clone(),
        group: group.clone(),
        power_transition_time: clean_f32(f32_at(&map.data, root + 0x16C).unwrap_or(0.0), 0.0),
        power_acceleration_time: clean_f32(f32_at(&map.data, root + 0x170).unwrap_or(0.0), 0.0),
        position_transition_time: clean_f32(f32_at(&map.data, root + 0x174).unwrap_or(0.0), 0.0),
        position_acceleration_time: clean_f32(f32_at(&map.data, root + 0x178).unwrap_or(0.0), 0.0),
        depower_transition_time: clean_f32(f32_at(&map.data, root + 0x17C).unwrap_or(0.0), 0.0),
        depower_acceleration_time: clean_f32(f32_at(&map.data, root + 0x180).unwrap_or(0.0), 0.0),
        machine_type: if group == "mach" { u16_at(&map.data, root + 0x210).unwrap_or(0) } else { 0 },
        machine_flags: if group == "mach" { u16_at(&map.data, root + 0x212).unwrap_or(0) } else { 0 },
        activation_radius: if group == "mach" {
            clean_f32(f32_at(&map.data, root + 0x1FC).unwrap_or(0.0), 0.0)
        } else {
            0.0
        },
        door_open_time: if group == "mach" {
            clean_f32(f32_at(&map.data, root + 0x204).unwrap_or(0.0), 0.0)
        } else {
            0.0
        },
        control_type: if group == "ctrl" { u16_at(&map.data, root + 0x1FC).unwrap_or(0) } else { 0 },
        control_flags: if group == "ctrl" { u16_at(&map.data, root + 0x200).unwrap_or(0) } else { 0 },
        press_sound,
        jmad_datum,
        mode_datum,
    })
}

fn find_position_clip(summary: &DecodedGraphSummary) -> Option<&DecodedClip> {
    summary
        .clips
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("device:position") || c.name.eq_ignore_ascii_case("device position"))
        .or_else(|| {
            summary
                .clips
                .iter()
                .find(|c| c.name.to_ascii_lowercase().contains("position"))
        })
        .or_else(|| summary.clips.first())
}

fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Shared Reach / Gen 4 machine motion classifier producing `h2_motion` (with
/// `period` and `keys` compatible with `h2_machines.py` & `merge_ce_scene.py`)
/// or `h2_door` (with rest-relative translation deltas for `h2_door_machines.py`).
pub(crate) fn classify_clip_motion_common(
    position_transition_time: f32,
    machine_type: u16,
    machine_flags: u16,
    door_open_time: f32,
    activation_radius: f32,
    summary: &DecodedGraphSummary,
    clip: &DecodedClip,
) -> DeviceMotion {
    let node_count = clip.frames.first().map(|f| f.len()).unwrap_or(0);
    if clip.frames.is_empty() || node_count == 0 {
        return DeviceMotion::Static;
    }
    let seconds = if position_transition_time > 0.0 {
        position_transition_time
    } else {
        (clip.frame_count.saturating_sub(1).max(1) as f32) / DEFAULT_FPS
    };

    // Detect single-node pure rotation (gear / turbine) matching `h2::animation::Turn`.
    let mut moved_nodes = 0usize;
    let mut rotated_only_node: Option<usize> = None;
    let mut translated = false;
    for ni in 0..node_count {
        let p0 = clip.frames[0][ni];
        let mut node_moved = false;
        for f in &clip.frames[1..] {
            let Some(&pf) = f.get(ni) else { continue };
            let dt = (pf.t[0] - p0.t[0]).abs() + (pf.t[1] - p0.t[1]).abs() + (pf.t[2] - p0.t[2]).abs();
            if dt > 1e-4 {
                translated = true;
                node_moved = true;
            }
            let dot = p0.r[0] * pf.r[0] + p0.r[1] * pf.r[1] + p0.r[2] * pf.r[2] + p0.r[3] * pf.r[3];
            if dot.abs() < 0.9999 {
                node_moved = true;
            }
        }
        if node_moved {
            moved_nodes += 1;
            rotated_only_node = Some(ni);
        }
    }

    if !translated && moved_nodes == 1 && machine_type != 0 && clip.frames.len() >= 2 {
        if let Some(ni) = rotated_only_node {
            // Find the frame with the largest relative rotation from frame 0 so
            // full-circle (360 deg) gears whose final frame returns to `q0` still
            // yield an authentic rotation axis and unwrapped key sequence.
            let q0 = clip.frames[0][ni].r;
            let mut best_rel = [0.0f32; 4];
            let mut best_vlen = 0.0f32;
            for f in &clip.frames[1..] {
                let rel = quat_mul(f[ni].r, quat_conj(q0));
                let vlen = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
                if vlen > best_vlen {
                    best_vlen = vlen;
                    best_rel = if rel[3] < 0.0 {
                        [-rel[0], -rel[1], -rel[2], -rel[3]]
                    } else {
                        rel
                    };
                }
            }
            if best_vlen > 1e-5 {
                let axis = [best_rel[0] / best_vlen, best_rel[1] / best_vlen, best_rel[2] / best_vlen];
                let period = if seconds > 0.05 { seconds } else { 1.0 };
                let denom = (clip.frames.len() - 1).max(1) as f32;
                let mut keys: Vec<[f32; 2]> = Vec::with_capacity(clip.frames.len());
                let mut accum_rad = 0.0f32;
                let mut prev_q = q0;
                keys.push([0.0, 0.0]);
                for (fi, f) in clip.frames.iter().enumerate().skip(1) {
                    let cur_q = f[ni].r;
                    let step = quat_mul(cur_q, quat_conj(prev_q));
                    let dot_ax = step[0] * axis[0] + step[1] * axis[1] + step[2] * axis[2];
                    let step_ang = 2.0 * dot_ax.atan2(step[3]);
                    // Keep shortest signed step angle in (-pi, pi]
                    let step_ang = if step_ang > std::f32::consts::PI {
                        step_ang - std::f32::consts::TAU
                    } else if step_ang < -std::f32::consts::PI {
                        step_ang + std::f32::consts::TAU
                    } else {
                        step_ang
                    };
                    accum_rad += step_ang;
                    prev_q = cur_q;
                    keys.push([round3(period * (fi as f32) / denom), round3(accum_rad.to_degrees())]);
                }
                let total_angle = accum_rad.abs().max(2.0 * best_vlen.atan2(best_rel[3].abs()));
                let rate = total_angle / period;
                return DeviceMotion::Gear(json!({
                    "kind": "gear",
                    "axis": axis,
                    "angle": total_angle,
                    "seconds": period,
                    "period": period,
                    "keys": keys,
                    "rate_rad_s": rate,
                    "rate": rate,
                }));
            }
        }
    }

    let nodes: Vec<Value> = summary
        .nodes
        .iter()
        .map(|j| json!({"name": j.name, "parent": j.parent, "t": j.translation, "r": j.rotation}))
        .collect();
    // `h2_door_machines.py:node_matrices` adds key translation to `rest.t` whenever
    // `tr` differs from `rest.t`. Emit `p.t - rest.t` when moved, else `rest.t`.
    let poses: Vec<Value> = clip
        .frames
        .iter()
        .map(|frame| {
            json!(frame
                .iter()
                .enumerate()
                .map(|(ni, p)| {
                    let rest_t = summary.nodes.get(ni).map(|j| j.translation).unwrap_or([0.0; 3]);
                    let d = [p.t[0] - rest_t[0], p.t[1] - rest_t[1], p.t[2] - rest_t[2]];
                    let moved = d[0].abs().max(d[1].abs()).max(d[2].abs()) > 1e-5;
                    let t_out = if moved { d } else { rest_t };
                    json!([t_out, p.r])
                })
                .collect::<Vec<_>>())
        })
        .collect();

    DeviceMotion::Door(json!({
        "anchor": "rest",
        "clip": clip.name,
        "frames": clip.frame_count,
        "seconds": seconds,
        "nodes": nodes,
        "poses": poses,
        "machine": {
            "type": machine_type,
            "flags": machine_flags,
            "door_open_time": door_open_time,
            "automatic_radius": activation_radius,
            "position_transition_time": position_transition_time,
        },
    }))
}

fn classify_clip_motion(
    spec: &DeviceTagSpec,
    summary: &DecodedGraphSummary,
    clip: &DecodedClip,
) -> DeviceMotion {
    classify_clip_motion_common(
        spec.position_transition_time,
        spec.machine_type,
        spec.machine_flags,
        spec.door_open_time,
        spec.activation_radius,
        summary,
        clip,
    )
}

/// Decode a Reach machine's `device:position` animation into `Gear` (`h2_motion`)
/// or `Door` (`h2_door`) JSON.
pub fn decode_machine_motion(cache: &mut Cache, object_datum: u32) -> Result<DeviceMotion, Error> {
    let Some(spec) = inspect_device_tag(&cache.map, object_datum) else {
        return Ok(DeviceMotion::Static);
    };
    let Some(jmad_datum) = spec.jmad_datum else {
        return Ok(DeviceMotion::Static);
    };
    let model_nodes = spec
        .mode_datum
        .and_then(|md| geometry::read_model(cache, md).ok())
        .map(|m| m.joints)
        .unwrap_or_default();
    let summary = reach_jmad::decode_graph(cache, jmad_datum, &model_nodes, 64)?;
    let Some(clip) = find_position_clip(&summary) else {
        return Ok(DeviceMotion::Static);
    };
    Ok(classify_clip_motion(&spec, &summary, clip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{CodecKind, DecodedJoint, DecodedPose};

    #[test]
    fn classify_clip_emits_gear_period_keys_and_door_translation_deltas() {
        let rest_joint = DecodedJoint {
            name: "leaf".into(),
            parent: -1,
            next_sibling: -1,
            first_child: -1,
            translation: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        let summary = DecodedGraphSummary {
            tag_path: "test".into(),
            engine: "haloreach".into(),
            node_count: 1,
            nodes: vec![rest_joint],
            animation_count: 1,
            sound_references: Vec::new(),
            effect_references: Vec::new(),
            codecs_seen: vec![2],
            missing_resource_pages: 0,
            clips: Vec::new(),
            notes: Vec::new(),
        };
        let s45 = std::f32::consts::FRAC_PI_4;
        let pose = |t: [f32; 3], r: [f32; 4]| DecodedPose { t, r, s: 1.0 };
        let gear_clip = DecodedClip {
            name: "device:position".into(),
            anim_type: 0,
            frame_count: 3,
            fps: DEFAULT_FPS,
            codec: CodecKind::UncompressedAnimated,
            static_codec: None,
            frames: vec![
                vec![pose([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0])],
                vec![pose([1.0, 2.0, 3.0], [0.0, 0.0, s45.sin(), s45.cos()])],
                vec![pose([1.0, 2.0, 3.0], [0.0, 0.0, 1.0, 0.0])],
            ],
            events: Vec::new(),
            decoded_poses: true,
        };
        let DeviceMotion::Gear(g) = classify_clip_motion_common(12.0, 2, 0, 0.0, 0.0, &summary, &gear_clip) else {
            panic!("expected gear");
        };
        assert_eq!(g["period"], json!(12.0));
        let keys = g["keys"].as_array().unwrap();
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0], json!([0.0, 0.0]));
        assert!((keys[2][1].as_f64().unwrap() - 180.0).abs() < 0.1);

        let door_clip = DecodedClip {
            name: "device:position".into(),
            anim_type: 0,
            frame_count: 2,
            fps: DEFAULT_FPS,
            codec: CodecKind::UncompressedAnimated,
            static_codec: None,
            frames: vec![
                vec![pose([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0])],
                vec![pose([1.5, 2.0, 4.0], [0.0, 0.0, 0.0, 1.0])],
            ],
            events: Vec::new(),
            decoded_poses: true,
        };
        let DeviceMotion::Door(d) = classify_clip_motion_common(2.0, 0, 0, 1.0, 2.0, &summary, &door_clip) else {
            panic!("expected door");
        };
        // Stationary frame 0 matches `rest_t`; moved frame 1 emits delta [0.5, 0.0, 1.0].
        assert_eq!(d["poses"][0][0][0], json!([1.0, 2.0, 3.0]));
        assert_eq!(d["poses"][1][0][0], json!([0.5, 0.0, 1.0]));
    }
}
