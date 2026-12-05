//! Clean-room Rust model of Halo: Campaign Evolved's combat loop: weapons
//! (`0x330` B), projectiles (`0x24c` B), damage application (`0x220` B
//! `damage_data`, deterministic LCG roll `0x5b8cb0`, all 16 `jpt!` flags), and
//! Reach equipment / armor abilities (`0x204` B, all 24 compiled
//! `global_equipment_type_flags` at `eqip_tag+0x230`).
//!
//! Every constant and algorithm matches `docs/engine_combat_weapons.md` (CU4).

pub mod damage;
pub mod equipment;
pub mod runtime;
pub mod rvas;

pub use damage::{
    compute_damage_roll, damage_data_offsets, projectile_datum_offsets, weapon_datum_offsets,
    BlamLcg, DamageEffectFlag, DamageEffectFlagSpec, DamageRollInput, AREA_DAMAGE_CANDIDATE_CAP,
    BLAM_LCG_INCREMENT, BLAM_LCG_MULTIPLIER, DAMAGE_DATA_SIZE, DAMAGE_EFFECT_FLAGS,
    DAMAGE_EFFECT_FLAG_COUNT,
};
pub use equipment::{
    equipment_deactivation_flags, equipment_has_type, EquipmentTypeFlag, EquipmentTypeSpec,
    EQUIPMENT_TAG_TYPE_FLAGS_OFFSET, EQUIPMENT_TYPE_COUNT, EQUIPMENT_TYPE_SPECS,
};
pub use runtime::{
    evaluate_area_damage_candidates, ActiveProjectile, AreaDamageCandidate, AreaDamageHit,
    EquipmentLoadout, WeaponSlotState,
};
