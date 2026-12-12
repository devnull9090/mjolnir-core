//! Clean-room Rust model of Halo: Campaign Evolved's Saved Film / Theater
//! recording and deterministic playback engine across both
//! `HaloSimulation_tag_release.dll` (`0x213678..0x2161c0`,
//! `0x385000..0x38c000`, `0x4d7570`) and UE5 `/Script/BlamSavedFilm`
//! (`Host[43]`, `exe+0x0c14c340`).
//!
//! Every constant and state rule matches `docs/engine_theater.md` (CU4).

pub mod film;
pub mod rvas;

pub use film::{
    clamp_playback_speed, Host43SlotSpec, SavedFilmConsoleCommandSpec, SavedFilmControlState,
    SavedFilmMode, FILO_SIGNATURE, GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET,
    GAME_OPTIONS_SAVED_FILM_MODE_OFFSET, HOST43_SAVED_FILM_SLOTS, HOST43_SLOT_COUNT,
    MAX_PLAYBACK_SPEED, MIN_PLAYBACK_SPEED, SAVED_FILM_CONSOLE_COMMANDS,
};
