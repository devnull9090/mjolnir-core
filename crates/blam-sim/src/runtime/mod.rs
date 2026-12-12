//! Clean-room Rust model of Halo: Campaign Evolved (CU4)'s tag runtime,
//! pre-biased 16-segment 32-bit pointer compression, 137 registered tag
//! groups, 15 string-id namespaces, 13-state launch state machine, and
//! zone-set / checkpoint runtime.
//!
//! All addresses and behaviour are traced in `docs/engine_level_and_tags.md`.

pub mod level;
pub mod rvas;
pub mod tags;

pub use level::{
    validate_zone_set_switch, LaunchState, LaunchStateSpec, ZoneSetSwitchError,
    LAUNCH_STATE_SPECS,
};
pub use tags::{
    SegmentError, SegmentTable, StringIdNamespace, TagGroupSpec, TagHandle, TagInstanceFlags,
    STRING_ID_NAMESPACES, TAG_GROUPS, TAG_GROUP_COUNT, TAG_SEGMENT_COUNT,
};
