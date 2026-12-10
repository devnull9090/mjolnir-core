//! Halo 1 / Custom Edition gameplay object metadata parsers (`weap`, `proj`,
//! `jpt!`, `eqip`, `vehi`) for custom-map classification and inspection.
//!
//! Offsets are empirically verified against retail `bloodgulch.map` and
//! community CE caches (`mystic`, `extinction`, `hugeass`, `cmt_snow_grove`,
//! `yoyorast`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Group};

const WEAP: Group = Group::new(b"weap");
const PROJ: Group = Group::new(b"proj");
const JPT: Group = Group::new(b"jpt!");
const EQIP: Group = Group::new(b"eqip");
const VEHI: Group = Group::new(b"vehi");
const EFFE: Group = Group::new(b"effe");
const MOD2: Group = Group::new(b"mod2");
const COLL: Group = Group::new(b"coll");
const PHYS: Group = Group::new(b"phys");

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn cstr32(s: crate::h1::cache::Struct<'_>, off: usize) -> String {
    let Some(bytes) = s.slice(off, 32) else {
        return String::new();
    };
    let nul = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..nul]).trim().to_string()
}

fn ref_name(map: &CacheFile, s: crate::h1::cache::Struct<'_>, off: usize, group: Group) -> Option<String> {
    let tr = s.tagref(off)?;
    if tr.group != group {
        return None;
    }
    map.entry(tr.datum)
        .filter(|e| !e.name.is_empty())
        .map(|e| e.name.clone())
}

/// Parsed Halo 1 `jpt!` damage effect summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageEffectSpec {
    pub tag_path: String,
    pub radius_lower: f32,
    pub radius_upper: f32,
    pub damage_lower: f32,
    pub damage_upper_min: f32,
    pub damage_upper_max: f32,
}

/// Parsed Halo 1 `proj` projectile summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectileSpec {
    pub tag_path: String,
    pub initial_velocity: f32,
    pub final_velocity: f32,
    pub guided_angular_velocity: f32,
    pub detonation_damage: Option<DamageEffectSpec>,
    pub impact_damage: Option<DamageEffectSpec>,
}

/// One magazine inside an H1 `weap` tag (`weap + 0x4F0`, stride `0x70`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MagazineSpec {
    pub rounds_recharged: i16,
    pub rounds_total_initial: i16,
    pub rounds_total_max: i16,
    pub rounds_loaded_max: i16,
}

/// One trigger inside an H1 `weap` tag (`weap + 0x4FC`, stride `0x114`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerSpec {
    pub rounds_per_second_lower: f32,
    pub rounds_per_second_upper: f32,
    pub projectiles_per_shot: i16,
    pub projectile: Option<ProjectileSpec>,
}

/// Parsed Halo 1 `weap` weapon metadata summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponSpec {
    pub tag_path: String,
    pub label: String,
    pub flags: u32,
    pub uses_battery: bool,
    pub zoom_levels: i16,
    pub zoom_magnification: [f32; 2],
    pub model: Option<String>,
    pub collision: Option<String>,
    pub magazines: Vec<MagazineSpec>,
    pub triggers: Vec<TriggerSpec>,
}

/// Parsed Halo 1 `eqip` equipment/powerup metadata summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquipmentSpec {
    pub tag_path: String,
    pub powerup_type: i16,
    pub powerup_type_name: &'static str,
    pub grenade_type: i16,
    pub powerup_time: f32,
    pub model: Option<String>,
}

/// Parsed Halo 1 `vehi` seat descriptor (`unit + 0x2E4`, stride `0x11C`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSpec {
    pub flags: u32,
    pub label: String,
    pub is_driver: bool,
    pub is_gunner: bool,
}

/// Parsed Halo 1 `vehi` vehicle metadata summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSpec {
    pub tag_path: String,
    pub flags: u32,
    pub vehicle_type: i16,
    pub vehicle_type_name: &'static str,
    pub max_forward_speed: f32,
    pub max_reverse_speed: f32,
    pub model: Option<String>,
    pub collision: Option<String>,
    pub physics: Option<String>,
    pub weapons: Vec<String>,
    pub seats: Vec<SeatSpec>,
}

/// Human-readable Halo 1 `vehi.type` slug matching `defs/level/ce-tag-map.json`.
pub fn vehicle_type_slug(vtype: i16) -> &'static str {
    match vtype {
        0 => "human_tank",
        1 => "human_jeep",
        2 => "human_boat",
        3 => "human_plane",
        4 => "alien_scout",
        5 => "alien_fighter",
        6 => "turret",
        _ => "unknown",
    }
}

/// Human-readable Halo 1 `eqip.powerup_type` slug.
pub fn powerup_type_slug(ptype: i16) -> &'static str {
    match ptype {
        0 => "none",
        1 => "double_speed",
        2 => "overshield",
        3 => "active_camouflage",
        4 => "full_spectrum_vision",
        5 => "health",
        6 => "grenade",
        _ => "unknown",
    }
}

/// Parse an H1 `jpt!` tag.
pub fn inspect_jpt(map: &CacheFile, jpt_datum: u32) -> Option<DamageEffectSpec> {
    let (entry, s) = map.tag(jpt_datum)?;
    if entry.group != JPT {
        return None;
    }
    Some(DamageEffectSpec {
        tag_path: entry.name.clone(),
        radius_lower: clean_f32(s.f32(0x00), 0.0).max(0.0),
        radius_upper: clean_f32(s.f32(0x04), 0.0).max(0.0),
        damage_lower: clean_f32(s.f32(0x1D0), 0.0).max(0.0),
        damage_upper_min: clean_f32(s.f32(0x1D4), 0.0).max(0.0),
        damage_upper_max: clean_f32(s.f32(0x1D8), 0.0).max(0.0),
    })
}

fn find_jpt_in_effe(map: &CacheFile, effe_datum: u32) -> Option<DamageEffectSpec> {
    let (entry, root) = map.tag(effe_datum)?;
    if entry.group != EFFE {
        return None;
    }
    let events = root.block(0x34, 0x44);
    let mut best: Option<DamageEffectSpec> = None;
    for ei in 0..events.count.min(32) {
        let Some(ev) = events.get(ei) else {
            continue;
        };
        let parts = ev.block(0x2C, 0x68);
        for pi in 0..parts.count.min(32) {
            let Some(pt) = parts.get(pi) else {
                continue;
            };
            if let Some(jpt_d) = pt.tagref_group(0x18, JPT) {
                if let Some(spec) = inspect_jpt(map, jpt_d) {
                    let dmg = spec.damage_upper_max.max(spec.damage_lower);
                    let replace = best
                        .as_ref()
                        .is_none_or(|b| dmg > b.damage_upper_max.max(b.damage_lower));
                    if replace {
                        best = Some(spec);
                    }
                }
            }
        }
    }
    best
}

/// Parse an H1 `proj` tag.
pub fn inspect_proj(map: &CacheFile, proj_datum: u32) -> Option<ProjectileSpec> {
    let (entry, s) = map.tag(proj_datum)?;
    if entry.group != PROJ {
        return None;
    }
    let detonation_damage = s
        .tagref_group(0x214, JPT)
        .and_then(|d| inspect_jpt(map, d))
        .or_else(|| {
            [0x1ACusize, 0x194usize]
                .into_iter()
                .filter_map(|off| s.tagref_group(off, EFFE))
                .find_map(|ed| find_jpt_in_effe(map, ed))
        });
    let impact_damage = s
        .tagref_group(0x224, JPT)
        .and_then(|d| inspect_jpt(map, d));
    Some(ProjectileSpec {
        tag_path: entry.name.clone(),
        initial_velocity: clean_f32(s.f32(0x1E4), 0.0),
        final_velocity: clean_f32(s.f32(0x1E8), 0.0),
        guided_angular_velocity: clean_f32(s.f32(0x1EC), 0.0),
        detonation_damage,
        impact_damage,
    })
}

/// Parse an H1 `weap` tag.
pub fn inspect_weapon(map: &CacheFile, weap_datum: u32) -> Option<WeaponSpec> {
    let (entry, s) = map.tag(weap_datum)?;
    if entry.group != WEAP {
        return None;
    }
    let flags = s.u32(0x308);
    let label = cstr32(s, 0x30C);
    let zoom_levels = s.i16(0x3DA).clamp(0, 16);
    let zoom_magnification = [clean_f32(s.f32(0x3DC), 0.0), clean_f32(s.f32(0x3E0), 0.0)];

    let magazines = s
        .block(0x4F0, 0x70)
        .iter()
        .take(8)
        .map(|m| MagazineSpec {
            rounds_recharged: m.i16(0x04),
            rounds_total_initial: m.i16(0x06),
            rounds_total_max: m.i16(0x08),
            rounds_loaded_max: m.i16(0x0A),
        })
        .collect();

    let triggers = s
        .block(0x4FC, 0x114)
        .iter()
        .take(8)
        .map(|t| TriggerSpec {
            rounds_per_second_lower: clean_f32(t.f32(0x04), 0.0).max(0.0),
            rounds_per_second_upper: clean_f32(t.f32(0x08), 0.0).max(0.0),
            projectiles_per_shot: t.i16(0x6E),
            projectile: t
                .tagref_group(0x94, PROJ)
                .and_then(|pd| inspect_proj(map, pd)),
        })
        .collect();

    Some(WeaponSpec {
        tag_path: entry.name.clone(),
        label,
        flags,
        uses_battery: (flags & 0x800) != 0,
        zoom_levels,
        zoom_magnification,
        model: ref_name(map, s, 0x28, MOD2),
        collision: ref_name(map, s, 0x70, COLL),
        magazines,
        triggers,
    })
}

/// Parse an H1 `eqip` tag.
pub fn inspect_equipment(map: &CacheFile, eqip_datum: u32) -> Option<EquipmentSpec> {
    let (entry, s) = map.tag(eqip_datum)?;
    if entry.group != EQIP {
        return None;
    }
    let powerup_type = s.i16(0x308);
    let grenade_type = s.i16(0x30A);
    let powerup_time = clean_f32(s.f32(0x30C), 0.0).max(0.0);
    Some(EquipmentSpec {
        tag_path: entry.name.clone(),
        powerup_type,
        powerup_type_name: powerup_type_slug(powerup_type),
        grenade_type,
        powerup_time,
        model: ref_name(map, s, 0x28, MOD2),
    })
}

/// Parse an H1 `vehi` tag.
pub fn inspect_vehicle(map: &CacheFile, vehi_datum: u32) -> Option<VehicleSpec> {
    let (entry, s) = map.tag(vehi_datum)?;
    if entry.group != VEHI {
        return None;
    }
    let flags = s.u32(0x2F0);
    let vehicle_type = s.i16(0x2F4);
    let max_forward_speed = clean_f32(s.f32(0x2F8), 0.0).max(0.0);
    let max_reverse_speed = clean_f32(s.f32(0x2FC), 0.0).max(0.0);

    let weapons = s
        .block(0x2D8, 0x24)
        .iter()
        .take(16)
        .filter_map(|w| ref_name(map, w, 0x00, WEAP))
        .collect();

    let seats = s
        .block(0x2E4, 0x11C)
        .iter()
        .take(32)
        .map(|seat| {
            let sflags = seat.u32(0x00);
            let label = cstr32(seat, 0x04);
            let lower = label.to_ascii_lowercase();
            let is_driver = lower.contains("driver") || lower.contains("pilot");
            let is_gunner = lower.contains("gunner") || (sflags & 0x80) != 0;
            SeatSpec {
                flags: sflags,
                label,
                is_driver,
                is_gunner,
            }
        })
        .collect();

    Some(VehicleSpec {
        tag_path: entry.name.clone(),
        flags,
        vehicle_type,
        vehicle_type_name: vehicle_type_slug(vehicle_type),
        max_forward_speed,
        max_reverse_speed,
        model: ref_name(map, s, 0x28, MOD2),
        collision: ref_name(map, s, 0x70, COLL),
        physics: ref_name(map, s, 0x80, PHYS),
        weapons,
        seats,
    })
}

/// Extract all `weap` and `eqip` specs present in `map` as `weapons.json`.
pub fn extract_weapons_json(map: &CacheFile) -> Option<Value> {
    let mut weapons: BTreeMap<String, WeaponSpec> = BTreeMap::new();
    let mut equipment: BTreeMap<String, EquipmentSpec> = BTreeMap::new();
    for t in &map.tags {
        if t.group == WEAP {
            if let Some(w) = inspect_weapon(map, t.datum) {
                weapons.insert(normalize_path(&t.name), w);
            }
        } else if t.group == EQIP {
            if let Some(e) = inspect_equipment(map, t.datum) {
                equipment.insert(normalize_path(&t.name), e);
            }
        }
    }
    if weapons.is_empty() && equipment.is_empty() {
        return None;
    }
    Some(json!({
        "source": if map.header.is_mcc { "halo1_mcc" } else { "halo1_classic" },
        "weapons": weapons,
        "equipment": equipment,
    }))
}

/// Extract all `vehi` specs present in `map` as `vehicles.json`.
pub fn extract_vehicles_json(map: &CacheFile) -> Option<Value> {
    let mut vehicles: BTreeMap<String, VehicleSpec> = BTreeMap::new();
    for t in &map.tags {
        if t.group == VEHI {
            if let Some(v) = inspect_vehicle(map, t.datum) {
                vehicles.insert(normalize_path(&t.name), v);
            }
        }
    }
    if vehicles.is_empty() {
        return None;
    }
    Some(json!({
        "source": if map.header.is_mcc { "halo1_mcc" } else { "halo1_classic" },
        "vehicles": vehicles,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn build_synthetic_objects_map() -> CacheFile {
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let tags_size = 40 + 5 * 32;
        let names = b"weapons\\custom\\br\0weapons\\custom\\br_bullet\0weapons\\custom\\br_dmg\0powerups\\custom_camo\0vehicles\\custom\\hog\0";
        let names_rel = tags_size;

        let weap_rel = (names_rel + names.len() + 3) & !3;
        let mag_rel = weap_rel + 0x520;
        let trig_rel = mag_rel + 0x70;
        let proj_rel = trig_rel + 0x120;
        let jpt_rel = proj_rel + 0x240;
        let eqip_rel = jpt_rel + 0x200;
        let vehi_rel = eqip_rel + 0x320;
        let seat_rel = vehi_rel + 0x320;
        let meta_size = seat_rel + 0x120;

        let mut buf = vec![0u8; index_off + meta_size];
        let total_len = buf.len() as u32;
        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&609u32.to_le_bytes());
        buf[8..12].copy_from_slice(&total_len.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(index_off as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(meta_size as u32).to_le_bytes());
        buf[0x7FC..0x800].copy_from_slice(b"toof");

        let tag_arr_va = vbase + 40;
        buf[index_off..index_off + 4].copy_from_slice(&tag_arr_va.to_le_bytes());
        buf[index_off + 4..index_off + 8].copy_from_slice(&0xE174_0000u32.to_le_bytes());
        buf[index_off + 12..index_off + 16].copy_from_slice(&5u32.to_le_bytes());
        buf[index_off + 36..index_off + 40].copy_from_slice(b"sgat");
        buf[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);

        let name_va = |needle: &[u8]| -> u32 {
            let pos = names.windows(needle.len()).position(|w| w == needle).unwrap();
            vbase + (names_rel + pos) as u32
        };

        let entries: [(&[u8; 4], u32, &[u8], usize); 5] = [
            (b"paew", 0xE174_0000, b"weapons\\custom\\br", weap_rel),
            (b"jorp", 0xE175_0001, b"weapons\\custom\\br_bullet", proj_rel),
            (b"!tpj", 0xE176_0002, b"weapons\\custom\\br_dmg", jpt_rel),
            (b"piqe", 0xE177_0003, b"powerups\\custom_camo", eqip_rel),
            (b"ihev", 0xE178_0004, b"vehicles\\custom\\hog", vehi_rel),
        ];
        for (i, (g, datum, nm, rel)) in entries.into_iter().enumerate() {
            let te = index_off + 40 + i * 32;
            buf[te..te + 4].copy_from_slice(g);
            buf[te + 12..te + 16].copy_from_slice(&datum.to_le_bytes());
            buf[te + 16..te + 20].copy_from_slice(&name_va(nm).to_le_bytes());
            buf[te + 20..te + 24].copy_from_slice(&(vbase + rel as u32).to_le_bytes());
        }

        // weap fields
        let wo = index_off + weap_rel;
        buf[wo + 0x30C..wo + 0x30E].copy_from_slice(b"br");
        buf[wo + 0x3DA..wo + 0x3DC].copy_from_slice(&1i16.to_le_bytes());
        buf[wo + 0x3DC..wo + 0x3E0].copy_from_slice(&2.0f32.to_le_bytes());
        buf[wo + 0x4F0..wo + 0x4F4].copy_from_slice(&1u32.to_le_bytes());
        buf[wo + 0x4F4..wo + 0x4F8].copy_from_slice(&(vbase + mag_rel as u32).to_le_bytes());
        buf[wo + 0x4FC..wo + 0x500].copy_from_slice(&1u32.to_le_bytes());
        buf[wo + 0x500..wo + 0x504].copy_from_slice(&(vbase + trig_rel as u32).to_le_bytes());

        let mo = index_off + mag_rel;
        buf[mo + 0x0A..mo + 0x0C].copy_from_slice(&36i16.to_le_bytes());

        let to = index_off + trig_rel;
        buf[to + 0x04..to + 0x08].copy_from_slice(&6.0f32.to_le_bytes());
        buf[to + 0x08..to + 0x0C].copy_from_slice(&6.0f32.to_le_bytes());
        buf[to + 0x6E..to + 0x70].copy_from_slice(&1i16.to_le_bytes());
        buf[to + 0x94..to + 0x98].copy_from_slice(b"jorp");
        buf[to + 0xA0..to + 0xA4].copy_from_slice(&0xE175_0001u32.to_le_bytes());

        // proj + jpt!
        let po = index_off + proj_rel;
        buf[po + 0x1E4..po + 0x1E8].copy_from_slice(&12.0f32.to_le_bytes());
        buf[po + 0x224..po + 0x228].copy_from_slice(b"!tpj");
        buf[po + 0x230..po + 0x234].copy_from_slice(&0xE176_0002u32.to_le_bytes());

        let jo = index_off + jpt_rel;
        buf[jo + 0x1D0..jo + 0x1D4].copy_from_slice(&24.0f32.to_le_bytes());
        buf[jo + 0x1D4..jo + 0x1D8].copy_from_slice(&24.0f32.to_le_bytes());
        buf[jo + 0x1D8..jo + 0x1DC].copy_from_slice(&30.0f32.to_le_bytes());

        // eqip camo
        let eo = index_off + eqip_rel;
        buf[eo + 0x308..eo + 0x30A].copy_from_slice(&3i16.to_le_bytes());
        buf[eo + 0x30C..eo + 0x310].copy_from_slice(&45.0f32.to_le_bytes());

        // vehi hog
        let vo = index_off + vehi_rel;
        buf[vo + 0x2E4..vo + 0x2E8].copy_from_slice(&1u32.to_le_bytes());
        buf[vo + 0x2E8..vo + 0x2EC].copy_from_slice(&(vbase + seat_rel as u32).to_le_bytes());
        buf[vo + 0x2F4..vo + 0x2F6].copy_from_slice(&1i16.to_le_bytes());
        buf[vo + 0x2F8..vo + 0x2FC].copy_from_slice(&0.22f32.to_le_bytes());
        let so = index_off + seat_rel;
        buf[so + 0x04..so + 0x0C].copy_from_slice(b"W-driver");

        CacheFile::from_bytes("obj_test.map".into(), buf).expect("parse obj map")
    }

    #[test]
    fn parses_synthetic_weapon_projectile_equipment_and_vehicle() {
        let map = build_synthetic_objects_map();
        let w = inspect_weapon(&map, 0xE174_0000).expect("weapon");
        assert_eq!(w.label, "br");
        assert_eq!(w.zoom_levels, 1);
        assert_eq!(w.magazines[0].rounds_loaded_max, 36);
        assert_eq!(w.triggers[0].projectiles_per_shot, 1);
        let proj = w.triggers[0].projectile.as_ref().expect("proj");
        assert_eq!(proj.initial_velocity, 12.0);
        let dmg = proj.impact_damage.as_ref().expect("jpt");
        assert_eq!(dmg.damage_upper_max, 30.0);

        let eq = inspect_equipment(&map, 0xE177_0003).expect("eqip");
        assert_eq!(eq.powerup_type, 3);
        assert_eq!(eq.powerup_type_name, "active_camouflage");
        assert_eq!(eq.powerup_time, 45.0);

        let veh = inspect_vehicle(&map, 0xE178_0004).expect("vehi");
        assert_eq!(veh.vehicle_type_name, "human_jeep");
        assert!(veh.seats[0].is_driver);

        let wj = extract_weapons_json(&map).expect("weapons.json");
        assert!(wj["weapons"]["weapons/custom/br"].is_object());
        assert!(wj["equipment"]["powerups/custom_camo"].is_object());
        let vj = extract_vehicles_json(&map).expect("vehicles.json");
        assert!(vj["vehicles"]["vehicles/custom/hog"].is_object());
    }

    #[test]
    fn optional_live_stock_bloodgulch_objects() {
        let p = Path::new(r"C:\Users\will\prj\HalcyonRing\maps\bloodgulch.map");
        if !p.is_file() {
            return;
        }
        let map = CacheFile::open(p).expect("open bloodgulch");
        let wj = extract_weapons_json(&map).expect("weapons.json");
        let sg = &wj["weapons"]["weapons/shotgun/shotgun"];
        assert_eq!(sg["triggers"][0]["projectiles_per_shot"], 15);
        assert_eq!(sg["magazines"][0]["rounds_loaded_max"], 12);
        let rl = &wj["weapons"]["weapons/rocket launcher/rocket launcher"];
        assert_eq!(rl["triggers"][0]["projectile"]["detonation_damage"]["radius_upper"], 2.0);
        let sr = &wj["weapons"]["weapons/sniper rifle/sniper rifle"];
        assert_eq!(sr["zoom_levels"], 2);
        assert_eq!(wj["equipment"]["powerups/active camouflage"]["powerup_type_name"], "active_camouflage");
        let vj = extract_vehicles_json(&map).expect("vehicles.json");
        assert_eq!(vj["vehicles"]["vehicles/warthog/mp_warthog"]["vehicle_type_name"], "human_jeep");
        assert_eq!(vj["vehicles"]["vehicles/scorpion/scorpion_mp"]["vehicle_type_name"], "human_tank");
    }
}
