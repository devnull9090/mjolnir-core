//! Clean-room Rust model of Halo: Campaign Evolved's AI behavior tree
//! (`g_behavior_names[221]` at `0x992bc0`), 256-bit character behavior mask
//! (`0x16e470`), all 35 named AI TLS structures (`ai_initialize` `0x07e5f0`), and
//! AI task/evaluator enums.
//!
//! Every constant, RVA, and algorithm matches `docs/engine_ai_behavior.md` (CU4).

pub mod behaviors;
pub mod command_scripts;
pub mod rvas;
pub mod tables;

pub use behaviors::{
    find_behavior_index, is_behavior_category_header, select_top_level_behavior, AiBehaviorMask,
    AiEvaluatorMode, AiTaskStatus, BehaviorNodeKind, CompositeBehaviorSpec,
    AI_BEHAVIOR_ACTION_COUNT, AI_BEHAVIOR_CATEGORY_COUNT, AI_BEHAVIOR_COMPOSITE_COUNT,
    AI_BEHAVIOR_CONCRETE_COUNT, AI_BEHAVIOR_CONCRETE_DEF_COUNT, AI_BEHAVIOR_DEF_ENTRY_STRIDE,
    AI_BEHAVIOR_IMPULSE_COUNT, AI_BEHAVIOR_NAMES, AI_BEHAVIOR_SUBSTATE_DECORATORS,
    AI_BEHAVIOR_SUBSTATE_DECORATOR_COUNT, AI_BEHAVIOR_TOTAL_COUNT, AI_COMBAT_STATUS_ACTIVE,
    AI_COMBAT_STATUS_ALERT, AI_COMBAT_STATUS_ASLEEP, AI_COMBAT_STATUS_BROKEN,
    AI_COMBAT_STATUS_IDLE, AI_COMBAT_STATUS_UNINSPECTED, AI_COMPOSITE_BEHAVIORS,
};
pub use command_scripts::{
    cs_atom_spec, cs_script_offsets, CommandScriptState, CsAbortPolicy, CsAtomChannel, CsAtomSlot,
    CsAtomSpec, CS_ATOM_CHANNELS_OFFSET, CS_ATOM_CHANNEL_COUNT, CS_ATOM_FLAG_ACTIVE,
    CS_ATOM_FLAG_BLOCKING, CS_ATOM_OPCODE_COUNT, CS_ATOM_SLOT_SIZE, CS_ATOM_SPECS,
    CS_SCRIPT_DATA_SIZE,
};
pub use tables::{
    AiTableKind, AiTlsTableSpec, AI_ACTOR_DATUM_SIZE, AI_ACTOR_MAX_COUNT, AI_SQUAD_DATUM_SIZE,
    AI_SQUAD_MAX_COUNT, AI_TLS_TABLE_SPECS,
};
