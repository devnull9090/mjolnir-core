//! Clean-room Rust model of Halo: Campaign Evolved (CU4)'s bi-directional
//! Unreal Engine 5 ↔ Blam simulation synchronization bridge.
//!
//! All addresses, vtable slots, and command layouts are traced in
//! `docs/engine_ue5_bridge.md`.

pub mod commands;
pub mod host;
pub mod live_sync;
pub mod match_state;
pub mod rvas;
pub mod shell;
pub mod transport;

pub use commands::{
    allows_quit_in_stock_cu4, CommandCategory, ConsoleCommand, LifecycleCommand,
    LifecycleCommandSpec, LoadMapPayload, TheaterCommand, TheaterPayload, UserCommand,
    ViewportResizePayload, CONSOLE_COMMAND_BUFFER_BYTES, LIFECYCLE_COMMANDS,
    LOAD_MAP_PAYLOAD_BYTES, USER_NAME_PAYLOAD_BYTES, USER_SIGNOUT_PAYLOAD_BYTES,
    USER_SIGN_IN_PAYLOAD_BYTES,
};
pub use host::{
    Host35SlotSpec, HostSlotKind, HostSlotSpec, TagIoSlotSpec, UePlayerSettingsBlock, HOST35_SLOTS,
    HOST_SLOTS, HOST_SLOT_COUNT, LOOSE_TAG_IO_SLOTS, LOOSE_TAG_IO_SLOT_COUNT, TAG_IO_SLOTS,
    TAG_IO_SLOT_COUNT, UE_PLAYER_SETTINGS_SIZE,
};
pub use match_state::{
    AiCarnageCounts, DamageSourceStats, Host45SlotSpec, MatchDifficultyName, MatchEndReasonName,
    MatchModeName, MatchNetworkKind, MatchStateSnapshot, PlayerMatchReport, AI_RACE_COUNT,
    AI_RACE_NAMES, AI_RANK_COUNT, AI_RANK_NAMES, DAMAGE_SOURCE_COUNT, DAMAGE_SOURCE_NAMES,
    HOST45_ACTIVE_SLOTS, MATCH_REPORT_PLAYER_COUNT, MATCH_REPORT_PLAYER_STRIDE,
    MATCH_STATE_PAYLOAD_BYTES, MAX_ACTIVE_SKULLS, PLAYER_GENERAL_STAT_COUNT,
    PLAYER_GENERAL_STAT_NAMES,
};
pub use shell::{
    BlamEngineStartupOptions, RunMode, ShellSlotSpec, ThreadProfilerSlot, EMBEDDED_QUEUE_SLOTS,
    PRIMARY_SHELL_SLOTS, RUNTIME_INSTANCE_SLOTS, THREAD_PROFILER_SLOTS,
};
pub use transport::{
    format_halo_id, swap_ipv4_u32, LanTransportShim, OnlineTransportShim, TransportSlotSpec,
    TRANSPORT_SLOTS, TRANSPORT_SLOT_COUNT,
};
