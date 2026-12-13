//! Clean-room Rust model of Halo: Campaign Evolved's Saved Film / Theater
//! recording and deterministic playback engine across both
//! `HaloSimulation_tag_release.dll` (`0x213678..0x2161c0`,
//! `0x385000..0x38c000`, `0x4d7570`) and UE5 `/Script/BlamSavedFilm`
//! (`Host[43]`, `exe+0x0c14c340`).
//!
//! Every constant and state rule matches `docs/engine_theater.md` (CU4).

pub mod film;
pub mod runner;
pub mod rvas;
pub mod stream;

pub use film::{
    clamp_playback_speed, evaluate_replay_upload_policy, inspect_saved_film_header,
    Host43SlotSpec, ReplayBookmark, ReplayBookmarkSet, ReplayUploadDecision, ReplayUploadPolicy,
    SavedFilmConsoleCommandSpec, SavedFilmControlState, SavedFilmHeaderSummary, SavedFilmMode,
    TheaterBootConfig, DEFAULT_AUTO_UPLOAD_MAX_BYTES, FILO_SIGNATURE,
    GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET, GAME_OPTIONS_SAVED_FILM_MODE_OFFSET,
    HOST43_SAVED_FILM_SLOTS, HOST43_SLOT_COUNT, MAX_HUB_REPLAY_BYTES, MAX_PLAYBACK_SPEED,
    MAX_REPLAY_BOOKMARKS, MIN_AUTO_UPLOAD_DURATION_MS, MIN_PLAYBACK_SPEED,
    SAVED_FILM_CONSOLE_COMMANDS, SAVED_FILM_GAME_OPTIONS_BYTES, SAVED_FILM_GAME_OPTIONS_OFFSET,
    SAVED_FILM_HEADER_BYTES, SAVED_FILM_MAGIC,
};
pub use runner::{
    build_synthetic_demo_film, replay_film_in_world, replay_film_with_vms, FilmPlayerSummary,
    FilmReplayConfig, FilmReplayReport, FilmTimelineEvent, FilmTimelineEventKind,
};
pub use stream::{
    decode_player_configuration_queue_element, jenkins_hashlittle, player_control_flag,
    FilmStreamRecord, PlayerAction, PlayerActionRequest, SavedFilmDocument, SavedFilmHeader,
    SavedFilmMarker, SavedFilmPlayerInfo, SimulationCameraOverride, SimulationQueueElement,
    SimulationQueueKind, SimulationUpdate, GAMESTATE_FOOTER_RECORD_BYTES, GAMESTATE_HASH_INITVAL,
    GAMESTATE_HEADER_RECORD_BYTES, MAX_FLMH_MARKERS, MAX_QUEUE_BYTES, MAX_QUEUE_ELEMENTS,
    MAX_SIM_UPDATE_BYTES, QUEUE_ELEMENT_HEADER_OVERHEAD,
};
