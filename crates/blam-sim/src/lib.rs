//! Clean-room Rust model of Halo: Campaign Evolved's Blam simulation DLL
//! (`HaloSimulation_tag_release.dll`) and UE5 host bridge
//! (`HaloCampaignEvolved.exe`).
//!
//! This crate turns the behavior traced in `docs/engine_forge.md`,
//! `docs/engine_multiplayer.md`, `docs/engine_replication.md`,
//! `docs/engine_network_drops.md`, `docs/engine_ue5_bridge.md`,
//! `docs/engine_level_and_tags.md`, `docs/engine_megalo.md`,
//! `docs/engine_world_sync.md`, `docs/engine_survival_and_ai.md`,
//! `docs/engine_theater.md`, `docs/engine_camera_director.md`,
//! `docs/engine_haloscript.md`, `docs/engine_combat_weapons.md`,
//! `docs/engine_physics_vehicles.md`, `docs/engine_audio_effects.md`,
//! `docs/engine_chud_profiles.md`, `docs/engine_animation.md`,
//! `docs/engine_ai_behavior.md`, `docs/engine_collision_devices_cinematics.md`,
//! and `docs/engine_sim_core.md` into executable, compiler-checked Rust:
//!
//! - Exact CU4 binary pins and verified RVAs ([`build_pin`], [`sandbox::rvas`],
//!   [`multiplayer::rvas`], [`replication::rvas`], [`bridge::rvas`],
//!   [`runtime::rvas`], [`megalo::rvas`], [`world::rvas`], [`survival::rvas`],
//!   [`theater::rvas`], [`camera::rvas`], [`haloscript::rvas`],
//!   [`combat::rvas`], [`physics::rvas`], [`audio_fx::rvas`], [`chud::rvas`],
//!   [`animation::rvas`], [`ai::rvas`], [`geometry::rvas`]).
//! - MSB-first bitstream encoder/decoder matching the simulation's 64-bit cache
//!   bitstream primitives ([`bitstream`]).
//! - Exact `#[repr(C)]` memory layouts verified with size and `offset_of!`
//!   tests for hooks and live memory readers.
//! - Pure-Rust reimplementations of traced Forge / sandbox algorithms
//!   ([`sandbox`]).
//! - Multiplayer session state machine (`0..=11`), all 37 session parameters,
//!   9-state life-cycle manager, per-mode player caps, all-Distributed
//!   `simulation-protocol` selection, and 22 game-start errors ([`multiplayer`]).
//! - Complete 48-message wire protocol, channel close & view kill diagnostics,
//!   5-state congestion controller, world inactivity drop evaluator, and all 30
//!   simulation entities + 71 simulation events ([`replication`]).
//! - Complete bi-directional UE5 ↔ Blam bridge ABI: `CreateBlamEngineShell`,
//!   `BlamEngineStartupOptions`, Primary/Embedded/RuntimeInstance vtables,
//!   Categories `0..=4` and all 17 Category-0 lifecycle commands, all 47
//!   `IBlamEngineHost` slots, and 13 IoStore `ITagIoHandler` slots ([`bridge`]).
//! - Tag runtime and level loading: all 137 compiled tag groups, 15 string-id
//!   namespaces, exact 16-segment pre-biased 32-bit pointer compression,
//!   13-state launch state machine, and zone-set switching ([`runtime`]).
//! - Complete 4-engine 114-slot vtable matrix, all 106 Megalo actions
//!   (including traced MCC/HCE extensions `99..=106`), all 17 conditions,
//!   6 trigger execution modes, 7 entry points, and 28-byte UE5 incident
//!   payload ([`megalo`]).
//! - Live world state, `0x70`-byte `d@t@` data-array headers, all 14
//!   `g_object_type_definitions`, all 20 UE5 `Host[38]` type registrations,
//!   and the 19-slot `Host[29]` per-frame object sync protocol ([`world`]).
//! - Survival (Firefight) game engine (`g_game_engines[4]`): all 18 vtable
//!   overrides, `0x19c`-byte Survival globals, dirty-bit `38`/`39` network
//!   replication, 15-bit skull mask, and multiplayer AI gates ([`survival`]).
//! - Saved Film / Theater engine across Blam and UE5 `/Script/BlamSavedFilm`
//!   (`Host[43]`): playback mode gates, `[0.0, 3.0]` speed clamping, keyframe
//!   tick-seek, and console command audit ([`theater`]).
//! - Camera, Observer, and Director hierarchy: all 6 live director subclasses,
//!   all 13 camera subclasses (`0..=12`), 5 TLS blocks, and `Host[32]`
//!   `ReadInput` (`0x134` B) ([`camera`]).
//! - HaloScript VM and Console runtime: 1,695 functions + 1,475 external
//!   globals (`3,170 = 0xc62`), all 69 value types, all 35 special forms,
//!   bit-15 thread pool dispatch, and `"determinize "` shell parsing
//!   ([`haloscript`]).
//! - Combat loop: weapons (`0x330` B), projectiles (`0x24c` B), deterministic
//!   LCG damage roll (`0x5b8cb0`), all 16 `jpt!` flags, and all 24 compiled
//!   Reach equipment / armor-ability flags ([`combat`]).
//! - Vehicles, bipeds, and Havok physics: `s_physics_constants` (`TLS+0x2a8`,
//!   gravity `4.1712594 wu/s²`), all 15 Reach vehicle physics blocks, all 16
//!   motor programs (`0x8e6780`), and all 27 Havok collision groups ([`physics`]).
//! - Wwise audio (`Host[20]` 17-slot inner interface, net sound events
//!   `0x16..=0x18`), `Host[35]` sound environments, `Host[23]` visual effects
//!   (15 slots + `effect` TLS arrays), and `rumble` (`TLS+0x278`) ([`audio_fx`]).
//! - CHUD runtime (`0x4682b0`), settled `0x50`-byte `Host[21]` observer/FOV
//!   snapshot (`0x00cebc..0x00d093`), incident/medal evaluator & 4-slot FIFO
//!   queue, and local player profiles (`Host[30]`/`Host[33]`/`Host[25]`) ([`chud`]).
//! - Animation graph (`jmad`), all 10 compiled compression codecs (`0xc79890`),
//!   exact `i16 / 32767` unit-normalized quaternion decompression (`0x3d74d0`,
//!   `0x3dca50`), IK / root motion enums, and `cached object render states`
//!   (`TLS+0x218`) ([`animation`]).
//! - AI behavior tree (`g_behavior_names[221]` at `0x992bc0`), 256-bit
//!   character behavior mask (`0x16e470`), and all 35 named AI TLS structures from
//!   `ai_initialize` (`0x07e5f0`) ([`ai`]).
//! - Scenario trigger volumes (`0x2e4600`, `0x14f1f0`), kill-volume (`TLS+0x340`)
//!   & soft-ceiling (`TLS+0x430`) bitsets, `device groups` (`TLS+0x1a8`), device
//!   power/position state, and cinematics (`TLS+0x80`/`TLS+0xa8`) ([`geometry`]).
//! - Executable clean-room 60 Hz simulation core (`DataArray<T>`, [`sim_core::BlamHost`]
//!   trait, [`sim_core::RecordingHost`], tick-driven [`sim_core::SimulationWorld`],
//!   cooperative HaloScript VM [`haloscript::HsVm`], and Megalo VM [`megalo::MegaloVm`])
//!   ([`sim_core`]).

pub mod ai;
pub mod animation;
pub mod appearance;
pub mod audio_fx;
pub mod bitstream;
pub mod bridge;
pub mod build_pin;
pub mod camera;
pub mod chud;
pub mod combat;
pub mod geometry;
pub mod haloscript;
pub mod hooks;
pub mod megalo;
pub mod multiplayer;
pub mod physics;
pub mod replication;
pub mod runtime;
pub mod sandbox;
pub mod sim_core;
pub mod survival;
pub mod theater;
pub mod world;

use thiserror::Error;

/// Errors returned by `blam-sim` codecs and validators.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SimError {
    #[error("value {value} does not fit in {bits} bits")]
    ValueTooWide { value: i64, bits: u32 },

    #[error("bitstream truncated at bit {at}: need {need} bits, only {remaining} left")]
    Truncated {
        at: usize,
        need: u32,
        remaining: usize,
    },

    #[error("invalid bit width {bits} (must be 0..=64)")]
    InvalidBitWidth { bits: u32 },

    #[error("unknown editor request type {0} (valid range 0..=14)")]
    UnknownRequestType(u16),

    #[error("rotation snap index {0} out of range (valid range 0..=5)")]
    InvalidSnapIndex(u8),

    #[error("invalid player index {0} (valid range 0..=15 or None)")]
    InvalidPlayerIndex(i32),

    #[error("invalid multiplayer object type {0} (valid range 0..=27)")]
    InvalidObjectType(u8),

    #[error("invalid boundary shape type {0} (valid range 0..=3)")]
    InvalidShapeType(u8),

    #[error("invalid team index {0} (valid range -1..=8)")]
    InvalidTeam(i8),

    #[error("invalid color index {0} (valid range 0..=7)")]
    InvalidColor(i8),

    #[error("invalid map-variant entry index {0} (valid range 0..651)")]
    InvalidEntryIndex(usize),

    #[error("invalid sandbox edit mode {0} (valid range 0..=1)")]
    InvalidEditMode(u8),

    #[error("invalid sandbox respawn time {0} (valid range 0..=60)")]
    InvalidRespawnTime(u16),

    #[error("editor request buffer address must be 2-byte aligned for Request 5")]
    UnalignedRequestBuffer,

    #[error("invalid replication packet field '{field}' value {value}")]
    InvalidPacketField { field: &'static str, value: u64 },
}

pub type Result<T> = std::result::Result<T, SimError>;
