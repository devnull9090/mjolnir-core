//! Protected Halo 1 / Custom Edition map tag repair.
//!
//! Community tools such as HEK+ / ZTeam (`ztpt`) / Prometheus tag protectors
//! obfuscate tag index entries in two ways while leaving compiled tag metadata
//! structs and `TagRef` pointers intact for the Halo engine:
//! 1. Corrupting tag group fourccs (for example `ztpt`) and/or `parent`/`grandparent`.
//! 2. Replacing tag names with blanks, `<protected>`, garbage bytes, or
//!    duplicate dummy strings across hundreds of entries.
//!
//! [`repair`] reconstructs original tag groups from scenario/BSP references and
//! 16-byte `TagRef`s in tag metadata, fixes canonical parent/grandparent groups,
//! restores stock external `bitm` names from `bitmaps.map` (plus optional
//! unambiguous `reference_maps` singletons), synthesizes deterministic unique
//! `protected/<group>/<idx>` names for remaining obscured entries, and
//! deduplicates any colliding `(group, name)` pairs.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::h1::cache::{BitmapsFile, CacheFile, Group};

const GROUP_NONE: Group = Group([0xFF, 0xFF, 0xFF, 0xFF]);

/// Complete set of Halo 1 / Custom Edition tag group codes (4 ASCII chars).
const KNOWN_H1_GROUPS: &[[u8; 4]] = &[
    *b"actr", *b"actv", *b"ant!", *b"antr", *b"bipd", *b"bitm", *b"boom", *b"cdmg", *b"coll",
    *b"colo", *b"cont", *b"ctrl", *b"deca", *b"DeLa", *b"devc", *b"devi", *b"dobc", *b"effe",
    *b"elec", *b"eqip", *b"flag", *b"fog ", *b"font", *b"foot", *b"garb", *b"glw!", *b"grhi",
    *b"hmt ", *b"hud#", *b"hudg", *b"item", *b"itmc", *b"jpt!", *b"lens", *b"lifi", *b"ligh",
    *b"lsnd", *b"mach", *b"matg", *b"metr", *b"mgs2", *b"mod2", *b"mode", *b"mply", *b"ngpr",
    *b"obje", *b"part", *b"pctl", *b"phys", *b"plac", *b"pphy", *b"proj", *b"rain", *b"sbsp",
    *b"scen", *b"scex", *b"schi", *b"scnr", *b"senv", *b"sgla", *b"shdr", *b"sky ", *b"smet",
    *b"snd!", *b"snde", *b"soso", *b"sotr", *b"Soul", *b"spla", *b"ssce", *b"str#", *b"swat",
    *b"tagc", *b"trak", *b"udlg", *b"unhi", *b"unit", *b"ustr", *b"vcky", *b"vehi", *b"weap",
    *b"wind", *b"wphi", *b"yelo",
];

/// Summary of repairs performed on a protected or obfuscated Halo 1 `.map`.
#[derive(Debug, Clone, Default)]
pub struct RepairReport {
    pub protected_detected: bool,
    pub classes_recovered: usize,
    pub names_recovered: usize,
    pub names_synthesized: usize,
    pub names_deduplicated: usize,
    pub unresolved_classes: usize,
}

fn is_known_group(g: Group) -> bool {
    KNOWN_H1_GROUPS.contains(&g.0)
}

fn is_empty_group(g: Group) -> bool {
    g == GROUP_NONE || g.0 == [0, 0, 0, 0] || g.0 == *b"    "
}

fn canonical_parents(g: Group) -> (Group, Group) {
    match &g.0 {
        b"bipd" | b"vehi" => (Group::new(b"unit"), Group::new(b"obje")),
        b"weap" | b"eqip" | b"garb" => (Group::new(b"item"), Group::new(b"obje")),
        b"mach" | b"ctrl" | b"lifi" => (Group::new(b"devi"), Group::new(b"obje")),
        b"scen" | b"proj" | b"ssce" | b"plac" => (Group::new(b"obje"), GROUP_NONE),
        b"unit" | b"item" | b"devi" => (Group::new(b"obje"), GROUP_NONE),
        b"senv" | b"soso" | b"sotr" | b"schi" | b"scex" | b"sgla" | b"smet" | b"spla" | b"swat" => {
            (Group::new(b"shdr"), GROUP_NONE)
        }
        _ => (GROUP_NONE, GROUP_NONE),
    }
}

fn is_obscured_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "<protected>"
        || lower == "protected"
        || lower.starts_with("<protect")
        || lower == "<zteam>"
        || lower.starts_with("<zt")
        || (trimmed.starts_with('<') && trimmed.ends_with('>'))
    {
        return true;
    }
    // Check for replacement characters, non-printable bytes, or Windows-illegal filename symbols
    // injected by map protectors (`<`, `>`, `:`, `"`, `|`, `?`, `*`).
    trimmed.bytes().any(|b| {
        b < 0x20 || b == 0x7F || b >= 0x80 || matches!(b, b'<' | b'>' | b':' | b'"' | b'|' | b'?' | b'*')
    }) || trimmed.contains('\u{FFFD}')
}

fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn scan_tagrefs_in_range(
    map: &CacheFile,
    start: usize,
    end: usize,
    meta_va_start: u32,
    meta_va_end: u32,
    votes: &mut HashMap<usize, HashMap<Group, usize>>,
) {
    let end = end.min(map.data.len());
    if start + 16 > end {
        return;
    }
    let mut pos = start;
    while pos + 16 <= end {
        let raw_g = [
            map.data[pos],
            map.data[pos + 1],
            map.data[pos + 2],
            map.data[pos + 3],
        ];
        let grp = Group::from_disk(raw_g);
        if is_known_group(grp) {
            let name_va = u32_le(&map.data, pos + 4).unwrap_or(u32::MAX);
            let path_len = u32_le(&map.data, pos + 8).unwrap_or(u32::MAX);
            let datum = u32_le(&map.data, pos + 12).unwrap_or(0);
            let valid_name_va = name_va == 0 || (name_va >= meta_va_start && name_va < meta_va_end);
            if valid_name_va && path_len <= 256 {
                if let Some(idx) = map.entry_index(datum) {
                    *votes
                        .entry(idx)
                        .or_default()
                        .entry(grp)
                        .or_insert(0) += 1;
                }
            }
        }
        pos += 4;
    }
}

fn collect_reference_singletons(ref_dir: &Path) -> HashMap<(Group, String), String> {
    // Only harvest singleton names per group (`matg`, `hudg`, `vcky`, `mply`, etc.)
    // when unambiguous across stock maps on disk.
    let mut candidates: HashMap<(Group, String), HashSet<String>> = HashMap::new();
    let Ok(rd) = std::fs::read_dir(ref_dir) else {
        return HashMap::new();
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("map") {
            continue;
        }
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if fname == "bitmaps.map" || fname == "sounds.map" || fname == "loc.map" {
            continue;
        }
        let Ok(cf) = CacheFile::open(&path) else {
            continue;
        };
        let mut group_counts: HashMap<Group, usize> = HashMap::new();
        for t in &cf.tags {
            if is_known_group(t.group) && !is_obscured_name(&t.name) {
                *group_counts.entry(t.group).or_insert(0) += 1;
            }
        }
        for t in &cf.tags {
            if group_counts.get(&t.group).copied() == Some(1) && !is_obscured_name(&t.name) {
                candidates
                    .entry((t.group, t.name.clone()))
                    .or_default()
                    .insert(cf.header.name.clone());
            }
        }
    }
    // Map group -> unique tag name if only one distinct tag name exists for that singleton group across refs.
    let mut by_group: HashMap<Group, HashSet<String>> = HashMap::new();
    for ((g, name), _) in candidates {
        by_group.entry(g).or_default().insert(name);
    }
    let mut out = HashMap::new();
    for (g, names) in by_group {
        if names.len() == 1 {
            if let Some(only) = names.into_iter().next() {
                out.insert((g, String::new()), only);
            }
        }
    }
    out
}

/// Detect and repair obscured/protected tag classes, parent links, and tag names in `map`.
pub fn repair(
    map: &mut CacheFile,
    bitmaps: Option<&BitmapsFile>,
    _sounds_names: Option<&[String]>,
    reference_maps: Option<&Path>,
) -> RepairReport {
    let mut report = RepairReport::default();
    if map.tags.is_empty() {
        return report;
    }

    let unknown_count = map
        .tags
        .iter()
        .filter(|t| !is_known_group(t.group))
        .count();
    let obscured_name_count = map
        .tags
        .iter()
        .filter(|t| is_obscured_name(&t.name))
        .count();

    let mut dup_check: HashMap<(Group, String), usize> = HashMap::new();
    for t in &map.tags {
        if !is_obscured_name(&t.name) {
            *dup_check
                .entry((t.group, t.name.to_ascii_lowercase()))
                .or_insert(0) += 1;
        }
    }
    let dup_names = dup_check.values().filter(|&&c| c > 1).count();

    if unknown_count == 0 && obscured_name_count == 0 && dup_names == 0 {
        return report;
    }
    report.protected_detected = true;

    // Step 1: Recover corrupted tag classes (`ztpt`, `XXXX`, etc.) when any are unknown.
    if unknown_count > 0 {
        let mut forced: HashMap<usize, Group> = HashMap::new();
        if let Some(scnr_idx) = map.entry_index(map.scenario_datum) {
            if !is_known_group(map.tags[scnr_idx].group) {
                forced.insert(scnr_idx, Group::new(b"scnr"));
            }
        }

        // Inspect scenario `sbsp` block (`scnr + 0x5A4`, stride `0x20`) to mark all `sbsp`
        // datums directly and gather BSP binary spans for TagRef scanning.
        let mut bsp_spans: Vec<(usize, usize)> = Vec::new();
        if let Some((_, scnr)) = map.tag(map.scenario_datum) {
            for bsp in scnr.block(0x5A4, 0x20).iter() {
                let off = bsp.u32(0x00) as usize;
                let sz = bsp.u32(0x04) as usize;
                if let Some(datum) = Some(bsp.u32(0x1C)).filter(|&d| d != 0 && d != u32::MAX) {
                    if let Some(idx) = map.entry_index(datum) {
                        if !is_known_group(map.tags[idx].group) {
                            forced.insert(idx, Group::new(b"sbsp"));
                        }
                    }
                }
                if sz > 0 && off < map.data.len() {
                    bsp_spans.push((off, off.saturating_add(sz).min(map.data.len())));
                }
            }
        }

        let meta_start = map.header.index_offset as usize;
        let meta_end = meta_start
            .saturating_add(map.header.meta_size as usize)
            .min(map.data.len());
        let meta_va_start = map.virtual_base;
        let meta_va_end = meta_va_start.saturating_add(map.header.meta_size);

        let mut votes: HashMap<usize, HashMap<Group, usize>> = HashMap::new();
        scan_tagrefs_in_range(
            map,
            meta_start,
            meta_end,
            meta_va_start,
            meta_va_end,
            &mut votes,
        );
        for (bsp_off, bsp_end) in bsp_spans {
            scan_tagrefs_in_range(
                map,
                bsp_off,
                bsp_end,
                meta_va_start,
                meta_va_end,
                &mut votes,
            );
        }

        for (i, t) in map.tags.iter_mut().enumerate() {
            if is_known_group(t.group) {
                continue;
            }
            let recovered = forced.get(&i).copied().or_else(|| {
                votes.get(&i).and_then(|counts| {
                    counts
                        .iter()
                        .max_by(|a, b| a.1.cmp(b.1).then_with(|| a.0 .0.cmp(&b.0 .0)))
                        .map(|(&g, _)| g)
                })
            });
            if let Some(grp) = recovered {
                t.group = grp;
                report.classes_recovered += 1;
            } else {
                report.unresolved_classes += 1;
            }
        }
    }

    // Step 2: Fix canonical parent/grandparent groups whenever corrupted or missing.
    for t in &mut map.tags {
        if is_known_group(t.group) {
            let (p, gp) = canonical_parents(t.group);
            if p != GROUP_NONE && (is_empty_group(t.parent) || !is_known_group(t.parent)) {
                t.parent = p;
            }
            if gp != GROUP_NONE
                && (is_empty_group(t.grandparent) || !is_known_group(t.grandparent))
            {
                t.grandparent = gp;
            }
        }
    }

    // Step 3: Recover names for obscured/blanked entries and deduplicate collisions.
    let singletons = if obscured_name_count > 0 {
        reference_maps
            .map(collect_reference_singletons)
            .unwrap_or_default()
    } else {
        HashMap::new()
    };

    let scenario_datum = map.scenario_datum;
    let map_name = map.header.name.clone();
    let is_mcc = map.header.is_mcc;
    let vbase = map.virtual_base;

    for i in 0..map.tags.len() {
        let obscured = is_obscured_name(&map.tags[i].name);
        if !obscured {
            continue;
        }
        let t = &map.tags[i];
        let mut restored: Option<String> = None;
        if t.datum == scenario_datum && t.group == Group::new(b"scnr") && !map_name.is_empty() {
            restored = Some(format!("levels\\{map_name}\\{map_name}"));
        } else if !is_mcc
            && t.externally_indexed
            && t.data_va < vbase
            && t.group == Group::new(b"bitm")
        {
            if let Some(bm_name) = bitmaps.and_then(|b| b.entry_name(t.data_va as usize)) {
                if !bm_name.is_empty() {
                    restored = Some(bm_name.to_string());
                }
            }
        }
        if restored.is_none() {
            if let Some(s) = singletons.get(&(t.group, String::new())) {
                restored = Some(s.clone());
            }
        }
        if let Some(name) = restored {
            map.tags[i].name = name;
            report.names_recovered += 1;
        } else {
            let grp = if is_known_group(map.tags[i].group) {
                map.tags[i].group.name()
            } else {
                "unknown".to_string()
            };
            map.tags[i].name = format!("protected\\{grp}\\tag_{:04}", i);
            report.names_synthesized += 1;
        }
    }

    // Step 4: Guarantee unique `(group, lowercase_name)` across all entries.
    let mut seen: HashSet<(Group, String)> = HashSet::with_capacity(map.tags.len());
    for i in 0..map.tags.len() {
        let g = map.tags[i].group;
        let base = map.tags[i].name.clone();
        let key = (g, base.to_ascii_lowercase());
        if !seen.insert(key) {
            let mut suffix = i;
            let candidate = loop {
                let cand = format!("{base}__{suffix}");
                if seen.insert((g, cand.to_ascii_lowercase())) {
                    break cand;
                }
                suffix = suffix.saturating_add(1);
            };
            map.tags[i].name = candidate;
            report.names_deduplicated += 1;
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_parents_and_obscured_detection() {
        assert!(is_obscured_name(""));
        assert!(is_obscured_name("<protected>"));
        assert!(is_obscured_name("protected"));
        assert!(is_obscured_name("<zteam>"));
        assert!(!is_obscured_name(r"weapons\assault rifle\assault rifle"));

        let (p, gp) = canonical_parents(Group::new(b"weap"));
        assert_eq!(p, Group::new(b"item"));
        assert_eq!(gp, Group::new(b"obje"));

        let (p2, _) = canonical_parents(Group::new(b"soso"));
        assert_eq!(p2, Group::new(b"shdr"));
    }

    #[test]
    fn synthetic_ztpt_and_zteam_repair_recovers_groups_and_dedups_names() {
        // Build a synthetic minimal H1 609 cache in memory with 3 tags:
        // [0] scnr (group='ztpt', name='<zteam>') holding one TagRef to tag [1] ('weap')
        // [1] weap (group='ztpt', name='<zteam>') holding one TagRef to tag [2] ('mod2')
        // [2] mod2 (group='ztpt', name='<protected>')
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let scnr_datum = 0xE174_0000u32;
        let weap_datum = 0xE175_0001u32;
        let mod2_datum = 0xE176_0002u32;

        let tags_size = 40 + 3 * 32;
        let names_rel = tags_size;
        let names = b"<zteam>\0<protected>\0";
        let scnr_rel = (names_rel + names.len() + 3) & !3;
        let weap_rel = scnr_rel + 0x600;
        let mod2_rel = weap_rel + 0x100;
        let meta_size = mod2_rel + 0x100;

        let mut buf = vec![0u8; index_off + meta_size];
        let total_len = buf.len() as u32;
        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&609u32.to_le_bytes());
        buf[8..12].copy_from_slice(&total_len.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(index_off as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(meta_size as u32).to_le_bytes());
        buf[0x20..0x24].copy_from_slice(b"test");
        buf[0x7FC..0x800].copy_from_slice(b"toof");

        let tag_arr_va = vbase + 40;
        buf[index_off..index_off + 4].copy_from_slice(&tag_arr_va.to_le_bytes());
        buf[index_off + 4..index_off + 8].copy_from_slice(&scnr_datum.to_le_bytes());
        buf[index_off + 12..index_off + 16].copy_from_slice(&3u32.to_le_bytes());
        buf[index_off + 36..index_off + 40].copy_from_slice(b"sgat");

        buf[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);
        let zteam_va = vbase + names_rel as u32;
        let prot_va = zteam_va + 8;

        for (i, (datum, nva, rrel)) in [
            (scnr_datum, zteam_va, scnr_rel),
            (weap_datum, zteam_va, weap_rel),
            (mod2_datum, prot_va, mod2_rel),
        ]
        .into_iter()
        .enumerate()
        {
            let o = index_off + 40 + i * 32;
            buf[o..o + 4].copy_from_slice(b"tptz");
            buf[o + 4..o + 8].copy_from_slice(b"tptz");
            buf[o + 8..o + 12].copy_from_slice(b"tptz");
            buf[o + 12..o + 16].copy_from_slice(&datum.to_le_bytes());
            buf[o + 16..o + 20].copy_from_slice(&nva.to_le_bytes());
            buf[o + 20..o + 24].copy_from_slice(&(vbase + rrel as u32).to_le_bytes());
        }

        // Write valid TagRef in scnr -> weap and weap -> mod2 (with nonzero path_len).
        let tr1 = index_off + scnr_rel;
        buf[tr1..tr1 + 4].copy_from_slice(b"paew");
        buf[tr1 + 4..tr1 + 8].copy_from_slice(&zteam_va.to_le_bytes());
        buf[tr1 + 8..tr1 + 12].copy_from_slice(&7u32.to_le_bytes());
        buf[tr1 + 12..tr1 + 16].copy_from_slice(&weap_datum.to_le_bytes());

        let tr2 = index_off + weap_rel;
        buf[tr2..tr2 + 4].copy_from_slice(b"2dom");
        buf[tr2 + 4..tr2 + 8].copy_from_slice(&0u32.to_le_bytes());
        buf[tr2 + 8..tr2 + 12].copy_from_slice(&0u32.to_le_bytes());
        buf[tr2 + 12..tr2 + 16].copy_from_slice(&mod2_datum.to_le_bytes());

        let mut map = CacheFile::from_bytes("prot.map".into(), buf).expect("parse synthetic");
        let rep = repair(&mut map, None, None, None);
        assert!(rep.protected_detected);
        assert_eq!(rep.classes_recovered, 3);
        assert_eq!(rep.unresolved_classes, 0);
        assert_eq!(map.tags[0].group, Group::new(b"scnr"));
        assert_eq!(map.tags[1].group, Group::new(b"weap"));
        assert_eq!(map.tags[1].parent, Group::new(b"item"));
        assert_eq!(map.tags[1].grandparent, Group::new(b"obje"));
        assert_eq!(map.tags[2].group, Group::new(b"mod2"));
        assert!(!map.tags.iter().any(|t| is_obscured_name(&t.name)));
        assert_eq!(map.tags[0].name, r"levels\test\test");
    }

    #[test]
    fn dedup_avoids_colliding_with_existing_suffixed_name() {
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let names = b"levels\\test\\dup\0levels\\test\\dup__2\0";
        let tags_size = 40 + 3 * 32;
        let names_rel = tags_size;
        let scnr_rel = (names_rel + names.len() + 3) & !3;
        let meta_size = scnr_rel + 0x20;
        let mut buf = vec![0u8; index_off + meta_size];
        let total_len = buf.len() as u32;
        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&609u32.to_le_bytes());
        buf[8..12].copy_from_slice(&total_len.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(index_off as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(meta_size as u32).to_le_bytes());
        buf[0x7FC..0x800].copy_from_slice(b"toof");
        buf[index_off..index_off + 4].copy_from_slice(&(vbase + 40).to_le_bytes());
        buf[index_off + 4..index_off + 8].copy_from_slice(&0xE174_0000u32.to_le_bytes());
        buf[index_off + 12..index_off + 16].copy_from_slice(&3u32.to_le_bytes());
        buf[index_off + 36..index_off + 40].copy_from_slice(b"sgat");
        buf[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);

        let nva = |off: usize| (vbase + (names_rel + off) as u32).to_le_bytes();
        // Entries 0 and 2 share `levels\test\dup`; entry 1 already holds `levels\test\dup__2`,
        // so entry 2 must skip `__2` and take `__3`.
        for (i, n_off) in [0usize, 16usize, 0usize].into_iter().enumerate() {
            let te = index_off + 40 + i * 32;
            buf[te..te + 4].copy_from_slice(b"rncs");
            buf[te + 12..te + 16].copy_from_slice(&(0xE174_0000u32 + i as u32).to_le_bytes());
            buf[te + 16..te + 20].copy_from_slice(&nva(n_off));
            buf[te + 20..te + 24].copy_from_slice(&(vbase + scnr_rel as u32).to_le_bytes());
        }
        let mut map = CacheFile::from_bytes("dup_test.map".into(), buf).expect("parse synthetic");
        let rep = repair(&mut map, None, None, None);
        assert_eq!(rep.names_deduplicated, 1);
        let lower: HashSet<String> = map.tags.iter().map(|t| t.name.to_ascii_lowercase()).collect();
        assert_eq!(lower.len(), 3);
    }
}
