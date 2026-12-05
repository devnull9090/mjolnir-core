//! Complete 44-byte (`0x2c`) Halo Reach / CU4 player/editor traits block
//! stored at `SandboxVariant + 0xf864..+0xf890` and applied to editing players
//! in sandbox engine vtable slot 32 (`0x303f10`).
//!
//! Field order, bit widths, and clamping rules mirror the five CU4 trait
//! readers (`0x21cb20` vitality, `0x21d0a0` weapons, `0x21d450` movement,
//! `0x21d7f0` appearance, `0x21da20` sensors) and the sandbox variant validator
//! (`0x398100`).

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::Result;

/// Sub-block 1 (`+0x00..+0x0c`, 12 bytes): Shields and vitality (`0x21cb20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct VitalityTraits {
    /// 4 bits (`0..=12`, `0` = unchanged, `12` = invulnerable).
    pub damage_resistance: u8,
    /// 3 bits (`0..=6`).
    pub health_multiplier: u8,
    /// 4 bits (`0..=14`).
    pub health_regen_rate: u8,
    /// 3 bits (`0..=6`).
    pub shield_multiplier: u8,
    /// 4 bits (`0..=14`).
    pub shield_regen_rate: u8,
    /// 4 bits (`0..=14`).
    pub overshield_regen_rate: u8,
    /// 2 bits (`0..=2`).
    pub headshot_immunity: u8,
    /// 3 bits (`0..=5`).
    pub shield_vampirism: u8,
    /// 2 bits (`0..=2`).
    pub assassination_immunity: u8,
    /// 2 bits (`0..=2`).
    pub cannot_die_from_damage: u8,
    pub _pad: [u8; 2],
}

/// Sub-block 2 (`+0x0c..+0x18`, 12 bytes): Weapons and damage (`0x21d0a0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct WeaponTraits {
    /// 4 bits (`0..=12`).
    pub damage_multiplier: u8,
    /// 4 bits (`0..=12`).
    pub melee_damage_multiplier: u8,
    /// 2 bits (`0..=2`).
    pub grenade_regen: u8,
    /// 2 bits (`0..=2`).
    pub weapon_pickup: u8,
    /// 4 bits (`0..=14`).
    pub grenade_count: u8,
    /// 2 bits (`0..=3`: unchanged, disabled, enabled, bottomless).
    pub infinite_ammo: u8,
    /// 2 bits (`0..=3`).
    pub ability_usage: u8,
    /// 2 bits (`0..=2`).
    pub abilities_drop_on_death: u8,
    /// 2 bits (`0..=2`).
    pub infinite_ability: u8,
    /// 8 bits signed (`-4..=63`, `-3` = unchanged).
    pub primary_weapon: i8,
    /// 8 bits signed (`-4..=63`, `-3` = unchanged).
    pub secondary_weapon: i8,
    /// 8 bits signed (`-4..=31`, `-3` = unchanged).
    pub ability: i8,
}

impl Default for WeaponTraits {
    fn default() -> Self {
        Self {
            damage_multiplier: 0,
            melee_damage_multiplier: 0,
            grenade_regen: 0,
            weapon_pickup: 0,
            grenade_count: 0,
            infinite_ammo: 0,
            ability_usage: 0,
            abilities_drop_on_death: 0,
            infinite_ability: 0,
            primary_weapon: -3,
            secondary_weapon: -3,
            ability: -3,
        }
    }
}

/// Sub-block 3 (`+0x18..+0x20`, 8 bytes): Movement (`0x21d450`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct MovementTraits {
    /// 5 bits (`0..=17`, `0` = unchanged, `6` = 100%, `17` = 300%).
    pub movement_speed: u8,
    /// 4 bits (`0..=13`).
    pub player_gravity: u8,
    /// 4 bits (`0..=8`).
    pub vehicle_usage: u8,
    /// 2 bits (`0..=3`).
    pub double_jump: u8,
    /// Optional 9-bit percentage (`-1` = unchanged, `0..=400`).
    pub jump_height: i32,
}

impl Default for MovementTraits {
    fn default() -> Self {
        Self {
            movement_speed: 0,
            player_gravity: 0,
            vehicle_usage: 0,
            double_jump: 0,
            jump_height: -1,
        }
    }
}

/// Sub-block 4 (`+0x20..+0x28`, 8 bytes): Appearance (`0x21d7f0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct AppearanceTraits {
    /// 3 bits (`0..=5`).
    pub active_camo: u8,
    /// 2 bits (`0..=3`).
    pub waypoint: u8,
    /// 2 bits (`0..=3`).
    pub visible_name: u8,
    /// 3 bits (`0..=4`).
    pub aura: u8,
    /// 4 bits (`0..=13`).
    pub forced_color: u8,
    pub _pad: [u8; 3],
}

/// Sub-block 5 (`+0x28..+0x2c`, 4 bytes): Sensors (`0x21da20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct SensorTraits {
    /// 3 bits (`0..=4`: unchanged, off, allies, normal, enhanced).
    pub radar_state: u8,
    /// 3 bits (`0..=7`: unchanged, 10m..150m).
    pub radar_range: u8,
    /// 2 bits (`0..=2`).
    pub directional_damage_indicator: u8,
    pub _pad: u8,
}

/// Complete `0x2c`-byte (44-byte) editor traits struct at
/// `SandboxVariant + 0xf864..+0xf890`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct EditorTraits {
    pub vitality: VitalityTraits,
    pub weapons: WeaponTraits,
    pub movement: MovementTraits,
    pub appearance: AppearanceTraits,
    pub sensors: SensorTraits,
}

impl EditorTraits {
    pub const SIZE: usize = 0x2c;

    /// Returns a clamped copy using the exact bounds checked by `0x398100`.
    pub fn sanitized(self) -> Self {
        let clamp_zero = |v: u8, limit: u8| if v < limit { v } else { 0 };
        let v = self.vitality;
        let w = self.weapons;
        let m = self.movement;
        let a = self.appearance;
        let s = self.sensors;

        Self {
            vitality: VitalityTraits {
                damage_resistance: clamp_zero(v.damage_resistance, 13),
                health_multiplier: clamp_zero(v.health_multiplier, 7),
                health_regen_rate: clamp_zero(v.health_regen_rate, 15),
                shield_multiplier: clamp_zero(v.shield_multiplier, 7),
                shield_regen_rate: clamp_zero(v.shield_regen_rate, 15),
                overshield_regen_rate: clamp_zero(v.overshield_regen_rate, 15),
                headshot_immunity: clamp_zero(v.headshot_immunity, 3),
                shield_vampirism: clamp_zero(v.shield_vampirism, 6),
                assassination_immunity: clamp_zero(v.assassination_immunity, 3),
                cannot_die_from_damage: clamp_zero(v.cannot_die_from_damage, 3),
                _pad: [0; 2],
            },
            weapons: WeaponTraits {
                damage_multiplier: clamp_zero(w.damage_multiplier, 13),
                melee_damage_multiplier: clamp_zero(w.melee_damage_multiplier, 13),
                grenade_regen: clamp_zero(w.grenade_regen, 3),
                weapon_pickup: clamp_zero(w.weapon_pickup, 3),
                grenade_count: clamp_zero(w.grenade_count, 15),
                infinite_ammo: clamp_zero(w.infinite_ammo, 4),
                ability_usage: clamp_zero(w.ability_usage, 4),
                abilities_drop_on_death: clamp_zero(w.abilities_drop_on_death, 3),
                infinite_ability: clamp_zero(w.infinite_ability, 3),
                primary_weapon: if (-4..=63).contains(&w.primary_weapon) {
                    w.primary_weapon
                } else {
                    -3
                },
                secondary_weapon: if (-4..=63).contains(&w.secondary_weapon) {
                    w.secondary_weapon
                } else {
                    -3
                },
                ability: if (-4..=31).contains(&w.ability) {
                    w.ability
                } else {
                    -3
                },
            },
            movement: MovementTraits {
                movement_speed: clamp_zero(m.movement_speed, 18),
                player_gravity: clamp_zero(m.player_gravity, 14),
                vehicle_usage: clamp_zero(m.vehicle_usage, 9),
                double_jump: clamp_zero(m.double_jump, 4),
                jump_height: if (-1..=400).contains(&m.jump_height) {
                    m.jump_height
                } else {
                    -1
                },
            },
            appearance: AppearanceTraits {
                active_camo: clamp_zero(a.active_camo, 6),
                waypoint: clamp_zero(a.waypoint, 4),
                visible_name: clamp_zero(a.visible_name, 4),
                aura: clamp_zero(a.aura, 5),
                forced_color: clamp_zero(a.forced_color, 14),
                _pad: [0; 3],
            },
            sensors: SensorTraits {
                radar_state: clamp_zero(s.radar_state, 5),
                radar_range: clamp_zero(s.radar_range, 8),
                directional_damage_indicator: clamp_zero(s.directional_damage_indicator, 3),
                _pad: 0,
            },
        }
    }

    /// Returns `true` if every field is within CU4 `0x398100`'s valid domain.
    pub fn is_valid(&self) -> bool {
        let mut norm = *self;
        norm.vitality._pad = [0; 2];
        norm.appearance._pad = [0; 3];
        norm.sensors._pad = 0;
        norm == norm.sanitized()
    }

    /// Encodes all 5 trait blocks into the simulation's bitstream (`0x21e230`),
    /// matching the field order verified in `0x21cb20..0x21da20`.
    pub fn encode_wire(&self, w: &mut BitWriter) -> Result<()> {
        let t = self.sanitized();
        // 1. Vitality (`0x21cb20`)
        w.write_u32(u32::from(t.vitality.damage_resistance), 4)?;
        w.write_u32(u32::from(t.vitality.health_multiplier), 3)?;
        w.write_u32(u32::from(t.vitality.health_regen_rate), 4)?;
        w.write_u32(u32::from(t.vitality.shield_multiplier), 3)?;
        w.write_u32(u32::from(t.vitality.shield_regen_rate), 4)?;
        w.write_u32(u32::from(t.vitality.overshield_regen_rate), 4)?;
        w.write_u32(u32::from(t.vitality.headshot_immunity), 2)?;
        w.write_u32(u32::from(t.vitality.shield_vampirism), 3)?;
        w.write_u32(u32::from(t.vitality.assassination_immunity), 2)?;
        w.write_u32(u32::from(t.vitality.cannot_die_from_damage), 2)?;

        // 2. Weapons (`0x21d0a0`)
        w.write_u32(u32::from(t.weapons.damage_multiplier), 4)?;
        w.write_u32(u32::from(t.weapons.melee_damage_multiplier), 4)?;
        w.write_u32(u32::from(t.weapons.primary_weapon as u8), 8)?;
        w.write_u32(u32::from(t.weapons.secondary_weapon as u8), 8)?;
        w.write_u32(u32::from(t.weapons.grenade_count), 4)?;
        w.write_u32(u32::from(t.weapons.infinite_ammo), 2)?;
        w.write_u32(u32::from(t.weapons.grenade_regen), 2)?;
        w.write_u32(u32::from(t.weapons.weapon_pickup), 2)?;
        w.write_u32(u32::from(t.weapons.ability_usage), 2)?;
        w.write_u32(u32::from(t.weapons.abilities_drop_on_death), 2)?;
        w.write_u32(u32::from(t.weapons.infinite_ability), 2)?;
        w.write_u32(u32::from(t.weapons.ability as u8), 8)?;

        // 3. Movement (`0x21d450`)
        w.write_u32(u32::from(t.movement.movement_speed), 5)?;
        w.write_u32(u32::from(t.movement.player_gravity), 4)?;
        w.write_u32(u32::from(t.movement.vehicle_usage), 4)?;
        w.write_u32(u32::from(t.movement.double_jump), 2)?;
        if t.movement.jump_height >= 0 {
            w.write_bool(true);
            w.write_u32(t.movement.jump_height as u32, 9)?;
        } else {
            w.write_bool(false);
        }

        // 4. Appearance (`0x21d7f0`)
        w.write_u32(u32::from(t.appearance.active_camo), 3)?;
        w.write_u32(u32::from(t.appearance.waypoint), 2)?;
        w.write_u32(u32::from(t.appearance.visible_name), 2)?;
        w.write_u32(u32::from(t.appearance.aura), 3)?;
        w.write_u32(u32::from(t.appearance.forced_color), 4)?;

        // 5. Sensors (`0x21da20`)
        w.write_u32(u32::from(t.sensors.radar_state), 3)?;
        w.write_u32(u32::from(t.sensors.radar_range), 3)?;
        w.write_u32(u32::from(t.sensors.directional_damage_indicator), 2)?;
        Ok(())
    }

    /// Decodes all 5 trait blocks from the simulation's bitstream with CU4's
    /// exact per-field clamps (`0x21cb20..0x21da20`).
    pub fn decode_wire(r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self::default();

        // 1. Vitality
        out.vitality.damage_resistance = r.read_u32(4)? as u8;
        out.vitality.health_multiplier = r.read_u32(3)? as u8;
        out.vitality.health_regen_rate = r.read_u32(4)? as u8;
        out.vitality.shield_multiplier = r.read_u32(3)? as u8;
        out.vitality.shield_regen_rate = r.read_u32(4)? as u8;
        out.vitality.overshield_regen_rate = r.read_u32(4)? as u8;
        out.vitality.headshot_immunity = r.read_u32(2)? as u8;
        out.vitality.shield_vampirism = r.read_u32(3)? as u8;
        out.vitality.assassination_immunity = r.read_u32(2)? as u8;
        out.vitality.cannot_die_from_damage = r.read_u32(2)? as u8;

        // 2. Weapons
        out.weapons.damage_multiplier = r.read_u32(4)? as u8;
        out.weapons.melee_damage_multiplier = r.read_u32(4)? as u8;
        let pw = (r.read_u32(8)? as u8) as i8;
        out.weapons.primary_weapon = if (-4..=63).contains(&pw) { pw } else { -3 };
        let sw = (r.read_u32(8)? as u8) as i8;
        out.weapons.secondary_weapon = if (-4..=63).contains(&sw) { sw } else { -3 };
        let gc = r.read_u32(4)? as u8;
        out.weapons.grenade_count = if gc > 14 { 1 } else { gc };
        out.weapons.infinite_ammo = r.read_u32(2)? as u8;
        let gr = r.read_u32(2)? as u8;
        out.weapons.grenade_regen = if gr > 2 { 1 } else { gr };
        let wp = r.read_u32(2)? as u8;
        out.weapons.weapon_pickup = if wp > 2 { 2 } else { wp };
        out.weapons.ability_usage = r.read_u32(2)? as u8;
        let ad = r.read_u32(2)? as u8;
        out.weapons.abilities_drop_on_death = if ad > 2 { 1 } else { ad };
        let ia = r.read_u32(2)? as u8;
        out.weapons.infinite_ability = if ia > 2 { 1 } else { ia };
        let ab = (r.read_u32(8)? as u8) as i8;
        out.weapons.ability = if (-4..=31).contains(&ab) { ab } else { -3 };

        // 3. Movement
        out.movement.movement_speed = r.read_u32(5)? as u8;
        out.movement.player_gravity = r.read_u32(4)? as u8;
        let vu = r.read_u32(4)? as u8;
        out.movement.vehicle_usage = if vu > 8 { 8 } else { vu };
        out.movement.double_jump = r.read_u32(2)? as u8;
        out.movement.jump_height = if r.read_bool()? {
            let jh = r.read_u32(9)? as i32;
            if jh > 400 { -1 } else { jh }
        } else {
            -1
        };

        // 4. Appearance
        let ac = r.read_u32(3)? as u8;
        out.appearance.active_camo = if ac > 5 { 0 } else { ac };
        out.appearance.waypoint = r.read_u32(2)? as u8;
        out.appearance.visible_name = r.read_u32(2)? as u8;
        let au = r.read_u32(3)? as u8;
        out.appearance.aura = if au > 4 { 0 } else { au };
        let fc = r.read_u32(4)? as u8;
        out.appearance.forced_color = if fc > 13 { 0 } else { fc };

        // 5. Sensors
        let rs = r.read_u32(3)? as u8;
        out.sensors.radar_state = if rs > 4 { 3 } else { rs };
        out.sensors.radar_range = r.read_u32(3)? as u8;
        let ddi = r.read_u32(2)? as u8;
        out.sensors.directional_damage_indicator = if ddi > 2 { 2 } else { ddi };

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn editor_traits_abi_layout_matches_0x398100() {
        assert_eq!(size_of::<VitalityTraits>(), 12);
        assert_eq!(size_of::<WeaponTraits>(), 12);
        assert_eq!(size_of::<MovementTraits>(), 8);
        assert_eq!(size_of::<AppearanceTraits>(), 8);
        assert_eq!(size_of::<SensorTraits>(), 4);
        assert_eq!(size_of::<EditorTraits>(), 0x2c);

        assert_eq!(offset_of!(EditorTraits, vitality), 0x00);
        assert_eq!(offset_of!(EditorTraits, weapons), 0x0c);
        assert_eq!(offset_of!(EditorTraits, movement), 0x18);
        assert_eq!(offset_of!(EditorTraits, appearance), 0x20);
        assert_eq!(offset_of!(EditorTraits, sensors), 0x28);

        // Verify sentinel offsets match 0x398070 (+0xf878 = +0x14, +0xf880 = +0x1c)
        assert_eq!(
            offset_of!(EditorTraits, weapons) + offset_of!(WeaponTraits, infinite_ability),
            0x14
        );
        assert_eq!(
            offset_of!(EditorTraits, weapons) + offset_of!(WeaponTraits, primary_weapon),
            0x15
        );
        assert_eq!(
            offset_of!(EditorTraits, movement) + offset_of!(MovementTraits, jump_height),
            0x1c
        );
    }

    #[test]
    fn editor_traits_wire_round_trip_and_sanitization() {
        let mut t = EditorTraits::default();
        assert!(t.is_valid());
        t.vitality.damage_resistance = 12; // invulnerable
        t.vitality.cannot_die_from_damage = 2; // enabled
        t.weapons.infinite_ammo = 3; // bottomless
        t.weapons.primary_weapon = 5;
        t.weapons.ability = 1;
        t.movement.movement_speed = 11; // 150%
        t.movement.jump_height = 175;
        t.appearance.waypoint = 3;
        t.appearance.forced_color = 2;
        t.sensors.radar_state = 4; // enhanced
        t.sensors.radar_range = 6; // 100m
        assert!(t.is_valid());

        let mut w = BitWriter::new();
        t.encode_wire(&mut w).unwrap();
        let bytes = w.finish();
        let dec = EditorTraits::decode_wire(&mut BitReader::new(&bytes)).unwrap();
        assert_eq!(dec, t);

        // Invalid values get sanitized per 0x398100
        let mut bad = t;
        bad.vitality.damage_resistance = 15;
        bad.movement.jump_height = 500;
        bad.weapons.primary_weapon = 99;
        assert!(!bad.is_valid());
        let fixed = bad.sanitized();
        assert!(fixed.is_valid());
        assert_eq!(fixed.vitality.damage_resistance, 0);
        assert_eq!(fixed.movement.jump_height, -1);
        assert_eq!(fixed.weapons.primary_weapon, -3);
    }
}
