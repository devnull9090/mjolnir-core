//! Complete CU4 Director (`0..=6`), Camera (`0..=12`), Observer (`TLS+0x4e8`),
//! and `Host[32]` `ReadInput` (`0x134` B) models.

use super::rvas::dll as rva;

/// Maximum local output users / viewports supported by `director globals` and `observer globals`.
pub const MAX_LOCAL_USERS: usize = 4;

/// Total byte size of `director globals` (`TLS+0x148`: `4 * 0x1ac` + `0x40` cached-mode tail).
pub const DIRECTOR_GLOBALS_SIZE: usize = 0x6f0;

/// Byte stride of one per-user `c_director` slot inside `director globals` (`TLS+0x148`).
pub const DIRECTOR_USER_STRIDE: usize = 0x1ac;

/// Total byte size of `scripted camera globals` (`TLS+0x78`).
pub const SCRIPTED_CAMERA_GLOBALS_SIZE: usize = 0x108;

/// Total byte size of `observer globals` (`TLS+0x4e8`: `4 * 0x410` + `0x10` header/tail).
pub const OBSERVER_GLOBALS_SIZE: usize = 0x1050;

/// Byte stride of one per-user observer record inside `observer globals` (`TLS+0x4e8`).
pub const OBSERVER_USER_STRIDE: usize = 0x410;

/// Byte size of the raw input struct filled by UE5 `Host[32]::ReadInput` (`exe+0x7b29220`).
pub const RAW_INPUT_BLOCK_SIZE: usize = 0x134;

/// Total camera subclasses (`0..=12`) dispatched by `c_director::set_camera_mode` (`0x219b90`).
pub const CAMERA_MODE_COUNT: usize = 13;

/// TLS offsets for all five camera/director/observer blocks on the simulation worker thread.
pub mod director_tls_offsets {
    pub const SCRIPTED_CAMERA_GLOBALS: usize = 0x078;
    pub const PLAYER_CONTROL_CAMERA_FLAGS: usize = 0x0b8;
    pub const DIRECTOR_GLOBALS: usize = 0x148;
    pub const DIRECTOR_SCRIPTING_FLAG: usize = 0x420;
    pub const OBSERVER_GAMESTATE_GLOBALS: usize = 0x440;
    pub const OBSERVER_GLOBALS: usize = 0x4e8;

    /// Offset of cached per-user `{ director_mode, camera_state, camera_mode }` table inside `director globals`.
    pub const DIRECTOR_CACHED_MODES_OFFSET: usize = 0x6b0;
    /// Offset of embedded `c_camera` inside each `0x1ac`-byte `c_director`.
    pub const DIRECTOR_EMBEDDED_CAMERA_OFFSET: usize = 0x008;
    /// Offset of `output_user_index` (`i32`) inside each `0x1ac`-byte `c_director`.
    pub const DIRECTOR_OUTPUT_USER_OFFSET: usize = 0x180;
}

/// Verified offsets inside each `0x410`-byte per-user record in `observer globals` (`TLS+0x4e8`).
pub mod observer_user_offsets {
    /// Smoothed camera world position `[f32; 3]` copied by `c_static_camera` (`0x219f85`).
    pub const POSITION: usize = 0x154;
    /// Smoothed camera forward vector `[f32; 3]` (`0x219f9f`).
    pub const FORWARD: usize = 0x17c;
    /// Smoothed vertical field of view (`f32`, `0x219fb9`).
    pub const FOV: usize = 0x194;
}

/// Verified offsets inside UE5 `Host[32]::ReadInput`'s `0x134`-byte block (`native/flycam/mjolnir_flycam.c`).
pub mod raw_input_block_offsets {
    /// Active input device identifier (`u32`, preserved when FlyCam blanks input).
    pub const DEVICE_ID: usize = 0x000;
    /// First byte cleared when FlyCam locks player movement (`0x004..0x134`).
    pub const CLEAR_START: usize = 0x004;
    /// Mouse look deltas.
    pub const MOUSE_LOOK: usize = 0x104;
    /// Mouse button state.
    pub const MOUSE_BUTTONS: usize = 0x11c;
}

/// All 6 live Director modes (`0..=6`; slot `4` is unused in CU4 `0x217e14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DirectorMode {
    Game = 0,
    SavedFilm = 1,
    Observer = 2,
    Debug = 3,
    Editor = 5,
    PlayerOrbit = 6,
}

impl DirectorMode {
    /// Converts a raw director mode integer (`0..=6`) into a live [`DirectorMode`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Game),
            1 => Some(Self::SavedFilm),
            2 => Some(Self::Observer),
            3 => Some(Self::Debug),
            5 => Some(Self::Editor),
            6 => Some(Self::PlayerOrbit),
            _ => None,
        }
    }
}

/// Descriptor for one concrete `c_director` subclass in CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectorModeSpec {
    pub mode: DirectorMode,
    pub vtable_rva: u32,
    pub slot_count: usize,
    pub update_rva: u32,
    pub name: &'static str,
}

/// All 6 live `c_director` subclasses traced from `0x217b40` and `0x218a80`.
pub const DIRECTOR_MODE_SPECS: [DirectorModeSpec; 6] = [
    DirectorModeSpec { mode: DirectorMode::Game, vtable_rva: rva::VTABLE_DIRECTOR_GAME, slot_count: 11, update_rva: 0x30f180, name: "c_game_director" },
    DirectorModeSpec { mode: DirectorMode::SavedFilm, vtable_rva: rva::VTABLE_DIRECTOR_SAVED_FILM, slot_count: 12, update_rva: 0x38ded0, name: "c_saved_film_director" },
    DirectorModeSpec { mode: DirectorMode::Observer, vtable_rva: rva::VTABLE_DIRECTOR_OBSERVER, slot_count: 12, update_rva: 0x3a0cd0, name: "c_observer_director" },
    DirectorModeSpec { mode: DirectorMode::Debug, vtable_rva: rva::VTABLE_DIRECTOR_DEBUG, slot_count: 11, update_rva: 0x3a0620, name: "c_debug_director" },
    DirectorModeSpec { mode: DirectorMode::Editor, vtable_rva: rva::VTABLE_DIRECTOR_EDITOR, slot_count: 11, update_rva: 0x21bfc0, name: "c_editor_director" },
    DirectorModeSpec { mode: DirectorMode::PlayerOrbit, vtable_rva: rva::VTABLE_DIRECTOR_PLAYER_ORBIT, slot_count: 11, update_rva: 0x3a2770, name: "c_player_orbit_director" },
];

/// All 13 concrete `c_camera` subclasses (`0..=12`) dispatched by `0x219b90`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CameraMode {
    Following = 0,
    Orbiting = 1,
    Flying = 2,
    FirstPerson = 3,
    Dead = 4,
    Static = 5,
    Scripted = 6,
    Authored = 7,
    FollowingObject = 8,
    UnitMarker = 9,
    TrackedTarget = 10,
    SandboxEditor = 11,
    UnitTagCamera = 12,
}

impl CameraMode {
    /// Converts a raw camera mode integer (`0..=12`) into a [`CameraMode`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Following),
            1 => Some(Self::Orbiting),
            2 => Some(Self::Flying),
            3 => Some(Self::FirstPerson),
            4 => Some(Self::Dead),
            5 => Some(Self::Static),
            6 => Some(Self::Scripted),
            7 => Some(Self::Authored),
            8 => Some(Self::FollowingObject),
            9 => Some(Self::UnitMarker),
            10 => Some(Self::TrackedTarget),
            11 => Some(Self::SandboxEditor),
            12 => Some(Self::UnitTagCamera),
            _ => None,
        }
    }

    /// Returns the CU4 [`CameraModeSpec`] for this camera mode.
    pub const fn spec(self) -> &'static CameraModeSpec {
        &CAMERA_MODE_SPECS[self as usize]
    }
}

/// Descriptor for one concrete 17-slot `c_camera` subclass in CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraModeSpec {
    pub mode: CameraMode,
    pub vtable_rva: u32,
    pub update_rva: u32,
    pub name: &'static str,
}

/// All 13 concrete `c_camera` subclasses (`0..=12`) traced from `0x21a304`.
pub const CAMERA_MODE_SPECS: [CameraModeSpec; CAMERA_MODE_COUNT] = [
    CameraModeSpec { mode: CameraMode::Following, vtable_rva: rva::VTABLE_CAMERA_FOLLOWING, update_rva: 0x3a2ba0, name: "c_following_camera" },
    CameraModeSpec { mode: CameraMode::Orbiting, vtable_rva: rva::VTABLE_CAMERA_ORBITING, update_rva: 0x3a5470, name: "c_orbiting_camera" },
    CameraModeSpec { mode: CameraMode::Flying, vtable_rva: rva::VTABLE_CAMERA_FLYING, update_rva: 0x3a5db0, name: "c_flying_camera" },
    CameraModeSpec { mode: CameraMode::FirstPerson, vtable_rva: rva::VTABLE_CAMERA_FIRST_PERSON, update_rva: 0x3a6f70, name: "c_first_person_camera" },
    CameraModeSpec { mode: CameraMode::Dead, vtable_rva: rva::VTABLE_CAMERA_DEAD, update_rva: 0x3a7f10, name: "c_dead_camera" },
    CameraModeSpec { mode: CameraMode::Static, vtable_rva: rva::VTABLE_CAMERA_STATIC, update_rva: 0x3a84e0, name: "c_static_camera" },
    CameraModeSpec { mode: CameraMode::Scripted, vtable_rva: rva::VTABLE_CAMERA_SCRIPTED, update_rva: 0x359240, name: "c_scripted_camera" },
    CameraModeSpec { mode: CameraMode::Authored, vtable_rva: rva::VTABLE_CAMERA_AUTHORED, update_rva: 0x3a8650, name: "c_authored_camera" },
    CameraModeSpec { mode: CameraMode::FollowingObject, vtable_rva: rva::VTABLE_CAMERA_FOLLOWING_OBJECT, update_rva: 0x3a8920, name: "c_following_object_camera" },
    CameraModeSpec { mode: CameraMode::UnitMarker, vtable_rva: rva::VTABLE_CAMERA_UNIT_MARKER, update_rva: 0x3a9f60, name: "c_unit_marker_camera" },
    CameraModeSpec { mode: CameraMode::TrackedTarget, vtable_rva: rva::VTABLE_CAMERA_TRACKED_TARGET, update_rva: 0x3aa3e0, name: "c_tracked_target_camera" },
    CameraModeSpec { mode: CameraMode::SandboxEditor, vtable_rva: rva::VTABLE_CAMERA_SANDBOX_EDITOR, update_rva: 0x3aa910, name: "c_sandbox_editor_camera" },
    CameraModeSpec { mode: CameraMode::UnitTagCamera, vtable_rva: rva::VTABLE_CAMERA_UNIT_TAG, update_rva: 0x3ab320, name: "c_unit_tag_camera" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn director_and_observer_sizes_agree() {
        assert_eq!(MAX_LOCAL_USERS * DIRECTOR_USER_STRIDE, director_tls_offsets::DIRECTOR_CACHED_MODES_OFFSET);
        const {
            assert!(
                director_tls_offsets::DIRECTOR_CACHED_MODES_OFFSET + MAX_LOCAL_USERS * 12
                    <= DIRECTOR_GLOBALS_SIZE
            );
            assert!(MAX_LOCAL_USERS * OBSERVER_USER_STRIDE <= OBSERVER_GLOBALS_SIZE);
        }
        assert_eq!(DirectorMode::from_u8(4), None);
        assert_eq!(DirectorMode::from_u8(1), Some(DirectorMode::SavedFilm));
    }

    #[test]
    fn all_13_camera_modes_contiguous_and_spaced() {
        assert_eq!(CAMERA_MODE_SPECS.len(), 13);
        for (i, spec) in CAMERA_MODE_SPECS.iter().enumerate() {
            assert_eq!(spec.mode as usize, i);
            assert_eq!(CameraMode::from_u8(i as u8), Some(spec.mode));
            assert_eq!(spec.mode.spec().vtable_rva, spec.vtable_rva);
        }
        assert_eq!(CameraMode::from_u8(13), None);
        // Modes 0..=5 and 7..=12 are packed 17*8 = 0x88 bytes apart in .rdata
        assert_eq!(
            CAMERA_MODE_SPECS[1].vtable_rva - CAMERA_MODE_SPECS[0].vtable_rva,
            17 * 8
        );
        assert_eq!(
            CAMERA_MODE_SPECS[12].vtable_rva - CAMERA_MODE_SPECS[11].vtable_rva,
            17 * 8
        );
    }
}
