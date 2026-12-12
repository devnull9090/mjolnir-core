//! Verified CU4 RVAs for CHUD, `Host[21]` observer/FOV snapshots, incidents /
//! medals (`ingd`/`gmeg`/`igpd`), and player profiles (`Host[30]`/`Host[33]`/`Host[25]`).

/// Simulation DLL RVAs (`HaloSimulation_tag_release.dll`, base `0x1_8000_0000`).
pub mod dll {
    /// CHUD TLS allocator (`chud widgets[0..3]`, global/user/draw blocks).
    pub const CHUD_INITIALIZE: u32 = 0x0046_82b0;
    /// Large CHUD update (`4,077` B).
    pub const CHUD_UPDATE_MAIN: u32 = 0x0046_be00;
    /// Per-user CHUD/control state pass (`4,242` B, `TLS+0x4f8`, `Host[30]`).
    pub const CHUD_USER_CONTROLS_UPDATE: u32 = 0x0046_ec20;
    /// Medal FIFO accessor (`4 × 0x14` B per player).
    pub const CHUD_GET_MEDAL_FIFO: u32 = 0x0046_7630;

    /// `Host[21]` per-local-player observer/FOV snapshot loop inside `0x00ce50`.
    pub const HOST21_OBSERVER_SNAPSHOT_LOOP: u32 = 0x0000_cebc;
    /// Gram-Schmidt 3×3 matrix orthonormalizer (`epsilon = 1e-4` at `0x8f259c`).
    pub const MATRIX3X3_ORTHONORMALIZE: u32 = 0x0025_7250;
    /// `observer_get_default_fov_radians(use_profile: bool)`.
    pub const OBSERVER_GET_DEFAULT_FOV_RADIANS: u32 = 0x0023_3be0;
    /// Base default FOV degrees float constant (`78.0f`).
    pub const DEFAULT_FOV_DEGREES_CONST: u32 = 0x009e_56a0;
    /// Fallback default FOV radians float constant (`1.3613568f`).
    pub const DEFAULT_FOV_RADIANS_CONST: u32 = 0x008f_2ae8;

    /// Incident & medal dispatch (`Host[23]->slot_4` + Blam response loop).
    pub const INCIDENT_NOTIFY_HOST23: u32 = 0x0040_6560;
    pub const INCIDENT_PROCESS_RESPONSES: u32 = 0x0040_66bf;
    pub const INCIDENT_CHECK_MODE_AND_DIFFICULTY: u32 = 0x0040_6b00;
    pub const INCIDENT_GET_AUDIENCE_RESPONSE: u32 = 0x0040_6ee0;
    pub const INCIDENT_DISPATCH_AUDIENCE: u32 = 0x0040_7210;
    /// Medal banner display duration float constant (`5.0f`).
    pub const MEDAL_DURATION_SECS_CONST: u32 = 0x008f_2cd8;

    /// Local player profile array (`4 × 0x16c` B `c_player_profile_interface`).
    pub const PLAYER_PROFILES_ARRAY: u32 = 0x0171_fea0;
    /// Global fallback profile flags/FOV when bit `0x8000` is set.
    pub const PLAYER_PROFILE_GLOBAL_FALLBACK: u32 = 0x0172_0510;
    /// Profile validity check (`c_player_profile_interface::is_valid`).
    pub const PLAYER_PROFILE_IS_VALID: u32 = 0x0045_cd50;
    /// Profile sync pulling bindings (`Host[33]`) and sensitivity (`Host[30]`).
    pub const PLAYER_PROFILE_SYNC: u32 = 0x0045_edf0;
    /// Sensitivity scale float (`0.01f`).
    pub const PROFILE_SENSITIVITY_SCALE_CONST: u32 = 0x008f_2694;
    /// Gamepad action table (`21` bytes: `0x7b0688..0x7b069d`).
    pub const GAMEPAD_ACTION_TABLE: u32 = 0x007b_0688;
    /// Keyboard/mouse action table (`30` bytes: `0x7b0668..0x7b0686`).
    pub const KBM_ACTION_TABLE: u32 = 0x007b_0668;
    /// `HS[1271] player_invert_look_y` (profile bit `0`, `Host[33]->slot_3`).
    pub const HS_PLAYER_INVERT_LOOK_Y: u32 = 0x001e_d0d0;
    /// `HS[1272] player_invert_look_x` (profile bit `18`, `Host[33]->slot_4`).
    pub const HS_PLAYER_INVERT_LOOK_X: u32 = 0x001e_d320;
    /// `preferences.dat` storage path builder & async `Host[25]` submit.
    pub const PREFERENCES_STORAGE_PATH: u32 = 0x001a_87b1;

    /// Backed CHUD debug highlight globals (`0xa342d8..0xa342e8`).
    pub const GLOBAL_CHUD_HIGHLIGHT_ALPHA: u32 = 0x00a3_42d8;
    pub const GLOBAL_CHUD_HIGHLIGHT_OBJECT: u32 = 0x00a3_42e8;
}

/// UE5 host executable RVAs (`HaloCampaignEvolved.exe`, base `0x1_4000_0000`).
pub mod exe {
    /// `Host[21]` locator: `[launcher + 0x50] + 0x1320`.
    pub const HOST_GET_OBSERVER_SNAPSHOT: u32 = 0x07ba_1740;
    /// `Host[30]` locator (`PlayerProfile`): `[launcher + 0xa8]`.
    pub const HOST_GET_PLAYER_PROFILE: u32 = 0x07ba_17c0;
    /// `Host[33]` locator (`Input/Control Settings`): `[launcher + 0xd8] + 0x28`.
    pub const HOST_GET_CONTROL_SETTINGS: u32 = 0x07ba_1810;
}
