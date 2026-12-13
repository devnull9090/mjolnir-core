//! Clean-room Rust model of Halo: Campaign Evolved (CU4) network transport,
//! 48-message protocol, channel close / view kill diagnostics, congestion
//! control, world inactivity drop logic, and all 30 entity / 71 event
//! replication definitions.
//!
//! All addresses and behaviour are traced in `docs/engine_replication.md` and
//! `docs/engine_network_drops.md`.

pub mod biped_codec;
pub mod drops;
pub mod engine;
pub mod entities;
pub mod events;
pub mod game_engine_codec;
pub mod messages;
pub mod motion;
pub mod rvas;
pub mod vehicle_codec;

pub use biped_codec::{
    BipedActionModePayload, BipedExtensionState, BipedMountState, BipedWeaponInventoryEntry,
    BipedWeaponSlotState, UnitAiStateRef, UnitAnimationState, UnitControlState, UnitExtensionState,
    UnitSyncActionState, WeaponSetSelection, BIPED_SECTION_STARTS, BIPED_STATE_SIZE_BYTES,
    UNIT_STATE_SIZE_BYTES,
};
pub use drops::{
    ChannelCloseReason, CongestionState, InactivityAction, SimulationViewMode,
    SimulationViewStateMachine, SimulationViewType, ViewKillReason, evaluate_world_inactivity,
};
pub use engine::{
    ReplicatedEntityDelta, ReplicatedSimEvent, ReplicationPacket, ReplicationViewSession,
};
pub use entities::{SimulationEntitySpec, SimulationEntityType, SIMULATION_ENTITIES};
pub use events::{SimulationEventSpec, SimulationEventType, SIMULATION_EVENTS};
pub use game_engine_codec::{
    CustomEngineGlobalsDelta, GameEnginePlayerDelta, MegaloHudWidgetDelta,
    SandboxEngineGlobalsDelta, CUSTOM_ENGINE_GLOBALS_SIZE_BYTES, GAME_ENGINE_PLAYER_SECTION_STARTS,
    GAME_ENGINE_PLAYER_SIZE_BYTES, SANDBOX_ENGINE_GLOBALS_SIZE_BYTES,
};
pub use messages::{
    ConnectClosedMessage, MessageDeliveryPath, NetworkMessageSpec, NetworkMessageType,
    NETWORK_MESSAGES,
};
pub use motion::{
    decode_aim_strength_4bit, decode_angle_12bit, decode_throttle_5bit, decode_trigger_5bit,
    encode_aim_strength_4bit, encode_angle_12bit, encode_throttle_5bit, encode_trigger_5bit,
    reconcile_predicted_position, AimAssistTarget, ControlViewMotionEnvelope, PlayerMotionUpdate,
    AIM_STRENGTH_4BIT_STEP, ANGLE_12BIT_BIAS, ANGLE_12BIT_SCALE, ANGLE_12BIT_STEP,
    PLAYER_MOTION_SLOT_SIZE, PREDICTION_FEEDBACK_SLOT_SIZE, THROTTLE_DECODE_BIAS,
    THROTTLE_DECODE_STEP, TRIGGER_DECODE_STEP,
};
pub use vehicle_codec::{
    VehicleExtensionState, VehiclePrimaryState, VehicleSeatRates, VEHICLE_SECTION_STARTS,
    VEHICLE_STATE_SIZE_BYTES,
};
