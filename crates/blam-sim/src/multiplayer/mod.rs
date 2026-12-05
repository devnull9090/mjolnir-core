//! Clean-room Rust model of Halo: Campaign Evolved (CU4) multiplayer sessions,
//! session parameters, life-cycle state machine, per-mode player caps, and
//! game-start validation.
//!
//! All addresses and behaviour are traced in `docs/engine_multiplayer.md`.

pub mod lifecycle;
pub mod parameters;
pub mod rvas;
pub mod session;

pub use lifecycle::{LifeCycleState, LifeCycleStateMachine, LifeCycleStateSpec, LIFE_CYCLE_STATES};
pub use parameters::{
    ParameterAccess, SessionParameterId, SessionParameterSpec, SESSION_PARAMETERS,
};
pub use session::{
    GameEngineType, GameStartError, GameStartRequest, NetworkConfigDefaults, SessionClass,
    SessionState, SessionType, SimulationProtocol, UiGameMode, CU4_NETWORK_CONFIG,
    validate_game_start,
};
