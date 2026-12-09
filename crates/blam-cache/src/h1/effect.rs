//! Halo 1 (Classic PC/CE and MCC v13) VFX tag extraction (`effe`, `part`, `pctl`, `cont`, `mgs2`).
//!
//! Empirically verified on live MCC Halo 1 maps (`timberland.map`, `deathisland.map`, `infinity.map`):
//! - `effe`: `locations` block at `+0x28` (stride `0x20`, `char[32]` marker),
//!   `events` block at `+0x34` (stride `0x44`: `parts` @ `+0x2C` stride `0x68` with TagRef `+0x18`,
//!   `particles` @ `+0x38` stride `0xE8` with `part` TagRef `+0x54`).
//! - `part`: primary sprite `bitm` TagRef at `+0x04`, secondary `bitm` TagRef at `+0xFC`.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::h1::cache::{CacheFile, Group, Struct};
use crate::ir::VfxEmitterHintIr;

const MAX_EFFECT_EVENTS: usize = 64;
const MAX_EVENT_PARTS: usize = 64;
const MAX_PART_REFS: usize = 256;

/// One referenced particle/emitter part inside a Halo 1 `effe` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H1EffectPart {
    pub group: String,
    pub tag_path: String,
    pub datum: u32,
}

/// Extracted summary of a Halo 1 `effe`, `part`, `pctl`, `cont`, or `mgs2` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H1VfxDescriptor {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub locations: Vec<String>,
    pub event_count: usize,
    pub part_count: usize,
    pub parts: Vec<H1EffectPart>,
    pub bitmaps: Vec<String>,
    pub suggested_niagara: String,
    pub scale_hint: f32,
}

fn collect_part_bitmaps(map: &CacheFile, part_datum: u32, out: &mut Vec<String>, seen: &mut HashSet<u32>) {
    let Some((entry, root)) = map.tag(part_datum) else {
        return;
    };
    if entry.group == Group::new(b"part") {
        let bitm_g = Group::new(b"bitm");
        for off in [0x04usize, 0xFCusize] {
            if let Some(bd) = root.tagref_group(off, bitm_g) {
                if seen.insert(bd) {
                    if let Some(be) = map.entry(bd).filter(|e| !e.name.is_empty()) {
                        out.push(be.name.clone());
                    }
                }
            }
        }
    } else {
        scan_bitm_refs_bounded(&root, 0x160, out, seen, map);
    }
}

fn scan_bitm_refs_bounded(
    root: &Struct<'_>,
    bytes: usize,
    out: &mut Vec<String>,
    seen: &mut HashSet<u32>,
    map: &CacheFile,
) {
    let bitm_g = Group::new(b"bitm");
    let mut off = 0usize;
    while off + 16 <= bytes && out.len() < MAX_PART_REFS {
        if let Some(bd) = root.tagref_group(off, bitm_g) {
            if seen.insert(bd) {
                if let Some(be) = map.entry(bd).filter(|e| !e.name.is_empty()) {
                    out.push(be.name.clone());
                }
            }
        }
        off += 4;
    }
}

/// Parse one Halo 1 `effe` tag descriptor with bounds-checked block reads.
pub fn parse_effect(map: &CacheFile, datum: u32) -> Option<H1VfxDescriptor> {
    let (entry, root) = map.tag(datum)?;
    if entry.group != Group::new(b"effe") {
        return None;
    }

    let locations: Vec<String> = root
        .block(0x28, 0x20)
        .iter()
        .take(MAX_EVENT_PARTS)
        .map(|l| l.cstr(0x00, 32))
        .filter(|s| !s.is_empty())
        .collect();

    let events = root.block(0x34, 0x44);
    let mut parts = Vec::new();
    let mut seen_parts = HashSet::new();
    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();

    for ev in events.iter().take(MAX_EFFECT_EVENTS) {
        for p in ev.block(0x2C, 0x68).iter().take(MAX_EVENT_PARTS) {
            if let Some(r) = p.tagref(0x18) {
                if seen_parts.insert(r.datum) {
                    let tag_path = map.entry(r.datum).map(|e| e.name.clone()).unwrap_or_default();
                    parts.push(H1EffectPart {
                        group: r.group.name(),
                        tag_path,
                        datum: r.datum,
                    });
                    collect_part_bitmaps(map, r.datum, &mut bitmaps, &mut seen_bitm);
                }
            }
        }
        for pt in ev.block(0x38, 0xE8).iter().take(MAX_EVENT_PARTS) {
            if let Some(r) = pt.tagref(0x54) {
                if seen_parts.insert(r.datum) {
                    let tag_path = map.entry(r.datum).map(|e| e.name.clone()).unwrap_or_default();
                    parts.push(H1EffectPart {
                        group: r.group.name(),
                        tag_path,
                        datum: r.datum,
                    });
                    collect_part_bitmaps(map, r.datum, &mut bitmaps, &mut seen_bitm);
                }
            }
        }
    }

    let suggested = crate::reach::effect::suggest_niagara_template("effe", &entry.name).to_string();
    Some(H1VfxDescriptor {
        datum,
        group: "effe".into(),
        tag_path: entry.name.clone(),
        locations,
        event_count: events.count,
        part_count: parts.len(),
        parts,
        bitmaps,
        suggested_niagara: suggested,
        scale_hint: 1.0,
    })
}

/// Parse one Halo 1 standalone particle/effect system (`part`, `pctl`, `cont`, `mgs2`).
pub fn parse_emitter(map: &CacheFile, datum: u32) -> Option<H1VfxDescriptor> {
    let (entry, _root) = map.tag(datum)?;
    let gs = entry.group.name();
    if !matches!(gs.as_str(), "part" | "pctl" | "cont" | "mgs2") {
        return None;
    }

    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();
    collect_part_bitmaps(map, datum, &mut bitmaps, &mut seen_bitm);

    let suggested = crate::reach::effect::suggest_niagara_template(&gs, &entry.name).to_string();
    Some(H1VfxDescriptor {
        datum,
        group: gs,
        tag_path: entry.name.clone(),
        locations: Vec::new(),
        event_count: 1,
        part_count: 1,
        parts: Vec::new(),
        bitmaps,
        suggested_niagara: suggested,
        scale_hint: 1.0,
    })
}

/// Collect all Halo 1 VFX descriptors across `effe`, `part`, `pctl`, `cont`, and `mgs2`.
pub fn collect_vfx_descriptors(map: &CacheFile) -> Vec<H1VfxDescriptor> {
    let mut out = Vec::new();
    for t in map.tags.iter().filter(|t| t.group == Group::new(b"effe")) {
        if let Some(d) = parse_effect(map, t.datum) {
            out.push(d);
        }
    }
    for grp in [b"part", b"pctl", b"cont", b"mgs2"] {
        let g = Group::new(grp);
        for t in map.tags.iter().filter(|t| t.group == g) {
            if let Some(d) = parse_emitter(map, t.datum) {
                out.push(d);
            }
        }
    }
    out
}

/// Build [`VfxEmitterHintIr`] summaries from Halo 1 `effe`/`part`/`pctl`/`cont`/`mgs2` tags.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_live_h1_timberland_and_deathisland_vfx_decode() {
        let map_dir = std::path::Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo1\maps",
        );
        let timb = map_dir.join("timberland.map");
        if timb.is_file() {
            let map = CacheFile::open(&timb).expect("open timberland.map");
            let descs = collect_vfx_descriptors(&map);
            let wf = descs
                .iter()
                .find(|d| d.group == "effe" && d.tag_path.contains("waterfall_jetspray_small"))
                .expect("waterfall_jetspray_small effe");
            assert_eq!(wf.suggested_niagara, "NS_CE_Waterfall");
            assert!(wf.locations.iter().any(|l| l == "mist"));
            assert!(
                wf.bitmaps.iter().any(|b| b.contains("waterfall_mist")),
                "expected waterfall_mist bitmap via part+0x04, got {:?}",
                wf.bitmaps
            );
        }
        let di = map_dir.join("deathisland.map");
        if di.is_file() {
            let map = CacheFile::open(&di).expect("open deathisland.map");
            let hints = collect_vfx_hints(&map);
            assert!(
                hints.iter().any(|h| h.source_name.contains("beam")),
                "expected beam VFX hints on deathisland"
            );
        }
    }
}
