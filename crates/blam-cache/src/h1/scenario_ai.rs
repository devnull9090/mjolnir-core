//! Halo 1 scenario AI extraction (actor palette, encounters/squads/zones).
//!
//! Verified bounds-safe reads for:
//! - `scnr + 0x40c`: `actor_palette` (stride `0x10`, `tagref` at `+0x00`).
//! - `scnr + 0x418`: `encounters` (stride `0xB0`, `name char[32]`, `flags @ +0x20`,
//!   `team i16 @ +0x24`, `squads @ +0x80` stride `0xE8`, `firing_positions @ +0x98` stride `0x18`).

use serde::{Deserialize, Serialize};

use crate::h1::cache::CacheFile;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiCharacterEntry {
    pub index: usize,
    pub tag_path: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiSquadGroup {
    pub index: usize,
    pub name: String,
    pub parent_index: i16,
    pub initial_orders: i16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiSquad {
    pub index: usize,
    pub name: String,
    pub group_index: i16,
    pub group_name: String,
    pub team: i16,
    pub cell_count: usize,
    pub initial_count: usize,
    pub character_index: Option<usize>,
    pub character_name: String,
    pub zone_index: i16,
    pub zone_name: String,
    pub spawn_points: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiZoneArea {
    pub index: usize,
    pub name: String,
    pub center: [f32; 3],
    pub radius: f32,
    pub flags: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiFiringPosition {
    pub position: [f32; 3],
    pub area_index: i16,
    pub flags: u16,
    pub facing_rad: [f32; 2],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiZone {
    pub index: usize,
    pub name: String,
    pub flags: u32,
    pub areas: Vec<AiZoneArea>,
    pub firing_positions: Vec<AiFiringPosition>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiObjective {
    pub index: usize,
    pub name: String,
    pub zone_index: i16,
    pub zone_name: String,
    pub flags: u16,
    pub task_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiPointSet {
    pub index: usize,
    pub name: String,
    pub bsp_index: i16,
    pub points: Vec<[f32; 3]>,
    pub point_names: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ScenarioAiDump {
    pub engine: String,
    pub map_name: String,
    pub characters: Vec<AiCharacterEntry>,
    pub squad_groups: Vec<AiSquadGroup>,
    pub squads: Vec<AiSquad>,
    pub zones: Vec<AiZone>,
    pub objectives: Vec<AiObjective>,
    pub point_sets: Vec<AiPointSet>,
}

pub(crate) fn clean_vec3(v: [f32; 3]) -> [f32; 3] {
    v.map(|c| if c.is_finite() { c } else { 0.0 })
}

pub(crate) fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

pub(crate) fn short_tag_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_string()
}

/// Extract Halo 1 scenario AI actors, encounters (as zones & squads), and firing positions.
pub fn extract(map: &CacheFile) -> Option<ScenarioAiDump> {
    let (_, scnr) = map.scenario().ok()?;

    let characters: Vec<AiCharacterEntry> = scnr
        .block(0x40c, 0x10)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let tag_path = entry
                .tagref(0)
                .and_then(|r| map.entry(r.datum))
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let display_name = short_tag_name(&tag_path);
            AiCharacterEntry {
                index,
                tag_path,
                display_name,
            }
        })
        .collect();

    let mut zones = Vec::new();
    let mut squads = Vec::new();

    for (enc_idx, enc) in scnr.block(0x418, 0xB0).iter().enumerate() {
        let enc_name = enc.cstr(0, 32);
        let flags = enc.u32(0x20);
        let team = enc.i16(0x24);

        let firing_positions: Vec<AiFiringPosition> = enc
            .block(0x98, 0x18)
            .iter()
            .map(|fp| AiFiringPosition {
                position: clean_vec3(fp.vec3(0x00)),
                area_index: fp.i16(0x10),
                flags: fp.u16(0x12),
                facing_rad: [0.0, 0.0],
            })
            .collect();

        zones.push(AiZone {
            index: enc_idx,
            name: enc_name.clone(),
            flags,
            areas: Vec::new(),
            firing_positions,
        });

        for sq in enc.block(0x80, 0xE8).iter() {
            let sq_name = sq.cstr(0, 32);
            let actor_idx = sq.i16(0x20);
            let char_idx = usize::try_from(actor_idx).ok();
            let character_name = char_idx
                .and_then(|i| characters.get(i))
                .map(|c| c.display_name.clone())
                .unwrap_or_default();
            let normal_count = sq.i16(0x28).max(0) as usize;
            let spawn_points: Vec<[f32; 3]> = sq
                .block(0xDC, 0x1C)
                .iter()
                .map(|sp| clean_vec3(sp.vec3(0x00)))
                .collect();

            squads.push(AiSquad {
                index: squads.len(),
                name: if sq_name.is_empty() {
                    format!("{enc_name}_squad_{}", squads.len())
                } else {
                    sq_name
                },
                group_index: -1,
                group_name: String::new(),
                team,
                cell_count: 1,
                initial_count: normal_count.max(spawn_points.len()),
                character_index: char_idx,
                character_name,
                zone_index: enc_idx as i16,
                zone_name: enc_name.clone(),
                spawn_points,
            });
        }
    }

    let engine = if map.header.is_mcc {
        "halo1_mcc"
    } else {
        "halo1_classic"
    };

    Some(ScenarioAiDump {
        engine: engine.to_string(),
        map_name: map.header.name.clone(),
        characters,
        squad_groups: Vec::new(),
        squads,
        zones,
        objectives: Vec::new(),
        point_sets: Vec::new(),
    })
}
