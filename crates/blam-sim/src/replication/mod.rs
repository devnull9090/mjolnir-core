//! Clean-room Rust model of Halo: Campaign Evolved (CU4) network transport,
//! 48-message protocol, channel close / view kill diagnostics, congestion
//! control, world inactivity drop logic, and all 30 entity / 71 event
//! replication definitions.
//!
//! All addresses and behaviour are traced in `docs/engine_replication.md` and
//! `docs/engine_network_drops.md`.

pub mod drops;
pub mod engine;
pub mod entities;
pub mod events;
pub mod messages;
pub mod rvas;

pub use drops::{
    ChannelCloseReason, CongestionState, InactivityAction, SimulationViewMode,
    SimulationViewStateMachine, SimulationViewType, ViewKillReason, evaluate_world_inactivity,
};
pub use engine::{
    ReplicatedEntityDelta, ReplicatedSimEvent, ReplicationPacket, ReplicationViewSession,
};
pub use entities::{SimulationEntitySpec, SimulationEntityType, SIMULATION_ENTITIES};
pub use events::{SimulationEventSpec, SimulationEventType, SIMULATION_EVENTS};
pub use messages::{
    ConnectClosedMessage, MessageDeliveryPath, NetworkMessageSpec, NetworkMessageType,
    NETWORK_MESSAGES,
};
