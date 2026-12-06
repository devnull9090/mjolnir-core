//! Halo 3 destructible physics props (`bloc`/`scen`) extraction (`G3.1`).
//!
//! Extracts rigid-body physics (`phmo`), damage vitality/sections/instant
//! responses (`hlmt` -> `new_damage_info`), object functions, and attachments,
//! and exports `h2/props.rs`-compatible `h2_physics`, `h2_damage`, and
//! `h2_functions` JSON payloads.
//!
//! Verified on live MCC `zanzibar.map`:
//! - `bloc`/`scen`: `hlmt` ref `+0x34`, `functions` block `+0xAC` (stride `0x2C`),
//!   `attachments` block `+0xBC` (stride `0x20`).
//! - `hlmt`: `mode` `+0x00`, `coll` `+0x10`, `phmo` `+0x30`,
//!   `new_damage_info` block `+0x88` (`maximum_vitality: f32 @ +0x0C`,
//!   `damage_sections` block `+0x68` stride `0x2C`).
//! - `damage_sections`: `name sid @ +0x00`, `flags @ +0x04`, `vitality_pct @ +0x08`,
//!   `instant_responses` block `+0x0C` (stride `0x88`: `flags @ +0x04`,
//!   `threshold @ +0x08`, `effe1 @ +0x10`, `effe2 @ +0x20`, `jpt! @ +0x30`,
//!   `region sid @ +0x40`, `marker sid @ +0x58`, `delay @ +0x64`).
//! - `phmo`: `rigid_bodies` block `+0x58` (stride `0xC0`: `mass: f32 @ +0x14`,
//!   `flags: u16 @ +0x18`, `motion_type: u16 @ +0x1A`), constraints blocks at
//!   `+0xAC`, `+0xE8`, `+0xF4`, `+0x100`, `+0x10C`, `+0x118`, `+0x124`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h3::{Cache, CacheFile, Group, Struct, Tag};

const STRIDE_FUNCTION: usize = 0x2C;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_RIGID_BODY: usize = 0xC0;
const STRIDE_DAMAGE_SECTION: usize = 0x2C;
const STRIDE_INSTANT_RESPONSE: usize = 0x88;

const PHMO_CONSTRAINT_OFFSETS: [usize; 7] = [0xAC, 0xE8, 0xF4, 0x100, 0x10C, 0x118, 0x124];

/// Rigid-body summary extracted from a Halo 3 `phmo` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicsSummary {
    pub mass: f32,
    /// First moving body's motion type (`0` sphere, `1` stabilized sphere,
    /// `2` box, `3` stabilized box, `4` keyframed, `5` fixed).
    pub motion: u16,
    pub bodies: usize,
    pub constraints: usize,
}

/// One instant damage response extracted from a Halo 3 `hlmt` damage section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageResponse {
    pub section: String,
    pub threshold: f32,
    pub flags: u32,
    pub delay: f32,
    pub region: Option<String>,
    pub marker: Option<String>,
    pub effect: Option<String>,
    pub secondary_effect: Option<String>,
    pub damage_effect: Option<String>,
    pub sounds: Vec<String>,
    pub decals: Vec<String>,
    pub debris: Vec<String>,
}

/// Aggregate damage specification for a Halo 3 `hlmt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageSummary {
    pub vitality: f32,
    pub responses: Vec<DamageResponse>,
}

/// Object attachment reference (`effe`, `ligh`, `lsnd`, `lens`, etc.).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub group: String,
    pub tag_path: String,
    pub marker: String,
    pub primary_scale: String,
}

/// Complete extracted prop specification compatible with `h2/props.rs` JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropSummary {
    pub tag_path: String,
    pub physics: Option<PhysicsSummary>,
    pub damage: Option<DamageSummary>,
    pub functions: Vec<(String, String)>,
    pub attachments: Vec<AttachmentRef>,
}

impl PropSummary {
    /// Emit `h2_physics`, `h2_damage`, `h2_functions`, and `attachments` JSON
    /// matching `h2/props.rs` and `h2/stage.rs` object manifest keys.
    pub fn to_h2_prop_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        if let Some(p) = &self.physics {
            obj.insert(
                "h2_physics".into(),
                json!({
                    "mass": p.mass,
                    "motion": p.motion,
                    "bodies": p.bodies,
                    "constraints": p.constraints,
                }),
            );
        }
        if let Some(d) = &self.damage {
            let responses: Vec<Value> = d
                .responses
                .iter()
                .map(|r| {
                    let effect = r.effect.as_ref().or(r.secondary_effect.as_ref());
                    json!({
                        "section": r.section,
                        "threshold": r.threshold,
                        "flags": r.flags,
                        "delay": r.delay,
                        "region": r.region,
                        "marker": r.marker,
                        "effect": effect,
                        "secondary_effect": r.secondary_effect,
                        "damage_effect": r.damage_effect,
                        "sounds": r.sounds,
                        "decals": r.decals,
                        "debris": r.debris,
                    })
                })
                .collect();
            obj.insert(
                "h2_damage".into(),
                json!({
                    "vitality": d.vitality,
                    "responses": responses,
                }),
            );
        }
        if !self.functions.is_empty() {
            obj.insert("h2_functions".into(), json!(self.functions));
        }
        if !self.attachments.is_empty() {
            obj.insert("attachments".into(), json!(self.attachments));
        }
        Value::Object(obj)
    }
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn model<'c>(object: &Tag<'c>) -> Option<Tag<'c>> {
    object.root.tagref(0x34)
}

/// Extract rigid-body physics when at least one rigid body moves (`motion < 4`).
pub fn physics_from_phmo(phmo: &Tag<'_>) -> Option<PhysicsSummary> {
    let bodies = phmo.root.block(0x58, STRIDE_RIGID_BODY);
    let moving: Vec<Struct<'_>> = bodies.iter().filter(|b| b.u16(0x1A) < 4).collect();
    let first = moving.first()?;
    let constraints = PHMO_CONSTRAINT_OFFSETS
        .iter()
        .map(|&off| phmo.root.block(off, 1).count)
        .sum();
    let mass = moving
        .iter()
        .map(|b| {
            let m = b.f32(0x14);
            if m.is_finite() && m > 0.0 { m } else { 0.0 }
        })
        .sum();
    Some(PhysicsSummary {
        mass,
        motion: first.u16(0x1A),
        bodies: bodies.count,
        constraints,
    })
}

/// Extract moving rigid-body physics for an H3 `bloc`/`scen` object tag.
pub fn physics(object: &Tag<'_>) -> Option<PhysicsSummary> {
    let hlmt = model(object)?;
    let phmo = hlmt.root.tagref(0x30)?;
    physics_from_phmo(&phmo)
}

/// Recursively scan bounded blocks inside an `effe` tag for `snd!`, `decs`, and
/// spawned debris (`bloc`) tag references.
pub fn scan_effect_references(
    file: &CacheFile,
    effect: &Tag<'_>,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut sounds = BTreeSet::new();
    let mut decals = BTreeSet::new();
    let mut debris = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue = Vec::new();
    queue.push((effect.root.at, 0x100usize));

    let snd_grp = Group::new(b"snd!");
    let decs_grp = Group::new(b"decs");
    let bloc_grp = Group::new(b"bloc");

    while let Some((base, span)) = queue.pop() {
        if visited.len() >= 256 || !visited.insert(base) {
            continue;
        }
        let end = base.saturating_add(span).min(file.data.len());
        if base + 12 > end {
            continue;
        }
        let mut off = base;
        while off + 16 <= end {
            let Some(chunk) = file.data.get(off..off + 16) else {
                break;
            };
            let fourcc = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let datum = u32::from_le_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]);
            if let Some(target) = file.entry(datum) {
                if target.group.0 == fourcc {
                    if target.group == snd_grp {
                        sounds.insert(target.name.clone());
                    } else if target.group == decs_grp {
                        decals.insert(target.name.clone());
                    } else if target.group == bloc_grp {
                        debris.insert(target.name.clone());
                    }
                }
            }
            // Also follow small nested blocks inside effect events/locations.
            let count = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
            let ptr = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            if (1..=64).contains(&count) {
                if let Some(child) = file.offset(ptr) {
                    if child > base && child < file.data.len() {
                        queue.push((child, (count * 0x80).min(4096)));
                    }
                }
            }
            off += 4;
        }
    }

    (
        sounds.into_iter().collect(),
        decals.into_iter().collect(),
        debris.into_iter().collect(),
    )
}

/// Extract vitality and instant damage responses directly from an H3 `hlmt` tag.
pub fn damage_from_hlmt(file: &CacheFile, hlmt: &Tag<'_>) -> Option<DamageSummary> {
    let info = hlmt.root.block(0x88, 0xA0).get(0)?;
    let vitality = info.f32(0x0C);
    if !(vitality > 0.0 && vitality.is_finite()) {
        return None;
    }
    let mut responses = Vec::new();
    for sec in info.block(0x68, STRIDE_DAMAGE_SECTION).iter() {
        let sec_name = sec.sid(0x00).to_string();
        for r in sec.block(0x0C, STRIDE_INSTANT_RESPONSE).iter() {
            let effe1 = r.tagref(0x10);
            let effe2 = r.tagref(0x20);
            let jpt = r.tagref(0x30);

            let mut sound_set = BTreeSet::new();
            let mut decal_set = BTreeSet::new();
            let mut debris_set = BTreeSet::new();
            for eff in effe1.iter().chain(effe2.iter()) {
                let (s, d, b) = scan_effect_references(file, eff);
                sound_set.extend(s);
                decal_set.extend(d);
                debris_set.extend(b);
            }

            let raw_thresh = r.f32(0x08);
            let raw_delay = r.f32(0x64);
            responses.push(DamageResponse {
                section: sec_name.clone(),
                threshold: if raw_thresh.is_finite() { raw_thresh } else { 0.0 },
                flags: r.u32(0x04),
                delay: if raw_delay.is_finite() && raw_delay >= 0.0 { raw_delay } else { 0.0 },
                region: non_empty(r.sid(0x40)),
                marker: non_empty(r.sid(0x58)),
                effect: effe1.map(|t| t.name().to_string()),
                secondary_effect: effe2.map(|t| t.name().to_string()),
                damage_effect: jpt.map(|t| t.name().to_string()),
                sounds: sound_set.into_iter().collect(),
                decals: decal_set.into_iter().collect(),
                debris: debris_set.into_iter().collect(),
            });
        }
    }
    Some(DamageSummary { vitality, responses })
}

/// Extract vitality and instant damage responses for an H3 `bloc`/`scen` tag.
pub fn damage(file: &CacheFile, object: &Tag<'_>) -> Option<DamageSummary> {
    let hlmt = model(object)?;
    damage_from_hlmt(file, &hlmt)
}

/// Extract `(import_name, export_name)` function pairs from an H3 `object` tag.
pub fn functions(object: &Tag<'_>) -> Vec<(String, String)> {
    object
        .root
        .block(0xAC, STRIDE_FUNCTION)
        .iter()
        .filter_map(|f| {
            let imp = f.sid(0x04);
            let exp = f.sid(0x08);
            (!imp.is_empty() && !exp.is_empty()).then(|| (imp.to_string(), exp.to_string()))
        })
        .collect()
}

/// Extract attachment tag references (`effe`, `ligh`, `lsnd`, `lens`) on an H3 `object` tag.
pub fn attachments(object: &Tag<'_>) -> Vec<AttachmentRef> {
    object
        .root
        .block(0xBC, STRIDE_ATTACHMENT)
        .iter()
        .filter_map(|a| {
            let target = a.tagref(0x00)?;
            Some(AttachmentRef {
                group: target.group().name().to_string(),
                tag_path: target.name().to_string(),
                marker: a.sid(0x10).to_string(),
                primary_scale: a.sid(0x18).to_string(),
            })
        })
        .collect()
}

/// Extract full prop metadata (`physics`, `damage`, `functions`, `attachments`)
/// for an H3 `bloc` or `scen` tag.
pub fn extract_prop(cache: &Cache, object: &Tag<'_>) -> PropSummary {
    PropSummary {
        tag_path: object.name().to_string(),
        physics: physics(object),
        damage: damage(&cache.map, object),
        functions: functions(object),
        attachments: attachments(object),
    }
}
