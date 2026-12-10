//! Halo: Reach MCC campaign AI extraction (character palette, squad groups,
//! squads, zones/areas/firing positions, AI objectives, and scripting point sets).
//!
//! Verified on live MCC Halo: Reach campaign map `m10.map`:
//! - `scnr + 0x38C`: `squad_groups` (stride `0x28`: `char[32] name`, `i16 parent @ +0x20`,
//!   `i16 initial_orders @ +0x22`).
//! - `scnr + 0x398`: `squads` (stride `0x6C`: `char[32] name`, `i16 team @ +0x24`,
//!   `i16 parent @ +0x26`, `i16 initial_zone @ +0x28`, `spawn_points @ +0x3C` stride `0x90`,
//!   `cells @ +0x54` stride `0x70`).
//! - `scnr + 0x3A4`: `zones` (stride `0x40`: `char[32] name`, `u32 flags @ +0x20`,
//!   `firing_positions @ +0x24` stride `0x28`, `areas @ +0x30` stride `0xA8`).
//! - `scnr + 0x3EC`: `character_palette` (stride `0x10`, `tagref` at `+0x00`).
//! - `scnr + 0x460`: `scripting_data` -> `point_sets` (`+0x00`, stride `0x38` -> `points @ +0x20` stride `0x40`).
//! - `scnr + 0x734`: `ai_objectives` (stride `0x24`: `u32 name_sid @ +0x00`, `u16 flags @ +0x10`,
//!   `i16 zone_index @ +0x12`, `tasks @ +0x18`).

pub use crate::h1::scenario_ai::{
    AiCharacterEntry, AiFiringPosition, AiObjective, AiPointSet, AiSquad, AiSquadGroup, AiZone,
    AiZoneArea, ScenarioAiDump,
};

use crate::h1::scenario_ai::{clean_f32, clean_vec3, short_tag_name};
use crate::h1::script::cstr_lossy;
use crate::h2::cache::Group;
use crate::reach::cache::{f32_at, i16_at, u16_at, u32_at, CacheFile};

fn vec3_at(b: &[u8], off: usize) -> [f32; 3] {
    clean_vec3([
        f32_at(b, off).unwrap_or(0.0),
        f32_at(b, off + 4).unwrap_or(0.0),
        f32_at(b, off + 8).unwrap_or(0.0),
    ])
}

/// Extract Halo: Reach scenario AI character palettes, squad groups, squads,
/// zones/areas/firing positions, AI objectives, and point sets.
pub fn extract(map: &CacheFile) -> Option<ScenarioAiDump> {
    let scnr_off = map.first(Group::new(b"scnr")).and_then(|t| t.offset)?;

    let (ch_cnt, ch_at) = map.block(scnr_off.saturating_add(0x3EC), 0x10);
    let mut characters = Vec::with_capacity(ch_cnt);
    for i in 0..ch_cnt {
        let e = ch_at + i * 0x10;
        let tag_path = map
            .tagref(e)
            .and_then(|(_, d)| map.entry(d))
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        characters.push(AiCharacterEntry {
            index: i,
            display_name: short_tag_name(&tag_path),
            tag_path,
            ..Default::default()
        });
    }

    let (sg_cnt, sg_at) = map.block(scnr_off.saturating_add(0x38C), 0x28);
    let mut squad_groups = Vec::with_capacity(sg_cnt);
    for i in 0..sg_cnt {
        let e = sg_at + i * 0x28;
        let Some(name) = map.data.get(e..e + 32).map(cstr_lossy) else {
            break;
        };
        squad_groups.push(AiSquadGroup {
            index: i,
            name,
            parent_index: i16_at(&map.data, e + 0x20).unwrap_or(-1),
            initial_orders: i16_at(&map.data, e + 0x22).unwrap_or(-1),
        });
    }

    let (zn_cnt, zn_at) = map.block(scnr_off.saturating_add(0x3A4), 0x40);
    let mut zones = Vec::with_capacity(zn_cnt);
    for i in 0..zn_cnt {
        let e = zn_at + i * 0x40;
        let Some(name) = map.data.get(e..e + 32).map(cstr_lossy) else {
            break;
        };
        let flags = u32_at(&map.data, e + 0x20).unwrap_or(0);

        let (fp_cnt, fp_at) = map.block(e + 0x24, 0x28);
        let mut firing_positions = Vec::with_capacity(fp_cnt);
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

        let (ar_cnt, ar_at) = map.block(e + 0x30, 0xA8);
        let mut areas = Vec::with_capacity(ar_cnt);
        for ai in 0..ar_cnt {
            let ae = ar_at + ai * 0xA8;
            let Some(aname) = map.data.get(ae..ae + 32).map(cstr_lossy) else {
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

        zones.push(AiZone {
            index: i,
            name,
            flags,
            areas,
            firing_positions,
        });
    }

    let (sq_cnt, sq_at) = map.block(scnr_off.saturating_add(0x398), 0x6C);
    let mut squads = Vec::with_capacity(sq_cnt);
    for i in 0..sq_cnt {
        let e = sq_at + i * 0x6C;
        let Some(name) = map.data.get(e..e + 32).map(cstr_lossy) else {
            break;
        };
        let team = i16_at(&map.data, e + 0x24).unwrap_or(0);
        let group_index = i16_at(&map.data, e + 0x26).unwrap_or(-1);
        let zone_index = i16_at(&map.data, e + 0x28).unwrap_or(-1);

        let (sp_cnt, sp_at) = map.block(e + 0x3C, 0x90);
        let mut spawn_points = Vec::with_capacity(sp_cnt);
        for si in 0..sp_cnt {
            spawn_points.push(vec3_at(&map.data, sp_at + si * 0x90 + 0x18));
        }

        let (cell_cnt, cell_at) = map.block(e + 0x54, 0x70);
        let mut initial_count = 0usize;
        let mut character_index = None;
        for ci in 0..cell_cnt {
            let ce = cell_at + ci * 0x70;
            initial_count += i16_at(&map.data, ce + 0x10).unwrap_or(0).max(0) as usize;
            if character_index.is_none() {
                let (ct_cnt, ct_at) = map.block(ce + 0x14, 0x10);
                if ct_cnt > 0 {
                    character_index = i16_at(&map.data, ct_at + 0x0C).and_then(|v| usize::try_from(v).ok());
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
            cell_count: cell_cnt,
            initial_count,
            character_index,
            character_name,
            zone_index,
            zone_name,
            spawn_points,
        });
    }

    let (ob_cnt, ob_at) = map.block(scnr_off.saturating_add(0x734), 0x24);
    let mut objectives = Vec::with_capacity(ob_cnt);
    for i in 0..ob_cnt {
        let e = ob_at + i * 0x24;
        let name = u32_at(&map.data, e)
            .map(|sid| map.string(sid).to_string())
            .unwrap_or_default();
        let flags = u16_at(&map.data, e + 0x10).unwrap_or(0);
        let zone_index = i16_at(&map.data, e + 0x12).unwrap_or(-1);
        let zone_name = usize::try_from(zone_index)
            .ok()
            .and_then(|zi| zones.get(zi))
            .map(|z| z.name.clone())
            .unwrap_or_default();
        let (task_count, _) = map.block(e + 0x18, 0x20);
        objectives.push(AiObjective {
            index: i,
            name,
            zone_index,
            zone_name,
            flags,
            task_count,
        });
    }

    let mut point_sets = Vec::new();
    let (sd_cnt, sd_at) = map.block(scnr_off.saturating_add(0x460), 0x0C);
    if sd_cnt > 0 {
        let (ps_cnt, ps_at) = map.block(sd_at, 0x38);
        for i in 0..ps_cnt {
            let pe = ps_at + i * 0x38;
            let Some(name) = map.data.get(pe..pe + 32).map(cstr_lossy) else {
                break;
            };
            let bsp_index = i16_at(&map.data, pe + 0x2C).unwrap_or(-1);
            let (pt_cnt, pt_at) = map.block(pe + 0x20, 0x40);
            let mut points = Vec::with_capacity(pt_cnt);
            let mut point_names = Vec::with_capacity(pt_cnt);
            for pi in 0..pt_cnt {
                let te = pt_at + pi * 0x40;
                let Some(pname) = map.data.get(te..te + 32).map(cstr_lossy) else {
                    break;
                };
                point_names.push(pname);
                points.push(vec3_at(&map.data, te + 0x24));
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

    Some(ScenarioAiDump {
        engine: "haloreach_mcc".to_string(),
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
