//! Saved Film / Theater playback state machine, speed clamping (`0x2149f0`),
//! controllability predicates (`0x20a730`, `0x215de0`, `0x215100`), UE5
//! `Host[43]` `/Script/BlamSavedFilm` 4-slot vtable catalog (`exe+0x0c14c340`),
//! and CU4 `saved_film_*` console command audit (`2` live / `9` stubbed).

use serde::{Deserialize, Serialize};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

/// Fixed byte size of the Halo: CE CU4 `.film` file header (`dll+0x214320`, `0x1f9b8` bytes).
pub const SAVED_FILM_HEADER_BYTES: usize = 0x1f9b8;

/// Byte offset of embedded `game_options` inside the CU4 `.film` BLF header (`0x385f30` at `0x386a24`: `r12 + 0x8f0` -> file `+0x08e8`).
pub const SAVED_FILM_GAME_OPTIONS_OFFSET: usize = 0x008e8;

/// Fixed byte size of serialized `game_options` (`0x1ebb0` B, `0x385f30` / `0x208cb0`).
pub const SAVED_FILM_GAME_OPTIONS_BYTES: usize = 0x1ebb0;

/// Boot-time Saved Film configuration inferred from `dll+0x214320` (playback open),
/// `dll+0x4d93e0` -> `dll+0x4d7570` (live capture open), and `game_options + 0x1da`.
#[derive(Debug, Clone, PartialEq)]
pub struct TheaterBootConfig {
    /// Film base name (e.g. `"autosave"` or map-specific capture stem).
    pub film_name: String,
    /// Saved Film operating mode (`0` none, `1` local playback, `2` network playback, `3` recording).
    pub mode: SavedFilmMode,
    /// Configured simulation tick rate (`ticks/sec`; film playback scales delta via `1.0 / tick_rate`).
    pub tick_rate: u16,
    /// Total recorded ticks in the film stream (playback mode) or `0` when opening a fresh recording.
    pub total_ticks: u32,
    /// Networked Theater peer count (relevant when `mode == SavedFilmMode::NetworkPlayback`).
    pub network_peers: u8,
}

impl TheaterBootConfig {
    /// Default configuration for opening a Saved Film playback session (`60 Hz`, local playback).
    pub fn playback(film_name: impl Into<String>, tick_rate: u16, total_ticks: u32) -> Self {
        Self {
            film_name: film_name.into(),
            mode: SavedFilmMode::LocalPlayback,
            tick_rate: tick_rate.max(1),
            total_ticks,
            network_peers: 1,
        }
    }

    /// Default configuration for live match Saved Film recording (`dll+0x4d93e0` -> `dll+0x4d7570`).
    pub fn recording(film_name: impl Into<String>, tick_rate: u16) -> Self {
        Self {
            film_name: film_name.into(),
            mode: SavedFilmMode::Recording,
            tick_rate: tick_rate.max(1),
            total_ticks: 0,
            network_peers: 1,
        }
    }

    /// Returns single-tick duration in seconds (`1.0 / tick_rate` scaling observed in `dll+0x214320`).
    pub fn tick_duration_seconds(&self) -> f64 {
        if self.tick_rate == 0 {
            0.0
        } else {
            1.0 / f64::from(self.tick_rate)
        }
    }

    /// Total film duration in seconds (`total_ticks / tick_rate`).
    pub fn duration_seconds(&self) -> f64 {
        f64::from(self.total_ticks) * self.tick_duration_seconds()
    }

    /// Returns the effective Saved Film operating mode (`SavedFilmMode`) initialized at boot.
    pub const fn boot_control_state(&self) -> SavedFilmMode {
        self.mode
    }
}

#[cfg(test)]
mod theater_boot_tests {
    use super::*;

    #[test]
    fn theater_boot_config_scales_duration_and_matches_header_size() {
        assert_eq!(SAVED_FILM_HEADER_BYTES, 0x1f9b8);

        let playback = TheaterBootConfig::playback("blood_gulch_match", 60, 3600);
        assert_eq!(playback.boot_control_state(), SavedFilmMode::LocalPlayback);
        assert!(playback.boot_control_state().is_playback());
        assert!((playback.duration_seconds() - 60.0).abs() < 1e-6);

        let recording = TheaterBootConfig::recording("temp_capture", 30);
        assert_eq!(recording.boot_control_state(), SavedFilmMode::Recording);
        assert!(recording.boot_control_state().is_active());
        assert!(!recording.boot_control_state().is_playback());
        assert_eq!(recording.duration_seconds(), 0.0);
    }
}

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

/// ASCII magic signature written by `"reach saved film"` header builder (`dll+0x385f30`).
pub const SAVED_FILM_MAGIC: &[u8; 16] = b"reach saved film";

/// Default compressed size ceiling for automatic post-match Hub attachment (4 MiB).
pub const DEFAULT_AUTO_UPLOAD_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum compressed `.film.gz` replay size accepted by the MJOLNIR Hub (24 MiB).
pub const MAX_HUB_REPLAY_BYTES: u64 = 24 * 1024 * 1024;

/// Minimum match length required for automatic replay upload (30 seconds).
pub const MIN_AUTO_UPLOAD_DURATION_MS: u32 = 30_000;

/// Maximum incident bookmarks stored per replay metadata envelope.
pub const MAX_REPLAY_BOOKMARKS: usize = 256;

/// Size-tiered post-match replay upload policy enforced consistently across
/// `blam-sim`, `mjolnir_theater.dll`, `mjolnir sim replay`, and MJOLNIR Hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayUploadPolicy {
    pub auto_upload_enabled: bool,
    pub auto_upload_max_bytes: u64,
    pub max_upload_bytes: u64,
    pub min_auto_duration_ms: u32,
}

impl Default for ReplayUploadPolicy {
    fn default() -> Self {
        Self {
            auto_upload_enabled: false,
            auto_upload_max_bytes: DEFAULT_AUTO_UPLOAD_MAX_BYTES,
            max_upload_bytes: MAX_HUB_REPLAY_BYTES,
            min_auto_duration_ms: MIN_AUTO_UPLOAD_DURATION_MS,
        }
    }
}

/// Outcome of evaluating a finalized replay against [`ReplayUploadPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tier", rename_all = "snake_case")]
pub enum ReplayUploadDecision {
    /// Small public replay: attach automatically to the match on the Hub.
    AutoUpload,
    /// Large/private/opt-out replay within Hub ceiling: save locally and offer one-click share.
    OptionalManualShare {
        compressed_bytes: u64,
        auto_limit_bytes: u64,
    },
    /// Abandoned/very short public match skipped by auto-upload (still shareable manually).
    TooShortForAuto {
        duration_ms: u32,
        min_duration_ms: u32,
    },
    /// Exceeds Hub maximum object limit (`MAX_HUB_REPLAY_BYTES`); keep locally in Theater only.
    TooLargeForHub {
        compressed_bytes: u64,
        max_bytes: u64,
    },
    /// Invalid zero-byte capture.
    EmptyFile,
}

impl ReplayUploadDecision {
    /// Returns `true` when the replay qualifies for automatic post-match Hub upload.
    pub const fn should_auto_upload(self) -> bool {
        matches!(self, Self::AutoUpload)
    }

    /// Returns `true` when the player is permitted to upload/share the replay to the Hub.
    pub const fn can_upload_manually(self) -> bool {
        !matches!(self, Self::EmptyFile | Self::TooLargeForHub { .. })
    }
}

/// Evaluates whether a finalized replay should auto-attach, wait for optional
/// manual share, or stay local-only.
pub fn evaluate_replay_upload_policy(
    compressed_bytes: u64,
    duration_ms: u32,
    is_public_match: bool,
    policy: &ReplayUploadPolicy,
) -> ReplayUploadDecision {
    if compressed_bytes == 0 {
        return ReplayUploadDecision::EmptyFile;
    }
    if compressed_bytes > policy.max_upload_bytes {
        return ReplayUploadDecision::TooLargeForHub {
            compressed_bytes,
            max_bytes: policy.max_upload_bytes,
        };
    }
    if !is_public_match || !policy.auto_upload_enabled {
        return ReplayUploadDecision::OptionalManualShare {
            compressed_bytes,
            auto_limit_bytes: policy.auto_upload_max_bytes,
        };
    }
    if duration_ms < policy.min_auto_duration_ms {
        return ReplayUploadDecision::TooShortForAuto {
            duration_ms,
            min_duration_ms: policy.min_auto_duration_ms,
        };
    }
    if compressed_bytes <= policy.auto_upload_max_bytes {
        ReplayUploadDecision::AutoUpload
    } else {
        ReplayUploadDecision::OptionalManualShare {
            compressed_bytes,
            auto_limit_bytes: policy.auto_upload_max_bytes,
        }
    }
}

/// Structural summary parsed from an uncompressed CU4 `.film` byte slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilmHeaderSummary {
    pub magic_found: bool,
    pub header_bytes: usize,
    pub total_bytes: u64,
    pub film_mode: Option<SavedFilmMode>,
    pub tick_rate: u16,
}

/// Inspects a CU4 `.film` stream (`0x1f9b8`-byte header from `dll+0x214320` / `0x385f30`).
pub fn inspect_saved_film_header(bytes: &[u8]) -> SavedFilmHeaderSummary {
    let header_len = bytes.len().min(SAVED_FILM_HEADER_BYTES);
    let header_slice = &bytes[..header_len];
    let magic_found = header_slice
        .windows(SAVED_FILM_MAGIC.len())
        .any(|w| w == SAVED_FILM_MAGIC);
    let is_blf = bytes.starts_with(b"_blf");
    let film_mode = if bytes.len() >= SAVED_FILM_HEADER_BYTES {
        let mode_off = if is_blf {
            SAVED_FILM_GAME_OPTIONS_OFFSET + GAME_OPTIONS_SAVED_FILM_MODE_OFFSET
        } else {
            GAME_OPTIONS_SAVED_FILM_MODE_OFFSET
        };
        bytes
            .get(mode_off)
            .copied()
            .and_then(SavedFilmMode::from_u8)
    } else {
        None
    };
    let tick_rate = if is_blf && bytes.len() >= SAVED_FILM_GAME_OPTIONS_OFFSET + 8 {
        let raw_hz = u16::from_le_bytes([
            bytes[SAVED_FILM_GAME_OPTIONS_OFFSET + 6],
            bytes[SAVED_FILM_GAME_OPTIONS_OFFSET + 7],
        ]);
        if (1..=300).contains(&raw_hz) {
            raw_hz
        } else {
            60
        }
    } else {
        60
    };
    SavedFilmHeaderSummary {
        magic_found,
        header_bytes: header_len,
        total_bytes: bytes.len() as u64,
        film_mode,
        tick_rate,
    }
}

/// One highlight / kill / medal / flag timestamp recorded alongside a `.film` for quick Theater seeking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayBookmark {
    pub t_ms: u32,
    pub tick: u32,
    pub kind: String,
    pub label: String,
    pub player_index: i8,
}

/// Ordered bookmark index attached to a match replay or used locally by `MJOLNIRTheater`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayBookmarkSet {
    pub host_match_id: Option<String>,
    pub preroll_ticks: u32,
    pub bookmarks: Vec<ReplayBookmark>,
}

impl Default for ReplayBookmarkSet {
    fn default() -> Self {
        Self {
            host_match_id: None,
            preroll_ticks: 180, // 3.0 seconds @ 60 Hz
            bookmarks: Vec::new(),
        }
    }
}

impl ReplayBookmarkSet {
    /// Appends a bookmark while enforcing [`MAX_REPLAY_BOOKMARKS`]. Returns `false` when full.
    pub fn push_capped(&mut self, bookmark: ReplayBookmark) -> bool {
        if self.bookmarks.len() >= MAX_REPLAY_BOOKMARKS {
            return false;
        }
        self.bookmarks.push(bookmark);
        true
    }

    /// Returns the seek target tick `(bookmark.tick - preroll_ticks)` for the previous bookmark
    /// strictly earlier than `current_tick + preroll_ticks`, or the first bookmark when none precede.
    pub fn prev_seek_tick(&self, current_tick: u32) -> Option<u32> {
        let seek_of = |b: &ReplayBookmark| b.tick.saturating_sub(self.preroll_ticks);
        self.bookmarks
            .iter()
            .rev()
            .find(|b| seek_of(b) < current_tick)
            .map(seek_of)
            .or_else(|| self.bookmarks.first().map(seek_of))
    }

    /// Returns the seek target tick `(bookmark.tick - preroll_ticks)` for the next bookmark
    /// strictly after `current_tick`, or the last bookmark when already past the end.
    pub fn next_seek_tick(&self, current_tick: u32) -> Option<u32> {
        let seek_of = |b: &ReplayBookmark| b.tick.saturating_sub(self.preroll_ticks);
        self.bookmarks
            .iter()
            .find(|b| seek_of(b) > current_tick)
            .map(seek_of)
            .or_else(|| self.bookmarks.last().map(seek_of))
    }
}

#[cfg(test)]
mod replay_policy_tests {
    use super::*;

    #[test]
    fn upload_policy_tiers_and_edges() {
        let mut policy = ReplayUploadPolicy::default();
        assert!(!evaluate_replay_upload_policy(512_000, 60_000, true, &policy).should_auto_upload());
        policy.auto_upload_enabled = true;

        assert_eq!(
            evaluate_replay_upload_policy(0, 60_000, true, &policy),
            ReplayUploadDecision::EmptyFile
        );
        assert!(!ReplayUploadDecision::EmptyFile.can_upload_manually());

        assert_eq!(
            evaluate_replay_upload_policy(DEFAULT_AUTO_UPLOAD_MAX_BYTES, 60_000, true, &policy),
            ReplayUploadDecision::AutoUpload
        );
        assert!(ReplayUploadDecision::AutoUpload.should_auto_upload());

        let over_auto = DEFAULT_AUTO_UPLOAD_MAX_BYTES + 1;
        let opt = evaluate_replay_upload_policy(over_auto, 60_000, true, &policy);
        assert_eq!(
            opt,
            ReplayUploadDecision::OptionalManualShare {
                compressed_bytes: over_auto,
                auto_limit_bytes: DEFAULT_AUTO_UPLOAD_MAX_BYTES,
            }
        );
        assert!(!opt.should_auto_upload());
        assert!(opt.can_upload_manually());

        assert_eq!(
            evaluate_replay_upload_policy(MAX_HUB_REPLAY_BYTES, 60_000, true, &policy),
            ReplayUploadDecision::OptionalManualShare {
                compressed_bytes: MAX_HUB_REPLAY_BYTES,
                auto_limit_bytes: DEFAULT_AUTO_UPLOAD_MAX_BYTES,
            }
        );

        let too_big = evaluate_replay_upload_policy(MAX_HUB_REPLAY_BYTES + 1, 60_000, true, &policy);
        assert_eq!(
            too_big,
            ReplayUploadDecision::TooLargeForHub {
                compressed_bytes: MAX_HUB_REPLAY_BYTES + 1,
                max_bytes: MAX_HUB_REPLAY_BYTES,
            }
        );
        assert!(!too_big.can_upload_manually());

        // Private match & disabled auto-upload always fall back to optional manual share.
        assert_eq!(
            evaluate_replay_upload_policy(1024 * 1024, 120_000, false, &policy),
            ReplayUploadDecision::OptionalManualShare {
                compressed_bytes: 1024 * 1024,
                auto_limit_bytes: DEFAULT_AUTO_UPLOAD_MAX_BYTES,
            }
        );
        let manual_only = ReplayUploadPolicy {
            auto_upload_enabled: false,
            ..policy
        };
        assert_eq!(
            evaluate_replay_upload_policy(1024 * 1024, 120_000, true, &manual_only),
            ReplayUploadDecision::OptionalManualShare {
                compressed_bytes: 1024 * 1024,
                auto_limit_bytes: DEFAULT_AUTO_UPLOAD_MAX_BYTES,
            }
        );

        // Short match (< 30 s) avoids auto-upload spam while remaining manually shareable.
        let short = evaluate_replay_upload_policy(512_000, 15_000, true, &policy);
        assert_eq!(
            short,
            ReplayUploadDecision::TooShortForAuto {
                duration_ms: 15_000,
                min_duration_ms: MIN_AUTO_UPLOAD_DURATION_MS,
            }
        );
        assert!(short.can_upload_manually());
    }

    #[test]
    fn header_inspection_and_bookmark_preroll_seeking() {
        let mut raw = vec![0u8; SAVED_FILM_HEADER_BYTES + 64];
        raw[0x20..0x30].copy_from_slice(SAVED_FILM_MAGIC);
        raw[GAME_OPTIONS_SAVED_FILM_MODE_OFFSET] = SavedFilmMode::Recording as u8;

        let summary = inspect_saved_film_header(&raw);
        assert!(summary.magic_found);
        assert_eq!(summary.header_bytes, SAVED_FILM_HEADER_BYTES);
        assert_eq!(summary.total_bytes, (SAVED_FILM_HEADER_BYTES + 64) as u64);
        assert_eq!(summary.film_mode, Some(SavedFilmMode::Recording));

        let mut set = ReplayBookmarkSet::default();
        for i in 0..3 {
            assert!(set.push_capped(ReplayBookmark {
                t_ms: (i + 1) * 10_000,
                tick: (i + 1) * 600,
                kind: "kill".into(),
                label: format!("Kill #{i}"),
                player_index: 0,
            }));
        }
        // Preroll is 180 ticks -> seek ticks are [420, 1020, 1620].
        assert_eq!(set.next_seek_tick(0), Some(420));
        assert_eq!(set.next_seek_tick(420), Some(1020));
        assert_eq!(set.prev_seek_tick(1100), Some(1020));
        assert_eq!(set.prev_seek_tick(1020), Some(420));
    }
}
