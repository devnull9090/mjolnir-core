//! Clean-room Rust model of Halo: Campaign Evolved's AI behavior tree
//! (`g_behavior_names[221]` at `0x992bc0`), 256-bit character behavior mask
//! (`0x16e470`), all 35 named AI TLS structures (`ai_initialize` `0x07e5f0`), and
//! AI task/evaluator enums.
//!
//! Every constant, RVA, and algorithm matches `docs/engine_ai_behavior.md` (CU4).

pub mod behaviors;
pub mod rvas;
pub mod tables;

pub use behaviors::{
    find_behavior_index, is_behavior_category_header, AiBehaviorMask, AiEvaluatorMode,
    AiTaskStatus, AI_BEHAVIOR_CATEGORY_COUNT, AI_BEHAVIOR_CONCRETE_COUNT, AI_BEHAVIOR_NAMES,
    AI_BEHAVIOR_TOTAL_COUNT,
};
pub use tables::{
    AiTableKind, AiTlsTableSpec, AI_ACTOR_DATUM_SIZE, AI_ACTOR_MAX_COUNT, AI_SQUAD_DATUM_SIZE,
    AI_SQUAD_MAX_COUNT, AI_TLS_TABLE_SPECS,
};
