//! Verified CU4 RVAs for the Camera, Observer, and Director subsystems across
//! `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`]) and
//! `HaloCampaignEvolved.exe` ([`crate::build_pin::CU4_HOST_EXE`]).

/// RVAs in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).
pub mod dll {
    // Initialization & mode dispatch
    /// Allocates `director globals` (`TLS+0x148`), `director scripting` (`TLS+0x420`), `scripted camera globals` (`TLS+0x78`).
    pub const DIRECTOR_INITIALIZE: u32 = 0x217970;
    /// Restores director (`0x217e14`) and camera (`0x217e30`) vtables across users `0..=3`.
    pub const DIRECTOR_RESET_FOR_NEW_MAP: u32 = 0x217b40;
    /// Jump table for director mode reset (`0..=6`; entry `4` is `0`).
    pub const DIRECTOR_RESET_JUMP_TABLE: u32 = 0x217e14;
    /// Jump table for camera mode reset (`0..=12`).
    pub const CAMERA_RESET_JUMP_TABLE: u32 = 0x217e30;
    /// `camera_control(bool)` body: writes `TLS+0x420` and installs `c_scripted_camera` (`mode 6`).
    pub const CAMERA_CONTROL_SET: u32 = 0x218880;
    /// `director_set_mode`: constructs one of the 6 director subclasses into `TLS+0x148 + user*0x1ac`.
    pub const DIRECTOR_SET_MODE: u32 = 0x218a80;
    /// `c_director::set_camera_mode(dir, mode, blend_time, force)`: dispatches all 13 camera modes (`0x21a304`).
    pub const DIRECTOR_SET_CAMERA_MODE: u32 = 0x219b90;
    /// Jump table inside `c_director::set_camera_mode` (`0..=12`).
    pub const SET_CAMERA_MODE_JUMP_TABLE: u32 = 0x21a304;
    /// Allocates `observer globals` (`TLS+0x4e8`, `0x1050` B) and `observer gamestate globals` (`TLS+0x440`, `0xc` B).
    pub const OBSERVER_INITIALIZE: u32 = 0x232f30;
    /// `observer_update_positions`: copies per-user cluster/leaf data into `TLS+0x440`.
    pub const OBSERVER_UPDATE: u32 = 0x233070;
    /// `observer_update(dt)`: steps the 6-group quintic minimum-jerk interpolator and collision pull-in.
    pub const OBSERVER_UPDATE_STEP: u32 = 0x233370;
    /// `observer_collide`: frustum-sphere camera pull-in (`tan(0.5 * fov)`).
    pub const OBSERVER_COLLIDE: u32 = 0x233640;
    /// `observer_get_camera(user)` returning active smoothed camera position/forward.
    pub const OBSERVER_GET_CAMERA: u32 = 0x233b60;
    /// `observer_compute_coefficients`: solves quintic boundary-value coefficients `c5..c0`.
    pub const OBSERVER_COMPUTE_COEFFICIENTS: u32 = 0x234720;
    /// `observer_update_accelerations`: evaluates `P''(T - dt)` into `+0x270`.
    pub const OBSERVER_UPDATE_ACCELERATIONS: u32 = 0x234a80;
    /// `observer_update_velocities`: evaluates `P'(T - dt)` into `+0x23c`.
    pub const OBSERVER_UPDATE_VELOCITIES: u32 = 0x235010;
    /// `observer_evaluate_polynomials`: advances `positions` (`+0x1c8`) by `P(T - dt)` or snaps.
    pub const OBSERVER_EVALUATE_POLYNOMIALS: u32 = 0x2352b0;
    /// `observer_compute_displacements`: computes `target - current` into `+0x3dc` (10 scalars + 3 axis-angle).
    pub const OBSERVER_COMPUTE_DISPLACEMENTS: u32 = 0x235840;
    /// Applies the 3-float axis-angle rotation delta to `forward` + `up` (`0x235578`).
    pub const OBSERVER_APPLY_ROTATION: u32 = 0x235a60;
    /// `.rdata` `i16[6]` storage widths `(3, 3, 2, 1, 1, 6)` = 16 floats for `positions`/`targets`.
    pub const OBSERVER_STORAGE_WIDTHS: u32 = 0x840488;
    /// `.rdata` `i16[6]` polynomial widths `(3, 3, 2, 1, 1, 3)` = 13 floats (`0x34` B) for `v`/`a`/`c5..c0`/`d`.
    pub const OBSERVER_POLY_WIDTHS: u32 = 0x840498;
    /// `snapshot_camera_hud`: pushes camera/HUD state to UE5 `Host[31]`.
    pub const SNAPSHOT_CAMERA_HUD: u32 = 0x01abd0;
    /// Resolves active unit/seat camera block for `Following`, `UnitMarker`, `TrackedTarget`, `UnitTagCamera`.
    pub const UNIT_GET_CAMERA_INFO: u32 = 0x603d10;
    /// Forge editor state getter `[TLS+0x38] + 0x17a4 + player*0x12c`, called by `SandboxEditor` camera (`mode 11`).
    pub const SANDBOX_GET_EDITOR_STATE: u32 = 0x2fe740;

    // Director vtables (modes 0, 1, 2, 3, 5, 6)
    pub const VTABLE_DIRECTOR_GAME: u32 = 0x85e5b8;
    pub const VTABLE_DIRECTOR_SAVED_FILM: u32 = 0x882028;
    pub const VTABLE_DIRECTOR_OBSERVER: u32 = 0x882140;
    pub const VTABLE_DIRECTOR_DEBUG: u32 = 0x8820e0;
    pub const VTABLE_DIRECTOR_EDITOR: u32 = 0x83c630;
    pub const VTABLE_DIRECTOR_PLAYER_ORBIT: u32 = 0x8821b0;

    // Camera vtables (base -1 and modes 0..=12)
    pub const VTABLE_CAMERA_BASE: u32 = 0x83c588;
    pub const VTABLE_CAMERA_FOLLOWING: u32 = 0x882208;
    pub const VTABLE_CAMERA_ORBITING: u32 = 0x882290;
    pub const VTABLE_CAMERA_FLYING: u32 = 0x882318;
    pub const VTABLE_CAMERA_FIRST_PERSON: u32 = 0x8823a0;
    pub const VTABLE_CAMERA_DEAD: u32 = 0x882428;
    pub const VTABLE_CAMERA_STATIC: u32 = 0x8824b0;
    pub const VTABLE_CAMERA_SCRIPTED: u32 = 0x865c48;
    pub const VTABLE_CAMERA_AUTHORED: u32 = 0x882538;
    pub const VTABLE_CAMERA_FOLLOWING_OBJECT: u32 = 0x8825c0;
    pub const VTABLE_CAMERA_UNIT_MARKER: u32 = 0x882648;
    pub const VTABLE_CAMERA_TRACKED_TARGET: u32 = 0x8826d0;
    pub const VTABLE_CAMERA_SANDBOX_EDITOR: u32 = 0x882758;
    pub const VTABLE_CAMERA_UNIT_TAG: u32 = 0x8827e0;

    // Live HaloScript camera evaluators
    pub const HS_EVAL_CAMERA_CONTROL: u32 = 0x1df3f0;
    pub const HS_EVAL_CAMERA_SET: u32 = 0x1df440;
    pub const HS_EVAL_CAMERA_SET_FIRST_PERSON: u32 = 0x1df8e0;
    pub const HS_EVAL_CAMERA_SET_FOV: u32 = 0x1dfba0;
    pub const HS_EVAL_PLAYER_CAMERA_CONTROL: u32 = 0x1e0e30;
    pub const HS_EVAL_CAMERA_SET_MODE: u32 = 0x1f0070;
    pub const HS_EVAL_CAMERA_SET_FLYING_AT_POINT: u32 = 0x1f01e0;
    pub const HS_EVAL_CAMERA_SET_TARGET: u32 = 0x1f0430;
    pub const HS_EVAL_CAMERA_SET_ORBITING_AT_POINT: u32 = 0x1f05a0;
    pub const HS_EVAL_MACHINIMA_CAMERA_TOGGLE: u32 = 0x1f4a00;

    // Backed camera globals
    /// `camera_fov` (`real`) backed storage.
    pub const G_CAMERA_FOV: u32 = 0x9e56a0;
    /// `CameraObserverAllowNonrecorderFirstPerson` (`boolean`) backed storage.
    pub const G_OBSERVER_ALLOW_NONRECORDER_FP: u32 = 0x2c34938;
    /// Editor/flycam speed scale scalar (`f32`) read by `c_editor_director`.
    pub const G_EDITOR_CAMERA_SPEED_SCALE: u32 = 0x9aa9d8;
}

/// RVAs in `HaloCampaignEvolved.exe` (image base `0x1_4000_0000`) for `Host[32]` RawInput.
pub mod exe {
    /// UE5 `Host[32]` (`RawInput`) 6-slot vtable.
    pub const HOST32_RAW_INPUT_VTABLE: u32 = 0x0c14b958;
    /// `Host[32]` slot 1: `ReadInput(source, user, block_0x134)`, hooked by `mjolnir_flycam.c`.
    pub const HOST32_READ_INPUT: u32 = 0x7b29220;
    /// UE5 `Host[22]` (`InputFocus`) 2-slot vtable.
    pub const HOST22_INPUT_FOCUS_VTABLE: u32 = 0x0c14bc30;
}
