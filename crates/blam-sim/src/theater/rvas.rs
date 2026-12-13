//! Verified CU4 RVAs for the Saved Film / Theater engine across both
//! `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`]) and
//! `HaloCampaignEvolved.exe` ([`crate::build_pin::CU4_HOST_EXE`]).

/// RVAs in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).
pub mod dll {
    /// `is_saved_film_active()`: checks `game_options` (`TLS+0x60`) valid and `[opts+0x1da] != 0`.
    pub const IS_SAVED_FILM_ACTIVE: u32 = 0x20a730;
    /// `is_saved_film_playback_controllable()`: checks pause/seeking/mode/end-tick gates.
    pub const IS_SAVED_FILM_PLAYBACK_CONTROLLABLE: u32 = 0x215de0;
    /// `is_local_saved_film_playback()`: checks `opts+0x1ebc0`, `opts+0x00/0x01`, `opts+0x1da == 1`, `0x13b3e88 == 0`, `0x13d4412 == 0`.
    pub const IS_LOCAL_SAVED_FILM_PLAYBACK: u32 = 0x215100;
    /// `Embedded[5]` Category-4 shell command enqueue handler (`0` speed, `1` pause/step, `2` seek).
    pub const QUEUE_PUSH_CAT4_THEATER: u32 = 0x00e5f0;
    /// `saved_film_set_playback_speed(f32)`: clamps `[0.0, 3.0]` (`0x8f2c54`) and stores to `0x13d440c`.
    pub const SAVED_FILM_SET_PLAYBACK_SPEED: u32 = 0x2149f0;
    /// `saved_film_seek_to_tick(i32)`: validates keyframe via `0x38a2e0` and stores to `0x13d4420`.
    pub const SAVED_FILM_SEEK_TO_TICK: u32 = 0x214d50;
    /// `saved_film_toggle_pause_step()`: sets `0x13d4410 = 1` and invokes `0x215af0` -> `0x4f9080`.
    pub const SAVED_FILM_TOGGLE_PAUSE_STEP: u32 = 0x215050;
    pub const SAVED_FILM_DISPATCH_PAUSE_STEP: u32 = 0x215af0;
    /// `saved_film_open_file` (1,350 B): formats `%s.film`, opens into `0x13d3858`, notifies `Host[43]` slot 1.
    pub const SAVED_FILM_OPEN_FILE: u32 = 0x214320;
    /// `saved_film_close_file`: notifies `Host[43]` slot 3.
    pub const SAVED_FILM_CLOSE_FILE: u32 = 0x214960;
    /// `sf_history.blob` reader/writer (929 B) using `Host[25]` (`+0xc8`).
    pub const SAVED_FILM_HISTORY_IO: u32 = 0x213724;
    /// Saved film `game_event` stream encoder/decoder (791 B).
    pub const SAVED_FILM_GAME_EVENT_IO: u32 = 0x213fd5;
    /// `"reach saved film"` header builder & file initializer (2,928 B).
    pub const SAVED_FILM_HEADER_BUILD: u32 = 0x385f30;
    /// `.film` container reader/writer (2,769 B).
    pub const SAVED_FILM_CONTAINER_IO: u32 = 0x387cd0;
    /// Keyframe / chapter snapshot lookup (1,159 B): scans keyframes `<= current_tick` (`0x13b3c68`).
    pub const SAVED_FILM_KEYFRAME_LOOKUP: u32 = 0x38a2e0;
    /// `sf_snippet.film` clip exporter (2,688 B) via `Host[25]`.
    pub const SAVED_FILM_SNIPPET_EXPORT: u32 = 0x38b810;
    /// Live match film recorder / session capture (7,131 B): writes `%s\\%s_%s.temp`, notifies `Host[43]` slot 2.
    pub const SAVED_FILM_LIVE_RECORDER: u32 = 0x4d7570;
    /// `.rdata` `g_game_systems` table slot pointing to `SAVED_FILM_LIVE_RECORDER` (`0x4d7570`).
    pub const SIM_INIT_NEW_MAP_TABLE_SLOT: u32 = 0x83a648;
    /// `simulation_dispose_from_old_map`: calls `0x4dc920` -> `0x214960` to finalize `.temp` -> `.film`.
    pub const SIM_DISPOSE_OLD_MAP: u32 = 0x4d9150;
    /// `.rdata` `g_game_systems` table slot pointing to `SIM_DISPOSE_OLD_MAP` (`0x4d9150`).
    pub const SIM_DISPOSE_OLD_MAP_TABLE_SLOT: u32 = 0x83a650;
    /// `simulation_close_saved_film`: invokes `saved_film_close_file` (`0x214960`) and clears active recording flag.
    pub const SIM_CLOSE_SAVED_FILM: u32 = 0x4dc920;

    // Traced CU4 `.film` BLF header, record framing, and `simulation_update` stream RVAs
    /// Initializes `_blf`, `chdr`, `athr`, `flmh`, `ssig`, and `flmd` chunk headers inside the `0x1f9b8`-byte header.
    pub const BLF_SAVED_FILM_HEADER_INIT: u32 = 0x205af0;
    /// Initializes `_blf` (48 B) + `chdr` (704 B) BLF envelope chunks.
    pub const BLF_CHDR_INIT: u32 = 0x205c20;
    /// `game_options` structural validator (`mode`, `simulation`, `tick_rate`, `scenario_path`, `game_engine`).
    pub const GAME_OPTIONS_VALIDATE: u32 = 0x208cb0;
    /// Bob Jenkins `lookup3::hashlittle` used to hash `.film` gamestate keyframe payloads (seed `0xffff_ffff`).
    pub const JENKINS_HASHLITTLE: u32 = 0x2f0d10;
    /// Reads and decodes a `SimulationUpdate` stream record (`type == 0`, `1..=0x10000` B).
    pub const SAVED_FILM_READ_UPDATE: u32 = 0x385b60;
    /// Reads and verifies a `GamestateHeader` (`type == 1`) + payload + `GamestateFooter` (`type == 2`).
    pub const SAVED_FILM_READ_GAMESTATE: u32 = 0x385d2b;
    /// Encodes and writes a `SimulationUpdate` stream record (`type == 0`).
    pub const SAVED_FILM_WRITE_UPDATE: u32 = 0x386aa0;
    /// Writes a `GamestateHeader` (`type == 1`) + payload + `GamestateFooter` (`type == 2`).
    pub const SAVED_FILM_WRITE_GAMESTATE: u32 = 0x386e90;
    /// Reads a `GamestateAuxBuffer` (`type == 3`) stream record.
    pub const SAVED_FILM_READ_AUX_BUFFER: u32 = 0x3874f2;
    /// Validates `flmd` length, `game_options`, and film tick length inside the `0x1f9b8`-byte header.
    pub const SAVED_FILM_VALIDATE_HEADER: u32 = 0x3888c0;
    /// `c_simulation_update` bitstream encoder.
    pub const SIMULATION_UPDATE_ENCODE: u32 = 0x510ca0;
    /// `c_simulation_update` bitstream decoder (outer masks + extension slots).
    pub const SIMULATION_UPDATE_DECODE: u32 = 0x511170;
    /// `c_simulation_update` core section decoder (tick, `PlayerAction` array, bookkeeping & game queues).
    pub const SIMULATION_UPDATE_CORE_DECODE: u32 = 0x511a40;
    /// `player_action` bitstream encoder (`0xb0`-byte action frame).
    pub const PLAYER_ACTION_ENCODE: u32 = 0x50f2f0;
    /// `player_action` bitstream decoder (`yaw`, `pitch`, throttle, triggers, requests).
    pub const PLAYER_ACTION_DECODE: u32 = 0x50fca0;
    /// Decodes 5-bit quantized `(throttle_x, throttle_y)` + optional analog throttle.
    pub const PLAYER_ACTION_THROTTLE_DECODE: u32 = 0x5122c0;
    /// Decodes trailing aim-assist / target fields inside `player_action`.
    pub const PLAYER_ACTION_AIM_ASSIST_DECODE: u32 = 0x27b470;
    /// Decodes optional camera override inside `simulation_update`.
    pub const SIMULATION_UPDATE_CAMERA_DECODE: u32 = 0x510bf0;
    /// 15-entry `c_simulation_queue` element kind jump table (`1..=15`).
    pub const SIMULATION_QUEUE_DISPATCH_TABLE: u32 = 0x500858;
    /// `c_simulation_update` per-player prediction decoder (stride `0x9c`).
    pub const PLAYER_PREDICTION_DECODE: u32 = 0x565d90;
    /// `c_simulation_queue` kind `9`: `PlayerConfiguration` add/update/swap.
    pub const SIMULATION_QUEUE_PLAYER_CONFIG: u32 = 0x4ff5da;
    /// `player_configuration` client payload decoder (gamertag, XUID, appearance, desired team).
    pub const PLAYER_CONFIG_CLIENT_DECODE: u32 = 0x514190;
    /// `player_configuration` host payload decoder (display name, authoritative team).
    pub const PLAYER_CONFIG_HOST_DECODE: u32 = 0x514590;
    /// `player_appearance` bitstream decoder (colors, gender, armor, emblem, service tag).
    pub const PLAYER_APPEARANCE_DECODE: u32 = 0x514e00;
    /// `player_service_tag` decoder (4 × 8-bit indices into 14-range Unicode table `0x8c0de0`).
    pub const PLAYER_SERVICE_TAG_DECODE: u32 = 0x515190;

    // Runtime globals
    /// `f32` maximum Theater playback speed constant (`3.0f`).
    pub const C_MAX_PLAYBACK_SPEED: u32 = 0x08f2c54;
    /// `i32` current playback tick.
    pub const G_CURRENT_PLAYBACK_TICK: u32 = 0x13b3c68;
    /// `i32` active film open state (`-1` = closed, `0` = open).
    pub const G_FILM_OPEN_STATE: u32 = 0x13b3e88;
    /// Saved film stream controller struct.
    pub const G_SAVED_FILM_MANAGER: u32 = 0x13d3858;
    /// Active film `'filo'` (`0x66696c6f`) file reference (`0x118` B).
    pub const G_SAVED_FILM_FILO: u32 = 0x13d3a20;
    /// `f32` active playback speed (`0.0..=3.0`).
    pub const G_PLAYBACK_SPEED: u32 = 0x13d440c;
    /// `u8` playback paused / blocked flag.
    pub const G_PLAYBACK_PAUSED_FLAG: u32 = 0x13d4410;
    /// `u8` playback seeking / transition flag.
    pub const G_PLAYBACK_SEEKING_FLAG: u32 = 0x13d4412;
    /// `i32` requested keyframe seek target tick (`0x214d50`).
    pub const G_SEEK_TARGET_TICK: u32 = 0x13d4420;
    /// `i32` playback gate / end tick (`-1` = none).
    pub const G_PLAYBACK_END_TICK: u32 = 0x13d4428;
    /// `u8` saved film open options flag.
    pub const G_SAVED_FILM_OPTIONS_FLAG: u32 = 0x13d4460;
}

/// RVAs in `HaloCampaignEvolved.exe` (image base `0x1_4000_0000`) for `/Script/BlamSavedFilm`.
pub mod exe {
    /// UE5 `Host[43]` (`SavedFilmStorage`) 4-slot vtable inside `/Script/BlamSavedFilm`.
    pub const HOST43_SAVED_FILM_VTABLE: u32 = 0x0c14c340;
    /// `Host[43]` slot 0: destructor.
    pub const HOST43_DESTRUCTOR: u32 = 0x7b38400;
    /// `Host[43]` slot 1: `OnSavedFilmOpenedForRead` (enqueues delegate event type `0` `{FString name, f32 duration}`).
    pub const HOST43_ON_OPENED_FOR_READ: u32 = 0x7a1dfe0;
    /// `Host[43]` slot 2: `OnSavedFilmOpenedForWrite` (enqueues delegate event type `1` `{FString name}`).
    pub const HOST43_ON_OPENED_FOR_WRITE: u32 = 0x7a1e160;
    /// `Host[43]` slot 3: `OnSavedFilmClosed` (enqueues delegate event type `2`).
    pub const HOST43_ON_CLOSED: u32 = 0x7a1e2d0;
}
