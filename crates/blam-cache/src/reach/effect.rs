//! MCC Halo: Reach particle & VFX tag extraction (`effe`, `prt3`, `beam`, `cntl`, `ltvl`).
//!
//! Verified on live MCC Reach caches (`20_sword_slayer.map`):
//! - `effe`: locations block at `+0x20`, events block at `+0x2C` (`stride 0x6C`),
//!   event parts block at `event + 0x34` (`stride 0x70`) with part TagRef at `+0x04`.
//! - `prt3`: `rmdf` shader definition TagRef at `+0x40`, float params `+0x1C..+0x3C`,
//!   sub-blocks at `+0x60` and `+0x78`.
//! - `beam`/`cntl`/`ltvl`: system block at `+0x00` with `rmop`/`rmt2`/`bitm` refs.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::h2::cache::Group;
use crate::ir::VfxEmitterHintIr;
use crate::reach::cache::{f32_at, CacheFile};

const MAX_EFFECT_EVENTS: usize = 64;
const MAX_EVENT_PARTS: usize = 64;
const MAX_PART_REFS: usize = 256;

/// One referenced particle/emitter part inside a Reach `effe` tag.
#[derive(Debug, Clone, Serialize)]
pub struct ReachEffectPart {
    pub group: String,
    pub tag_path: String,
    pub datum: u32,
}

/// Extracted summary of a Reach `effe`, `prt3`, `beam`, `cntl`, or `ltvl` tag.
#[derive(Debug, Clone, Serialize)]
pub struct ReachVfxDescriptor {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub shader_ref: Option<String>,
    pub event_count: usize,
    pub part_count: usize,
    pub parts: Vec<ReachEffectPart>,
    pub bitmaps: Vec<String>,
    pub suggested_niagara: String,
    pub scale_hint: f32,
}

/// Map a Reach tag group and path onto one of the canonical UE5 Niagara presets.
pub fn suggest_niagara_template(tag_group: &str, tag_path: &str) -> &'static str {
    let low = tag_path.to_ascii_lowercase();
    if low.contains("waterfall") || low.contains("water") || low.contains("splash") {
        "NS_CE_Waterfall"
    } else if low.contains("teleporter") || low.contains("grav_lift") || low.contains("beam") || tag_group == "beam" {
        "NS_CE_TeleporterBeam"
    } else if low.contains("flare") || low.contains("lens") || tag_group == "ltvl" {
        "NS_CE_LensFlare"
    } else if low.contains("ribbon") || low.contains("contrail") || low.contains("trail") || tag_group == "cntl" {
        "NS_CE_EnergyRibbon"
    } else if low.contains("explosion") || low.contains("detonation") || low.contains("blast") || low.contains("flash") {
        "NS_CE_Explosion"
    } else if low.contains("spark") || low.contains("electric") || low.contains("plasma") || low.contains("discharge") {
        "NS_CE_Sparks"
    } else {
        "NS_CE_Steam"
    }
}

fn scan_tagrefs_bounded(map: &CacheFile, start: usize, bytes: usize, target_groups: &[&[u8; 4]]) -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    let Some(end) = start.checked_add(bytes) else {
        return out;
    };
    if end > map.data.len() {
        return out;
    }
    let mut off = start;
    while off + 16 <= end && out.len() < MAX_PART_REFS {
        if let Some((grp, datum)) = map.tagref(off) {
            if target_groups.iter().any(|g| grp == Group::new(g)) {
                if let Some(name) = map.entry(datum).map(|e| e.name.as_str()).filter(|s| !s.is_empty()) {
                    out.push((grp.name(), datum, name.to_string()));
                }
            }
        }
        off += 4;
    }
    out
}

/// Parse one Reach `effe` tag descriptor with bounded block reads.
pub fn parse_effect(map: &CacheFile, datum: u32) -> Option<ReachVfxDescriptor> {
    let entry = map.entry(datum)?;
    if entry.group != Group::new(b"effe") {
        return None;
    }
    let root = entry.offset?;

    let (ev_count, ev_off) = map.block(root.saturating_add(0x2C), 0x6C);
    let mut parts = Vec::new();
    let mut seen_datums = HashSet::new();

    for i in 0..ev_count.min(MAX_EFFECT_EVENTS) {
        let ev = ev_off + i * 0x6C;
        let (part_cnt, part_off) = map.block(ev.saturating_add(0x34), 0x70);
        for j in 0..part_cnt.min(MAX_EVENT_PARTS) {
            let p = part_off + j * 0x70;
            if let Some((g, d)) = map.tagref(p.saturating_add(0x04)) {
                if seen_datums.insert(d) {
                    parts.push(ReachEffectPart {
                        group: g.name(),
                        tag_path: map.entry(d).map(|e| e.name.clone()).unwrap_or_default(),
                        datum: d,
                    });
                }
            }
        }
    }

    let bitmaps: Vec<String> = scan_tagrefs_bounded(map, root, 0xA0, &[b"bitm"])
        .into_iter()
        .map(|(_, _, n)| n)
        .collect();

    let suggested = suggest_niagara_template("effe", &entry.name).to_string();
    Some(ReachVfxDescriptor {
        datum,
        group: "effe".into(),
        tag_path: entry.name.clone(),
        shader_ref: None,
        event_count: ev_count,
        part_count: parts.len(),
        parts,
        bitmaps,
        suggested_niagara: suggested,
        scale_hint: 1.0,
    })
}

/// Parse one Reach `prt3`, `beam`, `cntl`, or `ltvl` emitter descriptor.
pub fn parse_emitter(map: &CacheFile, datum: u32) -> Option<ReachVfxDescriptor> {
    let entry = map.entry(datum)?;
    let gs = entry.group.name();
    if !matches!(gs.as_str(), "prt3" | "beam" | "cntl" | "ltvl") {
        return None;
    }
    let root = entry.offset?;

    let shader_ref = if gs == "prt3" {
        map.tagref(root.saturating_add(0x40))
            .and_then(|(_, d)| map.entry(d).map(|e| e.name.clone()))
            .filter(|s| !s.is_empty())
    } else {
        scan_tagrefs_bounded(map, root, 0xA0, &[b"rmop", b"rmt2", b"rmdf"])
            .into_iter()
            .map(|(_, _, n)| n)
            .next()
    };

    let bitmaps: Vec<String> = scan_tagrefs_bounded(map, root, 0xB0, &[b"bitm"])
        .into_iter()
        .map(|(_, _, n)| n)
        .collect();

    let scale_hint = f32_at(&map.data, root.saturating_add(0x34))
        .filter(|v| v.is_finite() && *v > 0.01 && *v <= 100.0)
        .unwrap_or(1.0);

    let suggested = suggest_niagara_template(&gs, &entry.name).to_string();
    Some(ReachVfxDescriptor {
        datum,
        group: gs,
        tag_path: entry.name.clone(),
        shader_ref,
        event_count: 1,
        part_count: 1,
        parts: Vec::new(),
        bitmaps,
        suggested_niagara: suggested,
        scale_hint,
    })
}

/// Collect all Reach VFX descriptors across `effe`, `prt3`, `beam`, `cntl`, and `ltvl`.
pub fn collect_vfx_descriptors(map: &CacheFile) -> Vec<ReachVfxDescriptor> {
    let mut out = Vec::new();
    for t in map.tags.iter().filter(|t| t.group == Group::new(b"effe")) {
        if let Some(d) = parse_effect(map, t.datum) {
            out.push(d);
        }
    }
    for grp in [b"prt3", b"beam", b"cntl", b"ltvl"] {
        let g = Group::new(grp);
        for t in map.tags.iter().filter(|t| t.group == g) {
            if let Some(d) = parse_emitter(map, t.datum) {
                out.push(d);
            }
        }
    }
    out
}

/// Build [`VfxEmitterHintIr`] summaries from Reach `effe`/`prt3`/`beam`/`cntl`/`ltvl` tags.
pub fn collect_vfx_hints(map: &CacheFile) -> Vec<VfxEmitterHintIr> {
    let mut counts: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    for desc in collect_vfx_descriptors(map) {
        let key = (desc.group, desc.tag_path);
        let entry = counts.entry(key).or_insert((0, desc.suggested_niagara));
        entry.0 += desc.part_count.max(1);
    }
    counts
        .into_iter()
        .map(|((tag_class, source_name), (instance_count, suggested))| VfxEmitterHintIr {
            source_name,
            tag_class,
            instance_count,
            suggested_niagara: Some(suggested),
        })
        .collect()
}
