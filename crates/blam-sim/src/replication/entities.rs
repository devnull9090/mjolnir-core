//! Complete CU4 `c_simulation_entity_definition` catalog (all 30 entity types
//! `0..=29`, registered in `0x4d6a20`).

/// All 30 CU4 simulation entity types (`0..=29`).
///
/// IDs `0..=17` are global/non-object entities (`vtable slot 7 = false`);
/// IDs `18..=29` are world objects (`vtable slot 7 = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SimulationEntityType {
    SandboxEngineGlobals = 0,
    CustomEngineGlobals = 1,
    SurvivalEngineGlobals = 2,
    CampaignEngineGlobals = 3,
    GameEnginePlayer = 4,
    GameEngineMegaloTeam = 5,
    GameEngineStatborg = 6,
    BreakableSurfaceGroup = 7,
    MapVariant = 8,
    GameAi = 9,
    DebugGlobals = 10,
    GameCampaignMetagame = 11,
    GameChudScriptingGlobal = 12,
    GameChudScriptingPlayer = 13,
    GameCinematic = 14,
    UserInterfaceObjectiveGlobals = 15,
    SoundScriptedLoop = 16,
    DeviceGroup = 17,
    Mover = 18,
    Unit = 19,
    Biped = 20,
    Creature = 21,
    Item = 22,
    Generic = 23,
    GenericGarbage = 24,
    Vehicle = 25,
    Projectile = 26,
    Weapon = 27,
    Device = 28,
    Equipment = 29,
}

impl SimulationEntityType {
    pub const COUNT: usize = 30;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        if (raw as usize) < Self::COUNT {
            Some(SIMULATION_ENTITIES[raw as usize].id)
        } else {
            None
        }
    }

    pub const fn spec(self) -> &'static SimulationEntitySpec {
        &SIMULATION_ENTITIES[self as usize]
    }

    /// True for world object entities (`18..=29`, `vtable slot 7 = 0x067550`).
    pub const fn is_object(self) -> bool {
        (self as u8) >= 18
    }

    /// True for the four per-engine globals entities (`0..=3`).
    pub const fn is_engine_globals(self) -> bool {
        (self as u8) <= 3
    }
}

/// Static CU4 metadata for one `c_simulation_entity_definition` vtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimulationEntitySpec {
    pub id: SimulationEntityType,
    pub name: &'static str,
    pub is_object: bool,
    pub vtable_rva: u32,
    pub state_size: u32,
    pub creation_size: u32,
    pub dirty_flag_count: u8,
    pub state_encode_rva: u32,
    pub state_decode_rva: u32,
    pub promote_to_authority_rva: Option<u32>,
}

impl SimulationEntitySpec {
    /// Bitmask covering all `dirty_flag_count` flags (`1..=64` bits).
    pub const fn full_dirty_mask(&self) -> u64 {
        if self.dirty_flag_count >= 64 {
            u64::MAX
        } else {
            (1u64 << self.dirty_flag_count) - 1
        }
    }
}

use SimulationEntityType as E;

/// Complete 30-entry CU4 simulation entity definition table (`0..=29`).
pub const SIMULATION_ENTITIES: [SimulationEntitySpec; SimulationEntityType::COUNT] = [
    SimulationEntitySpec { id: E::SandboxEngineGlobals, name: "sandbox-engine-globals", is_object: false, vtable_rva: 0x8c2f00, state_size: 692, creation_size: 0, dirty_flag_count: 48, state_encode_rva: 0x56ec10, state_decode_rva: 0x56f300, promote_to_authority_rva: Some(0x56eb20) },
    SimulationEntitySpec { id: E::CustomEngineGlobals, name: "custom-engine-globals", is_object: false, vtable_rva: 0x8c2ff0, state_size: 552, creation_size: 0, dirty_flag_count: 44, state_encode_rva: 0x56f520, state_decode_rva: 0x56fbc0, promote_to_authority_rva: Some(0x56f4d0) },
    SimulationEntitySpec { id: E::SurvivalEngineGlobals, name: "survival-engine-globals", is_object: false, vtable_rva: 0x8c30e0, state_size: 320, creation_size: 0, dirty_flag_count: 41, state_encode_rva: 0x56ffb0, state_decode_rva: 0x5702b0, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::CampaignEngineGlobals, name: "campaign-engine-globals", is_object: false, vtable_rva: 0x8c31d0, state_size: 168, creation_size: 0, dirty_flag_count: 39, state_encode_rva: 0x570510, state_decode_rva: 0x570670, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::GameEnginePlayer, name: "game-engine-player", is_object: false, vtable_rva: 0x8c3b10, state_size: 352, creation_size: 2, dirty_flag_count: 32, state_encode_rva: 0x570de0, state_decode_rva: 0x573100, promote_to_authority_rva: Some(0x570ce0) },
    SimulationEntitySpec { id: E::GameEngineMegaloTeam, name: "game-engine-megalo-team", is_object: false, vtable_rva: 0x8c3c00, state_size: 116, creation_size: 1, dirty_flag_count: 3, state_encode_rva: 0x576980, state_decode_rva: 0x576e70, promote_to_authority_rva: Some(0x576820) },
    SimulationEntitySpec { id: E::GameEngineStatborg, name: "game-engine-statborg", is_object: false, vtable_rva: 0x8c3cf0, state_size: 8, creation_size: 4, dirty_flag_count: 4, state_encode_rva: 0x577680, state_decode_rva: 0x5778b0, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::BreakableSurfaceGroup, name: "breakable-surface-group", is_object: false, vtable_rva: 0x8c3f08, state_size: 8, creation_size: 4, dirty_flag_count: 1, state_encode_rva: 0x5781a0, state_decode_rva: 0x578330, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::MapVariant, name: "map-variant", is_object: false, vtable_rva: 0x8c3fe0, state_size: 1680, creation_size: 4, dirty_flag_count: 63, state_encode_rva: 0x5797f0, state_decode_rva: 0x579ee0, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::GameAi, name: "game-ai", is_object: false, vtable_rva: 0x8c40c0, state_size: 584, creation_size: 0, dirty_flag_count: 49, state_encode_rva: 0x57b770, state_decode_rva: 0x57c030, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::DebugGlobals, name: "debug-globals", is_object: false, vtable_rva: 0x8c4b68, state_size: 324, creation_size: 0, dirty_flag_count: 33, state_encode_rva: 0x584bc0, state_decode_rva: 0x5855b0, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::GameCampaignMetagame, name: "game-campaign-metagame", is_object: false, vtable_rva: 0x8c41e0, state_size: 192, creation_size: 0, dirty_flag_count: 32, state_encode_rva: 0x57d260, state_decode_rva: 0x57d420, promote_to_authority_rva: Some(0x57caa0) },
    SimulationEntitySpec { id: E::GameChudScriptingGlobal, name: "game-chud-scripting-global", is_object: false, vtable_rva: 0x8c4360, state_size: 216, creation_size: 0, dirty_flag_count: 23, state_encode_rva: 0x57e4c0, state_decode_rva: 0x57f3c0, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::GameChudScriptingPlayer, name: "game-chud-scripting-player", is_object: false, vtable_rva: 0x8c4460, state_size: 448, creation_size: 4, dirty_flag_count: 16, state_encode_rva: 0x580620, state_decode_rva: 0x580b80, promote_to_authority_rva: Some(0x57fc10) },
    SimulationEntitySpec { id: E::GameCinematic, name: "game-cinematic", is_object: false, vtable_rva: 0x8c4548, state_size: 28, creation_size: 0, dirty_flag_count: 4, state_encode_rva: 0x581300, state_decode_rva: 0x581890, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::UserInterfaceObjectiveGlobals, name: "user-interface-objective-globals", is_object: false, vtable_rva: 0x8c4648, state_size: 168, creation_size: 0, dirty_flag_count: 22, state_encode_rva: 0x582400, state_decode_rva: 0x582b10, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::SoundScriptedLoop, name: "sound-scripted-loop", is_object: false, vtable_rva: 0x8c47b8, state_size: 4, creation_size: 16, dirty_flag_count: 1, state_encode_rva: 0x583520, state_decode_rva: 0x5836f0, promote_to_authority_rva: Some(0x583310) },
    SimulationEntitySpec { id: E::DeviceGroup, name: "device-group", is_object: false, vtable_rva: 0x8c4a80, state_size: 8, creation_size: 8, dirty_flag_count: 2, state_encode_rva: 0x5845c0, state_decode_rva: 0x584910, promote_to_authority_rva: None },
    SimulationEntitySpec { id: E::Mover, name: "mover", is_object: true, vtable_rva: 0x8be038, state_size: 1056, creation_size: 20, dirty_flag_count: 23, state_encode_rva: 0x54e140, state_decode_rva: 0x54e150, promote_to_authority_rva: Some(0x54de30) },
    SimulationEntitySpec { id: E::Unit, name: "unit", is_object: true, vtable_rva: 0x8bdf18, state_size: 1240, creation_size: 20, dirty_flag_count: 27, state_encode_rva: 0x54c0d0, state_decode_rva: 0x54c0e0, promote_to_authority_rva: Some(0x54bd80) },
    SimulationEntitySpec { id: E::Biped, name: "biped", is_object: true, vtable_rva: 0x8bddf8, state_size: 1592, creation_size: 104, dirty_flag_count: 64, state_encode_rva: 0x4e6b70, state_decode_rva: 0x4e8e10, promote_to_authority_rva: Some(0x4e68d0) },
    SimulationEntitySpec { id: E::Creature, name: "creature", is_object: true, vtable_rva: 0x8c4c40, state_size: 1104, creation_size: 20, dirty_flag_count: 24, state_encode_rva: 0x5868e0, state_decode_rva: 0x586ad0, promote_to_authority_rva: Some(0x54de30) },
    SimulationEntitySpec { id: E::Item, name: "item", is_object: true, vtable_rva: 0x8c2a18, state_size: 1040, creation_size: 20, dirty_flag_count: 22, state_encode_rva: 0x5870d0, state_decode_rva: 0x5870e0, promote_to_authority_rva: Some(0x54de30) },
    SimulationEntitySpec { id: E::Generic, name: "generic", is_object: true, vtable_rva: 0x8c4f18, state_size: 1456, creation_size: 20, dirty_flag_count: 21, state_encode_rva: 0x588020, state_decode_rva: 0x5883f0, promote_to_authority_rva: Some(0x54de30) },
    SimulationEntitySpec { id: E::GenericGarbage, name: "generic-garbage", is_object: true, vtable_rva: 0x8c4e00, state_size: 1456, creation_size: 20, dirty_flag_count: 21, state_encode_rva: 0x588020, state_decode_rva: 0x5883f0, promote_to_authority_rva: Some(0x54de30) },
    SimulationEntitySpec { id: E::Vehicle, name: "vehicle", is_object: true, vtable_rva: 0x8c5138, state_size: 1312, creation_size: 20, dirty_flag_count: 33, state_encode_rva: 0x58a080, state_decode_rva: 0x58b0e0, promote_to_authority_rva: Some(0x589ff0) },
    SimulationEntitySpec { id: E::Projectile, name: "projectile", is_object: true, vtable_rva: 0x8c55d8, state_size: 1040, creation_size: 64, dirty_flag_count: 21, state_encode_rva: 0x58c710, state_decode_rva: 0x58c920, promote_to_authority_rva: Some(0x58c4f0) },
    SimulationEntitySpec { id: E::Weapon, name: "weapon", is_object: true, vtable_rva: 0x8c2b30, state_size: 1052, creation_size: 36, dirty_flag_count: 23, state_encode_rva: 0x550e40, state_decode_rva: 0x551220, promote_to_authority_rva: Some(0x550c50) },
    SimulationEntitySpec { id: E::Device, name: "device", is_object: true, vtable_rva: 0x8c57c0, state_size: 1128, creation_size: 36, dirty_flag_count: 30, state_encode_rva: 0x590050, state_decode_rva: 0x5916d0, promote_to_authority_rva: Some(0x58fe90) },
    SimulationEntitySpec { id: E::Equipment, name: "equipment", is_object: true, vtable_rva: 0x8c2c48, state_size: 1060, creation_size: 20, dirty_flag_count: 27, state_encode_rva: 0x5583c0, state_decode_rva: 0x559020, promote_to_authority_rva: Some(0x557fc0) },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_catalog_invariants() {
        for (idx, spec) in SIMULATION_ENTITIES.iter().enumerate() {
            assert_eq!(spec.id as usize, idx);
            assert_eq!(SimulationEntityType::from_raw(idx as u8), Some(spec.id));
            assert_eq!(spec.is_object, spec.id.is_object());
            assert!((1..=64).contains(&spec.dirty_flag_count));
            assert!(spec.state_size > 0);
            if spec.is_object {
                assert!(spec.promote_to_authority_rva.is_some());
            }
        }
        assert_eq!(E::Biped.spec().full_dirty_mask(), u64::MAX);
        assert_eq!(E::MapVariant.spec().full_dirty_mask(), (1u64 << 63) - 1);
        assert_eq!(SimulationEntityType::from_raw(30), None);
    }
}
