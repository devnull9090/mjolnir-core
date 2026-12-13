//! Clean-room Rust model of Halo: Campaign Evolved's Camera, Observer, and
//! Director system (`TLS+0x148` `director globals`, `TLS+0x4e8` `observer
//! globals`, 6 live director subclasses, 13 camera subclasses `0..=12`,
//! `Host[31]` snapshot, and `Host[32]` `ReadInput`).
//!
//! Every constant and layout matches `docs/engine_camera_director.md` (CU4).

pub mod director;
pub mod observer;
pub mod rvas;

pub use director::{
    director_tls_offsets, observer_user_offsets, raw_input_block_offsets, CameraMode,
    CameraModeSpec, DirectorMode, DirectorModeSpec, CAMERA_MODE_COUNT, CAMERA_MODE_SPECS,
    DIRECTOR_GLOBALS_SIZE, DIRECTOR_MODE_SPECS, DIRECTOR_USER_STRIDE, MAX_LOCAL_USERS,
    OBSERVER_GLOBALS_SIZE, OBSERVER_USER_STRIDE, RAW_INPUT_BLOCK_SIZE,
    SCRIPTED_CAMERA_GLOBALS_SIZE,
};
pub use observer::{
    ObserverCamera, ObserverCollisionResult, ObserverGroup, ObserverPose, QuinticCoeffs,
    OBSERVER_GROUP_COUNT, OBSERVER_POLY_DOF_COUNT, OBSERVER_POLY_VEC_BYTES, OBSERVER_POLY_WIDTHS,
    OBSERVER_STORAGE_WIDTHS,
};
