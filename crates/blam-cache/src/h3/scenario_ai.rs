//! Halo 3 MCC campaign AI extraction (character palette, squad groups, squads,
//! zones/areas/firing positions, AI objectives, and scripting point sets).

pub use crate::h1::scenario_ai::{
    AiCharacterEntry, AiFiringPosition, AiObjective, AiPointSet, AiSquad, AiSquadGroup, AiZone,
    AiZoneArea, ScenarioAiDump,
};

use crate::h1::scenario_ai::{clean_f32, clean_vec3, short_tag_name};
use crate::h1::script::cstr_lossy;
use crate::h3::{Cache, Group};

/// Extract Halo 3 scenario AI character palettes, squad groups, squads, zones,
/// objectives, and point sets.
pub fn extract(cache: &Cache) -> Option<ScenarioAiDump> {
    let scnr = cache.first(Group::new(b"scnr"))?;
    let r = scnr.root;

    // `scnr + 0x3B4`: character_palette (stride 0x10)
    let characters: Vec<AiCharacterEntry> = r
        .block(0x3B4, 0x10)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let tag_path = entry
                .tagref(0x00)
                .map(|t| t.name().to_string())
                .unwrap_or_default();
            AiCharacterEntry {
                index,
                display_name: short_tag_name(&tag_path),
                tag_path,
                ..Default::default()
            }
        })
        .collect();

    // `scnr + 0x36C`: squad_groups (stride 0x28)
    let squad_groups: Vec<AiSquadGroup> = r
        .block(0x36C, 0x28)
        .iter()
        .enumerate()
        .map(|(index, sg)| AiSquadGroup {
            index,
            name: cstr_lossy(sg.bytes(0, 32)),
            parent_index: sg.i16(0x20),
            initial_orders: sg.i16(0x22),
        })
        .collect();

    // `scnr + 0x384`: zones (stride 0x40)
    let zones: Vec<AiZone> = r
        .block(0x384, 0x40)
        .iter()
        .enumerate()
        .map(|(index, z)| {
            let firing_positions = z
                .block(0x24, 0x28)
                .iter()
                .map(|fp| AiFiringPosition {
                    position: clean_vec3(fp.vec3(0x00)),
                    flags: fp.u16(0x10),
                    area_index: fp.i16(0x14),
                    facing_rad: [clean_f32(fp.f32(0x1C)), clean_f32(fp.f32(0x20))],
                })
                .collect();
            let areas = z
                .block(0x30, 0xA8)
                .iter()
                .enumerate()
                .map(|(ai, a)| AiZoneArea {
                    index: ai,
                    name: cstr_lossy(a.bytes(0, 32)),
                    flags: a.u32(0x20),
                    center: clean_vec3(a.vec3(0x24)),
                    radius: clean_f32(a.f32(0x34)),
                })
                .collect();
            AiZone {
                index,
                name: cstr_lossy(z.bytes(0, 32)),
                flags: z.u32(0x20),
                areas,
                firing_positions,
            }
        })
        .collect();

    // `scnr + 0x378`: squads (stride 0x68)
    let squads: Vec<AiSquad> = r
        .block(0x378, 0x68)
        .iter()
        .enumerate()
        .map(|(index, sq)| {
            let name = cstr_lossy(sq.bytes(0, 32));
            let team = sq.i16(0x24);
            let group_index = sq.i16(0x26);
            let zone_index = sq.i16(0x28);
            let spawn_points: Vec<[f32; 3]> = sq
                .block(0x34, 0x90)
                .iter()
                .map(|sp| clean_vec3(sp.vec3(0x18)))
                .collect();
            let cells = sq.block(0x4C, 0x70);
            let mut initial_count = 0usize;
            let mut character_index = None;
            for c in cells.iter() {
                initial_count += c.i16(0x10).max(0) as usize;
                if character_index.is_none() {
                    if let Some(ct) = c.block(0x14, 0x10).get(0) {
                        character_index = usize::try_from(ct.i16(0x0C)).ok();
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

            AiSquad {
                index,
                name,
                group_index,
                group_name,
                team,
                cell_count: cells.count,
                initial_count,
                character_index,
                character_name,
                zone_index,
                zone_name,
                spawn_points,
            }
        })
        .collect();

    // `scnr + 0x620`: ai_objectives (stride 0x24)
    let objectives: Vec<AiObjective> = r
        .block(0x620, 0x24)
        .iter()
        .enumerate()
        .map(|(index, obj)| {
            let zone_index = obj.i16(0x12);
            let zone_name = usize::try_from(zone_index)
                .ok()
                .and_then(|zi| zones.get(zi))
                .map(|z| z.name.clone())
                .unwrap_or_default();
            AiObjective {
                index,
                name: obj.sid(0x00).to_string(),
                zone_index,
                zone_name,
                flags: obj.u16(0x10),
                task_count: obj.block(0x18, 0x20).count,
            }
        })
        .collect();

    // `scnr + 0x41C`: scripting_data -> point_sets (stride 0x38 -> points stride 0x40)
    let mut point_sets = Vec::new();
    if let Some(sd) = r.block(0x41C, 0x0C).get(0) {
        for (index, ps) in sd.block(0x00, 0x38).iter().enumerate() {
            let mut points = Vec::new();
            let mut point_names = Vec::new();
            for pt in ps.block(0x20, 0x40).iter() {
                point_names.push(cstr_lossy(pt.bytes(0, 32)));
                points.push(clean_vec3(pt.vec3(0x24)));
            }
            point_sets.push(AiPointSet {
                index,
                name: cstr_lossy(ps.bytes(0, 32)),
                bsp_index: ps.i16(0x2C),
                points,
                point_names,
            });
        }
    }

    Some(ScenarioAiDump {
        engine: "halo3_mcc".to_string(),
        map_name: cache.map.name.clone(),
        characters,
        squad_groups,
        squads,
        zones,
        objectives,
        point_sets,
        ..Default::default()
    })
}
