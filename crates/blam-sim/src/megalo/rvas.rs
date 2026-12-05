//! Verified CU4 RVAs for the 4-engine table, Megalo VM, incident emitter,
//! `.mglo` hot-reload loader, and runtime switch patches inside
//! `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`]).

/// Four-engine singleton table and vtables.
pub mod engines {
    /// Global `g_game_engines[0..5]` table (slot 0 null, 1..4 engines).
    pub const G_GAME_ENGINES: u32 = 0xbd5210;
    /// `current_game_engine()` (reads `[TLS+0x38] + 0x846c`).
    pub const CURRENT_GAME_ENGINE: u32 = 0x180e70;
    /// Game-engine subsystem init (`0x8480` globals, `0xdce8` local, `0xe38` render, 512 × `0x94` `megalo_objects`).
    pub const GAME_ENGINE_INITIALIZE: u32 = 0x2ac210;
    /// New-map engine activation.
    pub const GAME_ENGINE_INIT_FOR_NEW_MAP: u32 = 0x2aca30;

    /// Engine 1 (Sandbox / Forge) singleton and 114-slot vtable.
    pub const SANDBOX_ENGINE_SINGLETON: u32 = 0xbd52d0;
    pub const SANDBOX_ENGINE_VTABLE: u32 = 0x85d740;
    pub const SANDBOX_VARIANT_SIZE: usize = 0xf890;

    /// Engine 2 (Megalo / Custom) singleton and 114-slot vtable.
    pub const MEGALO_ENGINE_SINGLETON: u32 = 0xc7a7b8;
    pub const MEGALO_ENGINE_VTABLE: u32 = 0x85dae8;
    pub const MEGALO_VARIANT_SIZE: usize = 0xf860;

    /// Engine 3 (Campaign) singleton and 112-slot vtable.
    pub const CAMPAIGN_ENGINE_SINGLETON: u32 = 0x9cbdc0;
    pub const CAMPAIGN_ENGINE_VTABLE: u32 = 0x855b48;
    pub const CAMPAIGN_VARIANT_SIZE: usize = 0x0838;

    /// Engine 4 (Survival / Firefight) singleton and 112-slot vtable.
    pub const SURVIVAL_ENGINE_SINGLETON: u32 = 0x9b1f78;
    pub const SURVIVAL_ENGINE_VTABLE: u32 = 0x845388;
    pub const SURVIVAL_VARIANT_SIZE: usize = 0x09d0;

    /// Shared slot `99` (`+0x318`) across all 4 engines: returns `2` (Distributed protocol).
    pub const SHARED_GET_SIM_PROTOCOL_DISTRIBUTED: u32 = 0x047d60;
}

/// Megalo bytecode VM, trigger runner, script codecs, incidents, and hot-reload.
pub mod vm {
    /// Action executor (11.5 KB): 1-based opcode `1..=106` at `[action + 0x10]`.
    pub const ACTION_EXECUTE: u32 = 0x399110;
    /// Action jump table (106 entries `0..=105` for opcodes `1..=106`).
    pub const ACTION_JUMP_TABLE: u32 = 0x39bc3c;
    /// Shared empty / compiled-out no-op target for actions `18, 26, 32, 88, 102, 103`.
    pub const ACTION_NOOP_TARGET: u32 = 0x39bbe4;
    /// Action `101` (`player_button_pressed`) 13-entry button sub-jump-table.
    pub const ACTION_101_BUTTON_SUBTABLE: u32 = 0x39bde4;
    /// Action `104`/`105` helper (`player_set_spawn_vehicle`, stores `'vehi'` handle at `player + 0x3f4`).
    pub const PLAYER_SET_SPAWN_VEHICLE: u32 = 0x197560;
    /// Action `106` helper (`object_set_hidden`, toggles `[obj_datum + 4]` bit 0).
    pub const OBJECT_SET_HIDDEN: u32 = 0x5a5fe0;

    /// Condition evaluator: 1-based opcode `1..=17` at `[cond + 0xc]`.
    pub const CONDITION_EVALUATE: u32 = 0x39e640;
    /// Condition jump table (17 entries `0..=16` for opcodes `1..=17`).
    pub const CONDITION_JUMP_TABLE: u32 = 0x39ecf4;

    /// Condition / action block sequencer.
    pub const TRIGGER_EVALUATE_BODY: u32 = 0x423a70;
    /// Trigger execution-mode runner (`[trigger + 8]` in `0..=5`).
    pub const TRIGGER_RUN: u32 = 0x39ed40;
    /// Trigger execution-mode jump table (6 entries `0..=5`).
    pub const TRIGGER_MODE_JUMP_TABLE: u32 = 0x39f120;
    /// Entry-point trigger dispatcher (`script + 8 + entry_idx * 12`).
    pub const RUN_ENTRY_POINT_TRIGGER: u32 = 0x404530;

    /// `megalo_globals_get()` (label object list heads at `+0x13a0 + label*4`).
    pub const MEGALO_GLOBALS_GET: u32 = 0x404620;
    /// `megalo_script_get()` (`[TLS+0x60] + 0x79e8`).
    pub const MEGALO_SCRIPT_GET: u32 = 0x404660;
    /// Script bitstream encoder / decoder.
    pub const SCRIPT_ENCODE: u32 = 0x3902d0;
    pub const SCRIPT_DECODE: u32 = 0x392a40;
    /// Megalo engine slot `79`: variable replication over simulation bitstream.
    pub const MEGALO_SYNC_VARIABLES: u32 = 0x403260;

    /// Megalo incident emitter (forwards 28-byte payload to UE5 `Host[23] +0xb8` → `vtable[4] +0x20`).
    pub const MEGALO_EMIT_INCIDENT: u32 = 0x406560;

    /// Round-reset `.mglo` hot-reload path, name buffer (`0x100` B), and reader (`0x5000` B ceiling).
    pub const ROUND_RESET_HOT_RELOAD: u32 = 0x2ad560;
    pub const G_HOT_RELOAD_VARIANT_NAME: u32 = 0x152a7c0;
    pub const G_HOT_RELOAD_DIR_PATH: u32 = 0xc79d40;
    pub const MGLO_FILE_READER: u32 = 0x3f8bb0;
    pub const MGLO_FILE_READER_IMPL: u32 = 0x3f8a00;
    pub const MGLO_MAX_FILE_BYTES: usize = 0x5000;
}

/// The 7 CU4 runtime patch addresses required to run Megalo modes under the
/// shipping UE5 host (see `docs/engine_megalo.md`).
pub mod patches {
    /// Request engine `2` (Megalo) instead of `3` (Campaign) inside `0x00f650`.
    pub const LAUNCH_ENGINE_BYTE: u32 = 0x00f6dd;
    /// Required session-parameter mask checks dropping bit 20 (missing map variant).
    pub const SESSION_PARAM_MASK_PREGAME: u32 = 0x55af5a;
    pub const SESSION_PARAM_MASK_INGAME: u32 = 0x45b1a7;
    pub const OPTIONS_BUILDER_MVAR_CHECK: u32 = 0x55e8c7;
    /// Skip post-load zone-set map-variant object reset inside `0x2ad2d0`.
    pub const ZONE_SET_MVAR_RESET_BRANCH: u32 = 0x2ad2e2;
    /// Bypass closed-handle `0x74f410` size query inside `.mglo` reader `0x3f8a00`.
    pub const MGLO_CLOSED_HANDLE_SIZE_QUERY: u32 = 0x3f8a8d;
    /// Allow shell command `0/7` (`0x00eeef`) to exit simulation loop when `mode == 2`.
    pub const QUIT_IN_MP_MODE_CHECK_JNE: u32 = 0x00ef18;
}
