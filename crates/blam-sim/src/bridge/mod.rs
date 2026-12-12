//! Clean-room Rust model of Halo: Campaign Evolved (CU4)'s bi-directional
//! Unreal Engine 5 ↔ Blam simulation synchronization bridge.
//!
//! All addresses, vtable slots, and command layouts are traced in
//! `docs/engine_ue5_bridge.md`.

pub mod commands;
pub mod host;
pub mod live_sync;
pub mod rvas;
pub mod shell;

pub use commands::{
    allows_quit_in_stock_cu4, CommandCategory, ConsoleCommand, LifecycleCommand,
    LifecycleCommandSpec, TheaterCommand, UserCommand, LIFECYCLE_COMMANDS,
};
pub use host::{
    HostSlotKind, HostSlotSpec, TagIoSlotSpec, HOST_SLOTS, HOST_SLOT_COUNT, TAG_IO_SLOTS,
    TAG_IO_SLOT_COUNT,
};
pub use shell::{
    BlamEngineStartupOptions, RunMode, ShellSlotSpec, ThreadProfilerSlot, EMBEDDED_QUEUE_SLOTS,
    PRIMARY_SHELL_SLOTS, RUNTIME_INSTANCE_SLOTS, THREAD_PROFILER_SLOTS,
};
