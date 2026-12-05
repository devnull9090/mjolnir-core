//! Saved Film / Theater playback state machine, speed clamping (`0x2149f0`),
//! controllability predicates (`0x20a730`, `0x215de0`, `0x215100`), UE5
//! `Host[43]` `/Script/BlamSavedFilm` 4-slot vtable catalog (`exe+0x0c14c340`),
//! and CU4 `saved_film_*` console command audit (`2` live / `9` stubbed).

use super::rvas::exe as exe_rva;

/// Minimum Theater playback speed (`0.0` = paused).
pub const MIN_PLAYBACK_SPEED: f32 = 0.0;

/// Maximum Theater playback speed (`3.0f` constant stored at `dll+0x08f2c54`).
pub const MAX_PLAYBACK_SPEED: f32 = 3.0;

/// FourCC signature `'filo'` (`0x6669_6c6f`) stored in the active film file reference (`0x13d3a20`).
pub const FILO_SIGNATURE: u32 = u32::from_be_bytes(*b"filo");

/// Offset inside `game_options` (`TLS+0x60`) storing [`SavedFilmMode`] (`u8`).
pub const GAME_OPTIONS_SAVED_FILM_MODE_OFFSET: usize = 0x001da;

/// Offset inside `game_options` (`TLS+0x60`) storing the saved-film subsystem active flag (`u8`).
pub const GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET: usize = 0x1ebc0;

/// Number of virtual slots in UE5's `Host[43]` `/Script/BlamSavedFilm` vtable (`exe+0x0c14c340`).
pub const HOST43_SLOT_COUNT: usize = 4;

/// Saved film operating mode stored at `game_options + 0x1da`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SavedFilmMode {
    /// `0`: Not recording or playing a saved film.
    None = 0,
    /// `1`: Deterministic local Theater playback.
    LocalPlayback = 1,
    /// `2`: Networked / co-op Theater playback.
    NetworkPlayback = 2,
    /// `3`: Live match capture to `%s\\%s_%s.temp` (`0x4d7570`).
    Recording = 3,
}

impl SavedFilmMode {
    /// Converts a raw byte from `game_options + 0x1da` to a [`SavedFilmMode`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::LocalPlayback),
            2 => Some(Self::NetworkPlayback),
            3 => Some(Self::Recording),
            _ => None,
        }
    }

    /// Matches `is_saved_film_active()` (`dll+0x20a730`): `true` for playback or recording (`!= 0`).
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Returns `true` for playback modes (`LocalPlayback` or `NetworkPlayback`) where Theater
    /// speed, pause/step, and keyframe seek controls are permitted.
    pub const fn is_playback(self) -> bool {
        matches!(self, Self::LocalPlayback | Self::NetworkPlayback)
    }
}

/// Models `saved_film_set_playback_speed(f32)` (`dll+0x2149f0`):
/// clamps `speed` into `[0.0, 3.0]` (`dll+0x8f2c54 = 3.0f`). NaN clamps to `0.0`.
pub fn clamp_playback_speed(speed: f32) -> f32 {
    if !speed.is_finite() || speed < MIN_PLAYBACK_SPEED {
        MIN_PLAYBACK_SPEED
    } else if speed > MAX_PLAYBACK_SPEED {
        MAX_PLAYBACK_SPEED
    } else {
        speed
    }
}

/// Snapshot of the CU4 Saved Film runtime flags evaluated by `0x20a730`,
/// `0x215de0`, and `0x215100`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SavedFilmControlState {
    pub game_options_valid: bool,
    /// `game_options + 0x00`
    pub game_options_flag0: u8,
    /// `game_options + 0x01`
    pub game_options_flag1: u8,
    /// `game_options + 0x1da`
    pub mode: SavedFilmMode,
    /// `game_options + 0x1ebc0`
    pub film_subsystem_active: bool,
    /// `dll+0x13b3e88` (`0` = open, `-1` = closed)
    pub film_open_state: i32,
    /// `dll+0x13d4410`
    pub paused_or_blocked: bool,
    /// `dll+0x13d4412`
    pub seeking: bool,
    /// `dll+0x13b3c68`
    pub current_tick: i32,
    /// `dll+0x13d4428` (`-1` = no end/gate tick)
    pub playback_gate_tick: i32,
}

impl SavedFilmControlState {
    /// Models `is_saved_film_active()` (`dll+0x20a730`).
    pub const fn is_active(&self) -> bool {
        self.game_options_valid && self.mode.is_active()
    }

    /// Models `is_saved_film_playback_controllable()` (`dll+0x215de0`):
    /// requires `!paused_or_blocked`, playback mode (`1` or `2`), `!seeking`,
    /// and (when `playback_gate_tick >= 0`) `current_tick >= playback_gate_tick`.
    pub const fn is_playback_controllable(&self) -> bool {
        if !self.game_options_valid
            || self.paused_or_blocked
            || !self.mode.is_playback()
            || self.seeking
        {
            return false;
        }
        if self.playback_gate_tick >= 0 && self.current_tick < self.playback_gate_tick {
            return false;
        }
        true
    }

    /// Models `is_local_saved_film_playback()` (`dll+0x215100`).
    pub const fn is_local_playback_ready(&self) -> bool {
        self.game_options_valid
            && self.film_subsystem_active
            && self.game_options_flag0 == 0
            && self.game_options_flag1 != 0
            && matches!(self.mode, SavedFilmMode::LocalPlayback)
            && self.film_open_state == 0
            && !self.seeking
    }
}

/// Descriptor for one virtual slot of UE5 `Host[43]` `/Script/BlamSavedFilm` (`exe+0x0c14c340`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host43SlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub exe_rva: u32,
    pub delegate_event_type: Option<u8>,
    pub name: &'static str,
}

/// All 4 live virtual slots of UE5's `Host[43]` `/Script/BlamSavedFilm` interface (`exe+0x0c14c340`).
pub const HOST43_SAVED_FILM_SLOTS: [Host43SlotSpec; HOST43_SLOT_COUNT] = [
    Host43SlotSpec {
        slot: 0,
        vtable_offset: 0x00,
        exe_rva: exe_rva::HOST43_DESTRUCTOR,
        delegate_event_type: None,
        name: "Destructor",
    },
    Host43SlotSpec {
        slot: 1,
        vtable_offset: 0x08,
        exe_rva: exe_rva::HOST43_ON_OPENED_FOR_READ,
        delegate_event_type: Some(0),
        name: "OnSavedFilmOpenedForReadDelegate",
    },
    Host43SlotSpec {
        slot: 2,
        vtable_offset: 0x10,
        exe_rva: exe_rva::HOST43_ON_OPENED_FOR_WRITE,
        delegate_event_type: Some(1),
        name: "OnSavedFilmOpenedForWriteDelegate",
    },
    Host43SlotSpec {
        slot: 3,
        vtable_offset: 0x18,
        exe_rva: exe_rva::HOST43_ON_CLOSED,
        delegate_event_type: Some(2),
        name: "OnSavedFilmClosedDelegate",
    },
];

/// Audit status of one `saved_film_*` HaloScript/console command in CU4 (`defs/hce/console.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedFilmConsoleCommandSpec {
    pub name: &'static str,
    pub live: bool,
}

/// Complete CU4 audit of all 11 `saved_film*` console commands (`2` live / `9` stubbed).
pub const SAVED_FILM_CONSOLE_COMMANDS: [SavedFilmConsoleCommandSpec; 11] = [
    SavedFilmConsoleCommandSpec { name: "saved_film_set_playback_game_speed", live: true },
    SavedFilmConsoleCommandSpec { name: "saved_film_set_repro_mode", live: true },
    SavedFilmConsoleCommandSpec { name: "saved_film_play", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_play_last", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_disable_version_checking", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_toggle_debug_saving", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_films_show_timestamp", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_seek_to_film_tick", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_seek_to_film_timestamp", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_insert_marker", live: false },
    SavedFilmConsoleCommandSpec { name: "saved_film_seek_to_marker", live: false },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_clamp_matches_0x2149f0() {
        assert_eq!(clamp_playback_speed(-2.0), 0.0);
        assert_eq!(clamp_playback_speed(0.0), 0.0);
        assert_eq!(clamp_playback_speed(1.5), 1.5);
        assert_eq!(clamp_playback_speed(3.0), 3.0);
        assert_eq!(clamp_playback_speed(10.0), 3.0);
        assert_eq!(clamp_playback_speed(f32::NAN), 0.0);
        assert_eq!(clamp_playback_speed(f32::INFINITY), 0.0);
    }

    #[test]
    fn saved_film_control_gates_match_trace() {
        let base = SavedFilmControlState {
            game_options_valid: true,
            game_options_flag0: 0,
            game_options_flag1: 1,
            mode: SavedFilmMode::LocalPlayback,
            film_subsystem_active: true,
            film_open_state: 0,
            paused_or_blocked: false,
            seeking: false,
            current_tick: 1200,
            playback_gate_tick: -1,
        };
        assert!(base.is_active());
        assert!(base.is_playback_controllable());
        assert!(base.is_local_playback_ready());

        // Recording mode is active (0x20a730) but not playback-controllable (0x215de0)
        let recording = SavedFilmControlState { mode: SavedFilmMode::Recording, ..base };
        assert!(recording.is_active());
        assert!(!recording.is_playback_controllable());
        assert!(!recording.is_local_playback_ready());

        // Gate tick ahead of current tick blocks playback controls
        let gated = SavedFilmControlState { playback_gate_tick: 1500, ..base };
        assert!(!gated.is_playback_controllable());
        let ungated = SavedFilmControlState { current_tick: 1500, playback_gate_tick: 1500, ..base };
        assert!(ungated.is_playback_controllable());
    }

    #[test]
    fn host43_slots_and_console_audit_match_cu4() {
        assert_eq!(HOST43_SAVED_FILM_SLOTS.len(), 4);
        for (i, slot) in HOST43_SAVED_FILM_SLOTS.iter().enumerate() {
            assert_eq!(slot.slot, i);
            assert_eq!(slot.vtable_offset, i * 8);
        }
        assert_eq!(FILO_SIGNATURE, 0x6669_6c6f);
        let live_count = SAVED_FILM_CONSOLE_COMMANDS.iter().filter(|c| c.live).count();
        let stub_count = SAVED_FILM_CONSOLE_COMMANDS.iter().filter(|c| !c.live).count();
        assert_eq!(live_count, 2);
        assert_eq!(stub_count, 9);
    }
}
