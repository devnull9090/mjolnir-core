//! Verified CU4 RVAs for vehicles, bipeds, motor programs, Havok, and water
//! physics in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).

/// Object type definitions (`g_object_type_definitions[0..=1]`).
pub mod object_types {
    /// `g_object_type_definitions[0]` (`bipd`, datum `0x0df8` B).
    pub const BIPED_TYPE_DEF: u32 = 0x00d6_ed60;
    pub const BIPED_NEW: u32 = 0x0061_5ad0;
    pub const BIPED_DELETE: u32 = 0x0061_59b0;
    pub const BIPED_UPDATE: u32 = 0x0061_7a80;
    pub const BIPED_MOVE: u32 = 0x0061_7de0;

    /// `g_object_type_definitions[1]` (`vehi`, datum `0x0dc0` B).
    pub const VEHICLE_TYPE_DEF: u32 = 0x00d6_ef70;
    pub const VEHICLE_NEW: u32 = 0x0062_42f0;
    pub const VEHICLE_DELETE: u32 = 0x0062_4140;
    pub const VEHICLE_INIT_TYPE: u32 = 0x0062_41e0;
    pub const VEHICLE_GET_TYPE: u32 = 0x0062_4510;
    pub const VEHICLE_UPDATE_TICK: u32 = 0x0062_4600;
    pub const VEHICLE_PHYSICS_UPDATE: u32 = 0x0062_5fc0;
    pub const VEHICLE_PHYSICS_JUMP_TABLE: u32 = 0x0062_7678;
    pub const VEHICLE_SUSPENSION_HELPER: u32 = 0x0063_0d20;
    /// `vehi` tag schema table of 15 consecutive vehicle physics blocks (`vehi_tag+0x4c0`).
    pub const VEHICLE_PHYSICS_SCHEMA_TABLE: u32 = 0x00a5_2860;
}

/// Motor program table (`g_motor_task_definitions[16]`).
pub mod motor {
    /// Pointer table of 16 motor/locomotion program descriptors (`0..=15`).
    pub const MOTOR_TASK_DEFINITIONS: u32 = 0x008e_6780;
    /// Motor program `[11]` (`0xb`, Vehicle motor descriptor struct).
    pub const VEHICLE_MOTOR_DEF: u32 = 0x00d7_1d10;
    pub const VEHICLE_MOTOR_INIT: u32 = 0x006b_bdd0;
    pub const VEHICLE_MOTOR_UPDATE: u32 = 0x006b_cab0;
    pub const VEHICLE_MOTOR_PHYSICS: u32 = 0x006c_05f0;
}

/// Havok physics, gravity, velocity, and water physics RVAs.
pub mod havok {
    /// String table of all 27 Havok collision groups (`everything`..`user01`).
    pub const COLLISION_GROUP_NAMES: u32 = 0x009f_6830;
    /// Allocates `havok gamestate` (`TLS+0x438`), `havok components`, `havok contact points`.
    pub const HAVOK_INIT: u32 = 0x002d_d05e;
    /// Allocates `ragdolls` (`0x1d4` × 7, `TLS+0x338`).
    pub const RAGDOLLS_INIT: u32 = 0x002d_d587;
    /// Allocates `havok proxies` (`0x50` × 16, `TLS+0x268`).
    pub const HAVOK_PROXIES_INIT: u32 = 0x0037_54a0;
    /// Allocates `water physics cache` (`0x9c` × 96).
    pub const WATER_PHYSICS_INIT: u32 = 0x0031_7390;

    /// `object_set_velocity(handle, fwd, left, up)` runtime helper.
    pub const OBJECT_SET_VELOCITY: u32 = 0x0066_3b90;
    /// `havok_set_velocity(handle, linear_vel, angular_vel, wake)` runtime helper.
    pub const HAVOK_SET_VELOCITY: u32 = 0x002e_1510;
    /// Epsilon-squared float (`1e-8`) checked by `havok_set_velocity`.
    pub const HAVOK_VELOCITY_EPSILON_SQ_CONST: u32 = 0x008f_24f0;

    /// `havok_update_world_gravity()` called by `physics_set_gravity`.
    pub const HAVOK_UPDATE_WORLD_GRAVITY: u32 = 0x002d_df70;
    /// `havok_wake_all_bodies()` called by `physics_set_gravity`.
    pub const HAVOK_WAKE_ALL_BODIES: u32 = 0x002d_da30;
    /// Default gravity float constant (`4.1712594 wu/s^2`, `0x40857af5`).
    pub const DEFAULT_GRAVITY_CONST: u32 = 0x008f_2cc4;

    /// HS evaluators for physics constants & velocity.
    pub const HS_OBJECT_SET_VELOCITY_2ARG: u32 = 0x001b_6320;
    pub const HS_OBJECT_SET_VELOCITY_4ARG: u32 = 0x001b_64f0;
    pub const HS_PHYSICS_CONSTANTS_RESET: u32 = 0x001b_8fe0;
    pub const HS_PHYSICS_SET_GRAVITY: u32 = 0x001b_9060;
    pub const HS_PHYSICS_SET_VELOCITY_FRAME: u32 = 0x001b_9110;
    pub const HS_PHYSICS_DISABLE_GROUND_ADHESION: u32 = 0x001b_9190;

    /// Backed HS float globals.
    pub const GLOBAL_MIN_HAVOK_OBJECT_ACCEL: u32 = 0x00a5_7f94;
    pub const GLOBAL_MIN_HAVOK_BIPED_ACCEL: u32 = 0x00a5_7f90;
    pub const GLOBAL_WATER_PHYSICS_VEL_MIN: u32 = 0x009e_2b64;
    pub const GLOBAL_WATER_PHYSICS_VEL_MAX: u32 = 0x009e_2b60;
    pub const GLOBAL_DISABLE_EXPENSIVE_REBUILDING: u32 = 0x009e_75f2;
}
