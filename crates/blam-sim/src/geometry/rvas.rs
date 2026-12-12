//! Verified CU4 RVAs for trigger volumes, kill volumes, soft ceilings,
//! devices / `device groups`, and cinematics in
//! `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).

/// `scenario_trigger_volume_test_point(vol_idx, bsp_idx, &pt)`.
pub const SCENARIO_TRIGGER_VOLUME_TEST_POINT: u32 = 0x002e_4600;
/// Computes a trigger volume's world-to-local `4x3` transform (`scale`, `3x3`, `origin`).
pub const TRIGGER_VOLUME_GET_MATRIX: u32 = 0x002e_41c0;
/// Box-type (`volume_type == 0`) branch inside `scenario_trigger_volume_test_point`.
pub const TRIGGER_VOLUME_TEST_BOX_BRANCH: u32 = 0x002e_497b;
/// Sector-type (`volume_type == 1`) 5-plane convex prism loop (`tv + 0x50/+0x54`, stride `0x70` B).
pub const TRIGGER_VOLUME_TEST_SECTOR_PRISMS: u32 = 0x002e_477a;
/// Branchless SIMD 3D AABB containment test for sector trigger volumes.
pub const AABB_CONTAINS_POINT_3D: u32 = 0x0014_f1f0;

/// Scale-guard float constants (`+0.0001` and `-0.0001`) and `1.0f`.
pub const FLOAT_SCALE_EPS_POS: u32 = 0x008f_259c;
pub const FLOAT_SCALE_EPS_NEG: u32 = 0x008f_3018;
pub const FLOAT_ONE: u32 = 0x008f_2a7c;

/// HaloScript evaluators for trigger volumes, kill volumes, and soft ceilings.
pub const HS_KILL_VOLUME_ENABLE: u32 = 0x001b_2440;
pub const HS_KILL_VOLUME_DISABLE: u32 = 0x001b_2540;
pub const HS_VOLUME_TEST_OBJECT: u32 = 0x001b_2820;
pub const HS_VOLUME_TEST_PLAYERS: u32 = 0x001b_2b70;
pub const HS_SOFT_CEILING_ENABLE: u32 = 0x001b_4670;

/// `device groups` `'d@t@'` initializer (`0x14` B × `0x600`, `TLS+0x1a8`).
pub const DEVICE_GROUPS_BIND_TLS: u32 = 0x005b_9890;
pub const DEVICE_GROUPS_INITIALIZE: u32 = 0x005b_9940;
/// Device power, position, and group runtime entry points.
pub const DEVICE_SET_POSITION: u32 = 0x005b_ad40;
pub const DEVICE_GET_POSITION: u32 = 0x005b_ae30;
pub const DEVICE_SET_POWER: u32 = 0x005b_aea0;
pub const DEVICE_GROUP_SET: u32 = 0x005b_afc0;
pub const DEVICE_GROUP_WAKE_DEVICES: u32 = 0x005b_de50;

/// Cinematics and scripted camera TLS initializers and runtime controls.
pub const CINEMATIC_INITIALIZE: u32 = 0x0021_0f90;
pub const CINEMATIC_START: u32 = 0x0021_1830;
pub const CINEMATIC_STOP: u32 = 0x0021_1a50;
pub const HS_CINEMATIC_SHOW_LETTERBOX: u32 = 0x001e_36d0;
pub const DIRECTOR_AND_SCRIPTED_CAMERA_INIT: u32 = 0x0021_7970;
