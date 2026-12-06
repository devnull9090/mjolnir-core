//! Verified CU4 RVAs in `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`])
//! for the HaloScript VM, symbol tables, thread pools, and console runtime.

/// Symbol tables (`1,695` functions + `1,475` external globals = `3,170` = `0xc62`).
pub mod tables {
    /// `hs_function_table[1695]` (`1,270` live / `425` stubbed to `0x1b2430`).
    pub const HS_FUNCTION_TABLE: u32 = 0x81ba20;
    /// `hs_external_globals[1475]` (`197` backed / `1,278` unbacked).
    pub const HS_EXTERNAL_GLOBALS_TABLE: u32 = 0x7ee540;
    /// `hs_type_names[69]` ASCII value-type names (`0..=68`).
    pub const HS_TYPE_NAMES: u32 = 0x9aa1c0;
    /// `hs_formatters[69]` per-type value formatters.
    pub const HS_FORMATTERS: u32 = 0x81f760;
    /// `hs_script_type_names[6]` (`startup`, `dormant`, `continuous`, `static`, `command_script`, `stub`).
    pub const HS_SCRIPT_TYPE_NAMES: u32 = 0x9aa180;
}

/// Core HaloScript VM, compiler, and console evaluation entry points.
pub mod runtime {
    /// Allocates `script node` (`0x10c36e0`), `object list header`, `det hs thread` (`TLS+0x360`),
    /// `non-det hs thread` (`TLS+0x350`), and `hs globals` (`TLS+0x2f0`).
    pub const HS_INITIALIZE: u32 = 0x1f4a9c;
    /// Global pointer to the `script node` (`0x18` B × 64,512) data array.
    pub const G_SCRIPT_NODE_ARRAY: u32 = 0x10c36e0;
    /// `hs_shell_execute`: checks `"determinize "` / `"undeterminize "` prefixes and calls `0x1f8b30`.
    pub const HS_SHELL_EXECUTE: u32 = 0x1f8710;
    /// `hs_compile_and_evaluate` (inner): parses (`0x34b330`) and runs one line with out value/type.
    pub const HS_COMPILE_AND_EVALUATE: u32 = 0x1f8b30;
    /// Input normalizer invoked at the head of `hs_compile_and_evaluate`.
    pub const HS_NORMALIZE_CONSOLE_LINE: u32 = 0x1f8470;
    /// Expression parser invoked by `hs_compile_and_evaluate`.
    pub const HS_COMPILE_EXPRESSION: u32 = 0x34b330;
    /// Default argument parser shared by 1,660 standard HS functions (`+0x18`).
    pub const HS_STANDARD_PARSE: u32 = 0x3504a0;
    /// `hs_evaluate(thread, expr_handle, destination, out_value)`: pushes `0x14`-byte frame (`0x1fe910`).
    pub const HS_EVALUATE: u32 = 0x1fde10;
    /// `hs_destination_pointer_resolve(thread, dest)`: resolves Null/Stack/Global/ThreadResult.
    pub const HS_DESTINATION_RESOLVE: u32 = 0x1fe080;
    /// `hs_return(i32 thread_handle, i32 value)`: bit-15 thread pool lookup + stack frame return.
    pub const HS_RETURN: u32 = 0x1fe100;
    /// `hs_stack_push(thread)` (`0x1fe910`) & `hs_stack_pop(thread)` (`0x1fe9c0`).
    pub const HS_STACK_PUSH: u32 = 0x1fe910;
    pub const HS_STACK_POP: u32 = 0x1fe9c0;
    /// `hs_arguments_evaluate(thread, count, types, init) -> i32*`.
    pub const HS_ARGUMENTS_EVALUATE: u32 = 0x1feca0;
    /// Thread stack frame allocator called by `hs_arguments_evaluate`.
    pub const HS_THREAD_STACK_ALLOC: u32 = 0x1fea30;
    /// Thread scheduler / tick loop checking `sleep_until` (`+0x0c`) and `flags` (`+0x21 & 0x40`).
    pub const HS_THREAD_TICK: u32 = 0x1fdb27;

    // Shared compiled-out stubs
    /// Shared 425-function stub evaluator (`mov ecx, edx; xor edx, edx; jmp hs_return`).
    pub const HS_STUB_EVALUATE_VOID: u32 = 0x1b2430;
    /// Secondary shared stub evaluator (38 functions).
    pub const HS_STUB_EVALUATE_SECONDARY: u32 = 0x1b1c10;
    /// Tertiary shared no-op evaluator (15 functions, including `tag_load_force` / `tag_unload_force`).
    pub const HS_STUB_EVALUATE_NOOP: u32 = 0x1b1bb0;

    // Compiler / console capture globals (used by native/blam_console/mjolnir_blam_console.c)
    pub const G_SHELL_DEFAULT_DETERMINISTIC: u32 = 0x182d1d0;
    pub const G_CONSOLE_OUT_SIZE: u32 = 0x2c2ef14;
    pub const G_CONSOLE_OUT_BUF: u32 = 0x2c2ef18;
    pub const G_COMPILE_ERR_MSG: u32 = 0x18327f0;
    pub const G_COMPILE_ERR_OFFSET: u32 = 0x18327f8;
    pub const STR_PREFIX_DETERMINIZE: u32 = 0x81f3b8;
    pub const STR_PREFIX_UNDETERMINIZE: u32 = 0x81f3c8;
    pub const STR_ANCHOR_SLEEP_UNTIL: u32 = 0x7f14c0;
}
