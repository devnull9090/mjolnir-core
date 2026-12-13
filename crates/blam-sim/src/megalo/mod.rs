//! Clean-room Rust model of Halo: Campaign Evolved (CU4)'s four-engine
//! hierarchy (`Sandbox`, `Megalo`, `Campaign`, `Survival`) and the Reach/MCC
//! Megalo virtual machine (106 actions, 17 conditions, 6 trigger execution
//! modes, 7 entry points, and the 28-byte UE5 incident payload).
//!
//! All addresses and behaviour are traced in `docs/engine_megalo.md`.

pub mod engines;
pub mod executor;
pub mod rvas;
pub mod vm;

pub use engines::{
    EngineSlotRelation, EngineVtableSlot, GameEngineSpec, ENGINE_VTABLE_MATRIX,
    ENGINE_VTABLE_SLOT_COUNT, GAME_ENGINE_SPECS,
};
pub use executor::{
    MegaloAction, MegaloCompareOp, MegaloCondition, MegaloNumRef, MegaloObjectSnapshot,
    MegaloPlayerSnapshot, MegaloTimerRef, MegaloTrigger, MegaloTriggerRole, MegaloVm,
    MegaloWorldBridge,
};
pub use vm::{
    BlamIncidentPayload, MegaloActionSpec, MegaloButtonIndex, MegaloButtonSlotSpec,
    MegaloConditionSpec, MegaloEntryPoint, TriggerExecutionMode, MEGALO_ACTIONS,
    MEGALO_ACTION_COUNT, MEGALO_BUTTON_SLOTS, MEGALO_CONDITIONS, MEGALO_CONDITION_COUNT,
    MEGALO_EMPTY_ACTION_IDS,
};
