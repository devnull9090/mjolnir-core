//! Verified CU4 RVAs for tag loading, segment pointer compression, string IDs,
//! the 13-state launch machine, scenario loading, zone sets, and checkpoints
//! inside `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`]).

/// Tag table, segment arena, tag groups, and string-id registry.
pub mod tags {
    /// Global pointer to the `tag instance` datum array (`stride 0x30`, max `32,767`).
    pub const G_TAG_INSTANCE_TABLE: u32 = 0x182d1e8;
    /// Size of one `tag instance` entry in bytes.
    pub const TAG_INSTANCE_STRIDE: usize = 0x30;
    /// Maximum number of `tag instance` slots.
    pub const TAG_INSTANCE_MAX_COUNT: usize = 32_767;

    /// 16 × `u64` pre-biased 1 GiB segment bases (`0x2c2ccc0..0x2c2cd40`), 7,552 xrefs.
    pub const G_TAG_SEGMENTS: u32 = 0x2c2ccc0;
    /// Segment `15` slot (`0x2c2ccc0 + 15*8`), permanently holding the DLL's `.data` 1 GiB window.
    pub const G_TAG_SEGMENT_15_DLL_DATA: u32 = 0x2c2cd38;
    /// Next downward dynamic heap segment index (initialized from `14`).
    pub const G_TAG_SEGMENT_DYNAMIC_NEXT: u32 = 0x97c9f0;
    /// Next upward static segment index (initialized from `0`).
    pub const G_TAG_SEGMENT_STATIC_NEXT: u32 = 0x97c9f1;
    /// Total active segment count (`<= 16`).
    pub const G_TAG_SEGMENT_ACTIVE_COUNT: u32 = 0x2c2cc8c;
    /// Lock protecting dynamic segment registration in `0x439e0`.
    pub const G_TAG_SEGMENT_LOCK: u32 = 0x182cc48;
    /// Static & segment-15 initializer.
    pub const TAG_SEGMENTS_INIT_STATIC: u32 = 0x0437c0;
    /// Dynamic 1 GiB heap window registrar.
    pub const TAG_SEGMENTS_REGISTER_DYNAMIC: u32 = 0x0439e0;

    /// Static pointer table of all 137 compiled tag groups (`0..=136`).
    pub const G_TAG_GROUPS_TABLE: u32 = 0x9aa460;
    /// 15-entry string-id namespace table (`global` .. `input`).
    pub const G_STRING_ID_NAMESPACES: u32 = 0x81fca0;
    /// Builtin string-id table (`2,678 × 16` B).
    pub const G_STRING_ID_BUILTINS: u32 = 0x82f0a0;
    /// String-id storage, string pointer array, count, and hash map globals.
    pub const G_STRING_ID_STORAGE: u32 = 0x1357490;
    pub const G_STRING_ID_STRINGS: u32 = 0x13574a0;
    pub const G_STRING_ID_HASH_TABLE: u32 = 0x13574c0;

    /// `tag_try_get_definition(group_fourcc, handle)`.
    pub const TAG_TRY_GET_DEFINITION: u32 = 0x2014f0;
    /// `tag_load` and `tag_lookup_by_path`.
    pub const TAG_LOAD: u32 = 0x203000;
    pub const TAG_LOOKUP_BY_PATH: u32 = 0x202f50;
    /// `tag_postprocess_hierarchy` (skips editor passes when `g_run_mode == 2`).
    pub const TAG_POSTPROCESS_HIERARCHY: u32 = 0x2034a0;
    /// `tags_dispose` (frees all tags in `0x182d1e8` bitset).
    pub const TAG_DISPOSE_ALL: u32 = 0x200cb0;
    /// `string_id_get_string` and `string_id_retrieve`.
    pub const STRING_ID_GET_STRING: u32 = 0x204b60;
    pub const STRING_ID_RETRIEVE: u32 = 0x205070;

    /// `ITagIoHandler` (`Host[37] +0x128`) bridge with Win32 loose-file fallback.
    pub const TAG_IO_OPEN: u32 = 0x40ebd0;
    pub const TAG_IO_GET_ROOT_DIR: u32 = 0x40f3c0;
    pub const TAG_IO_FIND_NEXT: u32 = 0x40f780;
    pub const TAG_IO_FIND_START: u32 = 0x40f820;
    pub const TAG_IO_IS_READ_ONLY: u32 = 0x40fb20;
    pub const TAG_IO_EXISTS: u32 = 0x40fb80;
    pub const TAG_IO_GET_TIMESTAMP: u32 = 0x40fc50;
    pub const TAG_IO_STREAM_OPEN: u32 = 0x410bc0;

    /// `tag_is_active` console evaluator (reads 4 KiB active-filter bitset `0xb6cb68`).
    pub const CONSOLE_TAG_IS_ACTIVE: u32 = 0x1f1210;
    /// `tag_active_set` object (`vtable 0x85f4c0`) and its inline 4 KiB bitset (`+0x18`).
    pub const G_TAG_ACTIVE_SET: u32 = 0xb6cb50;
    pub const G_TAG_ACTIVE_BITSET: u32 = 0xb6cb68;
    /// Byte gate enabling `0xb6cb68` enforcement inside `object_new` (`0x5a0fc0`).
    pub const G_TAG_ACTIVE_ENFORCE: u32 = 0x2c3de40;
    /// `tag_reload_force` console evaluator (live: reloads tag via `0x320de0`).
    pub const CONSOLE_TAG_RELOAD_FORCE: u32 = 0x1efe80;
    /// Shared compiled-out no-op evaluator for `tag_load_force` and `tag_unload_force`.
    pub const CONSOLE_TAG_LOAD_UNLOAD_FORCE_NOOP: u32 = 0x1b1bb0;
}

/// Launch state machine, scenario loader, zone sets, and checkpoints.
pub mod level {
    /// Active launch state integer (`0..=12`).
    pub const G_LAUNCH_STATE: u32 = 0x13574e0;
    /// 13-entry × 24-byte launch state callback table `{exit_fn, update_fn, enter_fn}`.
    pub const G_LAUNCH_STATE_TABLE: u32 = 0x839828;
    /// Launch state exit/reset helper.
    pub const LAUNCH_STATE_RESET: u32 = 0x205390;
    /// `main_game_launch_update` (launch state `4` update handler).
    pub const MAIN_GAME_LAUNCH_UPDATE: u32 = 0x205e50;
    /// `main_game_start` / options apply (7.2 KB).
    pub const MAIN_GAME_START: u32 = 0x206d70;
    /// `main_game_load_map` (3.6 KB).
    pub const MAIN_GAME_LOAD_MAP: u32 = 0x20d5d0;
    /// Map unload / cleanup.
    pub const MAIN_GAME_UNLOAD_MAP: u32 = 0x20d1b0;
    /// `scenario_load` (`globals\globals`, target `scnr`, BSPs).
    pub const SCENARIO_LOAD: u32 = 0x19bbd0;
    /// Active scenario tag handle (`scnr`) and root definition pointer.
    pub const G_SCENARIO_TAG_HANDLE: u32 = 0x9a14e4;
    pub const G_SCENARIO_DEFINITION: u32 = 0x10c3558;
    /// `switch_zone_set` console evaluator and implementation.
    pub const CONSOLE_SWITCH_ZONE_SET: u32 = 0x1e2b00;
    pub const SWITCH_ZONE_SET_IMPL: u32 = 0x1b0060;
    /// Pending zone-set switch flag (`u8`) and target index (`i32`).
    pub const G_ZONE_SET_SWITCH_PENDING: u32 = 0x1357071;
    pub const G_ZONE_SET_SWITCH_TARGET: u32 = 0x1357084;
    /// Game-engine zone-set reset handler (deletes map-variant objects unless patched at `0x2ad2e2`).
    pub const GAME_ENGINE_ZONE_SET_RESET: u32 = 0x2ad2d0;
    /// `map_reset` console evaluator.
    pub const CONSOLE_MAP_RESET: u32 = 0x1e2ae0;
    /// Gamestate / checkpoint save and load handlers (`Host[27]` / `Host[28]`).
    pub const GAMESTATE_CHECKPOINT_SAVE: u32 = 0x19d730;
    pub const GAMESTATE_CHECKPOINT_LOAD: u32 = 0x19df80;
    /// `mapinfo` / campaign level scanner (`Host[24]`).
    pub const MAPINFO_SCANNER: u32 = 0x324400;
    /// HaloScript globals `scenario_load_all_tags` and `scenario_use_non_bsp_zones`.
    pub const G_SCENARIO_LOAD_ALL_TAGS: u32 = 0x2c2ed92;
    pub const G_SCENARIO_USE_NON_BSP_ZONES: u32 = 0x2c2ed91;
}
