//! Halo 2 MCC VFX tag extraction (`effe`, `prt3`, `pctl`, `cont`, `tdtl`, `mgs2`)
//! and object attachment sockets (`obje + 0x94`, stride `0x18`).

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::h2::props::references;
use crate::h2::{Cache, Group, Tag};
use crate::ir::VfxEmitterHintIr;

const MAX_EFFECT_EVENTS: usize = 64;
const MAX_VFX_TAGS: usize = 512;

/// One referenced particle/emitter/lens/decal part inside a Halo 2 `effe` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H2EffectPart {
    pub group: String,
    pub tag_path: String,
    pub datum: u32,
}

/// Extracted summary of a Halo 2 `effe`, `prt3`, `pctl`, `cont`, `tdtl`, or `mgs2` tag.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct H2VfxDescriptor {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub locations: Vec<String>,
    pub event_count: usize,
    pub part_count: usize,
    pub parts: Vec<H2EffectPart>,
    pub bitmaps: Vec<String>,
    pub suggested_niagara: String,
    pub scale_hint: f32,
}

fn collect_refs(
    cache: &Cache,
    tag: &Tag<'_>,
    parts: &mut Vec<H2EffectPart>,
    seen_datums: &mut HashSet<u32>,
    bitmaps: &mut Vec<String>,
    seen_bitm: &mut HashSet<String>,
) {
    for b in references(cache, tag, b"bitm") {
        let name = b.name().to_string();
        if !name.is_empty() && seen_bitm.insert(name.clone()) {
            bitmaps.push(name);
        }
    }
    for grp in [b"prt3", b"pctl", b"cont", b"tdtl", b"mgs2", b"lens", b"jpt!"] {
        let g = Group::new(grp);
        for sub in references(cache, tag, grp) {
            if seen_datums.insert(sub.entry.datum) {
                parts.push(H2EffectPart {
                    group: g.name(),
                    tag_path: sub.name().to_string(),
                    datum: sub.entry.datum,
                });
                for b in references(cache, &sub, b"bitm") {
                    let name = b.name().to_string();
                    if !name.is_empty() && seen_bitm.insert(name.clone()) {
                        bitmaps.push(name);
                    }
                }
            }
        }
    }
}

/// Parse one Halo 2 `effe` tag descriptor with bounds-checked block and ref scans.
pub fn parse_effect(cache: &Cache, tag: &Tag<'_>) -> Option<H2VfxDescriptor> {
    if tag.entry.group != Group::new(b"effe") {
        return None;
    }
    let locations: Vec<String> = tag
        .root
        .block(0x10, 0x04)
        .iter()
        .take(MAX_EFFECT_EVENTS)
        .map(|l| l.sid(0x00).to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let events = tag.root.block(0x18, 0x38);
    let mut parts = Vec::new();
    let mut seen_datums = HashSet::new();
    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();
    collect_refs(cache, tag, &mut parts, &mut seen_datums, &mut bitmaps, &mut seen_bitm);

    let tag_path = tag.name().to_string();
    let suggested = crate::reach::effect::suggest_niagara_template("effe", &tag_path).to_string();
    Some(H2VfxDescriptor {
        datum: tag.entry.datum,
        group: "effe".into(),
        tag_path,
        locations,
        event_count: events.count.min(MAX_EFFECT_EVENTS),
        part_count: parts.len(),
        parts,
        bitmaps,
        suggested_niagara: suggested,
        scale_hint: 1.0,
    })
}

/// Parse one Halo 2 standalone `prt3`, `pctl`, `cont`, `tdtl`, or `mgs2` tag descriptor.
pub fn parse_emitter(cache: &Cache, tag: &Tag<'_>) -> Option<H2VfxDescriptor> {
    let gs = tag.entry.group.name();
    if !matches!(gs.as_str(), "prt3" | "pctl" | "cont" | "tdtl" | "mgs2") {
        return None;
    }
    let mut bitmaps = Vec::new();
    let mut seen_bitm = HashSet::new();
    for b in references(cache, tag, b"bitm") {
        let name = b.name().to_string();
        if !name.is_empty() && seen_bitm.insert(name.clone()) {
            bitmaps.push(name);
        }
    }
    let tag_path = tag.name().to_string();
    let suggested = crate::reach::effect::suggest_niagara_template(&gs, &tag_path).to_string();
    Some(H2VfxDescriptor {
        datum: tag.entry.datum,
        group: gs,
        tag_path,
        locations: Vec::new(),
        event_count: 1,
        part_count: 1,
        parts: Vec::new(),
        bitmaps,
        suggested_niagara: suggested,
        scale_hint: 1.0,
    })
}

/// Collect all Halo 2 VFX descriptors across scenario-local `effe`, `prt3`, `pctl`, `cont`, `tdtl`, `mgs2` tags.
pub fn collect_vfx_descriptors(cache: &Cache) -> Vec<H2VfxDescriptor> {
    let mut out = Vec::new();
    let map = &cache.map;
    for entry in map.tags.iter().filter(|t| t.group == Group::new(b"effe")).take(MAX_VFX_TAGS) {
        if let Some(tag) = cache.tag(map, entry.datum) {
            if let Some(d) = parse_effect(cache, &tag) {
                out.push(d);
            }
        }
    }
    for grp in [b"prt3", b"pctl", b"cont", b"tdtl", b"mgs2"] {
        let g = Group::new(grp);
        for entry in map.tags.iter().filter(|t| t.group == g).take(MAX_VFX_TAGS) {
            if let Some(tag) = cache.tag(map, entry.datum) {
                if let Some(d) = parse_emitter(cache, &tag) {
                    out.push(d);
                }
            }
        }
    }
    out
}

/// Build [`VfxEmitterHintIr`] summaries from Halo 2 VFX tags.
pub fn collect_vfx_hints(cache: &Cache) -> Vec<VfxEmitterHintIr> {
    let mut counts: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    for desc in collect_vfx_descriptors(cache) {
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

/// Extract static VFX attachment descriptor records on an H2 `obje` (`+0x94`, stride `0x18`).
pub fn object_vfx_refs<'c>(cache: &'c Cache, object: &Tag<'c>) -> Vec<(String, &'c str, Tag<'c>)> {
    let mut out = Vec::new();
    for a in object.root.block(0x94, 0x18).iter() {
        let Some(r) = a.tagref(0x00) else { continue };
        let gname = r.group.name();
        if !matches!(gname.as_str(), "effe" | "prt3" | "pctl" | "cont" | "tdtl" | "mgs2") {
            continue;
        }
        let Some(tag) = cache.follow(r) else { continue };
        out.push((gname, a.sid(0x08), tag));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn optional_live_h2_zanzibar_vfx_decode() {
        let p = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11\zanzibar.map",
        );
        if !p.is_file() {
            return;
        }
        let cache = Cache::open(p, None).expect("open zanzibar.map");
        let descs = collect_vfx_descriptors(&cache);
        assert!(descs.iter().any(|d| d.group == "effe"), "expected H2 effe descriptors");
        assert!(descs.iter().any(|d| d.group == "prt3"), "expected H2 prt3 descriptors");
        let hints = collect_vfx_hints(&cache);
        assert!(!hints.is_empty());
    }
}
