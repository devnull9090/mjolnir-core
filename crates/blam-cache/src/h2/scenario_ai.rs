//! Halo 2 MCC campaign AI extraction (character palette, squad groups, squads,
//! zones/areas/firing positions, and scripting point sets).

pub use crate::h1::scenario_ai::{
    AiCharacterEntry, AiFiringPosition, AiObjective, AiPointSet, AiSquad, AiSquadGroup, AiZone,
    AiZoneArea, ScenarioAiDump,
};

use crate::h1::scenario_ai::{clean_f32, clean_vec3, short_tag_name};
use crate::h1::script::cstr_lossy;
use crate::h2::cache::CacheFile;
use crate::h2::script::{block_checked, f32_checked, i16_checked, slice_at, u16_checked, u32_checked};
use crate::h2::Cache;

fn vec3_checked(file: &CacheFile, at: usize) -> [f32; 3] {
    clean_vec3([
        f32_checked(file, at).unwrap_or(0.0),
        f32_checked(file, at + 4).unwrap_or(0.0),
        f32_checked(file, at + 8).unwrap_or(0.0),
    ])
}

/// Extract Halo 2 scenario AI character palettes, squad groups, squads, zones, and point sets.
pub fn extract(cache: &Cache) -> Option<ScenarioAiDump> {
    let scnr = cache.scenario().ok()?;
    let file = scnr.file;
    let base = scnr.root.at;

    // `scnr + 0x178`: character_palette (stride 8, tagref at +0x00)
    let characters: Vec<AiCharacterEntry> = match block_checked(file, base + 0x178, 8) {
        Some((n, off)) => (0..n)
            .map(|i| {
                let datum = u32_checked(file, off + i * 8 + 4).unwrap_or(u32::MAX);
                let tag_path = file
                    .entry(datum)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                AiCharacterEntry {
                    index: i,
                    display_name: short_tag_name(&tag_path),
                    tag_path,
                    ..Default::default()
                }
            })
            .collect(),
        None => Vec::new(),
    };

    // `scnr + 0x158`: squad_groups (stride 0x24)
    let squad_groups: Vec<AiSquadGroup> = match block_checked(file, base + 0x158, 0x24) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x24;
                let name = slice_at(file, e, 32).map(cstr_lossy)?;
                Some(AiSquadGroup {
                    index: i,
                    name,
                    parent_index: i16_checked(file, e + 0x20).unwrap_or(-1),
                    initial_orders: i16_checked(file, e + 0x22).unwrap_or(-1),
                })
            })
            .collect(),
        None => Vec::new(),
    };

    // `scnr + 0x168`: zones (stride 0x38)
    let zones: Vec<AiZone> = match block_checked(file, base + 0x168, 0x38) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x38;
                let name = slice_at(file, e, 32).map(cstr_lossy)?;
                let flags = u32_checked(file, e + 0x20).unwrap_or(0);
                let firing_positions = match block_checked(file, e + 0x28, 0x20) {
                    Some((fn_cnt, f_off)) => (0..fn_cnt)
                        .map(|fi| {
                            let fe = f_off + fi * 0x20;
                            AiFiringPosition {
                                position: vec3_checked(file, fe),
                                flags: u16_checked(file, fe + 0x10).unwrap_or(0),
                                area_index: i16_checked(file, fe + 0x14).unwrap_or(-1),
                                facing_rad: [
                                    clean_f32(f32_checked(file, fe + 0x18).unwrap_or(0.0)),
                                    clean_f32(f32_checked(file, fe + 0x1c).unwrap_or(0.0)),
                                ],
                            }
                        })
                        .collect(),
                    None => Vec::new(),
                };
                let areas = match block_checked(file, e + 0x30, 0x88) {
                    Some((an_cnt, a_off)) => (0..an_cnt)
                        .filter_map(|ai| {
                            let ae = a_off + ai * 0x88;
                            Some(AiZoneArea {
                                index: ai,
                                name: slice_at(file, ae, 32).map(cstr_lossy)?,
                                flags: u32_checked(file, ae + 0x20).unwrap_or(0),
                                center: vec3_checked(file, ae + 0x24),
                                radius: clean_f32(f32_checked(file, ae + 0x34).unwrap_or(0.0)),
                            })
                        })
                        .collect(),
                    None => Vec::new(),
                };
                Some(AiZone {
                    index: i,
                    name,
                    flags,
                    areas,
                    firing_positions,
                })
            })
            .collect(),
        None => Vec::new(),
    };

    // `scnr + 0x160`: squads (stride 0x74)
    let squads: Vec<AiSquad> = match block_checked(file, base + 0x160, 0x74) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x74;
                let name = slice_at(file, e, 32).map(cstr_lossy)?;
                let team = i16_checked(file, e + 0x24).unwrap_or(0);
                let group_index = i16_checked(file, e + 0x26).unwrap_or(-1);
                let initial_count = i16_checked(file, e + 0x30).unwrap_or(0).max(0) as usize;
                let char_raw = i16_checked(file, e + 0x36).unwrap_or(-1);
                let zone_index = i16_checked(file, e + 0x38).unwrap_or(-1);
                let spawn_points = match block_checked(file, e + 0x64, 0x64) {
                    Some((sn, soff)) => (0..sn)
                        .map(|si| vec3_checked(file, soff + si * 0x64 + 0x0c))
                        .collect(),
                    None => Vec::new(),
                };
                let character_index = usize::try_from(char_raw).ok();
                let character_name = character_index
                    .and_then(|ci| characters.get(ci))
                    .map(|c| c.display_name.clone())
                    .unwrap_or_default();
                let group_name = usize::try_from(group_index)
                    .ok()
                    .and_then(|gi| squad_groups.get(gi))
                    .map(|g| g.name.clone())
                    .unwrap_or_default();
                let zone_name = usize::try_from(zone_index)
                    .ok()
                    .and_then(|zi| zones.get(zi))
                    .map(|z| z.name.clone())
                    .unwrap_or_default();

                Some(AiSquad {
                    index: i,
                    name,
                    group_index,
                    group_name,
                    team,
                    cell_count: 1,
                    initial_count,
                    character_index,
                    character_name,
                    zone_index,
                    zone_name,
                    spawn_points,
                })
            })
            .collect(),
        None => Vec::new(),
    };

    // `scnr + 0x1d8`: scripting_data -> `point_sets`
    let mut point_sets = Vec::new();
    if let Some((sd_cnt, sd_off)) = block_checked(file, base + 0x1d8, 8) {
        if sd_cnt > 0 {
            if let Some((ps_cnt, ps_off)) = block_checked(file, sd_off, 0x34) {
                for i in 0..ps_cnt {
                    let pe = ps_off + i * 0x34;
                    let Some(name) = slice_at(file, pe, 32).map(cstr_lossy) else {
                        break;
                    };
                    let bsp_index = i16_checked(file, pe + 0x28).unwrap_or(-1);
                    let mut points = Vec::new();
                    let mut point_names = Vec::new();
                    if let Some((pt_cnt, pt_off)) = block_checked(file, pe + 0x20, 0x3C) {
                        for pi in 0..pt_cnt {
                            let te = pt_off + pi * 0x3C;
                            let p_name = slice_at(file, te, 32).map(cstr_lossy).unwrap_or_default();
                            point_names.push(p_name);
                            points.push(vec3_checked(file, te + 0x20));
                        }
                    }
                    point_sets.push(AiPointSet {
                        index: i,
                        name,
                        bsp_index,
                        points,
                        point_names,
                    });
                }
            }
        }
    }

    Some(ScenarioAiDump {
        engine: "halo2_mcc".to_string(),
        map_name: cache.map.header.name.clone(),
        characters,
        squad_groups,
        squads,
        zones,
        objectives: Vec::new(),
        point_sets,
        ..Default::default()
    })
}
