//! Gen 4 (Halo 4 MCC / Halo 2: Anniversary multiplayer) destructible physics
//! props (`bloc`/`scen`) extraction (`G3.1`).
//!
//! Extracts rigid-body physics (`phmo`), damage vitality/sections/instant
//! responses (`hlmt`), object functions, and attachments, returning typed
//! summaries and `h2/props.rs`-compatible JSON (`h2_physics`, `h2_damage`,
//! `h2_functions`).
//!
//! Verified on live MCC `z11_valhalla.map` & `ca_ascension.map`:
//! - `bloc`/`scen`: `hlmt` ref `+0x64`, `functions` block `+0xF0` (stride `0x40`),
//!   `attachments` block `+0x118` (stride `0x20`).
//! - `hlmt`: `mode` `+0x00`, `coll` `+0x10`, `phmo` `+0x30`,
//!   `maximum_vitality: f32 @ +0x104`, `damage_sections` block `+0x114` (stride `0xB4`).
//! - `damage_sections`: `name sid @ +0x00`, `flags @ +0x04`, `vitality_pct @ +0x08`,
//!   `instant_responses` block `+0x84` (stride `0xB4`: `flags @ +0x04`,
//!   `threshold: f32 @ +0x0C`, `effe1 @ +0x10`, `effe2 @ +0x24`, `jpt! @ +0x38`,
//!   `effe3 @ +0x4C`, `marker sid @ +0x5C`, `region sid @ +0x68`).
//! - `phmo`: `rigid_bodies` block `+0x5C` (stride `0xE0`: `mass: f32 @ +0x14`,
//!   `flags: u16 @ +0x18`, `motion_type: u16 @ +0x1C`), constraints blocks at
//!   `+0x50`, `+0xE0`, `+0xEC`, `+0xF8`, `+0x104`, `+0x110`, `+0x11C`, `+0x128`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h4::cache::{u16_at, u32_at, CacheFile, TagEntry};
use crate::h4::{Cache, Group};

const STRIDE_FUNCTION: usize = 0x40;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_RIGID_BODY: usize = 0xE0;
const STRIDE_DAMAGE_SECTION: usize = 0xB4;
const STRIDE_INSTANT_RESPONSE: usize = 0xB4;

const PHMO_CONSTRAINT_OFFSETS: [usize; 8] = [0x50, 0xE0, 0xEC, 0xF8, 0x104, 0x110, 0x11C, 0x128];

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn tag_label(entry: &TagEntry) -> String {
    if entry.name.is_empty() {
        format!("{}_{:#010x}", entry.group.name().trim(), entry.datum)
    } else {
        entry.name.clone()
    }
}

fn follow_tag<'a>(map: &'a CacheFile, field_off: usize) -> Option<&'a TagEntry> {
    let (grp, datum) = map.tagref(field_off)?;
    let entry = map.entry(datum)?;
    (entry.group == grp && entry.offset.is_some()).then_some(entry)
}

/// Rigid-body physics summary extracted from a Gen 4 `phmo` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicsSummary {
    pub mass: f32,
    /// First moving body's motion type (`0..=3` moving, `4` keyframed, `5` fixed).
    pub motion: u16,
    pub bodies: usize,
    pub constraints: usize,
}

/// One instant damage response from a Gen 4 `hlmt` damage section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageResponse {
    pub section: String,
    pub threshold: f32,
    pub flags: u32,
    pub marker: Option<String>,
    pub region: Option<String>,
    pub effect: Option<String>,
    pub secondary_effect: Option<String>,
    pub tertiary_effect: Option<String>,
    pub damage_effect: Option<String>,
    pub sounds: Vec<String>,
    pub decals: Vec<String>,
    pub debris: Vec<String>,
}

/// Damage vitality and responses for a Gen 4 `hlmt` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageSummary {
    pub vitality: f32,
    pub responses: Vec<DamageResponse>,
}

/// Attachment entry (`effe`, `ligh`, `lsnd`, `lens`, etc.) on a Gen 4 `object`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub group: String,
    pub tag_path: String,
    pub marker: String,
    pub primary_scale: String,
}

/// Full destructible prop specification compatible with `h2/props.rs` JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropSummary {
    pub tag_path: String,
    pub physics: Option<PhysicsSummary>,
    pub damage: Option<DamageSummary>,
    pub functions: Vec<(String, String)>,
    pub attachments: Vec<AttachmentRef>,
}

impl PropSummary {
    /// Emit `h2_physics`, `h2_damage`, `h2_functions`, and `attachments` JSON.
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
                    let effect = r
                        .effect
                        .as_ref()
                        .or(r.secondary_effect.as_ref())
                        .or(r.tertiary_effect.as_ref());
                    json!({
                        "section": r.section,
                        "threshold": r.threshold,
                        "flags": r.flags,
                        "marker": r.marker,
                        "region": r.region,
                        "effect": effect,
                        "secondary_effect": r.secondary_effect,
                        "tertiary_effect": r.tertiary_effect,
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

/// Extract rigid-body physics from a Gen 4 `phmo` tag when any body moves.
pub fn physics_from_phmo(map: &CacheFile, phmo: &TagEntry) -> Option<PhysicsSummary> {
    let root = phmo.offset?;
    let (count, base) = map.block_checked(root.checked_add(0x5C)?, STRIDE_RIGID_BODY)?;
    let mut moving_mass = 0.0f32;
    let mut first_motion = None;
    for i in 0..count {
        let off = base + i * STRIDE_RIGID_BODY;
        let motion = u16_at(&map.data, off + 0x1C)?;
        if motion < 4 {
            if first_motion.is_none() {
                first_motion = Some(motion);
            }
            let mass = f32_at(&map.data, off + 0x14).unwrap_or(0.0);
            if mass.is_finite() && mass > 0.0 {
                moving_mass += mass;
            }
        }
    }
    let motion = first_motion?;
    let constraints = PHMO_CONSTRAINT_OFFSETS
        .iter()
        .map(|&rel| {
            root.checked_add(rel)
                .and_then(|at| map.block(at))
                .map(|(c, _)| c)
                .unwrap_or(0)
        })
        .sum();
    Some(PhysicsSummary {
        mass: moving_mass,
        motion,
        bodies: count,
        constraints,
    })
}

/// Extract rigid-body physics for a Gen 4 `bloc` or `scen` object tag.
pub fn physics(map: &CacheFile, object: &TagEntry) -> Option<PhysicsSummary> {
    let root = object.offset?;
    let hlmt = follow_tag(map, root.checked_add(0x64)?)?;
    let hlmt_off = hlmt.offset?;
    let phmo = follow_tag(map, hlmt_off.checked_add(0x30)?)?;
    physics_from_phmo(map, phmo)
}

/// Scan bounded Gen 4 `effe` blocks for `snd!`, `decs`, and `bloc` debris refs.
pub fn scan_effect_references(
    map: &CacheFile,
    effect: &TagEntry,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let Some(root) = effect.offset else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let mut sounds = BTreeSet::new();
    let mut decals = BTreeSet::new();
    let mut debris = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue = vec![(root, 0x120usize)];

    let snd_grp = Group::new(b"snd!");
    let decs_grp = Group::new(b"decs");
    let bloc_grp = Group::new(b"bloc");

    while let Some((base, span)) = queue.pop() {
        if visited.len() >= 256 || !visited.insert(base) {
            continue;
        }
        let end = base.saturating_add(span).min(map.data.len());
        let mut off = base;
        while off + 16 <= end {
            if let Some((grp, datum)) = map.tagref(off) {
                if let Some(target) = map.entry(datum) {
                    if target.group == grp {
                        if grp == snd_grp {
                            sounds.insert(tag_label(target));
                        } else if grp == decs_grp {
                            decals.insert(tag_label(target));
                        } else if grp == bloc_grp {
                            debris.insert(tag_label(target));
                        }
                    }
                }
            }
            if let Some(count) = u32_at(&map.data, off) {
                if (1..=64).contains(&count) {
                    if let Some(ptr) = u32_at(&map.data, off + 4) {
                        if let Some(child) = map.offset_ptr(ptr) {
                            if child > base && child < map.data.len() {
                                queue.push((child, (count as usize * 0x80).min(4096)));
                            }
                        }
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

/// Extract vitality and instant damage responses directly from a Gen 4 `hlmt` tag.
pub fn damage_from_hlmt(map: &CacheFile, hlmt: &TagEntry) -> Option<DamageSummary> {
    let hlmt_off = hlmt.offset?;
    let vitality = f32_at(&map.data, hlmt_off.checked_add(0x104)?)?;
    if !(vitality > 0.0 && vitality.is_finite()) {
        return None;
    }

    let (sec_count, sec_base) =
        map.block_checked(hlmt_off.checked_add(0x114)?, STRIDE_DAMAGE_SECTION)?;
    let mut responses = Vec::new();
    for s in 0..sec_count {
        let sec_off = sec_base + s * STRIDE_DAMAGE_SECTION;
        let sec_name = u32_at(&map.data, sec_off)
            .and_then(|id| map.string_id(id))
            .unwrap_or_default();
        let Some((resp_count, resp_base)) =
            map.block_checked(sec_off + 0x84, STRIDE_INSTANT_RESPONSE)
        else {
            continue;
        };
        for r in 0..resp_count {
            let ro = resp_base + r * STRIDE_INSTANT_RESPONSE;
            let flags = u32_at(&map.data, ro + 0x04).unwrap_or(0);
            let raw_thresh = f32_at(&map.data, ro + 0x0C).unwrap_or(0.0);
            let threshold = if raw_thresh.is_finite() { raw_thresh } else { 0.0 };

            let effe1 = follow_tag(map, ro + 0x10);
            let effe2 = follow_tag(map, ro + 0x24);
            let jpt = follow_tag(map, ro + 0x38);
            let effe3 = follow_tag(map, ro + 0x4C);

            let marker = u32_at(&map.data, ro + 0x5C).and_then(|id| map.string_id(id));
            let region = u32_at(&map.data, ro + 0x68).and_then(|id| map.string_id(id));

            let mut sound_set = BTreeSet::new();
            let mut decal_set = BTreeSet::new();
            let mut debris_set = BTreeSet::new();
            for eff in effe1.into_iter().chain(effe2).chain(effe3) {
                let (sn, dc, db) = scan_effect_references(map, eff);
                sound_set.extend(sn);
                decal_set.extend(dc);
                debris_set.extend(db);
            }

            responses.push(DamageResponse {
                section: sec_name.clone(),
                threshold,
                flags,
                marker,
                region,
                effect: effe1.map(tag_label),
                secondary_effect: effe2.map(tag_label),
                tertiary_effect: effe3.map(tag_label),
                damage_effect: jpt.map(tag_label),
                sounds: sound_set.into_iter().collect(),
                decals: decal_set.into_iter().collect(),
                debris: debris_set.into_iter().collect(),
            });
        }
    }

    Some(DamageSummary { vitality, responses })
}

/// Extract vitality and instant damage responses for a Gen 4 `bloc` or `scen` tag.
pub fn damage(map: &CacheFile, object: &TagEntry) -> Option<DamageSummary> {
    let root = object.offset?;
    let hlmt = follow_tag(map, root.checked_add(0x64)?)?;
    damage_from_hlmt(map, hlmt)
}

/// Extract `(import_name, export_name)` function pairs from a Gen 4 `object`.
pub fn functions(map: &CacheFile, object: &TagEntry) -> Vec<(String, String)> {
    let Some(root) = object.offset.and_then(|o| o.checked_add(0xF0)) else {
        return Vec::new();
    };
    let Some((count, base)) = map.block_checked(root, STRIDE_FUNCTION) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..count {
        let fo = base + i * STRIDE_FUNCTION;
        let Some(imp) = u32_at(&map.data, fo + 0x04).and_then(|id| map.string_id(id)) else {
            continue;
        };
        let Some(exp) = u32_at(&map.data, fo + 0x08).and_then(|id| map.string_id(id)) else {
            continue;
        };
        if !imp.is_empty() && !exp.is_empty() {
            out.push((imp, exp));
        }
    }
    out
}

/// Extract attachments (`effe`, `ligh`, `lsnd`, `lens`, etc.) on a Gen 4 `object`.
pub fn attachments(map: &CacheFile, object: &TagEntry) -> Vec<AttachmentRef> {
    let Some(root) = object.offset.and_then(|o| o.checked_add(0x118)) else {
        return Vec::new();
    };
    let Some((count, base)) = map.block_checked(root, STRIDE_ATTACHMENT) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..count {
        let ao = base + i * STRIDE_ATTACHMENT;
        let Some(target) = follow_tag(map, ao) else {
            continue;
        };
        let marker = u32_at(&map.data, ao + 0x10)
            .and_then(|id| map.string_id(id))
            .unwrap_or_default();
        let primary_scale = u32_at(&map.data, ao + 0x18)
            .and_then(|id| map.string_id(id))
            .unwrap_or_default();
        out.push(AttachmentRef {
            group: target.group.name().to_string(),
            tag_path: tag_label(target),
            marker,
            primary_scale,
        });
    }
    out
}

/// Extract full prop metadata (`physics`, `damage`, `functions`, `attachments`)
/// for a Gen 4 `bloc` or `scen` tag.
pub fn extract_prop(cache: &Cache, object: &TagEntry) -> PropSummary {
    PropSummary {
        tag_path: tag_label(object),
        physics: physics(&cache.map, object),
        damage: damage(&cache.map, object),
        functions: functions(&cache.map, object),
        attachments: attachments(&cache.map, object),
    }
}
