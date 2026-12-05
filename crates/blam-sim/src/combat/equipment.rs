//! All 24 compiled Halo Reach equipment / armor-ability type flags
//! (`global_equipment_type_flags` at `dll+0xa510d0`, stored at `eqip_tag+0x230`)
//! and `equipment_deactivated_by_flags`.

/// Offset of the 24-bit `global_equipment_type_flags` word inside an `eqip` tag definition.
pub const EQUIPMENT_TAG_TYPE_FLAGS_OFFSET: usize = 0x230;

/// Total compiled Reach equipment / armor-ability type bits (`0..=23`) at `0xa510d0`.
pub const EQUIPMENT_TYPE_COUNT: usize = 24;

/// All 24 compiled Reach equipment / armor-ability type bits (`0..=23`) traced from `dll+0xa510d0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EquipmentTypeFlag {
    MultiplayerPowerup = 0,
    Spawner = 1,
    ProximityMine = 2,
    MotionTrackerNoise = 3,
    Showme = 4,
    InvincibilityMode = 5,
    TreeOfLife = 6,
    Shapeshifter = 7,
    PlayerTraitField = 8,
    AiTraitField = 9,
    RepulsorField = 10,
    Daddy = 11,
    LaserDesignation = 12,
    SuperJump = 13,
    AmmoPack = 14,
    PowerFist = 15,
    HealthPack = 16,
    JetPack = 17,
    Hologram = 18,
    SpecialWeapon = 19,
    SpecialMove = 20,
    EngineerShields = 21,
    Sprint = 22,
    Flashlight = 23,
}

impl EquipmentTypeFlag {
    pub const fn from_bit(bit: u8) -> Option<Self> {
        match bit {
            0 => Some(Self::MultiplayerPowerup),
            1 => Some(Self::Spawner),
            2 => Some(Self::ProximityMine),
            3 => Some(Self::MotionTrackerNoise),
            4 => Some(Self::Showme),
            5 => Some(Self::InvincibilityMode),
            6 => Some(Self::TreeOfLife),
            7 => Some(Self::Shapeshifter),
            8 => Some(Self::PlayerTraitField),
            9 => Some(Self::AiTraitField),
            10 => Some(Self::RepulsorField),
            11 => Some(Self::Daddy),
            12 => Some(Self::LaserDesignation),
            13 => Some(Self::SuperJump),
            14 => Some(Self::AmmoPack),
            15 => Some(Self::PowerFist),
            16 => Some(Self::HealthPack),
            17 => Some(Self::JetPack),
            18 => Some(Self::Hologram),
            19 => Some(Self::SpecialWeapon),
            20 => Some(Self::SpecialMove),
            21 => Some(Self::EngineerShields),
            22 => Some(Self::Sprint),
            23 => Some(Self::Flashlight),
            _ => None,
        }
    }

    pub const fn mask(self) -> u32 {
        1u32 << (self as u8)
    }
}

/// Models the bit test inside `equipment_has_active_type` (`dll+0x5da390`):
/// checks `(eqip_tag_flags_230 >> bit) & 1 != 0 && equipment_is_active`.
pub const fn equipment_has_type(
    eqip_tag_flags_230: u32,
    flag: EquipmentTypeFlag,
    is_active: bool,
) -> bool {
    is_active && (eqip_tag_flags_230 & flag.mask()) != 0
}

/// Descriptor for one of the 24 `global_equipment_type_flags` bits (`dll+0xa510d0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipmentTypeSpec {
    pub flag: EquipmentTypeFlag,
    pub bit: u8,
    pub mask: u32,
    pub name: &'static str,
}

/// All 24 compiled Reach equipment / armor-ability type flags traced at `dll+0xa510d0`.
pub const EQUIPMENT_TYPE_SPECS: [EquipmentTypeSpec; EQUIPMENT_TYPE_COUNT] = [
    EquipmentTypeSpec { flag: EquipmentTypeFlag::MultiplayerPowerup, bit: 0, mask: 1 << 0, name: "multiplayer_powerup" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Spawner, bit: 1, mask: 1 << 1, name: "spawner" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::ProximityMine, bit: 2, mask: 1 << 2, name: "proximity_mine" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::MotionTrackerNoise, bit: 3, mask: 1 << 3, name: "motion_tracker_noise" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Showme, bit: 4, mask: 1 << 4, name: "showme" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::InvincibilityMode, bit: 5, mask: 1 << 5, name: "invincibility_mode" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::TreeOfLife, bit: 6, mask: 1 << 6, name: "treeoflife" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Shapeshifter, bit: 7, mask: 1 << 7, name: "shapeshifter" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::PlayerTraitField, bit: 8, mask: 1 << 8, name: "player_trait_field" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::AiTraitField, bit: 9, mask: 1 << 9, name: "ai_trait_field" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::RepulsorField, bit: 10, mask: 1 << 10, name: "repulsor_field" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Daddy, bit: 11, mask: 1 << 11, name: "daddy" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::LaserDesignation, bit: 12, mask: 1 << 12, name: "laser_designation" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::SuperJump, bit: 13, mask: 1 << 13, name: "super_jump" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::AmmoPack, bit: 14, mask: 1 << 14, name: "ammo_pack" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::PowerFist, bit: 15, mask: 1 << 15, name: "power_fist" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::HealthPack, bit: 16, mask: 1 << 16, name: "health_pack" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::JetPack, bit: 17, mask: 1 << 17, name: "jet_pack" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Hologram, bit: 18, mask: 1 << 18, name: "hologram" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::SpecialWeapon, bit: 19, mask: 1 << 19, name: "special_weapon" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::SpecialMove, bit: 20, mask: 1 << 20, name: "special_move" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::EngineerShields, bit: 21, mask: 1 << 21, name: "engineer_shields" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Sprint, bit: 22, mask: 1 << 22, name: "sprint" },
    EquipmentTypeSpec { flag: EquipmentTypeFlag::Flashlight, bit: 23, mask: 1 << 23, name: "flashlight" },
];

/// `equipment_deactivated_by_flags` defined at `dll+0x8c5f00`.
pub mod equipment_deactivation_flags {
    pub const RELOAD: u32 = 1 << 0;
    pub const MELEE: u32 = 1 << 1;
    pub const WEAPONS: u32 = 1 << 2;
    pub const GRENADES: u32 = 1 << 3;
    pub const CROUCH: u32 = 1 << 4;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_type_flags_cover_all_24_reach_bits() {
        assert_eq!(EQUIPMENT_TYPE_SPECS.len(), 24);
        let mut combined = 0u32;
        for (i, spec) in EQUIPMENT_TYPE_SPECS.iter().enumerate() {
            assert_eq!(spec.bit as usize, i);
            assert_eq!(spec.mask, 1u32 << i);
            assert_eq!(EquipmentTypeFlag::from_bit(i as u8), Some(spec.flag));
            combined |= spec.mask;
        }
        assert_eq!(combined, 0x00ff_ffff);
        assert_eq!(EquipmentTypeFlag::from_bit(24), None);

        // Matches 0x5d8f00 (treeoflife = 0x40) & 0x5d8fe0 (special_weapon = 0x80000)
        assert_eq!(EquipmentTypeFlag::TreeOfLife.mask(), 0x40);
        assert_eq!(EquipmentTypeFlag::SpecialWeapon.mask(), 0x80000);
        assert_eq!(EquipmentTypeFlag::SpecialMove.mask(), 0x100000);

        assert!(equipment_has_type(0x0002_0000, EquipmentTypeFlag::JetPack, true));
        assert!(!equipment_has_type(0x0002_0000, EquipmentTypeFlag::JetPack, false));
    }
}
