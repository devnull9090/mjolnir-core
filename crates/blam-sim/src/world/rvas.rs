//! Verified CU4 RVAs in `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`])
//! for thread-local data arrays, `g_object_type_definitions`, `Host[38]` type
//! registration, and the per-frame UE5 snapshot writers.

/// PE TLS and global object-type metadata RVAs.
pub mod globals {
    /// PE TLS `AddressOfIndex` (`0x650`-byte per-thread simulation globals block at `TEB+0x58`).
    pub const PE_TLS_INDEX: u32 = 0x0d72730;
    /// Size of the module's static TLS block in bytes.
    pub const TLS_BLOCK_SIZE: usize = 0x650;
    /// `g_object_type_definitions[14]`: pointer table for all 14 world object classes (`0..=13`).
    pub const G_OBJECT_TYPE_DEFINITIONS: u32 = 0x08ca850;
    /// Scratch buffer used by `0x11d20` when packing object skeleton node matrices for `Host[29]+0x18`.
    pub const SNAPSHOT_NODE_MATRIX_SCRATCH: u32 = 0x2c2d8ee;
}

/// Core `data_array` constructors and object subsystem init RVAs.
pub mod constructors {
    /// Registers all 20 Blam → UE5 type IDs (`0x00..=0x13`, categories `0..=6`) with `Host[38]`.
    pub const REGISTER_OBJECT_TYPES_TO_HOST: u32 = 0x003b820;
    /// Object subsystem init: links all 14 `g_object_type_definitions` hierarchies and creates `object`, `lights`, `recycling_group`.
    pub const OBJECTS_SUBSYSTEM_INIT: u32 = 0x059c520;
    /// Players subsystem init: creates `players` (`0x4b0` × 16) at `TLS+0x30`.
    pub const PLAYERS_SUBSYSTEM_INIT: u32 = 0x0181010;
    /// AI actor data array constructor (`0xd10` × 96) at `TLS+0x28`.
    pub const ACTORS_ARRAY_CTOR: u32 = 0x007e931;
    /// Active VFX `effect` data array constructor (`0xb0` × 920) at `TLS+0x90`.
    pub const EFFECTS_ARRAY_CTOR: u32 = 0x025905e;
    /// Replication `sim. object glue` data array constructor (`0xc` × 4096) at `TLS+0xc0`.
    pub const SIM_OBJECT_GLUE_CTOR: u32 = 0x04d68db;
    /// Co-op / Firefight `fire team` data array constructor (`0xd4` × 16) at `TLS+0x138`.
    pub const FIRE_TEAM_ARRAY_CTOR: u32 = 0x02a231b;
    /// Spatial collision tree `collision hierarchy node headers` (`0x1c` × 6144) at `TLS+0x140`.
    pub const COLLISION_HIERARCHY_CTOR: u32 = 0x036f3d4;
    /// `lights` data array constructor (`0xbc` × 600) at `TLS+0x178`.
    pub const LIGHTS_ARRAY_CTOR: u32 = 0x059cd02;
    /// `object` header data array constructor (`0x18` × 2048) at `TLS+0x20`.
    pub const OBJECTS_ARRAY_CTOR: u32 = 0x059d041;
    /// `cached object render states` (`0x1e8` × 1024) at `TLS+0x218`.
    pub const CACHED_RENDER_STATES_CTOR: u32 = 0x0455ee1;
    /// `havok proxies` (`0x50` × 16) at `TLS+0x268`.
    pub const HAVOK_PROXIES_CTOR: u32 = 0x037555b;
    /// `hs globals` (`0x8` × 4096) at `TLS+0x2f0`.
    pub const HS_GLOBALS_CTOR: u32 = 0x01f4ff7;
    /// `ragdolls` (`0x1d4` × 7) at `TLS+0x338`.
    pub const RAGDOLLS_CTOR: u32 = 0x02dd618;
    /// `det hs thread` (`0x52c` × 320) at `TLS+0x360`.
    pub const DET_HS_THREAD_CTOR: u32 = 0x01f4e0b;
    /// `megalo_objects` (`0x94` × 512) at `TLS+0x3a0`.
    pub const MEGALO_OBJECTS_CTOR: u32 = 0x02ac8cb;
    /// `predicted data` (`0x8` × 200) at `TLS+0x3b0`.
    pub const PREDICTED_DATA_CTOR: u32 = 0x0334c37;
    /// `chud widgets[0]/[1]` (`0x20` × 128) at `TLS+0x528`.
    pub const CHUD_WIDGETS_CTOR: u32 = 0x0468382;
    /// `havok components` (`0xc0` × 1500) in gamestate.
    pub const HAVOK_COMPONENTS_CTOR: u32 = 0x02dd1dd;
    /// `havok contact points` (`0x50` × 1024) in gamestate.
    pub const HAVOK_CONTACTS_CTOR: u32 = 0x02dd2c5;
    /// `script node` (`0x18` × 64512) in gamestate.
    pub const SCRIPT_NODE_CTOR: u32 = 0x01f4b41;
    /// `simulation distributed view` (`0x14f38` × 16) in network heap.
    pub const SIM_DISTRIBUTED_VIEW_CTOR: u32 = 0x04f66a4;
}

/// Per-frame UE5 snapshot writers and live-object helpers.
pub mod snapshot {
    /// Orchestrates `Host[29]`, `Host[23]` VFX flush, and `Host[26]` world/lighting publish.
    pub const PUBLISH_FRAME_SNAPSHOT: u32 = 0x01af290;
    /// Core double-buffered state writer (`0x1a870`, `0x11950`, `0x1bf50`, `0x1abd0`, `Host[21]`).
    pub const WRITE_FRAME_SNAPSHOT: u32 = 0x000ce50;
    /// Live-object iterator (`0x5a9710`) dispatching `0x11d20` per live object and `0x152b0` for removals.
    pub const ITERATE_OBJECTS_FOR_SNAPSHOT: u32 = 0x0011950;
    /// `snapshot_objects_units` (13,708 B): calls all 20 `Host[29]` per-object/subclass vtable slots.
    pub const SNAPSHOT_OBJECTS_UNITS: u32 = 0x0011d20;
    /// Removed-object notification into `Host[29]`.
    pub const SNAPSHOT_REMOVED_OBJECTS: u32 = 0x00152b0;
    /// `snapshot_weapons_fx` (733 B): pushes active FX/beam/attachment state to `Host[29]` `+0xc0/+0xc8`.
    pub const SNAPSHOT_WEAPONS_FX: u32 = 0x001bf50;
    /// `snapshot_camera_hud`: pushes camera/HUD state to `Host[31]` `+0x00/+0x48/+0x58/+0x60`.
    pub const SNAPSHOT_CAMERA_HUD: u32 = 0x001abd0;
    /// `snapshot_world_batch` (`Host[26]` `+0x10/+0x20`).
    pub const SNAPSHOT_WORLD_BATCH: u32 = 0x0019f90;
    /// `snapshot_lighting_batch` (`Host[26]` `+0x18`).
    pub const SNAPSHOT_LIGHTING_BATCH: u32 = 0x001a2e0;
    /// `snapshot_match_state` (3,115 B): pushes match/lobby/roster snapshot to `Host[45]`.
    pub const SNAPSHOT_MATCH_STATE: u32 = 0x0010420;
    /// `object_get_health`: reads damage section 0 from `object_datum+0x174/+0x176`.
    pub const OBJECT_GET_HEALTH: u32 = 0x05b7e60;
    /// `object_get_shield` / shield-section lookup via `object_tag+0x60` (`hlmt+0xf0`).
    pub const OBJECT_GET_SHIELD: u32 = 0x05b8230;
    pub const MODEL_SHIELD_SECTION_LOOKUP: u32 = 0x05b83b0;
    /// Object hidden/in-limbo toggle (Megalo Action `106`, toggles `object_datum+0x04` bit 0).
    pub const OBJECT_SET_HIDDEN: u32 = 0x05a5fe0;
}
