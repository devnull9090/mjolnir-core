//! Clean-room Rust model of Halo: Campaign Evolved's scenario trigger volumes
//! (`0x2e4600`, `0x14f1f0`), kill-volume (`TLS+0x340`) & soft-ceiling
//! (`TLS+0x430`) bitsets, `device groups` (`TLS+0x1a8`, `0x5b9940`), device
//! power/position runtime (`0x5bad40..0x5bafc0`), and cinematics
//! (`TLS+0x80`/`TLS+0xa8`/`TLS+0x348`, `0x210f90`, `0x211830`, `0x211a50`).
//!
//! Every constant, RVA, and state transition matches
//! `docs/engine_collision_devices_cinematics.md` (CU4).

pub mod cinematics;
pub mod collision;
pub mod devices;
pub mod rvas;
pub mod volumes;

pub use cinematics::{
    CinematicState, CINEMATIC_GLOBALS_NONDET_SIZE, CINEMATIC_GLOBALS_NONDET_TLS_OFFSET,
    CINEMATIC_GLOBALS_SIZE, CINEMATIC_GLOBALS_TLS_OFFSET, CINEMATIC_NEW_GLOBALS_SIZE,
    CINEMATIC_NEW_GLOBALS_TLS_OFFSET, SCRIPTED_CAMERA_GLOBALS_SIZE,
    SCRIPTED_CAMERA_GLOBALS_TLS_OFFSET,
};
pub use collision::{Aabb, CollisionTriangle, CollisionWorld, RayHit};
pub use devices::{
    DeviceGroup, DeviceGroupTable, DeviceState, MachineMotionState, DEVICE_GROUP_DATUM_SIZE,
    DEVICE_GROUP_FLAG_CHANGED, DEVICE_GROUP_FLAG_CHANGE_ONLY_ONCE, DEVICE_GROUP_MAX_COUNT,
    DEVICE_GROUP_TLS_OFFSET,
};
pub use volumes::{
    aabb_contains_point, KillVolumeBitset, PhantomLiftShape, PhantomLiftZone, SoftCeilingBarrier,
    SoftCeilingBitset, SoftCeilingKind, TriggerVolume, TriggerVolumePrism, TriggerVolumeShape,
    KILL_VOLUME_DIRTY_MASK, KILL_VOLUME_TLS_OFFSET, SOFT_CEILING_DIRTY_MASK,
    SOFT_CEILING_TLS_OFFSET, TRIGGER_VOLUME_PRISM_STRIDE, TRIGGER_VOLUME_SCALE_EPS_NEG,
    TRIGGER_VOLUME_SCALE_EPS_POS, TRIGGER_VOLUME_TAG_STRIDE,
};
