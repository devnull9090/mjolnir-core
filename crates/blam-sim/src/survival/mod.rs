//! Clean-room Rust model of Halo: Campaign Evolved's Survival (Firefight) game
//! engine (`g_game_engines[4]`, `c_survival_game_engine`, vtable `0x845388`)
//! and the simulation's multiplayer AI placement, allegiance, team-pair,
//! perception, and Havok proxy gates.
//!
//! Every constant and algorithm matches `docs/engine_survival_and_ai.md` (CU4).

pub mod ai_gates;
pub mod engine;
pub mod runtime;
pub mod rvas;

pub use ai_gates::{
    allows_ai_place_in_stock_cu4, evaluate_ai_perception_hostility,
    remaining_ai_havok_proxy_budget, GameOptionsMode, UnitTeamPair, HAVOK_PROXIES_MAX_COUNT,
    MAX_CAMPAIGN_TEAMS,
};
pub use engine::{
    allows_survival_respawn, survival_globals_offsets, SurvivalVtableOverride, ACTIVE_SKULLS_MASK,
    FIREFIGHT_LEVELS_MAX, SURVIVAL_DIRTY_BIT_CORE_STATE, SURVIVAL_DIRTY_BIT_TEAM_RECORDS,
    SURVIVAL_ENGINE_INDEX, SURVIVAL_GLOBALS_SIZE, SURVIVAL_MAX_TEAMS, SURVIVAL_OVERRIDE_COUNT,
    SURVIVAL_VARIANT_INFINITE_LIVES_OFFSET, SURVIVAL_VARIANT_SIZE, SURVIVAL_VTABLE_OVERRIDES,
};
pub use runtime::{
    FirefightConfig, FirefightPhase, FirefightRuntime, SurvivalBootConfig, SurvivalSkull,
};
