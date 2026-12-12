//! Halo 1 scenario AI extraction (actor palette, encounters/squads/zones, command lists).
//!
//! Verified bounds-safe binary offsets across H1 CE/MCC (`final_control.map`, `firefight-containment.map`):
//! - `scnr + 0x420`: `actor_palette` (stride `0x10`, `actv` tagref at `+0x00`).
//! - `scnr + 0x42C`: `encounters` (stride `0xB0`, `name char[32]`, `flags @ +0x20`,
//!   `team i16 @ +0x24`, `squads @ +0x80` stride `0xE8`, `firing_positions @ +0x98` stride `0x18`).
//!   Inside `squad`: `actor_type i16 @ +0x20`, `normal_diff_count i16 @ +0x44`,
//!   `insane_diff_count i16 @ +0x46`, `starting_locations @ +0xD0` stride `0x1C`.
//! - `scnr + 0x438`: `ai_command_lists` (stride `0x60`, `name char[32]` at `+0x00`).
//! - `actv` tag: `actr` at `+0x04`, `bipd` (`unit`) at `+0x14`, `weap` at `+0x64`.

use serde::{Deserialize, Serialize};

use crate::h1::cache::{CacheFile, Group};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AiCharacterEntry {
    pub index: usize,
    pub tag_path: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biped_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_tag: Option<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command_lists: Vec<String>,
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

    let resolve_ref = |st: &crate::h1::cache::Struct<'_>, off: usize, grp: &[u8; 4]| -> Option<String> {
        st.tagref_group(off, Group::new(grp))
            .and_then(|d| map.entry(d))
            .map(|e| e.name.clone())
            .filter(|s| !s.is_empty())
    };

    let characters: Vec<AiCharacterEntry> = scnr
        .block(0x420, 0x10)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let actv_datum = entry.tagref(0).map(|r| r.datum);
            let tag_path = actv_datum
                .and_then(|d| map.entry(d))
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let display_name = short_tag_name(&tag_path);
            let (actor_tag, biped_tag, weapon_tag) = actv_datum
                .and_then(|d| map.tag(d))
                .map(|(_, actv)| {
                    (
                        resolve_ref(&actv, 0x04, b"actr"),
                        resolve_ref(&actv, 0x14, b"bipd"),
                        resolve_ref(&actv, 0x64, b"weap"),
                    )
                })
                .unwrap_or((None, None, None));
            AiCharacterEntry {
                index,
                tag_path,
                display_name,
                actor_tag,
                biped_tag,
                weapon_tag,
            }
        })
        .collect();

    let mut zones = Vec::new();
    let mut squads = Vec::new();

    for (enc_idx, enc) in scnr.block(0x42C, 0xB0).iter().enumerate() {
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
            let normal_count = sq.i16(0x44).max(0) as usize;
            let insane_count = sq.i16(0x46).max(0) as usize;
            let spawn_points: Vec<[f32; 3]> = sq
                .block(0xD0, 0x1C)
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
                initial_count: normal_count.max(insane_count).max(spawn_points.len()),
                character_index: char_idx,
                character_name,
                zone_index: enc_idx as i16,
                zone_name: enc_name.clone(),
                spawn_points,
            });
        }
    }

    let command_lists: Vec<String> = scnr
        .block(0x438, 0x60)
        .iter()
        .map(|cmd| cmd.cstr(0, 32))
        .filter(|s| !s.is_empty())
        .collect();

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
        command_lists,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_h1_ai_encounters_and_actv_offsets() {
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let tags_size = 40 + 5 * 32;
        let names = b"levels\\test\\ai\0characters\\grunt\\grunt_major\0characters\\grunt\\grunt\0characters\\grunt\\grunt_mp\0weapons\\plasma pistol\\plasma pistol\0";
        let names_rel = tags_size;

        let scnr_rel = (names_rel + names.len() + 3) & !3;
        let act_pal_rel = scnr_rel + 0x500;
        let enc_rel = act_pal_rel + 0x40;
        let sq_rel = enc_rel + 0xC0;
        let sl_rel = sq_rel + 0x100;
        let fp_rel = sl_rel + 0x40;
        let cmd_rel = fp_rel + 0x40;
        let actv_rel = cmd_rel + 0x80;
        let actr_rel = actv_rel + 0x100;
        let bipd_rel = actr_rel + 0x40;
        let weap_rel = bipd_rel + 0x40;
        let meta_size = weap_rel + 0x40;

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
        data[index_off + 12..index_off + 16].copy_from_slice(&5u32.to_le_bytes());
        data[index_off + 36..index_off + 40].copy_from_slice(b"sgat");
        data[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);

        let name_va = |needle: &[u8]| -> u32 {
            let mut pat = needle.to_vec();
            pat.push(0);
            let pos = names.windows(pat.len()).position(|w| w == pat.as_slice()).unwrap();
            vbase + (names_rel + pos) as u32
        };

        let entries: [(&[u8; 4], u32, &[u8], usize); 5] = [
            (b"rncs", 0xE174_0001, b"levels\\test\\ai", scnr_rel),
            (b"vtca", 0xE175_0002, b"characters\\grunt\\grunt_major", actv_rel),
            (b"rtca", 0xE176_0003, b"characters\\grunt\\grunt", actr_rel),
            (b"dpib", 0xE177_0004, b"characters\\grunt\\grunt_mp", bipd_rel),
            (b"paew", 0xE178_0005, b"weapons\\plasma pistol\\plasma pistol", weap_rel),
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
        let w_i16 = |b: &mut [u8], o: usize, v: i16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let w_tagref = |b: &mut [u8], o: usize, grp: &[u8; 4], datum: u32| {
            let mut rev = *grp;
            rev.reverse();
            b[o..o + 4].copy_from_slice(&rev);
            b[o + 12..o + 16].copy_from_slice(&datum.to_le_bytes());
        };
        let w_cstr = |b: &mut [u8], o: usize, s: &str| {
            let bytes = s.as_bytes();
            let n = bytes.len().min(31);
            b[o..o + n].copy_from_slice(&bytes[..n]);
        };

        w_u32(&mut data, off(scnr_rel) + 0x420, 1);
        w_u32(&mut data, off(scnr_rel) + 0x424, va(act_pal_rel));
        w_u32(&mut data, off(scnr_rel) + 0x42C, 1);
        w_u32(&mut data, off(scnr_rel) + 0x430, va(enc_rel));
        w_u32(&mut data, off(scnr_rel) + 0x438, 1);
        w_u32(&mut data, off(scnr_rel) + 0x43C, va(cmd_rel));

        w_tagref(&mut data, off(act_pal_rel), b"actv", 0xE175_0002);

        w_cstr(&mut data, off(enc_rel), "wave1");
        w_i16(&mut data, off(enc_rel) + 0x24, 3);
        w_u32(&mut data, off(enc_rel) + 0x80, 1);
        w_u32(&mut data, off(enc_rel) + 0x84, va(sq_rel));
        w_u32(&mut data, off(enc_rel) + 0x98, 1);
        w_u32(&mut data, off(enc_rel) + 0x9C, va(fp_rel));

        w_cstr(&mut data, off(sq_rel), "grunts");
        w_i16(&mut data, off(sq_rel) + 0x20, 0);
        w_i16(&mut data, off(sq_rel) + 0x44, 4);
        w_i16(&mut data, off(sq_rel) + 0x46, 6);
        w_u32(&mut data, off(sq_rel) + 0xD0, 1);
        w_u32(&mut data, off(sq_rel) + 0xD4, va(sl_rel));

        w_f32(&mut data, off(sl_rel), 10.0);
        w_f32(&mut data, off(sl_rel) + 4, 20.0);
        w_f32(&mut data, off(sl_rel) + 8, 1.5);
        w_f32(&mut data, off(fp_rel), 12.0);
        w_f32(&mut data, off(fp_rel) + 4, 22.0);
        w_f32(&mut data, off(fp_rel) + 8, 1.5);
        w_cstr(&mut data, off(cmd_rel), "rush_hill");

        w_tagref(&mut data, off(actv_rel) + 0x04, b"actr", 0xE176_0003);
        w_tagref(&mut data, off(actv_rel) + 0x14, b"bipd", 0xE177_0004);
        w_tagref(&mut data, off(actv_rel) + 0x64, b"weap", 0xE178_0005);

        let cache = CacheFile::from_bytes("synthetic_ai.map".into(), data).expect("parse synthetic ai");
        let ai = extract(&cache).expect("expected extracted AI dump");
        assert_eq!(ai.characters.len(), 1);
        assert_eq!(ai.characters[0].display_name, "grunt_major");
        assert_eq!(ai.characters[0].actor_tag.as_deref(), Some("characters\\grunt\\grunt"));
        assert_eq!(ai.characters[0].biped_tag.as_deref(), Some("characters\\grunt\\grunt_mp"));
        assert_eq!(ai.characters[0].weapon_tag.as_deref(), Some("weapons\\plasma pistol\\plasma pistol"));
        assert_eq!(ai.squads.len(), 1);
        assert_eq!(ai.squads[0].name, "grunts");
        assert_eq!(ai.squads[0].team, 3);
        assert_eq!(ai.squads[0].initial_count, 6);
        assert_eq!(ai.squads[0].spawn_points, vec![[10.0, 20.0, 1.5]]);
        assert_eq!(ai.zones[0].firing_positions.len(), 1);
        assert_eq!(ai.command_lists, vec!["rush_hill".to_string()]);
    }
}
