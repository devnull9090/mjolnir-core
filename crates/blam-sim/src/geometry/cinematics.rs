//! Cinematic runtime state mirroring `cinematic_initialize` (`0x210f90`),
//! `cinematic_start` (`0x211830`), `cinematic_stop` (`0x211a50`), and
//! `cinematic_show_letterbox` (`0x1e36d0`).

/// `"cinematic globals"` TLS offset (`0x211032`) and byte size (`0x210fba`).
pub const CINEMATIC_GLOBALS_TLS_OFFSET: usize = 0x0a8;
pub const CINEMATIC_GLOBALS_SIZE: usize = 0x0040;

/// `"cinematic globals non deterministic"` TLS offset (`0x2110b1`) and size (`0x211027`).
pub const CINEMATIC_GLOBALS_NONDET_TLS_OFFSET: usize = 0x348;
pub const CINEMATIC_GLOBALS_NONDET_SIZE: usize = 0x0010;

/// `"cinematic new globals"` TLS offset (`0x21113b`) and size (`0x211096`).
pub const CINEMATIC_NEW_GLOBALS_TLS_OFFSET: usize = 0x080;
pub const CINEMATIC_NEW_GLOBALS_SIZE: usize = 0x1a4c;

/// `"scripted camera globals"` TLS offset (`0x217b02`) and size (`0x217a76`).
pub const SCRIPTED_CAMERA_GLOBALS_TLS_OFFSET: usize = 0x078;
pub const SCRIPTED_CAMERA_GLOBALS_SIZE: usize = 0x0108;

/// Clean-room cinematic runtime state mirroring `[TLS+0x80]`, `[TLS+0xa8]`,
/// `[TLS+0x150]+0x14` (HUD hide), and `[TLS+0x40]+0x48` (AI active).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CinematicState {
    /// `[TLS+0xa8] + 0x05`: cinematic in progress.
    pub in_progress: bool,
    /// `[TLS+0xa8] + 0x04`: letterbox bars shown (`0x1e36d0`).
    pub letterbox: bool,
    /// `[TLS+0x150] + 0x14 == 0x0101`: HUD suppressed during cinematic.
    pub hud_hidden: bool,
    /// Mirrors `[TLS+0x40] + 0x48`: `false` while paused by `cinematic_start`.
    pub ai_enabled: bool,
    /// `[TLS+0x80] + 0x00`: active cinematic tag handle (`-1` when none).
    pub active_cinematic_tag: i32,
    /// `[TLS+0x80] + 0x04`: active scene handle forwarded to `Host[35]->slot_4` on stop.
    pub active_scene_handle: i32,
    /// Active shot index (`cinematic_set_shot`).
    pub active_shot: i32,
    /// Remaining ticks of active screen fade (`fade_in` / `fade_out`).
    pub fade_ticks_remaining: u32,
    /// Replication dirty mask (`0x200`) toggled by `start`/`stop`.
    pub replication_dirty: bool,
}

impl Default for CinematicState {
    fn default() -> Self {
        Self {
            in_progress: false,
            letterbox: false,
            hud_hidden: false,
            ai_enabled: true,
            active_cinematic_tag: -1,
            active_scene_handle: -1,
            active_shot: -1,
            fade_ticks_remaining: 0,
            replication_dirty: false,
        }
    }
}

impl CinematicState {
    /// Mirrors `cinematic_start` (`0x211830`): hides HUD, pauses AI, flags active.
    pub fn start(&mut self) {
        self.in_progress = true;
        self.hud_hidden = true;
        self.ai_enabled = false;
        self.replication_dirty = true;
    }

    /// Mirrors `cinematic_stop` (`0x211a50`): returns scene handle for `Host[35]->slot_4`,
    /// restores HUD & AI, and clears active state.
    pub fn stop(&mut self) -> i32 {
        let scene_handle = self.active_scene_handle;
        self.in_progress = false;
        self.letterbox = false;
        self.hud_hidden = false;
        self.ai_enabled = true;
        self.active_cinematic_tag = -1;
        self.active_scene_handle = -1;
        self.active_shot = -1;
        self.fade_ticks_remaining = 0;
        self.replication_dirty = true;
        scene_handle
    }

    /// Advances active screen fade timer by one 60 Hz tick.
    pub fn tick(&mut self) {
        self.fade_ticks_remaining = self.fade_ticks_remaining.saturating_sub(1);
    }

    /// Mirrors `cinematic_show_letterbox` (`0x1e36d0`).
    pub fn set_letterbox(&mut self, show: bool) {
        self.letterbox = show;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinematic_start_and_stop_match_0x211830_and_0x211a50() {
        let mut c = CinematicState::default();
        assert!(!c.in_progress && c.ai_enabled && !c.hud_hidden);
        c.active_scene_handle = 0x1234;
        c.start();
        c.set_letterbox(true);
        assert!(c.in_progress && c.letterbox && c.hud_hidden && !c.ai_enabled);
        let stopped_scene = c.stop();
        assert_eq!(stopped_scene, 0x1234);
        assert!(!c.in_progress && !c.letterbox && !c.hud_hidden && c.ai_enabled);
        assert_eq!(c.active_scene_handle, -1);
    }
}
