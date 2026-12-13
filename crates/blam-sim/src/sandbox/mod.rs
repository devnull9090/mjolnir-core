//! Forge (*sandbox*) game engine (`engine_type == 1`) subsystem model.
//!
//! Mirrors the sandbox engine documented in `docs/engine_forge.md`:
//! - [`rvas`]: CU4 RVAs, all 32 differing sandbox vtable slots, and update anchors.
//! - [`properties`]: Complete `0x1c`-byte `ForgeObjectProperties`, 11-bit shape
//!   quantization, all 8 flag bits, all 28 multiplayer object types, and 5
//!   teleporter passability flags.
//! - [`orientation`]: World-point quantization, 20-bit cube-map unit-vector +
//!   14-bit yaw orientation compression, and 3-axis Euler rotation snapping.
//! - [`request`]: Exact `0x40`-byte `EditorRequestRaw` (including Request 5's
//!   `+0x08` properties offset), all 15 typed `EditorRequest` variants (`0..=14`),
//!   wire bitstream codec, and local queue kind `0xb` framing.
//! - [`physics`]: Live physics states (`0..=3`), object flag transitions,
//!   release behavior, grab distance bounds, and the 32-slot settling tracker.
//! - [`quota`]: `MapVariantEntry`, `QuotaEntry`, `PlayerEditorState`,
//!   `SandboxVariantTail`, and pure-Rust budget/quota/parent-transform logic.
//! - [`replication`]: 31 × 21 map-variant entity dirty tracking and the
//!   `0x2b4`-byte sandbox globals replication entity (`bits 44..=47`).

pub mod orientation;
pub mod physics;
pub mod properties;
pub mod quota;
pub mod replication;
pub mod request;
pub mod rvas;
pub mod traits;

pub use orientation::{Basis3, RotationAxesMode, RotationSnap, Vec3, WorldBounds};
pub use physics::{LivePhysicsState, SettlingList};
pub use properties::{
    BoundaryShape, ForgeObjectFlags, ForgeObjectProperties, MultiplayerObjectType, ObjectColor,
    PhysicsMode, Symmetry, Team, TeleporterPassability, TypeExtras,
};
pub use quota::{
    MapVariantEntry, MapVariantState, PaletteEntryDef, PlayerEditorState, QuotaEntry,
    SandboxEditMode, SandboxVariantFlags, SandboxVariantTail,
};
pub use replication::{
    EntryDirtyMask, MapVariantReplicationTracker, ReplicatedObjectRef, SandboxGlobalsDirtyBit,
    SandboxGlobalsState,
};
pub use request::{ClientRouting, EditorRequest, EditorRequestRaw, ObjectTagCodec, RawObjectTagCodec};
pub use traits::{
    AppearanceTraits, EditorTraits, MovementTraits, SensorTraits, VitalityTraits, WeaponTraits,
};

/// Game engine index for Forge (sandbox) inside the engine table (`0xbd5210`).
pub const ENGINE_INDEX_SANDBOX: u32 = 1;
/// Game engine index for Megalo (parent class of sandbox).
pub const ENGINE_INDEX_MEGALO: u32 = 2;
/// Network simulation event ID for client→host `player_editor_request`.
pub const NET_EVENT_EDITOR_REQUEST: u32 = 0x3e;
/// Local simulation event-queue kind for editor requests (`0x4074c0` / `0x4cd900`).
pub const LOCAL_EVENT_QUEUE_KIND: u32 = 0x0b;
/// Maximum number of players tracked by sandbox editor state and globals.
pub const MAX_PLAYERS: usize = 16;
/// Maximum number of entries in an in-memory map variant (`0x28b`).
pub const MAX_MAP_VARIANT_ENTRIES: usize = 651;
/// Maximum number of palette quota slots across all scenario palettes.
pub const MAX_PALETTE_QUOTAS: usize = 256;
/// Maximum number of scenario palettes (4-bit palette index in Request 0).
pub const MAX_SCENARIO_PALETTES: usize = 16;
/// Maximum number of object variants per palette entry (5-bit index in Request 0).
pub const MAX_VARIANTS_PER_ENTRY: usize = 32;
/// Maximum number of post-release Normal-physics settling objects (`G + 0x2c64`).
pub const MAX_SETTLING_OBJECTS: usize = 32;
