//! Verified CU4 RVAs for the UE5 ↔ Blam synchronization bridge across both
//! `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`]) and
//! `HaloCampaignEvolved.exe` ([`crate::build_pin::CU4_HOST_EXE`]).

/// RVAs in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).
pub mod dll {
    /// Single exported factory: `bool CreateBlamEngineShell(IBlamEngineHost*, IBlamEngineShell**)`.
    pub const CREATE_BLAM_ENGINE_SHELL: u32 = 0x006980;
    /// Global shell singleton pointer (`0x5a0` B object; host context at `+0x10`, embedded queue at `+0x140`).
    pub const G_BLAM_ENGINE_SHELL: u32 = 0x2c40028;
    /// Shell object allocation size in bytes (32-byte aligned).
    pub const SHELL_OBJECT_SIZE: usize = 0x5a0;
    /// Shell object alignment in bytes.
    pub const SHELL_OBJECT_ALIGN: usize = 0x20;
    /// Offset of `IBlamEngineHost*` inside the shell object.
    pub const SHELL_HOST_OFFSET: usize = 0x10;
    /// Offset of the embedded command queue interface inside the shell object.
    pub const SHELL_EMBEDDED_QUEUE_OFFSET: usize = 0x140;

    /// Primary shell interface vtable (9 slots, `0..=8`).
    pub const PRIMARY_SHELL_VTABLE: u32 = 0x7b0560;
    /// Embedded command queue vtable (9 slots, `0..=8`).
    pub const EMBEDDED_QUEUE_VTABLE: u32 = 0x7b0610;
    /// `RuntimeInstance` (`0x488` B) outer vtable (9 slots).
    pub const RUNTIME_INSTANCE_VTABLE: u32 = 0x7b0518;
    /// `RuntimeInstance` embedded `ITagDatabase` (`+0x10`) vtable (24 slots).
    pub const TAG_DATABASE_VTABLE: u32 = 0x7b6940;
    /// Global mirror pointer to `ITagDatabase` (`RuntimeInstance + 0x10`).
    pub const G_TAG_DATABASE: u32 = 0xd72d68;
    /// Live tag field reflection vtable (72 slots).
    pub const TAG_FIELD_REFLECTION_VTABLE: u32 = 0x7b18f0;
    /// Live tag block/struct reflection vtable (58 slots).
    pub const TAG_BLOCK_REFLECTION_VTABLE: u32 = 0x7b1b38;
    /// `RuntimeInstance` allocation size in bytes.
    pub const RUNTIME_INSTANCE_SIZE: usize = 0x488;

    /// Primary[0]: shutdown and free global shell.
    pub const SHELL_SHUTDOWN: u32 = 0x007230;
    /// Primary[1]: initialize root path (`+0x28..+0x127`) and build version.
    pub const SHELL_INITIALIZE_ROOT: u32 = 0x007280;
    /// Primary[2]: initialize tag/string systems, build `RuntimeInstance`, spawn 60 Hz worker.
    pub const SHELL_STARTUP: u32 = 0x007360;
    /// Primary[3]: stop worker thread and free `RuntimeInstance`.
    pub const SHELL_STOP_WORKER: u32 = 0x0089f0;
    /// Primary[4]: return `this + 0x140` (embedded command queue).
    pub const SHELL_GET_COMMAND_QUEUE: u32 = 0x006940;
    /// Primary[5]: enumerate all `0xc62` (3,170) HaloScript console commands for UE5 `IConsoleManager`.
    pub const SHELL_GET_CONSOLE_COMMAND_LIST: u32 = 0x008b00;
    /// Primary[6]: return empty `shared_ptr<vector>` (control block vtable `0x7b04d8`).
    pub const SHELL_CREATE_AUX_LIST: u32 = 0x009a00;
    /// Primary[7]: compiled-out 4-callback registrar (destroys 4 `std::function` values).
    pub const SHELL_REGISTER_DEBUG_CALLBACKS: u32 = 0x009a70;
    /// Shared CFG no-op (`ret`).
    pub const SHELL_NOOP: u32 = 0x006130;

    /// Dedicated 60 Hz simulation worker thread entry (4 MiB stack).
    pub const WORKER_THREAD_MAIN: u32 = 0x009e60;
    /// Byte flag set to `1` once `WORKER_THREAD_MAIN` completes boot.
    pub const G_WORKER_READY: u32 = 0xd72c1e;
    /// Global simulation run mode (`0` standalone, `1` other, `2` UE5 host).
    pub const G_RUN_MODE: u32 = 0x97c144;
    /// Main simulation tick loop (`0x1357023 != 0` terminates).
    pub const SIMULATION_MAIN_LOOP: u32 = 0x1af6e0;
    /// Byte flag that exits `SIMULATION_MAIN_LOOP` when non-zero.
    pub const G_SIMULATION_SHOULD_EXIT: u32 = 0x1357023;
    /// Shutdown sequence executed after `SIMULATION_MAIN_LOOP` returns.
    pub const SIMULATION_SHUTDOWN: u32 = 0x0061f0;

    /// Embedded[0]: per-tick lock-free SLIST command queue drain.
    pub const QUEUE_DRAIN: u32 = 0x00e670;
    /// Embedded[1]: enqueue Category 0 (lifecycle/session/map/pause/checkpoint).
    pub const QUEUE_PUSH_CAT0_LIFECYCLE: u32 = 0x00e140;
    /// Embedded[2]: enqueue Category 1 (user identity/sign-in).
    pub const QUEUE_PUSH_CAT1_USER: u32 = 0x00e2a0;
    /// Embedded[4]: enqueue Category 3 (profile/console/viewport/atomic).
    pub const QUEUE_PUSH_CAT3_CONSOLE: u32 = 0x00e510;
    /// Embedded[5]: enqueue Category 4 (Saved Film / Theater).
    pub const QUEUE_PUSH_CAT4_THEATER: u32 = 0x00e5f0;
    /// Category 0 jump table (`0x00..=0x10`, 17 entries).
    pub const CAT0_JUMP_TABLE: u32 = 0x00f460;
    /// Mode check `jne` inside Category `0/7` quit handler (`0xeeef`), patched for MP quit.
    pub const CAT0_QUIT_MODE_CHECK_JNE: u32 = 0x00ef18;
    /// Category `0/0xb` LoadMap payload handler.
    pub const CAT0_LOAD_MAP_HANDLER: u32 = 0x00f650;
    /// HaloScript / console command evaluator called by Category `3/1` and `3/2`.
    pub const HS_SHELL_EXECUTE: u32 = 0x1f8710;

    /// `get_active_host_for_sync()`: checks `Host[16]` (`IsSyncActive`), 75 call sites.
    pub const GET_ACTIVE_HOST_FOR_SYNC: u32 = 0x00cdc0;
    /// `get_host_context()`: unconditionally returns `[0x2c40028] + 0x10`.
    pub const GET_HOST_CONTEXT: u32 = 0x00ce40;
    /// Per-frame UE5 snapshot publish orchestrator.
    pub const PUBLISH_FRAME_SNAPSHOT: u32 = 0x1af290;
    /// Core double-buffered state writer (`Host[29]`/`Host[31]`/`Host[21]`/`Host[32]`).
    pub const WRITE_FRAME_SNAPSHOT: u32 = 0x00ce50;
    /// Input reader invoked from `WRITE_FRAME_SNAPSHOT`.
    pub const SNAPSHOT_READ_INPUT: u32 = 0x01a870;
    /// Render/globals snapshot writer.
    pub const SNAPSHOT_WRITE_GLOBALS: u32 = 0x011950;
    /// Objects and units snapshot writer (13.7 KB).
    pub const SNAPSHOT_WRITE_OBJECTS: u32 = 0x011d20;
    /// Weapons and FX state snapshot writer.
    pub const SNAPSHOT_WRITE_WEAPONS_FX: u32 = 0x01bf50;
    /// Camera and HUD snapshot writer (`Host[31]`).
    pub const SNAPSHOT_WRITE_CAMERA_HUD: u32 = 0x01abd0;
    /// World/BSP/lighting batch snapshot writers (`Host[26]`).
    pub const SNAPSHOT_WRITE_WORLD_BATCH: u32 = 0x019f90;
    pub const SNAPSHOT_WRITE_LIGHTING_BATCH: u32 = 0x01a2e0;
    /// Match / in-game state snapshot writer (`Host[45]`, 3.1 KB).
    pub const SNAPSHOT_WRITE_MATCH_STATE: u32 = 0x010420;
    /// Thread profiler / Unreal Insights thread namer (`Host[46]`).
    pub const REGISTER_THREAD_PROFILER_NAME: u32 = 0x0110a0;
    /// 12-entry Blam worker thread name table (`MAIN`, `ASYNC_0..2`, ..., `job0..3`).
    pub const THREAD_PROFILER_NAME_TABLE: u32 = 0x7b17a0;

    /// Startup registration helpers pushing tag groups, object types, and string-id namespaces to UE5.
    pub const REGISTER_TAG_GROUPS_TO_HOST: u32 = 0x03b740;
    pub const REGISTER_OBJECT_TYPES_TO_HOST: u32 = 0x03b820;
    pub const REGISTER_STRING_ID_NAMESPACES_TO_HOST: u32 = 0x03bac0;
    /// Total HaloScript / console commands exported by `SHELL_GET_CONSOLE_COMMAND_LIST`.
    pub const CONSOLE_COMMAND_TABLE: u32 = 0x7ee540;
    pub const CONSOLE_COMMAND_COUNT: usize = 0xc62;
}

/// RVAs in `HaloCampaignEvolved.exe` (image base `0x1_4000_0000`).
pub mod exe {
    /// `FBlamEngineLauncher::Initialize`: constructs `IBlamEngineHost`, loads DLL, creates shell and 23 sub-interfaces.
    pub const LAUNCHER_INITIALIZE: u32 = 0x7b20bf6;
    /// Constructs PlayFab / online session and peer address sub-interfaces (`+0x180`, `+0x190`).
    pub const LAUNCHER_INIT_ONLINE: u32 = 0x7b21cf0;
    /// Post-init startup: calls `Primary[2]`, `Primary[5]` (`IConsoleManager`), and `Primary[7]`.
    pub const LAUNCHER_POST_STARTUP: u32 = 0x7b23810;
    /// Clean shutdown request: transitions `+0x1a8` `0 -> 1`, sets stop flag, posts command `0/7`.
    pub const LAUNCHER_REQUEST_STOP: u32 = 0x7b24160;
    /// Clean shutdown wait loop: spins until `[launcher + 0x1a8] == 2`.
    pub const LAUNCHER_WAIT_FOR_STOP: u32 = 0x7b1d8e0;
    /// Constructs `IBlamEngineHost` (`exe+0x0c1657b0`) holding `FBlamEngineLauncher*` at `+0x40`.
    pub const BLAM_ENGINE_HOST_CTOR: u32 = 0x7b316b0;
    /// `IBlamEngineHost` vtable (47 slots, `0..=46`, offsets `+0x000..+0x170`).
    pub const BLAM_ENGINE_HOST_VTABLE: u32 = 0x0c1657b0;
    /// `ITagIoHandler` (IoStore) vtable (13 slots, `0..=12`, ctor `0x7ba54c0`).
    pub const TAG_IO_HANDLER_IOSTORE_VTABLE: u32 = 0x0c163720;
    /// `ITagIoHandler` (loose files) vtable (14 slots, ctor `0x7ba5580`).
    pub const TAG_IO_HANDLER_LOOSE_VTABLE: u32 = 0x0c162248;
    /// Global flag byte whose bit 0 populates `BlamEngineStartupOptions.flags` bit 1.
    pub const G_STARTUP_FLAG_SOURCE: u32 = 0x0d4b530c;
    /// `GetBlamSubsys` helper invoked by game-thread delegate notifications (`Host[7..=15]`).
    pub const GET_BLAM_SUBSYS: u32 = 0x7b30430;
    /// Map GUID registry singleton getter used by `Host[40]` (`+0x140`).
    pub const GET_MAP_GUID_REGISTRY: u32 = 0x7b7dfc0;
}
