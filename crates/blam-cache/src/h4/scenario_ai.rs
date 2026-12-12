//! Gen 4 (Halo 4 MCC and Halo 2: Anniversary MP `groundhog`) campaign AI
//! extraction (character palette, squad groups, squads, zones, objectives, and
//! scripting point sets).

pub use crate::h1::scenario_ai::{
    AiCharacterEntry, AiFiringPosition, AiObjective, AiPointSet, AiSquad, AiSquadGroup, AiZone,
    AiZoneArea, ScenarioAiDump,
};

use crate::detect::Game;
use crate::h1::scenario_ai::{clean_f32, clean_vec3, short_tag_name};
use crate::h1::script::cstr_lossy;
use crate::h2::Group;
use crate::h4::cache::{f32_at, i16_at, u16_at, u32_at, CacheFile};

fn vec3_at(b: &[u8], off: usize) -> [f32; 3] {
    clean_vec3([
        f32_at(b, off).unwrap_or(0.0),
        f32_at(b, off + 4).unwrap_or(0.0),
        f32_at(b, off + 8).unwrap_or(0.0),
    ])
}

/// Extract Gen 4 (`Halo 4` and `H2A MP`) scenario AI character palettes,
/// squad groups, squads, zones, AI objectives, and scripting point sets.
pub fn extract(map: &CacheFile) -> Option<ScenarioAiDump> {
    let scnr_off = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset)?;
    let engine = match map.game {
        Game::Halo2Anniversary => "halo2a_mcc",
        _ => "halo4_mcc",
    };

    // Character palette (`scnr + 0x448` stride `0x10`, with fallback to `char` tags if palette empty)
    let mut characters = Vec::new();
    if let Some((ch_cnt, ch_at)) = map.block_checked(scnr_off + 0x448, 0x10) {
        for i in 0..ch_cnt {
            let tag_path = map
                .tagref(ch_at + i * 0x10)
                .map(|(_, d)| map.tag_name(d).to_string())
                .unwrap_or_default();
            characters.push(AiCharacterEntry {
                index: i,
                display_name: short_tag_name(&tag_path),
                tag_path,
                ..Default::default()
            });
        }
    }

    // Squad groups (`scnr + 0x3D8`, stride `0x28`)
    let mut squad_groups = Vec::new();
    if let Some((sg_cnt, sg_at)) = map.block_checked(scnr_off + 0x3D8, 0x28) {
        for i in 0..sg_cnt {
            let e = sg_at + i * 0x28;
            let Some(name) = map.slice(e, 32).map(cstr_lossy) else {
                break;
            };
            squad_groups.push(AiSquadGroup {
                index: i,
                name,
                parent_index: i16_at(&map.data, e + 0x20).unwrap_or(-1),
                initial_orders: i16_at(&map.data, e + 0x22).unwrap_or(-1),
            });
        }
    }

    // Zones (`scnr + 0x3F0`, stride `0x40`)
    let mut zones = Vec::new();
    if let Some((zn_cnt, zn_at)) = map.block_checked(scnr_off + 0x3F0, 0x40) {
        for i in 0..zn_cnt {
            let e = zn_at + i * 0x40;
            let Some(name) = map.slice(e, 32).map(cstr_lossy) else {
                break;
            };
            let flags = u32_at(&map.data, e + 0x20).unwrap_or(0);
            let mut firing_positions = Vec::new();
            if let Some((fp_cnt, fp_at)) = map.block_checked(e + 0x24, 0x28) {
                for fi in 0..fp_cnt {
                    let fe = fp_at + fi * 0x28;
                    firing_positions.push(AiFiringPosition {
                        position: vec3_at(&map.data, fe),
                        flags: u16_at(&map.data, fe + 0x10).unwrap_or(0),
                        area_index: i16_at(&map.data, fe + 0x14).unwrap_or(-1),
                        facing_rad: [
                            clean_f32(f32_at(&map.data, fe + 0x1C).unwrap_or(0.0)),
                            clean_f32(f32_at(&map.data, fe + 0x20).unwrap_or(0.0)),
                        ],
                    });
                }
            }
            let mut areas = Vec::new();
            if let Some((ar_cnt, ar_at)) = map.block_checked(e + 0x30, 0xA8) {
                for ai in 0..ar_cnt {
                    let ae = ar_at + ai * 0xA8;
                    let Some(aname) = map.slice(ae, 32).map(cstr_lossy) else {
                        break;
                    };
                    areas.push(AiZoneArea {
                        index: ai,
                        name: aname,
                        flags: u32_at(&map.data, ae + 0x20).unwrap_or(0),
                        center: vec3_at(&map.data, ae + 0x24),
                        radius: clean_f32(f32_at(&map.data, ae + 0x34).unwrap_or(0.0)),
                    });
                }
            }
            zones.push(AiZone {
                index: i,
                name,
                flags,
                areas,
                firing_positions,
            });
        }
    }

    // Squads (`scnr + 0x3E4`, stride `0x6C`)
    let mut squads = Vec::new();
    if let Some((sq_cnt, sq_at)) = map.block_checked(scnr_off + 0x3E4, 0x6C) {
        for i in 0..sq_cnt {
            let e = sq_at + i * 0x6C;
            let Some(name) = map.slice(e, 32).map(cstr_lossy) else {
                break;
            };
            let team = i16_at(&map.data, e + 0x24).unwrap_or(0);
            let group_index = i16_at(&map.data, e + 0x26).unwrap_or(-1);
            let zone_index = i16_at(&map.data, e + 0x28).unwrap_or(-1);

            let mut spawn_points = Vec::new();
            if let Some((sp_cnt, sp_at)) = map.block_checked(e + 0x3C, 0x90) {
                for si in 0..sp_cnt {
                    spawn_points.push(vec3_at(&map.data, sp_at + si * 0x90 + 0x18));
                }
            }

            let mut cell_count = 0usize;
            let mut initial_count = 0usize;
            let mut character_index = None;
            if let Some((c_cnt, c_at)) = map.block_checked(e + 0x54, 0x70) {
                cell_count = c_cnt;
                for ci in 0..c_cnt {
                    let ce = c_at + ci * 0x70;
                    initial_count += i16_at(&map.data, ce + 0x10).unwrap_or(0).max(0) as usize;
                    if character_index.is_none() {
                        if let Some((ct_cnt, ct_at)) = map.block_checked(ce + 0x14, 0x10) {
                            if ct_cnt > 0 {
                                character_index = i16_at(&map.data, ct_at + 0x0C)
                                    .and_then(|v| usize::try_from(v).ok());
                            }
                        }
                    }
                }
            }
            if initial_count == 0 {
                initial_count = spawn_points.len();
            }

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

            squads.push(AiSquad {
                index: i,
                name,
                group_index,
                group_name,
                team,
                cell_count,
                initial_count,
                character_index,
                character_name,
                zone_index,
                zone_name,
                spawn_points,
            });
        }
    }

    // AI objectives (`scnr + 0x6C4`, stride `0x24`)
    let mut objectives = Vec::new();
    if let Some((ob_cnt, ob_at)) = map.block_checked(scnr_off + 0x6C4, 0x24) {
        for i in 0..ob_cnt {
            let e = ob_at + i * 0x24;
            let name = u32_at(&map.data, e)
                .and_then(|sid| map.string_id(sid))
                .unwrap_or_default();
            let flags = u16_at(&map.data, e + 0x10).unwrap_or(0);
            let zone_index = i16_at(&map.data, e + 0x12).unwrap_or(-1);
            let zone_name = usize::try_from(zone_index)
                .ok()
                .and_then(|zi| zones.get(zi))
                .map(|z| z.name.clone())
                .unwrap_or_default();
            let task_count = map.block_checked(e + 0x18, 0x20).map(|(c, _)| c).unwrap_or(0);
            objectives.push(AiObjective {
                index: i,
                name,
                zone_index,
                zone_name,
                flags,
                task_count,
            });
        }
    }

    // Scripting data -> point sets (`scnr + 0x4BC`, stride `0x0C`)
    let mut point_sets = Vec::new();
    if let Some((sd_cnt, sd_at)) = map.block_checked(scnr_off + 0x4BC, 0x0C) {
        if sd_cnt > 0 {
            if let Some((ps_cnt, ps_at)) = map.block_checked(sd_at, 0x38) {
                for i in 0..ps_cnt {
                    let pe = ps_at + i * 0x38;
                    let Some(name) = map.slice(pe, 32).map(cstr_lossy) else {
                        break;
                    };
                    let bsp_index = i16_at(&map.data, pe + 0x2C).unwrap_or(-1);
                    let mut points = Vec::new();
                    let mut point_names = Vec::new();
                    if let Some((pt_cnt, pt_at)) = map.block_checked(pe + 0x20, 0x40) {
                        for pi in 0..pt_cnt {
                            let te = pt_at + pi * 0x40;
                            let Some(pname) = map.slice(te, 32).map(cstr_lossy) else {
                                break;
                            };
                            point_names.push(pname);
                            points.push(vec3_at(&map.data, te + 0x24));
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
        engine: engine.to_string(),
        map_name: map.name.clone(),
        characters,
        squad_groups,
        squads,
        zones,
        objectives,
        point_sets,
        ..Default::default()
    })
}
