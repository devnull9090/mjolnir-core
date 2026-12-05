//! Damage application (`0x5b8cb0`, `0x65cf00`), deterministic Blam LCG RNG
//! (`[TLS+0x4b0]`), all 16 `jpt!` `damage_effect_flags` (`0xa6a930`), and key
//! `weapon_datum` (`0x330` B) / `projectile_datum` (`0x24c` B) runtime offsets.

/// Byte size of the `DamageData` packet initialized by `damage_data_new` (`0x65cf00`).
pub const DAMAGE_DATA_SIZE: usize = 0x220;

/// Maximum objects considered by one `area_damage` (`0x679560`) explosion (`docs/engine_area_damage.md`).
pub const AREA_DAMAGE_CANDIDATE_CAP: usize = 64;

/// Total `jpt!` `damage_effect_flags` bits (`0..=15`) traced at `0xa6a930`.
pub const DAMAGE_EFFECT_FLAG_COUNT: usize = 16;

/// Multiplier of Blam's deterministic 32-bit LCG at `[TLS+0x4b0]` (`0x5b8d2b`).
pub const BLAM_LCG_MULTIPLIER: u32 = 0x0019_660d;
/// Additive increment of Blam's deterministic 32-bit LCG (`0x5b8d31`).
pub const BLAM_LCG_INCREMENT: u32 = 0x3c6e_f35f;

/// Deterministic 32-bit linear congruential generator used by `[TLS+0x4b0]`
/// inside `object_cause_damage` (`0x5b8cb0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlamLcg {
    pub seed: u32,
}

impl BlamLcg {
    pub const fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// Advances the LCG one step and returns a uniform float in `[0.0, 1.0)`
    /// matching `((seed >> 16) as f32) * (1.0 / 65536.0)` (`0x5b8d2b..0x5b8d48`).
    pub fn next_unit_f32(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(BLAM_LCG_MULTIPLIER)
            .wrapping_add(BLAM_LCG_INCREMENT);
        ((self.seed >> 16) as f32) * (1.0 / 65536.0)
    }
}

/// Inputs to `object_cause_damage`'s damage roll (`dll+0x5b8cb0..0x5b8d7f`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageRollInput {
    /// `jpt! + 0x20`
    pub damage_minimum: f32,
    /// `jpt! + 0x24`
    pub damage_lower_bound: f32,
    /// `jpt! + 0x28`
    pub damage_upper_bound: f32,
    /// `jpt! + 0x98`
    pub bonus_damage: f32,
    /// `damage_data + 0x54` (initialized to `1.0f` by `0x65cf00`)
    pub damage_scale: f32,
    /// `damage_data + 0x5c` (initialized to `1.0f` by `0x65cf00`)
    pub modifier_scale: f32,
    /// `damage_data + 0x68 != 0`
    pub apply_bonus: bool,
}

/// Pure-Rust model of `object_cause_damage`'s exact deterministic roll (`0x5b8cf6..0x5b8d7f`).
/// Only consumes `rng` when `damage_lower_bound != damage_upper_bound` (matching `0x5b8d00`).
pub fn compute_damage_roll(input: &DamageRollInput, rng: &mut BlamLcg) -> f32 {
    let base = if input.damage_lower_bound != input.damage_upper_bound {
        let roll = rng.next_unit_f32();
        input.damage_lower_bound + (input.damage_upper_bound - input.damage_lower_bound) * roll
    } else {
        input.damage_lower_bound
    };
    let mut dmg = input.damage_minimum * (1.0 - input.damage_scale) + base * input.damage_scale;
    if input.apply_bonus {
        dmg += input.bonus_damage;
    }
    dmg * input.modifier_scale
}

/// All 16 `jpt!` `damage_effect_flags` bits (`0..=15`) traced from `dll+0xa6a930`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DamageEffectFlag {
    DoesNotHurtOwner = 0,
    CanCauseHeadshots = 1,
    IgnoresHeadshotObstructions = 2,
    PingsResistantUnits = 3,
    DoesNotHurtFriends = 4,
    DoesNotPingUnits = 5,
    DetonatesExplosives = 6,
    OnlyHurtsShields = 7,
    CausesFlamingDeath = 8,
    DamageIndicatorsAlwaysPointDown = 9,
    SkipsShields = 10,
    OnlyHurtsOneInfectionForm = 11,
    InfectionFormPop = 12,
    IgnoreSeatScaleForDirDmg = 13,
    ForcesHardPingIfBodyDmg = 14,
    ForcesHardPingAlways = 15,
}

impl DamageEffectFlag {
    pub const fn mask(self) -> u16 {
        1u16 << (self as u8)
    }
}

/// Descriptor for one `jpt!` `damage_effect_flags` bit (`dll+0xa6a930`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageEffectFlagSpec {
    pub flag: DamageEffectFlag,
    pub bit: u8,
    pub mask: u16,
    pub name: &'static str,
}

/// All 16 `jpt!` `damage_effect_flags` traced from `dll+0xa6a930`.
pub const DAMAGE_EFFECT_FLAGS: [DamageEffectFlagSpec; DAMAGE_EFFECT_FLAG_COUNT] = [
    DamageEffectFlagSpec { flag: DamageEffectFlag::DoesNotHurtOwner, bit: 0, mask: 0x0001, name: "does not hurt owner" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::CanCauseHeadshots, bit: 1, mask: 0x0002, name: "can cause headshots" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::IgnoresHeadshotObstructions, bit: 2, mask: 0x0004, name: "ignores headshot obstructions" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::PingsResistantUnits, bit: 3, mask: 0x0008, name: "pings resistant units" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::DoesNotHurtFriends, bit: 4, mask: 0x0010, name: "does not hurt friends" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::DoesNotPingUnits, bit: 5, mask: 0x0020, name: "does not ping units" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::DetonatesExplosives, bit: 6, mask: 0x0040, name: "detonates explosives" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::OnlyHurtsShields, bit: 7, mask: 0x0080, name: "only hurts shields" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::CausesFlamingDeath, bit: 8, mask: 0x0100, name: "causes flaming death" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::DamageIndicatorsAlwaysPointDown, bit: 9, mask: 0x0200, name: "damage indicators always point down" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::SkipsShields, bit: 10, mask: 0x0400, name: "skips shields" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::OnlyHurtsOneInfectionForm, bit: 11, mask: 0x0800, name: "only hurts one infection form" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::InfectionFormPop, bit: 12, mask: 0x1000, name: "infection form pop" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::IgnoreSeatScaleForDirDmg, bit: 13, mask: 0x2000, name: "ignore seat scale for dir. dmg" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::ForcesHardPingIfBodyDmg, bit: 14, mask: 0x4000, name: "forces hard ping if body dmg" },
    DamageEffectFlagSpec { flag: DamageEffectFlag::ForcesHardPingAlways, bit: 15, mask: 0x8000, name: "forces hard ping always" },
];

/// Verified CU4 field offsets inside `DamageData` (`0x220` B, `0x65cf00`).
pub mod damage_data_offsets {
    pub const JPT_TAG_HANDLE: usize = 0x000;
    pub const FLAGS: usize = 0x004;
    pub const LOCATION_BSP: usize = 0x020;
    pub const ORIGIN: usize = 0x024;
    pub const DAMAGE_SCALE: usize = 0x054;
    pub const DAMAGE_MULTIPLIER: usize = 0x058;
    pub const MODIFIER_SCALE: usize = 0x05c;
    pub const APPLY_BONUS_BYTE: usize = 0x068;
    pub const RNG_TLS_OFFSET: usize = 0x4b0;
}

/// Verified CU4 runtime offsets inside `weapon_datum` (`0x330` B, `0x5beab0` & `0x11d20`).
pub mod weapon_datum_offsets {
    pub const WEAPON_FLAGS: usize = 0x1b8;
    pub const BARREL_OR_RELOAD_BYTE: usize = 0x1c1;
    pub const HEAT: usize = 0x1d0;
    pub const AGE_OR_BATTERY: usize = 0x1e8;
    pub const TRIGGER_STATES: usize = 0x1f4;
    pub const MAGAZINE_FLAGS: usize = 0x29d;
    pub const MAGAZINE_AMMO_COUNT: usize = 0x2b4;
    pub const FIRE_OR_CHARGE_TICKS: usize = 0x2f0;
    pub const TRACKED_TARGET_HANDLE: usize = 0x2f4;
}

/// Verified CU4 runtime offsets inside `projectile_datum` (`0x24c` B, `0x645450` & `0x11d20`).
pub mod projectile_datum_offsets {
    pub const PROJECTILE_FLAGS: usize = 0x198;
    pub const MATERIAL_RESPONSE_INDEX: usize = 0x1a6;
    pub const SYNCED_FLIGHT_FLAGS: usize = 0x1aa;
    pub const HOMING_TARGET_HANDLES: usize = 0x1c0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_damage_roll_matches_0x5b8cb0() {
        let mut rng = BlamLcg::new(0x1234_5678);
        // When lower == upper, RNG seed must NOT advance!
        let fixed = DamageRollInput {
            damage_minimum: 10.0,
            damage_lower_bound: 50.0,
            damage_upper_bound: 50.0,
            bonus_damage: 5.0,
            damage_scale: 0.5,
            modifier_scale: 2.0,
            apply_bonus: true,
        };
        let dmg = compute_damage_roll(&fixed, &mut rng);
        assert_eq!(rng.seed, 0x1234_5678);
        // (10 * 0.5 + 50 * 0.5 + 5) * 2 = 35 * 2 = 70
        assert!((dmg - 70.0).abs() < 1e-5);

        // When lower != upper, RNG advances by LCG step
        let ranged = DamageRollInput {
            damage_lower_bound: 40.0,
            damage_upper_bound: 60.0,
            damage_scale: 1.0,
            modifier_scale: 1.0,
            apply_bonus: false,
            ..fixed
        };
        let d2 = compute_damage_roll(&ranged, &mut rng);
        assert_eq!(
            rng.seed,
            0x1234_5678u32
                .wrapping_mul(BLAM_LCG_MULTIPLIER)
                .wrapping_add(BLAM_LCG_INCREMENT)
        );
        assert!((40.0..=60.0).contains(&d2));
    }

    #[test]
    fn jpt_damage_flags_cover_all_16_bits() {
        assert_eq!(DAMAGE_EFFECT_FLAGS.len(), 16);
        let mut combined = 0u16;
        for (i, spec) in DAMAGE_EFFECT_FLAGS.iter().enumerate() {
            assert_eq!(spec.bit as usize, i);
            assert_eq!(spec.mask, 1u16 << i);
            assert_eq!(spec.flag.mask(), spec.mask);
            combined |= spec.mask;
        }
        assert_eq!(combined, 0xffff);
    }
}
