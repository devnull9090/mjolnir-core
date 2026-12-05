//! All 15 Reach vehicle physics subclasses (`vehi_tag+0x4c0`, `0x624510` /
//! `0x625fc0` / `0x627678`) and all 16 shared motor programs
//! (`g_motor_task_definitions` at `dll+0x8e6780`).

/// Tag-body byte offset where the 15 consecutive 12-byte vehicle physics blocks begin (`0x624574`).
pub const VEHICLE_PHYSICS_BLOCKS_TAG_OFFSET: usize = 0x4c0;

/// Total vehicle physics subclasses checked by `vehicle_get_type` (`0x624510`).
pub const VEHICLE_PHYSICS_TYPE_COUNT: usize = 15;

/// Total motor programs in `g_motor_task_definitions` (`dll+0x8e6780`).
pub const MOTOR_TASK_COUNT: usize = 16;

/// Motor program index activated by `vehicle_new` (`0x624461`: `mov dword ptr [rsi+r14], 0xb`).
pub const VEHICLE_MOTOR_TASK_INDEX: usize = 11;

/// All 15 vehicle physics subclasses (`0..=14`) in exact `vehi_tag+0x4c0` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VehiclePhysicsType {
    HumanTank = 0,
    HumanJeep = 1,
    HumanPlane = 2,
    Wolverine = 3,
    AlienScout = 4,
    AlienFighter = 5,
    Turret = 6,
    Mantis = 7,
    Vtol = 8,
    Chopper = 9,
    Guardian = 10,
    JackalGlider = 11,
    Boat = 12,
    SpaceFighter = 13,
    Revenant = 14,
}

impl VehiclePhysicsType {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::HumanTank),
            1 => Some(Self::HumanJeep),
            2 => Some(Self::HumanPlane),
            3 => Some(Self::Wolverine),
            4 => Some(Self::AlienScout),
            5 => Some(Self::AlienFighter),
            6 => Some(Self::Turret),
            7 => Some(Self::Mantis),
            8 => Some(Self::Vtol),
            9 => Some(Self::Chopper),
            10 => Some(Self::Guardian),
            11 => Some(Self::JackalGlider),
            12 => Some(Self::Boat),
            13 => Some(Self::SpaceFighter),
            14 => Some(Self::Revenant),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static VehiclePhysicsSpec {
        &VEHICLE_PHYSICS_TYPE_SPECS[self as usize]
    }
}

/// Verified CU4 metadata for one `vehi_tag+0x4c0` physics block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehiclePhysicsSpec {
    pub kind: VehiclePhysicsType,
    pub tag_block_offset: usize,
    pub schema_name: &'static str,
    pub block_name: &'static str,
    pub update_jump_rva: u32,
}

/// All 15 vehicle physics types traced from `0xa52860` and jump table `0x627678`.
pub const VEHICLE_PHYSICS_TYPE_SPECS: [VehiclePhysicsSpec; VEHICLE_PHYSICS_TYPE_COUNT] = [
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanTank, tag_block_offset: 0x4c0, schema_name: "type-human_tank", block_name: "human_tank_block", update_jump_rva: 0x0062_607c },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanJeep, tag_block_offset: 0x4cc, schema_name: "type-human_jeep", block_name: "human_jeep_block", update_jump_rva: 0x0062_61bb },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::HumanPlane, tag_block_offset: 0x4d8, schema_name: "type-human_plane", block_name: "human_plane_block", update_jump_rva: 0x0062_66a9 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Wolverine, tag_block_offset: 0x4e4, schema_name: "type-wolverine", block_name: "wolverine_block", update_jump_rva: 0x0062_63c7 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::AlienScout, tag_block_offset: 0x4f0, schema_name: "type-alien_scout", block_name: "alien_scout_block", update_jump_rva: 0x0062_6762 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::AlienFighter, tag_block_offset: 0x4fc, schema_name: "type-alien_fighter", block_name: "alien_fighter_block", update_jump_rva: 0x0062_6998 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Turret, tag_block_offset: 0x508, schema_name: "type-turret", block_name: "turret_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Mantis, tag_block_offset: 0x514, schema_name: "type-mantis", block_name: "mantis_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Vtol, tag_block_offset: 0x520, schema_name: "type-vtol", block_name: "vtol_block", update_jump_rva: 0x0062_6a00 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Chopper, tag_block_offset: 0x52c, schema_name: "type-chopper", block_name: "chopper_block", update_jump_rva: 0x0062_6d17 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Guardian, tag_block_offset: 0x538, schema_name: "type-guardian", block_name: "guardian_block", update_jump_rva: 0x0062_69f8 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::JackalGlider, tag_block_offset: 0x544, schema_name: "type-jackal-glider", block_name: "jackal_glider_block", update_jump_rva: 0x0062_6814 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Boat, tag_block_offset: 0x550, schema_name: "type-boat", block_name: "boat_block", update_jump_rva: 0x0062_6fb5 },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::SpaceFighter, tag_block_offset: 0x55c, schema_name: "type-space-fighter", block_name: "space_fighter_block", update_jump_rva: 0x0062_718d },
    VehiclePhysicsSpec { kind: VehiclePhysicsType::Revenant, tag_block_offset: 0x568, schema_name: "type-revenant", block_name: "revenant_block", update_jump_rva: 0x0062_71ed },
];

/// Exact model of `vehicle_get_type` (`dll+0x624510`): scans the 15 block element
/// counts starting at `vehi_tag+0x4c0` and returns the first non-zero type.
pub fn select_vehicle_type(block_counts: &[u32; VEHICLE_PHYSICS_TYPE_COUNT]) -> Option<VehiclePhysicsType> {
    for (idx, &count) in block_counts.iter().enumerate() {
        if count != 0 {
            return VehiclePhysicsType::from_u8(idx as u8);
        }
    }
    None
}

/// Descriptor for one motor/locomotion program in `g_motor_task_definitions` (`dll+0x8e6780`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotorTaskSpec {
    pub index: u8,
    pub struct_rva: u32,
    pub init_rva: u32,
    pub update_rva: u32,
    pub physics_rva: u32,
    pub anchor_hint: &'static str,
}

/// All 16 motor program definitions traced from `dll+0x8e6780`.
pub const MOTOR_TASK_SPECS: [MotorTaskSpec; MOTOR_TASK_COUNT] = [
    MotorTaskSpec { index: 0, struct_rva: 0x00d7_1800, init_rva: 0x006a_f3c0, update_rva: 0x006b_0ef0, physics_rva: 0x006b_39d0, anchor_hint: "motor_0" },
    MotorTaskSpec { index: 1, struct_rva: 0x00d7_1890, init_rva: 0x006b_3cb0, update_rva: 0x006b_40d0, physics_rva: 0x006b_5850, anchor_hint: "motor_1" },
    MotorTaskSpec { index: 2, struct_rva: 0x00d7_1680, init_rva: 0x0069_eaf0, update_rva: 0x006a_0800, physics_rva: 0x006a_16c0, anchor_hint: "biped_relaxation_pose_rebuild" },
    MotorTaskSpec { index: 3, struct_rva: 0x00d7_1920, init_rva: 0x006b_6670, update_rva: 0x006b_66e0, physics_rva: 0x006b_6970, anchor_hint: "motor_3" },
    MotorTaskSpec { index: 4, struct_rva: 0x00d7_19b0, init_rva: 0x006b_6d40, update_rva: 0x006b_6de0, physics_rva: 0x006b_73c0, anchor_hint: "motor_4" },
    MotorTaskSpec { index: 5, struct_rva: 0x00d7_1a40, init_rva: 0x006b_85e0, update_rva: 0x006b_86d0, physics_rva: 0x006b_8d30, anchor_hint: "motor_5" },
    MotorTaskSpec { index: 6, struct_rva: 0x00d7_1ad0, init_rva: 0x006b_93c0, update_rva: 0x006b_9580, physics_rva: 0x006b_97c0, anchor_hint: "motor_6" },
    MotorTaskSpec { index: 7, struct_rva: 0x00d7_1b60, init_rva: 0x006b_9920, update_rva: 0x006b_99c0, physics_rva: 0x006b_a2f0, anchor_hint: "motor_7" },
    MotorTaskSpec { index: 8, struct_rva: 0x00d7_1770, init_rva: 0x006a_a9b0, update_rva: 0x006a_ac20, physics_rva: 0x006a_bd00, anchor_hint: "biped_ground_hoist" },
    MotorTaskSpec { index: 9, struct_rva: 0x00d7_1bf0, init_rva: 0x006b_abf0, update_rva: 0x006b_ad40, physics_rva: 0x006b_afc0, anchor_hint: "motor_9" },
    MotorTaskSpec { index: 10, struct_rva: 0x00d7_1c80, init_rva: 0x006b_b100, update_rva: 0x006b_b240, physics_rva: 0x006b_b5c0, anchor_hint: "motor_10" },
    MotorTaskSpec { index: 11, struct_rva: 0x00d7_1d10, init_rva: 0x006b_bdd0, update_rva: 0x006b_cab0, physics_rva: 0x006c_05f0, anchor_hint: "vehicle_motor" },
    MotorTaskSpec { index: 12, struct_rva: 0x00d7_1da0, init_rva: 0x006c_1550, update_rva: 0x006c_2ea0, physics_rva: 0x006c_2fd0, anchor_hint: "motor_12" },
    MotorTaskSpec { index: 13, struct_rva: 0x00d7_1e30, init_rva: 0x006c_3080, update_rva: 0x006c_3160, physics_rva: 0x006c_3450, anchor_hint: "motor_13" },
    MotorTaskSpec { index: 14, struct_rva: 0x00d7_1ec0, init_rva: 0x006c_3a10, update_rva: 0x006c_3b60, physics_rva: 0x006c_4490, anchor_hint: "creature_ground_infect" },
    MotorTaskSpec { index: 15, struct_rva: 0x00d7_1f50, init_rva: 0x006c_46c0, update_rva: 0x006c_4800, physics_rva: 0x006c_4b90, anchor_hint: "giant_fake_ping" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicle_physics_blocks_contiguous_12_byte_stride() {
        assert_eq!(VEHICLE_PHYSICS_TYPE_SPECS.len(), 15);
        for (i, spec) in VEHICLE_PHYSICS_TYPE_SPECS.iter().enumerate() {
            assert_eq!(spec.kind as usize, i);
            assert_eq!(spec.tag_block_offset, VEHICLE_PHYSICS_BLOCKS_TAG_OFFSET + i * 12);
            assert_eq!(VehiclePhysicsType::from_u8(i as u8), Some(spec.kind));
        }
        assert_eq!(VehiclePhysicsType::from_u8(15), None);

        let mut counts = [0u32; VEHICLE_PHYSICS_TYPE_COUNT];
        assert_eq!(select_vehicle_type(&counts), None);
        counts[4] = 1; // alien_scout (Ghost/Wraith)
        counts[8] = 1; // vtol (lower index must win)
        assert_eq!(select_vehicle_type(&counts), Some(VehiclePhysicsType::AlienScout));
    }

    #[test]
    fn motor_task_table_has_16_entries_with_vehicle_at_11() {
        assert_eq!(MOTOR_TASK_SPECS.len(), 16);
        assert_eq!(MOTOR_TASK_SPECS[VEHICLE_MOTOR_TASK_INDEX].struct_rva, 0x00d7_1d10);
        for (i, spec) in MOTOR_TASK_SPECS.iter().enumerate() {
            assert_eq!(spec.index as usize, i);
        }
    }
}
