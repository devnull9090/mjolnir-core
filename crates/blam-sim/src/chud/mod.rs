//! Clean-room Rust model of Halo: Campaign Evolved's CHUD runtime (`0x4682b0`),
//! settled `0x50`-byte `Host[21]` observer/FOV snapshot (`0x00cebc..0x00d093`),
//! incident & medal evaluator (`0x406560..0x406fe0`, `ingd`/`gmeg`/`igpd`),
//! and local player profiles / controls (`0x171fea0`, `Host[30]`/`Host[33]`/`Host[25]`).
//!
//! Every constant, RVA, and algorithm matches `docs/engine_chud_profiles.md` (CU4).

pub mod hud;
pub mod incidents;
pub mod profiles;
pub mod rvas;

pub use hud::{
    map_perspective_mode, orthonormalize_basis, resolve_default_fov_radians, ChudTlsSpec,
    ObserverHostSnapshot, CHUD_TLS_SPECS, CHUD_WIDGETS_MAX_COUNT, CHUD_WIDGET_ENTRY_SIZE,
    DEFAULT_FOV_DEGREES, DEFAULT_FOV_RADIANS, MAX_VALID_FOV_RADIANS, MIN_VALID_FOV_RADIANS,
    OBSERVER_HOST_SNAPSHOT_SIZE, ORTHONORMALIZE_EPSILON,
};
pub use incidents::{
    resolve_audience_role, IncidentAudienceRole, IncidentGlobalProperties, IncidentModeFlags,
    MedalBannerEntry, MedalBannerQueue, MedalClass, GMEG_MEDAL_COUNT, INGD_INCIDENT_COUNT,
    INGD_MP_MEDAL_COUNT, MEDAL_BANNER_DURATION_SECS, MEDAL_BANNER_ENTRY_SIZE,
    MEDAL_BANNER_FIFO_CAPACITY, MEDAL_CLASS_COUNT,
};
pub use profiles::{
    PlayerProfileConfig, GAMEPAD_BINDING_COUNT, KBM_BINDING_COUNT, MAX_LOCAL_PROFILES,
    PLAYER_PROFILE_STRIDE, PROFILE_DISABLE_IMPULSE_TRIGGERS_OFFSET,
    PROFILE_DISABLE_VIBRATION_OFFSET, PROFILE_FLAG_GLOBAL_FALLBACK, PROFILE_FLAG_INVERT_LOOK_X,
    PROFILE_FLAG_INVERT_LOOK_Y, PROFILE_FOV_OFFSET, PROFILE_SENSITIVITY_SCALE,
    PROFILE_SWAP_TRIGGERS_OFFSET,
};
