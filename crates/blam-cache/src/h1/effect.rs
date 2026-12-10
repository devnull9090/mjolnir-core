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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawn_rate: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_scale: Option<f32>,
}

fn bounded_range_avg(a: f32, b: f32, lo: f32, hi: f32) -> Option<f32> {
    let valid = |v: f32| v.is_finite() && v >= lo && v <= hi;
    match (valid(a), valid(b)) {
        (true, true) => Some((a + b) * 0.5),
        (true, false) => Some(a),
        (false, true) => Some(b),
        (false, false) => None,
    }
}

fn part_params(map: &CacheFile, part_datum: u32) -> (Option<f32>, Option<f32>) {
    let Some((entry, root)) = map.tag(part_datum) else {
        return (None, None);
    };
    if entry.group != Group::new(b"part") {
        return (None, None);
    }
    // Empirically verified on H1 `part`: lifespan min/max @ +0x38/+0x3C, sprite scale @ +0x74/+0x78.
    let lifetime = bounded_range_avg(root.f32(0x38), root.f32(0x3C), 0.01, 120.0);
    let sprite_scale = bounded_range_avg(root.f32(0x74), root.f32(0x78), 0.01, 50.0);
    (lifetime, sprite_scale)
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

    let mut lifetime: Option<f32> = None;
    let mut sprite_scale: Option<f32> = None;
    let mut particle_rate_sum: f32 = 0.0;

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
                    if lifetime.is_none() || sprite_scale.is_none() {
                        let (lt, sc) = part_params(map, r.datum);
                        if lifetime.is_none() {
                            lifetime = lt;
                        }
                        if sprite_scale.is_none() {
                            sprite_scale = sc;
                        }
                    }
                }
            }
        }
        for pt in ev.block(0x38, 0xE8).iter().take(MAX_EVENT_PARTS) {
            let cnt = pt.u16(0x48);
            if cnt > 0 {
                particle_rate_sum += f32::from(cnt);
            }
            if let Some(r) = pt.tagref(0x54) {
                if seen_parts.insert(r.datum) {
                    let tag_path = map.entry(r.datum).map(|e| e.name.clone()).unwrap_or_default();
                    parts.push(H1EffectPart {
                        group: r.group.name(),
                        tag_path,
                        datum: r.datum,
                    });
                    collect_part_bitmaps(map, r.datum, &mut bitmaps, &mut seen_bitm);
                    if lifetime.is_none() || sprite_scale.is_none() {
                        let (lt, sc) = part_params(map, r.datum);
                        if lifetime.is_none() {
                            lifetime = lt;
                        }
                        if sprite_scale.is_none() {
                            sprite_scale = sc;
                        }
                    }
                }
            }
        }
    }

    let spawn_rate = if particle_rate_sum > 0.0 {
        Some(particle_rate_sum.clamp(1.0, 5000.0))
    } else {
        None
    };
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
        lifetime,
        spawn_rate,
        sprite_scale,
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
    let (lifetime, sprite_scale) = if gs == "part" {
        part_params(map, datum)
    } else {
        (None, None)
    };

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
        lifetime,
        spawn_rate: None,
        sprite_scale,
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

    #[test]
    fn extract_h1_part_and_effe_parameters() {
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let tags_size = 40 + 2 * 32;
        let names = b"effects\\test\\spark_burst\0effects\\particles\\spark\0";
        let names_rel = tags_size;

        let effe_rel = (names_rel + names.len() + 3) & !3;
        let ev_rel = effe_rel + 0x100;
        let pt_rel = ev_rel + 0x60;
        let part_rel = pt_rel + 0x100;
        let meta_size = part_rel + 0x180;

        let mut data = vec![0u8; index_off + meta_size];
        let total_len = data.len() as u32;
        data[0..4].copy_from_slice(b"daeh");
        data[4..8].copy_from_slice(&609u32.to_le_bytes());
        data[8..12].copy_from_slice(&total_len.to_le_bytes());
        data[0x10..0x14].copy_from_slice(&(index_off as u32).to_le_bytes());
        data[0x14..0x18].copy_from_slice(&(meta_size as u32).to_le_bytes());
        data[0x7FC..0x800].copy_from_slice(b"toof");

        let tag_arr_va = vbase + 40;
        data[index_off..index_off + 4].copy_from_slice(&tag_arr_va.to_le_bytes());
        data[index_off + 4..index_off + 8].copy_from_slice(&0xE174_0001u32.to_le_bytes());
        data[index_off + 12..index_off + 16].copy_from_slice(&2u32.to_le_bytes());
        data[index_off + 36..index_off + 40].copy_from_slice(b"sgat");
        data[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);

        let name_va = |needle: &[u8]| -> u32 {
            let pos = names.windows(needle.len()).position(|w| w == needle).unwrap();
            vbase + (names_rel + pos) as u32
        };

        let entries: [(&[u8; 4], u32, &[u8], usize); 2] = [
            (b"effe", 0xE174_0001, b"effects\\test\\spark_burst", effe_rel),
            (b"trap", 0xE175_0002, b"effects\\particles\\spark", part_rel),
        ];
        for (i, (g, datum, nm, rel)) in entries.into_iter().enumerate() {
            let te = index_off + 40 + i * 32;
            data[te..te + 4].copy_from_slice(g);
            data[te + 12..te + 16].copy_from_slice(&datum.to_le_bytes());
            data[te + 16..te + 20].copy_from_slice(&name_va(nm).to_le_bytes());
            data[te + 20..te + 24].copy_from_slice(&(vbase + rel as u32).to_le_bytes());
        }

        let va = |rel: usize| vbase + rel as u32;
        let off = |rel: usize| index_off + rel;
        let w_u32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let w_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let w_tagref = |b: &mut [u8], o: usize, grp: &[u8; 4], datum: u32| {
            let mut rev = *grp;
            rev.reverse();
            b[o..o + 4].copy_from_slice(&rev);
            b[o + 12..o + 16].copy_from_slice(&datum.to_le_bytes());
        };

        w_u32(&mut data, off(effe_rel) + 0x34, 1);
        w_u32(&mut data, off(effe_rel) + 0x38, va(ev_rel));
        w_u32(&mut data, off(ev_rel) + 0x38, 1);
        w_u32(&mut data, off(ev_rel) + 0x3C, va(pt_rel));
        w_u16(&mut data, off(pt_rel) + 0x48, 24);
        w_tagref(&mut data, off(pt_rel) + 0x54, b"part", 0xE175_0002);
        w_f32(&mut data, off(part_rel) + 0x38, 1.0);
        w_f32(&mut data, off(part_rel) + 0x3C, 2.0);
        w_f32(&mut data, off(part_rel) + 0x74, 1.5);
        w_f32(&mut data, off(part_rel) + 0x78, 2.5);

        let map = CacheFile::from_bytes("synthetic_vfx.map".into(), data).expect("parse synthetic vfx");
        let p = parse_emitter(&map, 0xE175_0002).expect("part emitter");
        assert!((p.lifetime.unwrap() - 1.5).abs() < 1e-6);
        assert!((p.sprite_scale.unwrap() - 2.0).abs() < 1e-6);

        let e = parse_effect(&map, 0xE174_0001).expect("effe descriptor");
        assert!((e.lifetime.unwrap() - 1.5).abs() < 1e-6);
        assert!((e.sprite_scale.unwrap() - 2.0).abs() < 1e-6);
        assert!((e.spawn_rate.unwrap() - 24.0).abs() < 1e-6);
    }
}
