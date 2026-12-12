//! Local player profile & control settings model (`g_player_profiles[4]` at
//! `dll+0x171fea0`, stride `0x16c` B, synced via `Host[30]` / `Host[33]` / `Host[25]`).

/// Maximum local controller profiles at `dll+0x171fea0`.
pub const MAX_LOCAL_PROFILES: usize = 4;

/// Byte stride of one `c_player_profile_interface` record (`0x1ed168`, `0x233c4c`).
pub const PLAYER_PROFILE_STRIDE: usize = 0x16c;

/// Offset of user FOV (degrees, `f32`) relative to `c_player_profile_interface` start (`0x233c85`: `+0x08 + 0x84`).
pub const PROFILE_FOV_OFFSET: usize = 0x8c;

/// Offset of trigger-swap bool relative to `c_player_profile_interface` start (`0x1a971b`: `+0x08 + 0x14`).
pub const PROFILE_SWAP_TRIGGERS_OFFSET: usize = 0x1c;

/// Offset of impulse-trigger disable bool relative to `c_player_profile_interface` start (`0x1a96de`: `+0x08 + 0x17`).
pub const PROFILE_DISABLE_IMPULSE_TRIGGERS_OFFSET: usize = 0x1f;

/// Offset of grip-vibration disable bool relative to `c_player_profile_interface` start (`0x1a9669`: `+0x08 + 0x18`).
pub const PROFILE_DISABLE_VIBRATION_OFFSET: usize = 0x20;

/// Bit `0` in `profile+0x08` flags: invert Y-axis look (`0x1ed28b`, `Host[33]->slot_3`).
pub const PROFILE_FLAG_INVERT_LOOK_Y: u32 = 1 << 0;

/// Bit `15` (`0x8000`) in `profile+0x08` flags: redirect reads to global fallback `0x1720510`.
pub const PROFILE_FLAG_GLOBAL_FALLBACK: u32 = 1 << 15;

/// Bit `18` in `profile+0x08` flags: invert X-axis look (`0x1ed45d`, `Host[33]->slot_4`).
pub const PROFILE_FLAG_INVERT_LOOK_X: u32 = 1 << 18;

/// Sensitivity multiplier applied to raw `Host[30]` floats (`0x45f05c`, `0x8f2694`).
pub const PROFILE_SENSITIVITY_SCALE: f32 = 0.01;

/// Number of gamepad actions queried from `Host[33]->slot_1` (`0x7b0688..0x7b069d`).
pub const GAMEPAD_BINDING_COUNT: usize = 21;

/// Number of keyboard/mouse actions queried from `Host[33]` (`0x7b0668..0x7b0686`).
pub const KBM_BINDING_COUNT: usize = 30;

/// Clean-room model of one local player's profile and control preferences.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerProfileConfig {
    pub controller_index: u8,
    pub flags: u32,
    pub fov_degrees: f32,
    pub look_sensitivity_x: f32,
    pub look_sensitivity_y: f32,
}

impl Default for PlayerProfileConfig {
    fn default() -> Self {
        Self {
            controller_index: 0,
            flags: 0,
            fov_degrees: 78.0,
            look_sensitivity_x: 0.05,
            look_sensitivity_y: 0.05,
        }
    }
}

impl PlayerProfileConfig {
    /// Applies raw sensitivity percentages from `Host[30]->slot_0` scaled by `0.01f` (`0x45f05c`).
    pub fn apply_host30_sensitivity(&mut self, raw_x: f32, raw_y: f32) {
        self.look_sensitivity_x = raw_x * PROFILE_SENSITIVITY_SCALE;
        self.look_sensitivity_y = raw_y * PROFILE_SENSITIVITY_SCALE;
    }

    /// Toggles look-Y inversion (`HS[1271] player_invert_look_y`, `0x1ed0d0`).
    /// Blocked when `saved_film_playback_mode != 0` (`game_options+0x1da != 0`).
    pub fn toggle_invert_look_y(&mut self, saved_film_playback_mode: u8) -> bool {
        if saved_film_playback_mode != 0 {
            return false;
        }
        self.flags ^= PROFILE_FLAG_INVERT_LOOK_Y;
        true
    }

    /// Toggles look-X inversion (`HS[1272] player_invert_look_x`, `0x1ed320`).
    /// Blocked when `saved_film_playback_mode != 0` (`game_options+0x1da != 0`).
    pub fn toggle_invert_look_x(&mut self, saved_film_playback_mode: u8) -> bool {
        if saved_film_playback_mode != 0 {
            return false;
        }
        self.flags ^= PROFILE_FLAG_INVERT_LOOK_X;
        true
    }

    pub const fn is_invert_look_y(&self) -> bool {
        (self.flags & PROFILE_FLAG_INVERT_LOOK_Y) != 0
    }

    pub const fn is_invert_look_x(&self) -> bool {
        (self.flags & PROFILE_FLAG_INVERT_LOOK_X) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_sensitivity_and_theater_inversion_gate() {
        let mut p = PlayerProfileConfig::default();
        p.apply_host30_sensitivity(5.0, 4.0);
        assert!((p.look_sensitivity_x - 0.05).abs() < 1e-6);
        assert!((p.look_sensitivity_y - 0.04).abs() < 1e-6);

        // Blocked during Saved Film playback
        assert!(!p.toggle_invert_look_y(2));
        assert!(!p.is_invert_look_y());

        // Allowed in live gameplay
        assert!(p.toggle_invert_look_y(0));
        assert!(p.is_invert_look_y());
        assert!(p.toggle_invert_look_x(0));
        assert!(p.is_invert_look_x());
    }
}
