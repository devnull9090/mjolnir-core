//! Clean-room Rust model of Halo: Campaign Evolved's HaloScript (HSC) VM and
//! console runtime (`hs_function_table` `0x81ba20`, `hs_external_globals`
//! `0x7ee540`, all 69 value types, all 6 script types, all 35 special forms,
//! dual deterministic / non-deterministic thread pools, and `hs_shell_execute`).
//!
//! Every constant and layout matches `docs/engine_haloscript.md` (CU4).

pub mod bytecode;
pub mod eval;
pub mod rvas;
pub mod vm;

pub use bytecode::{
    HsBinaryHandle, HsBinaryScriptMeta, HsNodeKind, HsSyntaxTable, HS_BINARY_MAX_DEPTH,
    HS_FREE_SLOT_FILL,
};
pub use eval::{
    parse_hs_command, parse_hs_program, HsExpr, HsExternHost, HsParseError, HsScriptDef,
    HsStepOutcome, HsValue, HsVm, HsVmThread, HsVmThreadState, NullHsHost,
};
pub use vm::{
    decode_hs_destination, decode_thread_handle, hs_node_flags, hs_thread_offsets,
    parse_shell_determinism_prefix, walk_hs_thread_stack, HsDestinationTarget, HsScriptType,
    HsSpecialFormSpec, HsStackFrame, HsSyntaxNode, HsThreadPool, HsValueTypeSpec,
    ShellDeterminismPrefix, DET_HS_THREAD_MAX, HS_CONSOLE_TOTAL_ENTRIES, HS_EXTERNAL_GLOBAL_BACKED,
    HS_EXTERNAL_GLOBAL_COUNT, HS_EXTERNAL_GLOBAL_UNBACKED, HS_FUNCTION_COUNT, HS_FUNCTION_LIVE,
    HS_FUNCTION_STUBBED, HS_GLOBALS_MAX, HS_SCENARIO_GLOBAL_SLOT_BIAS, HS_SCRIPT_TYPE_COUNT,
    HS_SPECIAL_FORMS, HS_SPECIAL_FORM_COUNT, HS_STACK_FRAME_SIZE, HS_STRING_DATA_RESERVE,
    HS_SYNTAX_NODE_MAX, HS_SYNTAX_NODE_SIZE, HS_THREAD_SIZE, HS_THREAD_STACK_SIZE, HS_VALUE_TYPES,
    HS_VALUE_TYPE_COUNT, NONDET_HS_THREAD_MAX,
};
