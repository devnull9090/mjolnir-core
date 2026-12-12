//! Verified CU4 RVAs in `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`])
//! for weapons, projectiles, damage application, and Reach equipment / armor abilities.

/// Weapon subsystem RVAs (`g_object_type_definitions[2]` = `0xd6f180`).
pub mod weapon {
    pub const WEAPON_TYPE_DEF: u32 = 0xd6f180;
    pub const WEAPON_NEW: u32 = 0x5beab0;
    pub const WEAPON_PLACE: u32 = 0x5be730;
    pub const WEAPON_DELETE: u32 = 0x5bed60;
    /// Main per-tick weapon update (8,076 B).
    pub const WEAPON_UPDATE: u32 = 0x5c1090;
    /// Weapon fire/trigger controller (5,074 B).
    pub const WEAPON_FIRE_UPDATE: u32 = 0x5c3020;
    pub const WEAPON_COMPUTE_FUNCTION: u32 = 0x5c4400;
    /// Barrel firing / projectile spawning / hitscan blast core (10,203 B).
    pub const WEAPON_BARREL_FIRE: u32 = 0x5cf8fa;
    /// Object placement & spawning helpers called by `WEAPON_BARREL_FIRE` and `cheat_all_weapons`.
    pub const OBJECT_PLACEMENT_DATA_NEW: u32 = 0x5ee570;
    pub const OBJECT_NEW: u32 = 0x5a0fc0;
}

/// Projectile subsystem RVAs (`g_object_type_definitions[5]` = `0xa51a80`).
pub mod projectile {
    pub const PROJECTILE_TYPE_DEF: u32 = 0xa51a80;
    pub const PROJECTILE_NEW: u32 = 0x645450;
    pub const PROJECTILE_UPDATE: u32 = 0x645950;
    /// Ballistic integration & collision sweep (16,215 B).
    pub const PROJECTILE_MOVE_AND_COLLIDE: u32 = 0x646f53;
    /// Impact & detonation handler (7,620 B).
    pub const PROJECTILE_IMPACT_DETONATE: u32 = 0x64ce90;
    pub const PROJECTILE_RENDER_UPDATE: u32 = 0x64c4b0;
    pub const PROJECTILE_COMPUTE_FUNCTION: u32 = 0x64ed80;
}

/// Damage effect (`jpt!`) and AoE damage pipeline RVAs.
pub mod damage {
    /// Initializes `0x220`-byte `DamageData` packet (`+0x54/+0x58/+0x5c = 1.0f`).
    pub const DAMAGE_DATA_NEW: u32 = 0x65cf00;
    /// Deterministic damage roll (`[TLS+0x4b0]` LCG) + engine slot 65 gate -> `0x66f1f0`.
    pub const OBJECT_CAUSE_DAMAGE: u32 = 0x5b8cb0;
    /// Parent-chain propagation + damage core entry.
    pub const OBJECT_CAUSE_DAMAGE_INTERNAL: u32 = 0x66f1f0;
    /// Shield/body/damage-section/headshot/EMP/death core solver (6,018 B).
    pub const DAMAGE_APPLY_CORE: u32 = 0x672ed0;
    /// Area-of-effect blast dispatcher (64-object cap via `0x3e3d10`, see `docs/engine_area_damage.md`).
    pub const AREA_DAMAGE: u32 = 0x679560;
    /// Per-object AoE distance/obstruction/damage handler.
    pub const AREA_DAMAGE_HANDLE_ONE: u32 = 0x67a3f0;
    /// Spatial sphere candidate gather (2,048 raw -> caller cap).
    pub const OBJECTS_IN_SPHERE: u32 = 0x3e3d10;
    /// `.rdata` string array for all 16 `jpt!` `damage_effect_flags`.
    pub const JPT_DAMAGE_EFFECT_FLAGS_NAMES: u32 = 0xa6a930;
    /// Constant `1.0 / 65536.0` (`f32`) used to normalize LCG roll in `OBJECT_CAUSE_DAMAGE`.
    pub const C_INV_65536_F32: u32 = 0x8f255c;
}

/// Equipment / Reach Armor Ability subsystem RVAs (`g_object_type_definitions[3]` = `0xd6f390`).
pub mod equipment {
    pub const EQUIPMENT_TYPE_DEF: u32 = 0xd6f390;
    pub const EQUIPMENT_NEW: u32 = 0x5d7cd0;
    pub const EQUIPMENT_PLACE: u32 = 0x5d7e20;
    pub const EQUIPMENT_DISPOSE: u32 = 0x5d7ed0;
    pub const EQUIPMENT_UPDATE: u32 = 0x5d8160;
    pub const EQUIPMENT_COMPUTE_FUNCTION: u32 = 0x5d94c0;
    /// Returns `true` if the equipment instance is currently active.
    pub const EQUIPMENT_IS_ACTIVE: u32 = 0x5d9840;
    /// `equipment_has_active_type(eqip_handle, bit_index)` (21 live callers).
    pub const EQUIPMENT_HAS_ACTIVE_TYPE: u32 = 0x5da390;
    /// Equipment activation handler (1,793 B).
    pub const EQUIPMENT_ACTIVATE: u32 = 0x5daa90;
    /// Live queries for specific ability bits (`invincibility_mode`/`showme`, `treeoflife`, `special_weapon`).
    pub const EQUIPMENT_QUERY_INVINCIBILITY_OR_SHOWME: u32 = 0x5d8e20;
    pub const EQUIPMENT_QUERY_TREEOFLIFE: u32 = 0x5d8f00;
    pub const EQUIPMENT_QUERY_SPECIAL_WEAPON: u32 = 0x5d8fe0;
    /// Live handlers for `ai_trait_field`/`repulsor_field` (`0x5da200`) and `special_move` / Evade (`0x5da8d0`, `0x5db1a0`).
    pub const EQUIPMENT_HANDLE_TRAIT_OR_REPULSOR: u32 = 0x5da200;
    pub const EQUIPMENT_HANDLE_SPECIAL_MOVE_A: u32 = 0x5da8d0;
    pub const EQUIPMENT_HANDLE_SPECIAL_MOVE_B: u32 = 0x5db1a0;
    /// `.rdata` string array for all 24 `global_equipment_type_flags` (`eqip_tag+0x230`).
    pub const GLOBAL_EQUIPMENT_TYPE_FLAGS_NAMES: u32 = 0xa510d0;
}
