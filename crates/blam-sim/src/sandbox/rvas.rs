//! Verified CU4 RVAs, vtable differences, and update anchors for the Forge
//! (sandbox) subsystem inside `HaloSimulation_tag_release.dll`.
//!
//! All addresses are RVAs relative to [`crate::build_pin::CU4`] (`0x180000000`).

/// Core globals, vtables, and constant tables.
pub mod globals {
    pub const GAME_ENGINE_TABLE: u32 = 0x00bd_5210;
    pub const SANDBOX_ENGINE_INSTANCE: u32 = 0x00bd_52d0;
    pub const SANDBOX_ENGINE_VTABLE: u32 = 0x0085_d740;
    pub const MEGALO_ENGINE_VTABLE: u32 = 0x0085_dae8;
    pub const SANDBOX_VARIANT_VTABLE: u32 = 0x0083_c470;
    pub const NET_EVENT_3E_VTABLE: u32 = 0x008c_3a50;
    pub const CACHED_SANDBOX_VARIANT: u32 = 0x02c3_3ab0;
    pub const CURSOR_IMPACT_EFFECT_TAG: u32 = 0x009d_e808;
    pub const ROTATION_SNAP_DEGREES_TABLE: u32 = 0x0085_dad0;
    pub const UNIT_VECTOR_TABLE_BASE: u32 = 0x00c7_9c40;
    pub const UNIT_VECTOR_20BIT_ENTRY: u32 = 0x00c7_9ce0;
    pub const STRING_PLAYER_EDITOR_REQUEST: u32 = 0x008c_32d8;
    pub const PHYSICS_RIGID_BODY_TABLE: u32 = 0x010c_cc90;
}

/// Byte offsets within TLS-backed engine globals and map variant structures.
pub mod offsets {
    pub const TLS_GAME_ENGINE_GLOBALS: usize = 0x38;
    pub const TLS_GAME_OPTIONS: usize = 0x60;
    pub const TLS_MAP_VARIANT_SLOT: usize = 0x250;

    pub const ENGINE_GLOBALS_EDITOR_STATES: usize = 0x17a4;
    pub const PLAYER_EDITOR_STATE_STRIDE: usize = 300;
    pub const ENGINE_GLOBALS_SETTLING_OBJECTS: usize = 0x2a64;
    pub const ENGINE_GLOBALS_SETTLING_POINTS: usize = 0x2ae4;
    pub const ENGINE_GLOBALS_SETTLING_COUNT: usize = 0x2c64;
    pub const ENGINE_GLOBALS_MEGALO_TRIGGERS_ENABLED: usize = 0x2c69;

    pub const MAP_VARIANT_SIZE: usize = 0xd9c0;
    pub const MAP_VARIANT_WORLD_BOUNDS: usize = 0x02c8;
    pub const MAP_VARIANT_EDITOR_OBJECTS_HIDDEN: usize = 0x02e8;
    pub const MAP_VARIANT_ENTRIES: usize = 0x14fc;
    pub const MAP_VARIANT_ENTRY_STRIDE: usize = 0x4c;
    pub const MAP_VARIANT_QUOTAS: usize = 0xd640;
    pub const MAP_VARIANT_QUOTA_STRIDE: usize = 3;
    pub const MAP_VARIANT_REPLICATION_ENTITIES: usize = 0xd940;

    pub const SANDBOX_VARIANT_BASE_SIZE: usize = 0xf860;
    pub const SANDBOX_VARIANT_TOTAL_SIZE: usize = 0xf890;
    pub const SANDBOX_VARIANT_TAIL_OFFSET: usize = 0xf860;
    pub const SANDBOX_VARIANT_EDITOR_TRAITS_OFFSET: usize = 0xf864;

    pub const SANDBOX_GLOBALS_ENTITY_SIZE: usize = 0x2b4;
    pub const SANDBOX_GLOBALS_BUDGET_SPENT: usize = 0x228;
    pub const SANDBOX_GLOBALS_IS_EDITOR_MASK: usize = 0x22c;
    pub const SANDBOX_GLOBALS_HELD_HANDLES: usize = 0x230;
    pub const SANDBOX_GLOBALS_MEGALO_TRIGGERS: usize = 0x2b0;
}

/// Traced function RVAs for Forge requests, properties, physics, map variants,
/// sandbox variants, and replication.
pub mod funcs {
    // Request pipeline
    pub const EDITOR_REQUEST_DISPATCH: u32 = 0x0040_74c0;
    pub const EDITOR_REQUEST_EXTRACT_OBJECT: u32 = 0x0040_7860;
    pub const EDITOR_REQUEST_ENCODE: u32 = 0x0040_78c0;
    pub const EDITOR_REQUEST_DECODE: u32 = 0x0040_7c50;
    pub const LOCAL_QUEUE_KIND_0B_CONSUME: u32 = 0x004c_d900;
    pub const EDITOR_REQUEST_APPLY_LOCAL: u32 = 0x0030_5a90;
    pub const EDITOR_REQUEST_LOCAL_JUMP_TABLE: u32 = 0x0030_621c;
    pub const NET_EVENT_3E_ENCODE: u32 = 0x0057_45f0;
    pub const NET_EVENT_3E_DECODE: u32 = 0x0057_4600;
    pub const NET_EVENT_3E_APPLY: u32 = 0x0057_4620;
    pub const NET_EVENT_3E_JUMP_TABLE: u32 = 0x0057_4e60;

    // Editor actions
    pub const ACTION_PLACE_FROM_PALETTE: u32 = 0x0030_6260;
    pub const ACTION_DUPLICATE_CHECK: u32 = 0x0030_6550;
    pub const ACTION_DELETE_OBJECT: u32 = 0x0030_6730;
    pub const ACTION_GRAB_IMPL: u32 = 0x0030_6890;
    pub const ACTION_GRAB_WRAPPER: u32 = 0x0030_6d30;
    pub const ACTION_RELEASE_IMPL: u32 = 0x0030_6d80;
    pub const ACTION_RELEASE_CLIENT: u32 = 0x0030_7090;
    pub const ACTION_RELEASE_WRAPPER: u32 = 0x0030_70e0;
    pub const ACTION_APPLY_PROPERTIES: u32 = 0x0030_71e0;
    pub const PERMISSION_CAN_EDIT_OBJECT: u32 = 0x0030_7390;
    pub const FIND_HOLDER_OF_ENTRY: u32 = 0x0030_79a0;
    pub const TOGGLE_MONITOR: u32 = 0x0030_0240;
    pub const SPAWN_MONITOR_AND_PARK_BIPED: u32 = 0x0030_54f0;
    pub const FIND_PARKED_BIPED: u32 = 0x0030_59a0;
    pub const START_NEW_ROUND: u32 = 0x002a_fa70;

    // Editor state, physics, rotation, settling
    pub const GET_PLAYER_EDITOR_STATE: u32 = 0x002f_e740;
    pub const IS_PLAYER_EDITING: u32 = 0x002f_e810;
    pub const FIND_HOLDER_OF_OBJECT: u32 = 0x002f_e8e0;
    pub const RESOLVE_PHYSICS_STATE: u32 = 0x002f_e9f0;
    pub const APPLY_LIVE_PHYSICS_FLAGS: u32 = 0x002f_eb20;
    pub const IS_OBJECT_SETTLING: u32 = 0x002f_ec80;
    pub const APPLY_ANALOG_ROTATION: u32 = 0x002f_eff0;
    pub const UPDATE_HELD_OBJECT: u32 = 0x002f_f820;
    pub const SNAP_BASIS_EULER: u32 = 0x0030_7400;
    pub const MATRIX_FROM_EULER: u32 = 0x0025_6d30;
    pub const MATRIX3X3_INVERSE: u32 = 0x0025_8190;
    pub const MATRIX3X3_MULTIPLY: u32 = 0x0025_82c0;
    pub const CURSOR_RAYCAST: u32 = 0x0030_12c0;
    pub const UPDATE_PLAYER_CURSOR_AND_HOLD: u32 = 0x0030_1510;
    pub const CHECK_FORBIDDEN_ZONE: u32 = 0x0030_7630;
    pub const UPDATE_SETTLING_OBJECTS: u32 = 0x0030_4b90;
    pub const REMOVE_SETTLING_OBJECT: u32 = 0x0030_4eb0;
    pub const CAPTURE_OBJECT_POSE: u32 = 0x0030_5250;

    // Map variant, properties, palettes, orientation, world points
    pub const GET_LIVE_MAP_VARIANT: u32 = 0x0032_b600;
    pub const LOOKUP_CHANGE_COLOR_RGB: u32 = 0x0032_b980;
    pub const CAN_CREATE_FROM_PALETTE: u32 = 0x0030_49e0;
    pub const TAG_TO_FLAT_INDEX: u32 = 0x0032_cd50;
    pub const PALETTE_TO_FLAT_INDEX: u32 = 0x0032_ce10;
    pub const FLAT_INDEX_TO_PALETTE_ENTRY: u32 = 0x0032_cef0;
    pub const PROPERTIES_ENCODE: u32 = 0x0032_ff40;
    pub const PROPERTIES_DECODE: u32 = 0x0033_0230;
    pub const BOUNDARY_SHAPE_ENCODE: u32 = 0x0068_6440;
    pub const BOUNDARY_SHAPE_DECODE: u32 = 0x0068_6520;
    pub const BOUNDARY_DIM_ENCODE_11BIT: u32 = 0x0068_6840;
    pub const MAP_VARIANT_ENCODE: u32 = 0x0032_cfb0;
    pub const MAP_VARIANT_DECODE: u32 = 0x0032_d810;
    pub const ORIENTATION_ENCODE: u32 = 0x0033_0da0;
    pub const UNIT_VECTOR_DECODE_20BIT: u32 = 0x003f_57d0;
    pub const TANGENT_FRAME_FROM_UP: u32 = 0x002a_aea0;
    pub const FORWARD_FROM_UP_AND_YAW: u32 = 0x002a_b000;
    pub const ROTATE_VECTOR_AROUND_AXIS: u32 = 0x001a_0240;
    pub const WORLD_POINT_QUANTIZE: u32 = 0x0050_e340;
    pub const WORLD_POINT_ENCODE: u32 = 0x0050_e760;
    pub const WORLD_POINT_DECODE: u32 = 0x0050_e990;
    pub const WORLD_POINT_AXIS_BITS: u32 = 0x0051_2fc0;
    pub const MAP_VARIANT_CREATE_ENTRY: u32 = 0x0032_eff0;
    pub const MAP_VARIANT_SPAWN_ENTRY: u32 = 0x0032_f450;
    pub const MAP_VARIANT_FILL_PLACEMENT: u32 = 0x0032_f780;
    pub const MAP_VARIANT_APPLY_LIVE_PROPS: u32 = 0x0032_f940;
    pub const MAP_VARIANT_REFRESH_ENTRY: u32 = 0x0032_fcd0;
    pub const MAP_VARIANT_RESOLVE_TRANSFORM: u32 = 0x0032_ea10;
    pub const MAP_VARIANT_REAPPLY_TRANSFORM: u32 = 0x0032_e870;
    pub const MAP_VARIANT_RECOUNT_BUDGET: u32 = 0x0032_e300;
    pub const MAP_VARIANT_RECOUNT_QUOTA: u32 = 0x0032_e3b0;
    pub const MAP_VARIANT_DELETE_ENTRY: u32 = 0x0032_e580;
    pub const MAP_VARIANT_SET_EDITOR_VISIBILITY: u32 = 0x0033_04a0;

    // Sandbox variant tail
    pub const SANDBOX_VARIANT_INIT_DEFAULT: u32 = 0x0039_8070;
    pub const SANDBOX_VARIANT_VALIDATE: u32 = 0x0039_8100;
    pub const SANDBOX_VARIANT_ENCODE: u32 = 0x0039_8450;
    pub const SANDBOX_VARIANT_DECODE: u32 = 0x0039_8550;

    // Replication
    pub const MAP_VARIANT_MARK_DIRTY: u32 = 0x004d_1b70;
    pub const MAP_VARIANT_REPLICATION_APPLY: u32 = 0x0057_9350;
    pub const SANDBOX_GLOBALS_ENTITY_INIT: u32 = 0x0030_3770;
    pub const SANDBOX_GLOBALS_ENTITY_DIFF: u32 = 0x0030_3920;
    pub const SANDBOX_GLOBALS_ENTITY_APPLY: u32 = 0x0030_3bd0;
}

/// One of the 32 vtable slots where Sandbox (`0x85d740`) differs from Megalo (`0x85dae8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VtableOverride {
    pub slot: usize,
    pub sandbox_rva: u32,
    pub megalo_rva: u32,
    pub summary: &'static str,
}

/// Complete list of all 32 vtable slots (out of 114) that distinguish the
/// sandbox game engine from Megalo in CU4.
pub const SANDBOX_VTABLE_OVERRIDES: [VtableOverride; 32] = [
    VtableOverride { slot: 0, sandbox_rva: 0x006970, megalo_rva: 0x047d60, summary: "Returns engine index 1" },
    VtableOverride { slot: 4, sandbox_rva: 0x3044e0, megalo_rva: 0x400660, summary: "Populates sandbox HUD crosshair, budget, and axes state" },
    VtableOverride { slot: 7, sandbox_rva: 0x067550, megalo_rva: 0x3ef910, summary: "Enough-teams check returns true for solo play" },
    VtableOverride { slot: 8, sandbox_rva: 0x300ce0, megalo_rva: 0x3fd550, summary: "New map: caches variant, resets 16 editor states and settling list" },
    VtableOverride { slot: 9, sandbox_rva: 0x300cb0, megalo_rva: 0x3fd710, summary: "Dispose sandbox TLS state" },
    VtableOverride { slot: 10, sandbox_rva: 0x300f60, megalo_rva: 0x3fd740, summary: "New round: recounts budget, hides editor-only objects, clears holds" },
    VtableOverride { slot: 15, sandbox_rva: 0x006130, megalo_rva: 0x3f0260, summary: "No-op in sandbox" },
    VtableOverride { slot: 16, sandbox_rva: 0x301230, megalo_rva: 0x006130, summary: "Player leaving: exits monitor, drops held object, deletes parked biped" },
    VtableOverride { slot: 19, sandbox_rva: 0x303010, megalo_rva: 0x006130, summary: "Releases player held object on host" },
    VtableOverride { slot: 21, sandbox_rva: 0x301130, megalo_rva: 0x006130, summary: "Player respawn: spawns monitor_editor if is_editor == 1" },
    VtableOverride { slot: 23, sandbox_rva: 0x301110, megalo_rva: 0x006130, summary: "Refreshes map-variant bounds and palette state" },
    VtableOverride { slot: 29, sandbox_rva: 0x303060, megalo_rva: 0x3fdad0, summary: "Per-tick world update: reapplies transforms and client drift correction" },
    VtableOverride { slot: 30, sandbox_rva: 0x302260, megalo_rva: 0x3f09b0, summary: "Per-player tick: cursor/hold update and native editor input dispatch" },
    VtableOverride { slot: 32, sandbox_rva: 0x303f10, megalo_rva: 0x3ff1b0, summary: "Applies sandbox editor_traits (+0xf864..+0xf890) while editing" },
    VtableOverride { slot: 39, sandbox_rva: 0x304470, megalo_rva: 0x401c00, summary: "Denies pickup of objects held by an editor" },
    VtableOverride { slot: 42, sandbox_rva: 0x2fe470, megalo_rva: 0x4011d0, summary: "Megalo object filter (by props), bypassed by requires_all_objects" },
    VtableOverride { slot: 43, sandbox_rva: 0x2fe5f0, megalo_rva: 0x401300, summary: "Megalo object filter (by placement), bypassed by requires_all_objects" },
    VtableOverride { slot: 50, sandbox_rva: 0x300a90, megalo_rva: 0x401470, summary: "Object deleted: clears cursor/held refs and removes from settling list" },
    VtableOverride { slot: 56, sandbox_rva: 0x303760, megalo_rva: 0x3f1650, summary: "Records sandbox engine metric bucket 0x10b" },
    VtableOverride { slot: 62, sandbox_rva: 0x3046e0, megalo_rva: 0x3fea10, summary: "Sandbox incident handler and cross-team kill scoring" },
    VtableOverride { slot: 64, sandbox_rva: 0x304930, megalo_rva: 0x3fe6a0, summary: "Object death: drops held object and deletes parked biped" },
    VtableOverride { slot: 66, sandbox_rva: 0x304670, megalo_rva: 0x006130, summary: "Suppresses interaction when object is held by an editor" },
    VtableOverride { slot: 72, sandbox_rva: 0x2feeb0, megalo_rva: 0x006130, summary: "Releases all held objects on game event 2" },
    VtableOverride { slot: 73, sandbox_rva: 0x300b80, megalo_rva: 0x01e700, summary: "Round-end check: ends only when fewer than 1 active team remains" },
    VtableOverride { slot: 74, sandbox_rva: 0x300c70, megalo_rva: 0x067550, summary: "Round timer gate: returns G+0x2c69 (megalo_triggers_enabled)" },
    VtableOverride { slot: 77, sandbox_rva: 0x006960, megalo_rva: 0x006970, summary: "Returns 0" },
    VtableOverride { slot: 79, sandbox_rva: 0x304190, megalo_rva: 0x403260, summary: "Host migration: recreates 31 replication entities and resets editors" },
    VtableOverride { slot: 86, sandbox_rva: 0x303770, megalo_rva: 0x401e20, summary: "Sandbox globals replication entity init (0x2b4 bytes)" },
    VtableOverride { slot: 87, sandbox_rva: 0x303920, megalo_rva: 0x401ee0, summary: "Sandbox globals replication diff/build (bits 44..=47)" },
    VtableOverride { slot: 88, sandbox_rva: 0x303bd0, megalo_rva: 0x4022b0, summary: "Sandbox globals replication client apply (bits 44..=47)" },
    VtableOverride { slot: 103, sandbox_rva: 0x01e700, megalo_rva: 0x067550, summary: "Require >= 2 teams/players returns false" },
    VtableOverride { slot: 113, sandbox_rva: 0x3036f0, megalo_rva: 0x3fe520, summary: "Megalo script tick wrapper gated by G+0x2c69" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vtable_overrides_are_sorted_and_distinct() {
        assert_eq!(SANDBOX_VTABLE_OVERRIDES.len(), 32);
        for w in SANDBOX_VTABLE_OVERRIDES.windows(2) {
            assert!(w[0].slot < w[1].slot);
        }
        for entry in SANDBOX_VTABLE_OVERRIDES {
            assert_ne!(entry.sandbox_rva, entry.megalo_rva);
            assert!(entry.slot < 114);
        }
    }
}
