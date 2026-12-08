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

fn classify_clip_motion(
    spec: &DeviceTagSpec,
    summary: &DecodedGraphSummary,
    clip: &DecodedClip,
) -> DeviceMotion {
    let node_count = clip.frames.first().map(|f| f.len()).unwrap_or(0);
    if clip.frames.is_empty() || node_count == 0 {
        return DeviceMotion::Static;
    }
    let seconds = if spec.position_transition_time > 0.0 {
        spec.position_transition_time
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

    if !translated && moved_nodes == 1 && spec.machine_type != 0 {
        if let Some(ni) = rotated_only_node {
            let q0 = clip.frames[0][ni].r;
            let q1 = clip.frames[clip.frames.len() - 1][ni].r;
            // Relative rotation q1 * conj(q0)
            let rel = [
                q1[0] * q0[3] - q1[3] * q0[0] - q1[1] * q0[2] + q1[2] * q0[1],
                q1[1] * q0[3] - q1[3] * q0[1] - q1[2] * q0[0] + q1[0] * q0[2],
                q1[2] * q0[3] - q1[3] * q0[2] - q1[0] * q0[1] + q1[1] * q0[0],
                q1[3] * q0[3] + q1[0] * q0[0] + q1[1] * q0[1] + q1[2] * q0[2],
            ];
            let vlen = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
            if vlen > 1e-5 {
                let axis = [rel[0] / vlen, rel[1] / vlen, rel[2] / vlen];
                let angle = 2.0 * vlen.atan2(rel[3].abs());
                let rate = if seconds > 0.0 { angle / seconds } else { angle };
                return DeviceMotion::Gear(json!({
                    "kind": "gear",
                    "axis": axis,
                    "angle": angle,
                    "seconds": seconds,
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
    let poses: Vec<Value> = clip
        .frames
        .iter()
        .map(|frame| json!(frame.iter().map(|p| json!([p.t, p.r])).collect::<Vec<_>>()))
        .collect();

    DeviceMotion::Door(json!({
        "anchor": "rest",
        "clip": clip.name,
        "frames": clip.frame_count,
        "seconds": seconds,
        "nodes": nodes,
        "poses": poses,
        "machine": {
            "type": spec.machine_type,
            "flags": spec.machine_flags,
            "door_open_time": spec.door_open_time,
            "automatic_radius": spec.activation_radius,
            "position_transition_time": spec.position_transition_time,
        },
    }))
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
