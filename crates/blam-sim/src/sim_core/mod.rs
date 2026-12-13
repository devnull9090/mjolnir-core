//! Executable clean-room Rust core of `HaloSimulation_tag_release.dll`.
//!
//! Combines the subsystems traced and modeled across `blam-sim` into a runnable,
//! deterministic 60 Hz simulation engine without requiring the proprietary DLL:
//!
//! - [`data_array`]: Generic `'d@t@'` slab allocator (`DataArray<T>`) with
//!   deterministic name-seeded 16-bit generation handles (`DatumHandle`) and
//!   [`crate::world::DataArrayHeader`] snapshot export.
//! - [`host_trait`]: Clean-room Rust [`BlamHost`] trait mirroring the UE5
//!   `IBlamEngineHost` callbacks (`Host[20]` audio, `Host[21]` `0x50`-byte
//!   observer snapshots, `Host[23]` effects & 28-byte incidents, `Host[29]`
//!   object sync), plus [`RecordingHost`] for verification and replay testing.
//! - [`world_sim`]: Tick-driven [`SimulationWorld`] executing physics/gravity,
//!   deterministic LCG combat damage/shields/medals, AI actor placement gates,
//!   Forge editor requests + dirty-bit replication, Saved Film playback gates,
//!   director/camera modes, and deterministic HaloScript thread scheduling.

pub mod data_array;
pub mod host_trait;
pub mod world_sim;

pub use data_array::{DataArray, DatumHandle};
pub use host_trait::{
    BlamHost, EffectSpawnEvent, ObjectSyncRecord, RecordingHost, SoundImpulseEvent,
};
pub use world_sim::{
    DamageOutcome, FilmQueueDispatchOutcome, HsScriptThread, HsThreadState, PlayerActionEffects,
    SimActor, SimEngineCapabilities, SimEngineProfile, SimObject, SimPlayer, SimSquad,
    SimulationWorld, WorldMegaloBridge, INCIDENT_KILL, SIM_TICK_DT, SIM_TICK_RATE_HZ,
};
