//! Clean-room Rust model of Halo: Campaign Evolved's Blam simulation DLL
//! (`HaloSimulation_tag_release.dll`).
//!
//! This crate turns the behavior traced in `docs/engine_forge.md` (and future
//! simulation reference chapters) into executable, compiler-checked Rust:
//!
//! - Exact CU4 binary pin and verified RVAs ([`build_pin`], [`sandbox::rvas`]).
//! - MSB-first bitstream encoder/decoder matching the simulation's 64-bit cache
//!   bitstream primitives ([`bitstream`]).
//! - Exact `#[repr(C)]` memory layouts verified with size and `offset_of!`
//!   tests for hooks and live memory readers.
//! - Pure-Rust reimplementations of traced Forge / sandbox algorithms: all 15
//!   editor requests (`0..=14`), the `0x1c`-byte property block and 11-bit
//!   boundary shape quantization, 20-bit unit-vector + 14-bit yaw orientation
//!   compression, 3-axis Euler rotation snapping, physics state resolution,
//!   palette/quota/budget rules, and 31 × 21 map-variant replication dirty
//!   tracking ([`sandbox`]).

pub mod bitstream;
pub mod build_pin;
pub mod sandbox;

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
}

pub type Result<T> = std::result::Result<T, SimError>;
