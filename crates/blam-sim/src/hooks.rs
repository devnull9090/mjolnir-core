//! Definitive MJOLNIR Core hook and runtime patch catalog for
//! `HaloSimulation_tag_release.dll` (CU4, base `0x180000000`) and
//! `HaloCampaignEvolved.exe` (CU4, base `0x140000000`).
//!
//! Every entry pulls directly from verified `crate::*::rvas` constants where
//! defined, classifies threading & safety constraints, and documents MJOLNIR Core
//! use cases and known hazards.

use crate::bridge::rvas::{dll as bridge_dll, exe as bridge_exe};
use crate::camera::rvas::{dll as camera_dll, exe as camera_exe};
use crate::haloscript::rvas::runtime as hs_runtime;
use crate::megalo::rvas::{patches as megalo_patches, vm as megalo_vm};
use crate::multiplayer::rvas::{init as mp_init, lifecycle as mp_lifecycle, session as mp_session};
use crate::physics::rvas::{havok as phys_havok, object_types as phys_objs};
use crate::replication::rvas::{messages as rep_msgs, views as rep_views};
use crate::runtime::rvas::level as rt_level;
use crate::sandbox::rvas::funcs as forge_funcs;
use crate::survival::rvas::{ai as survival_ai, engine as survival_eng};
use crate::theater::rvas::{dll as theater_dll, exe as theater_exe};
use crate::world::rvas::snapshot as world_snap;

/// Target PE image hosting a hook or byte patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookModule {
    /// `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).
    SimulationDll,
    /// `HaloCampaignEvolved.exe` (image base `0x1_4000_0000`).
    Ue5HostExe,
}

impl HookModule {
    /// Human-readable module name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SimulationDll => "HaloSimulation_tag_release.dll",
            Self::Ue5HostExe => "HaloCampaignEvolved.exe",
        }
    }
}

/// Functional subsystem category for MJOLNIR Core hook orchestration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookCategory {
    Ue5Bridge,
    Multiplayer,
    Replication,
    Megalo,
    Forge,
    SurvivalAi,
    Theater,
    CameraObserver,
    ConsoleHaloScript,
    WorldSync,
    Physics,
}

impl HookCategory {
    /// All 11 hook categories in canonical documentation order.
    pub const ALL: [Self; 11] = [
        Self::Ue5Bridge,
        Self::Multiplayer,
        Self::Replication,
        Self::Megalo,
        Self::Forge,
        Self::SurvivalAi,
        Self::Theater,
        Self::CameraObserver,
        Self::ConsoleHaloScript,
        Self::WorldSync,
        Self::Physics,
    ];

    /// Canonical slug used by `mjolnir sim hooks --category <slug>`.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Ue5Bridge => "ue5-bridge",
            Self::Multiplayer => "multiplayer",
            Self::Replication => "replication",
            Self::Megalo => "megalo",
            Self::Forge => "forge",
            Self::SurvivalAi => "survival-ai",
            Self::Theater => "theater",
            Self::CameraObserver => "camera-observer",
            Self::ConsoleHaloScript => "console-haloscript",
            Self::WorldSync => "world-sync",
            Self::Physics => "physics",
        }
    }

    /// Parses a case-insensitive CLI category slug.
    pub fn from_slug(slug: &str) -> Option<Self> {
        let norm = slug.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.slug() == norm || norm == c.slug().replace('-', "_"))
    }
}

/// Threading, TLS, and determinism safety discipline required to use a hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HookSafety {
    /// Pure inspection / telemetry tap; never mutates simulation or TLS state.
    ReadOnlyObserve,
    /// Enqueues lock-free commands (`Embedded[1..5]`) safe to invoke from the UE5 game thread.
    ThreadSafeQueue,
    /// Must execute strictly on the 60 Hz Blam simulation worker thread (accesses TLS globals).
    SimThreadOnly,
    /// In-memory byte patch applied cleanly at DLL/boot setup (single instruction or constant).
    PatchBytesOnly,
}

impl HookSafety {
    /// Canonical human-readable safety tag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnlyObserve => "read-only-observe",
            Self::ThreadSafeQueue => "thread-safe-queue",
            Self::SimThreadOnly => "sim-thread-only",
            Self::PatchBytesOnly => "patch-bytes-only",
        }
    }
}

/// One verified CU4 hook or runtime patch target for MJOLNIR Core modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookEntry {
    pub id: &'static str,
    pub module: HookModule,
    pub category: HookCategory,
    pub rva: u32,
    pub symbol: &'static str,
    pub signature: &'static str,
    pub safety: HookSafety,
    pub mjolnir_use_case: &'static str,
    pub hazards: &'static str,
}

/// Complete catalog of 44 verified CU4 MJOLNIR Core hooks across DLL & EXE.
pub const MJOLNIR_HOOKS: &[HookEntry] = &[
    // --- UE5 <-> Blam Bridge (8) ---
    HookEntry {
        id: "bridge_create_shell",
        module: HookModule::SimulationDll,
        category: HookCategory::Ue5Bridge,
        rva: bridge_dll::CREATE_BLAM_ENGINE_SHELL,
        symbol: "CreateBlamEngineShell",
        signature: "bool (IBlamEngineHost* host, IBlamEngineShell** out_shell)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Capture IBlamEngineHost* + IBlamEngineShell* at startup without scanning memory.",
        hazards: "Called once on launcher startup; never alter out_shell ABI layout (0x5a0 B).",
    },
    HookEntry {
        id: "bridge_launcher_init",
        module: HookModule::Ue5HostExe,
        category: HookCategory::Ue5Bridge,
        rva: bridge_exe::LAUNCHER_INITIALIZE_ENTRY,
        symbol: "FBlamEngineLauncher::Initialize",
        signature: "bool (FBlamEngineLauncher* self, ...)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Intercept UE5-side launcher construction and override BlamEngineStartupOptions.",
        hazards: "Early boot path before FBlamEngineLauncher+0xb8 sub-interfaces finish init.",
    },
    HookEntry {
        id: "bridge_sync_during_physics",
        module: HookModule::Ue5HostExe,
        category: HookCategory::Ue5Bridge,
        rva: bridge_exe::SYNC_DURING_PHYSICS_TICK,
        symbol: "FBlamSyncDuringPhysicsTickFunction::ExecuteTick",
        signature: "void (FBlamSyncDuringPhysicsTickFunction* self, ...)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Game-thread sync boundary consuming Host[29] and Host[23] snapshots.",
        hazards: "Game thread only; double-buffer swap assumes lockless producer completion.",
    },
    HookEntry {
        id: "bridge_loose_tag_io_open",
        module: HookModule::Ue5HostExe,
        category: HookCategory::Ue5Bridge,
        rva: bridge_exe::LOOSE_TAG_IO_OPEN,
        symbol: "LooseTagIoHandler::Open",
        signature: "void* (ITagIoHandler* self, const char* path, ...)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Loose-file tag/map/variant override outside signed IoStore containers.",
        hazards: "Must stay thread-safe; sim worker & async tag tasks invoke Host[37].",
    },
    HookEntry {
        id: "bridge_queue_push_cat0",
        module: HookModule::SimulationDll,
        category: HookCategory::Ue5Bridge,
        rva: bridge_dll::QUEUE_PUSH_CAT0_LIFECYCLE,
        symbol: "EmbeddedQueue::PushCategory0Lifecycle",
        signature: "bool (void* embedded_queue, uint32_t subtype, const void* payload)",
        safety: HookSafety::ThreadSafeQueue,
        mjolnir_use_case: "Inject session/map/pause/checkpoint lifecycle commands via lock-free SLIST.",
        hazards: "Subtypes > 0x10 exceed jump table 0x00f460; must use valid payload size.",
    },
    HookEntry {
        id: "bridge_queue_push_cat3_console",
        module: HookModule::SimulationDll,
        category: HookCategory::Ue5Bridge,
        rva: bridge_dll::QUEUE_PUSH_CAT3_CONSOLE,
        symbol: "EmbeddedQueue::PushCategory3Console",
        signature: "bool (void* embedded_queue, uint32_t subtype, const void* payload)",
        safety: HookSafety::ThreadSafeQueue,
        mjolnir_use_case: "Safe HaloScript/console evaluation from UE5/Lua without TLS spoofing.",
        hazards: "Commands execute asynchronously on the next tick in 0x00e670 drain.",
    },
    HookEntry {
        id: "bridge_quit_mode_check_patch",
        module: HookModule::SimulationDll,
        category: HookCategory::Ue5Bridge,
        rva: megalo_patches::QUIT_IN_MP_MODE_CHECK_JNE,
        symbol: "cat0_quit_mode_check_jne",
        signature: "patch byte (jne -> nop/jmp inside 0x00eeef)",
        safety: HookSafety::PatchBytesOnly,
        mjolnir_use_case: "Permit Category 0/7 shutdown cleanly when launched under Megalo mode (2).",
        hazards: "Needed alongside LAUNCH_ENGINE_BYTE patch so match quit doesn't hang.",
    },
    HookEntry {
        id: "bridge_snapshot_match_state",
        module: HookModule::SimulationDll,
        category: HookCategory::Ue5Bridge,
        rva: bridge_dll::SNAPSHOT_WRITE_MATCH_STATE,
        symbol: "snapshot_match_state",
        signature: "void (void* host45_ctx)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Tap full 0x1f7d8 B PGCR / 16-player scoreboard / team summary snapshot.",
        hazards: "Large 0x1f7d8 B stack frame; observe before/after Host[45]->slot_0 push.",
    },

    // --- Multiplayer & Sessions (5) ---
    HookEntry {
        id: "mp_session_idle",
        module: HookModule::SimulationDll,
        category: HookCategory::Multiplayer,
        rva: mp_session::SESSION_IDLE,
        symbol: "c_network_session::idle",
        signature: "void (c_network_session* session)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Monitor the 12-state session machine, host handoff, and peer timeouts.",
        hazards: "Never block inside idle; mutating m_local_state (+0x5b460) requires valid transitions.",
    },
    HookEntry {
        id: "mp_lifecycle_transition",
        module: HookModule::SimulationDll,
        category: HookCategory::Multiplayer,
        rva: mp_lifecycle::MANAGER_TRANSITION_TO_STATE,
        symbol: "c_life_cycle_state_manager::transition_to_state",
        signature: "void (void* mgr, uint32_t target_state, uint32_t reason)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Observe pre-game / in-game / post-game life-cycle state transitions (0..=8).",
        hazards: "Bypassing transition checks risks orphaned replication views.",
    },
    HookEntry {
        id: "mp_pregame_start_status",
        module: HookModule::SimulationDll,
        category: HookCategory::Multiplayer,
        rva: mp_lifecycle::PRE_GAME_GET_START_STATUS,
        symbol: "c_life_cycle_state_handler_pre_game::get_game_start_status",
        signature: "uint32_t (void* handler)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Diagnose or override the 22 pre-game start readiness blockers.",
        hazards: "Overriding start status while session parameters are incomplete stalls loading.",
    },
    HookEntry {
        id: "mp_forge_player_cap_patch",
        module: HookModule::SimulationDll,
        category: HookCategory::Multiplayer,
        rva: mp_init::CFG_MAX_FORGE_PLAYERS,
        symbol: "g_network_configuration.max_forge_players",
        signature: "u32 data global (CU4 default = 8; max safe = 16)",
        safety: HookSafety::PatchBytesOnly,
        mjolnir_use_case: "Raise Forge lobby cap from 8 to 16 (verified 16-slot engine tables).",
        hazards: "Local split-screen camera limit remains 4; 0.25 inactivity drop triggers at 4 stalled peers.",
    },
    HookEntry {
        id: "mp_campaign_flow_subsystem",
        module: HookModule::Ue5HostExe,
        category: HookCategory::Multiplayer,
        rva: bridge_exe::CAMPAIGN_FLOW_GAME_SUBSYSTEM,
        symbol: "UBlamCampaignFlowGameSubsystem",
        signature: "UE5 subsystem class / transition orchestration",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Track UE5 playlist map-transition ordering before main_game_load_map.",
        hazards: "Megalo->Megalo transitions without view/map-variant cleanup leave 0 spawned objects.",
    },

    // --- Replication & Transport (4) ---
    HookEntry {
        id: "rep_gateway_receive_oob",
        module: HookModule::SimulationDll,
        category: HookCategory::Replication,
        rva: rep_msgs::GATEWAY_RECEIVE_OOB,
        symbol: "c_network_message_gateway::receive_oob",
        signature: "void (void* gateway, const void* addr, const void* buf, int32_t size)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Inspect out-of-band connect/session negotiation packets before channel bind.",
        hazards: "Untrusted network bytes; keep parsing strictly bounds-checked.",
    },
    HookEntry {
        id: "rep_channel_dispatch_msg",
        module: HookModule::SimulationDll,
        category: HookCategory::Replication,
        rva: rep_msgs::CHANNEL_DISPATCH_MESSAGE,
        symbol: "c_network_channel::dispatch_message",
        signature: "bool (void* channel, int32_t msg_id, void* bitstream)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Hook reliable in-channel messages (IDs 2..=47) such as custom MJOLNIR events.",
        hazards: "Must consume exact message bit count or remaining channel framing desyncs.",
    },
    HookEntry {
        id: "rep_view_kill",
        module: HookModule::SimulationDll,
        category: HookCategory::Replication,
        rva: rep_views::VIEW_KILL,
        symbol: "c_simulation_view::kill",
        signature: "void (void* view, uint32_t reason)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Capture exact ViewKillReason diagnostics before fireteam disconnects.",
        hazards: "Read-only diagnostics; preventing kill on fatal error corrupts entity view.",
    },
    HookEntry {
        id: "rep_control_view_sandbox",
        module: HookModule::SimulationDll,
        category: HookCategory::Replication,
        rva: rep_views::CONTROL_VIEW_WRITE_SANDBOX_TRANSFORM,
        symbol: "c_replication_control_view::write_sandbox_transform",
        signature: "void (void* view, void* bitstream, ...)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Inspect/upgrade client->host 21-bit world pos + 20b/14b Forge held transforms.",
        hazards: "Runs only in Sandbox engine; paired with player+0x32c..+0x33c clear in 0x185b80.",
    },

    // --- Megalo & Map Loading (6) ---
    HookEntry {
        id: "megalo_action_execute",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: megalo_vm::ACTION_EXECUTE,
        symbol: "megalo_action_execute",
        signature: "void (const void* action, void* trigger_ctx)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Trace or extend Megalo bytecode actions (1..=106) and MCC extensions.",
        hazards: "Action 101 subtable 0x39bde4 has NULL crash hole at slot 10 (no bounds check).",
    },
    HookEntry {
        id: "megalo_emit_incident",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: megalo_vm::MEGALO_EMIT_INCIDENT,
        symbol: "megalo_emit_incident",
        signature: "void (const BlamIncidentPayload* payload_28b)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Intercept 28-byte kill/medal/announcer payloads before Host[23] vtable[4].",
        hazards: "Requires valid Halo string IDs present in msit/ingd.",
    },
    HookEntry {
        id: "megalo_hot_reload_round_reset",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: megalo_vm::ROUND_RESET_HOT_RELOAD,
        symbol: "megalo_round_reset_hot_reload",
        signature: "void (void)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Swap .mglo gametype scripts on round reset without restarting the map.",
        hazards: "Fixed 0x5000 B (20 KiB) file cap; requires MGLO_CLOSED_HANDLE_SIZE_QUERY patch.",
    },
    HookEntry {
        id: "megalo_launch_engine_byte",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: megalo_patches::LAUNCH_ENGINE_BYTE,
        symbol: "cat0_load_map_launch_engine_byte",
        signature: "patch byte (0x03 Campaign -> 0x02 Megalo / 0x01 Sandbox / 0x04 Survival)",
        safety: HookSafety::PatchBytesOnly,
        mjolnir_use_case: "Switch booted Blam game engine away from stock Campaign (3).",
        hazards: "Also patch session param masks (0x55af5a, 0x45b1a7, 0x55e8c7) and 0x2ad2e2 for MP/Forge.",
    },
    HookEntry {
        id: "megalo_main_game_load_map",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: rt_level::MAIN_GAME_LOAD_MAP,
        symbol: "main_game_load_map",
        signature: "bool (const void* game_options)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Ensure 0x20f530 / 0x198fe0 zone override & 0x20f8a0 cleanup complete on map swap.",
        hazards: "Dirty zone override (0x1357088) or skipped reset leaves 0 spawned placements.",
    },
    HookEntry {
        id: "megalo_zone_set_reset_patch",
        module: HookModule::SimulationDll,
        category: HookCategory::Megalo,
        rva: megalo_patches::ZONE_SET_MVAR_RESET_BRANCH,
        symbol: "game_engine_zone_set_reset_branch",
        signature: "patch branch inside 0x2ad2d0",
        safety: HookSafety::PatchBytesOnly,
        mjolnir_use_case: "Prevent post-load zone-set initialization from wiping spawned map-variant objects.",
        hazards: "Required for Forged / custom Megalo maps to keep placements alive.",
    },

    // --- Forge / Sandbox Engine (5) ---
    HookEntry {
        id: "forge_editor_request_dispatch",
        module: HookModule::SimulationDll,
        category: HookCategory::Forge,
        rva: forge_funcs::EDITOR_REQUEST_DISPATCH,
        symbol: "sandbox_editor_request_dispatch",
        signature: "void (const BlamForgeEditorRequestC* req)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Issue Requests 0..=14 (place, grab, release, properties, transform, budget, trait).",
        hazards: "Request 5 MUST place properties at req+0x08 (not +0x0c); snap_index MUST be <= 5.",
    },
    HookEntry {
        id: "forge_apply_properties",
        module: HookModule::SimulationDll,
        category: HookCategory::Forge,
        rva: forge_funcs::ACTION_APPLY_PROPERTIES,
        symbol: "sandbox_apply_object_properties",
        signature: "void (int32_t player, uint32_t obj, const ForgeObjectProperties* props)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Apply 0x1c-byte Forge properties directly on the host without local grab.",
        hazards: "Must mark map-variant entry dirty (mask 1) via 0x4d1b70 for fireteam replication.",
    },
    HookEntry {
        id: "forge_grab_impl",
        module: HookModule::SimulationDll,
        category: HookCategory::Forge,
        rva: forge_funcs::ACTION_GRAB_IMPL,
        symbol: "sandbox_grab_object_impl",
        signature: "bool (int32_t player, uint32_t obj, ...)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Intercept grab checks to guard Havok-less scenery markers from crash.",
        hazards: "Dereferences object+0xcc -> *0x10ccc90 -> +0x30 -> +0x40 -> +0x170 without NULL check.",
    },
    HookEntry {
        id: "forge_player_cursor_hold",
        module: HookModule::SimulationDll,
        category: HookCategory::Forge,
        rva: forge_funcs::UPDATE_PLAYER_CURSOR_AND_HOLD,
        symbol: "player_update_forge_cursor_and_hold",
        signature: "void (int32_t player_idx)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Consumes player+0x32c..+0x33c push/pull & pitch/yaw/roll before clearing.",
        hazards: "player_update (0x185b80) clears +0x32c..+0x33c at 0x186856 after tick.",
    },
    HookEntry {
        id: "forge_map_variant_mark_dirty",
        module: HookModule::SimulationDll,
        category: HookCategory::Forge,
        rva: forge_funcs::MAP_VARIANT_MARK_DIRTY,
        symbol: "map_variant_mark_entry_dirty",
        signature: "void (int32_t entry_idx, uint32_t mask)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Trigger exact client replication after programmatic map-variant edits.",
        hazards: "Mask bits: 1=props, 2=transform, 4=quota, 7=create/delete.",
    },

    // --- Survival (Firefight) & AI (4) ---
    HookEntry {
        id: "survival_variant_init",
        module: HookModule::SimulationDll,
        category: HookCategory::SurvivalAi,
        rva: survival_eng::VARIANT_INITIALIZE_DEFAULT,
        symbol: "game_engine_variant_initialize",
        signature: "void (void* out_variant, int32_t engine_type)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Construct valid 0x9d0-byte Survival variant (type=4) or 0xf890 Sandbox variant (type=1).",
        hazards: "Buffer must be sized for the maximum variant (0xf890 B) if reused across engines.",
    },
    HookEntry {
        id: "survival_ai_place_internal",
        module: HookModule::SimulationDll,
        category: HookCategory::SurvivalAi,
        rva: survival_ai::AI_PLACE_INTERNAL,
        symbol: "ai_place_internal",
        signature: "bool (int32_t squad_index, ...)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Observe squad spawning and havok proxies capacity (max 16 proxies at TLS+0x268).",
        hazards: "Stock CU4 blocks mode==3 (Multiplayer) unless AI_PLACE_MODE_GATE_JE (0xfd83d) is patched.",
    },
    HookEntry {
        id: "survival_ai_place_gate_patch",
        module: HookModule::SimulationDll,
        category: HookCategory::SurvivalAi,
        rva: survival_ai::AI_PLACE_MODE_GATE_JE,
        symbol: "ai_place_mode_gate_je",
        signature: "patch 0x74 0x22 -> 0xeb 0x22 inside 0xfd810",
        safety: HookSafety::PatchBytesOnly,
        mjolnir_use_case: "Unlock HaloScript ai_place inside custom Megalo/Forge multiplayer modes.",
        hazards: "Keep dynamic AI bipeds <= 16 unless havok proxies header/limit (0x37555b) is extended.",
    },
    HookEntry {
        id: "survival_ai_perception_update",
        module: HookModule::SimulationDll,
        category: HookCategory::SurvivalAi,
        rva: survival_ai::AI_PERCEPTION_UPDATE,
        symbol: "ai_perception_update",
        signature: "void (void* actor)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Bridge campaign_team <-> multiplayer_team AI hostility matrices in MP bots.",
        hazards: "Reads campaign_team only; UNIT_WRITE_AI_TEAM_PAIR overwrites unit+0x1ba every tick.",
    },

    // --- Saved Film / Theater (3) ---
    HookEntry {
        id: "theater_open_file",
        module: HookModule::SimulationDll,
        category: HookCategory::Theater,
        rva: theater_dll::SAVED_FILM_OPEN_FILE,
        symbol: "saved_film_open_file",
        signature: "bool (const char* stem)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Open .film (0x1f9b8-byte header) for deterministic Theater replay + Host[43].",
        hazards: "Requires game_options+0x1da in {1, 2} and +0x1ebc0 != 0 for playback controls.",
    },
    HookEntry {
        id: "theater_live_recorder",
        module: HookModule::SimulationDll,
        category: HookCategory::Theater,
        rva: theater_dll::SAVED_FILM_LIVE_RECORDER,
        symbol: "saved_film_live_recorder",
        signature: "bool (void)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Trigger or capture automatic %s\\%s_%s.temp match film recording.",
        hazards: "Recording mode (0x1da == 3) locks out playback seek/speed controls.",
    },
    HookEntry {
        id: "theater_host43_opened_for_read",
        module: HookModule::Ue5HostExe,
        category: HookCategory::Theater,
        rva: theater_exe::HOST43_ON_OPENED_FOR_READ,
        symbol: "BlamSavedFilm::OnOpenedForRead",
        signature: "void (void* host43, const void* name_fstring, float duration_secs)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Synchronize UE5 Theater HUD scrub bar with opened .film total duration.",
        hazards: "Enqueues UE5 delegate event type 0; do not mutate FString memory asynchronously.",
    },

    // --- Camera & Observer (3) ---
    HookEntry {
        id: "camera_director_set_mode",
        module: HookModule::SimulationDll,
        category: HookCategory::CameraObserver,
        rva: camera_dll::DIRECTOR_SET_CAMERA_MODE,
        symbol: "c_director::set_camera_mode",
        signature: "void (void* director, int32_t mode, float blend_secs, bool force)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Switch across all 13 CU4 camera classes (Flying=2, Authored=7, SandboxEditor=11).",
        hazards: "Director vtable must permit requested mode or fallback resets to Following/Dead.",
    },
    HookEntry {
        id: "camera_observer_collide",
        module: HookModule::SimulationDll,
        category: HookCategory::CameraObserver,
        rva: camera_dll::OBSERVER_COLLIDE,
        symbol: "observer_collide",
        signature: "void (void* observer_user, ...)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Suppress or customize third-person camera BSP pull-in for machinima/flycam.",
        hazards: "Must still sanitize NaN eye positions before snapshot_camera_hud (0x01abd0).",
    },
    HookEntry {
        id: "camera_host32_read_input",
        module: HookModule::Ue5HostExe,
        category: HookCategory::CameraObserver,
        rva: camera_exe::HOST32_READ_INPUT,
        symbol: "BlamRawInput::ReadInput",
        signature: "void (void* host32, int32_t source, int32_t user, void* block_0x134)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Capture or zero UE5 controller/mouse input cleanly for flycam & Inspector UI lock.",
        hazards: "Only suppress via deadman timeout (e.g. 2.5 s) so paused/closed UI never softlocks input.",
    },

    // --- Console & HaloScript VM (2) ---
    HookEntry {
        id: "hs_shell_execute",
        module: HookModule::SimulationDll,
        category: HookCategory::ConsoleHaloScript,
        rva: hs_runtime::HS_SHELL_EXECUTE,
        symbol: "hs_shell_execute",
        signature: "bool (const char* command)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Evaluate live HaloScript expressions & console commands from MJOLNIRBlamConsole.",
        hazards: "Non-determinize prefix required unless determinism lock is desired in synced MP.",
    },
    HookEntry {
        id: "hs_compile_and_evaluate",
        module: HookModule::SimulationDll,
        category: HookCategory::ConsoleHaloScript,
        rva: hs_runtime::HS_COMPILE_AND_EVALUATE,
        symbol: "hs_compile_and_evaluate",
        signature: "bool (const char* expr, void* out_val, int32_t* out_type)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Capture compiler errors (0x18327f0) and typed return values for REPL tooling.",
        hazards: "Uses fixed global compile/output buffers (0x2c2ef14/0x2c2ef18); single-thread only.",
    },

    // --- World Sync (2) ---
    HookEntry {
        id: "world_snapshot_objects_units",
        module: HookModule::SimulationDll,
        category: HookCategory::WorldSync,
        rva: world_snap::SNAPSHOT_OBJECTS_UNITS,
        symbol: "snapshot_objects_units",
        signature: "void (void* host29_ctx)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Stream live Blam object positions, health, shields, and bone matrices to UE5.",
        hazards: "Writes 13.7 KB inner loop over 2,048 object slots; keep hook overhead minimal.",
    },
    HookEntry {
        id: "world_sync_objects_dispatch",
        module: HookModule::Ue5HostExe,
        category: HookCategory::WorldSync,
        rva: bridge_exe::SYNC_OBJECTS_DISPATCH,
        symbol: "BlamSync::SyncObjectsDispatch",
        signature: "void (void* host29_ctx)",
        safety: HookSafety::ReadOnlyObserve,
        mjolnir_use_case: "Inspect how UE5 maps Blam 20-class object handles to UBlam/AActor instances.",
        hazards: "2048-bit TBlamDatumBitArray tracks live actors on the UE5 game thread.",
    },

    // --- Physics & Havok (2) ---
    HookEntry {
        id: "physics_object_set_velocity",
        module: HookModule::SimulationDll,
        category: HookCategory::Physics,
        rva: phys_havok::OBJECT_SET_VELOCITY,
        symbol: "object_set_velocity",
        signature: "void (uint32_t obj_handle, float fwd, float left, float up)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Apply deterministic impulse/launch velocities (man-cannons, knockback, Forge flinging).",
        hazards: "Inner 0x2e1510 filters |v|^2 < 1e-8 unless explicitly woken.",
    },
    HookEntry {
        id: "physics_vehicle_update",
        module: HookModule::SimulationDll,
        category: HookCategory::Physics,
        rva: phys_objs::VEHICLE_PHYSICS_UPDATE,
        symbol: "vehicle_physics_update",
        signature: "void (uint32_t vehicle_handle, void* motion_state)",
        safety: HookSafety::SimThreadOnly,
        mjolnir_use_case: "Tune or inspect the 15 Reach vehicle physics solvers (Mongoose..Pelican/VTOL).",
        hazards: "Runs per active vehicle tick; non-finite velocities poison Havok broadphase.",
    },
];

/// Returns all hooks matching `category`.
pub fn hooks_by_category(category: HookCategory) -> Vec<&'static HookEntry> {
    MJOLNIR_HOOKS
        .iter()
        .filter(|entry| entry.category == category)
        .collect()
}

/// Returns all hooks targeting `module`.
pub fn hooks_by_module(module: HookModule) -> Vec<&'static HookEntry> {
    MJOLNIR_HOOKS
        .iter()
        .filter(|entry| entry.module == module)
        .collect()
}

/// Looks up a single hook entry by its stable `id`.
pub fn find_hook(id: &str) -> Option<&'static HookEntry> {
    MJOLNIR_HOOKS.iter().find(|entry| entry.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn mjolnir_hooks_catalog_is_unique_complete_and_single_source() {
        assert_eq!(MJOLNIR_HOOKS.len(), 44);

        let mut ids = HashSet::new();
        let mut rva_pairs = HashSet::new();
        let mut cats_seen = HashSet::new();
        let mut modules_seen = HashSet::new();

        for entry in MJOLNIR_HOOKS {
            assert!(ids.insert(entry.id), "duplicate hook id {}", entry.id);
            assert_ne!(entry.rva, 0, "hook {} has zero RVA", entry.id);
            assert!(
                rva_pairs.insert((entry.module, entry.rva)),
                "duplicate (module, rva) for hook {}",
                entry.id
            );
            assert!(!entry.symbol.is_empty());
            assert!(!entry.signature.is_empty());
            assert!(!entry.mjolnir_use_case.is_empty());
            assert!(!entry.hazards.is_empty());
            cats_seen.insert(entry.category);
            modules_seen.insert(entry.module);
        }

        for cat in HookCategory::ALL {
            assert!(cats_seen.contains(&cat), "missing category {cat:?}");
            assert!(!hooks_by_category(cat).is_empty());
            assert_eq!(HookCategory::from_slug(cat.slug()), Some(cat));
        }

        assert!(modules_seen.contains(&HookModule::SimulationDll));
        assert!(modules_seen.contains(&HookModule::Ue5HostExe));
        assert_eq!(
            find_hook("bridge_create_shell").unwrap().rva,
            bridge_dll::CREATE_BLAM_ENGINE_SHELL
        );
        assert_eq!(
            find_hook("camera_host32_read_input").unwrap().rva,
            camera_exe::HOST32_READ_INPUT
        );
    }
}
