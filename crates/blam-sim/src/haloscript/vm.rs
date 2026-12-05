//! Exact CU4 HaloScript VM structures, all 69 value types (`0x9aa1c0`), all 6
//! script types (`0x9aa180`), all 35 special forms (`0..=34`), bit-15 thread
//! pool dispatch (`0x1fe100`), and `"determinize "` / `"undeterminize "`
//! shell prefix parsing (`0x1f8710`).

/// Total HaloScript functions in `hs_function_table` (`0x81ba20`).
pub const HS_FUNCTION_COUNT: usize = 1695;
/// Live HaloScript functions in CU4 (`evaluate != 0x1b2430`).
pub const HS_FUNCTION_LIVE: usize = 1270;
/// Compiled-out HaloScript functions pointing to shared stub `0x1b2430`.
pub const HS_FUNCTION_STUBBED: usize = 425;

/// Total external globals in `hs_external_globals` (`0x7ee540..0x7f1358`).
pub const HS_EXTERNAL_GLOBAL_COUNT: usize = 1475;
/// External globals backed by live `.data`/`.bss` storage in CU4.
pub const HS_EXTERNAL_GLOBAL_BACKED: usize = 197;
/// External globals with `NULL` storage pointer in CU4.
pub const HS_EXTERNAL_GLOBAL_UNBACKED: usize = 1278;

/// Exact sum `HS_FUNCTION_COUNT + HS_EXTERNAL_GLOBAL_COUNT = 3,170 = 0xc62`,
/// matching `Primary[5]` (`GetConsoleCommandList`, `dll+0x008b00`).
pub const HS_CONSOLE_TOTAL_ENTRIES: usize = HS_FUNCTION_COUNT + HS_EXTERNAL_GLOBAL_COUNT;

/// Total HS value types (`0..=68`) in `hs_type_names` (`0x9aa1c0`).
pub const HS_VALUE_TYPE_COUNT: usize = 69;

/// Total HS script declaration types (`0..=5`) in `hs_script_type_names` (`0x9aa180`).
pub const HS_SCRIPT_TYPE_COUNT: usize = 6;

/// Number of special forms (`indices 0..=34`, `flags = 0x2`) at the head of `0x81ba20`.
pub const HS_SPECIAL_FORM_COUNT: usize = 35;

/// Exact byte size of one `hs_syntax_datum` node (`script node`, max 64,512).
pub const HS_SYNTAX_NODE_SIZE: usize = 0x18;
pub const HS_SYNTAX_NODE_MAX: usize = 0xfc00; // 64,512

/// Trailing runtime reserve in scenario `script string data` (`4,096` bytes).
pub const HS_STRING_DATA_RESERVE: usize = 0x1000;

/// Exact byte size of one `hs_thread` record (`det` and `non-det`).
pub const HS_THREAD_SIZE: usize = 0x52c;
/// Per-thread evaluation stack capacity (`+0x2c..+0x52c`).
pub const HS_THREAD_STACK_SIZE: usize = 0x500;
/// Maximum deterministic script threads (`det hs thread` at `TLS+0x360`).
pub const DET_HS_THREAD_MAX: usize = 320;
/// Maximum non-deterministic console threads (`non-det hs thread` at `TLS+0x350`).
pub const NONDET_HS_THREAD_MAX: usize = 4;
/// Maximum scenario `hs globals` slots (`TLS+0x2f0`, 8 B stride).
pub const HS_GLOBALS_MAX: usize = 4096;

/// Exact `0x18`-byte HaloScript syntax node (`script node`, `0x10c36e0`, `scnr+0x498`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct HsSyntaxNode {
    /// `+0x00`: Handle reuse generation counter (`0` on freed `0xBA`-filled slots).
    pub generation: u16,
    /// `+0x02`: Engine function index, script index, or global index.
    pub opcode: u16,
    /// `+0x04`: Value type index (`0..=68`).
    pub value_type: u16,
    /// `+0x06`: Node kind bitfield (see [`hs_node_flags`]).
    pub flags: u16,
    /// `+0x08`: Next sibling node handle (`0xFFFF_FFFF` = none).
    pub next_sibling: u32,
    /// `+0x0c`: Offset into `script string data` or source file.
    pub string_offset: u32,
    /// `+0x10`: First child handle for calls, or literal payload.
    pub data: u32,
    /// `+0x14`: 1-based source line number.
    pub line_number: u16,
    /// `+0x16`: Reserved (`0` in all shipped scenarios).
    pub reserved: u16,
}

/// Bit flags stored in `HsSyntaxNode::flags` (`+0x06`).
pub mod hs_node_flags {
    pub const PRIMITIVE: u16 = 1 << 0;
    pub const SCRIPT_INDEX: u16 = 1 << 1;
    pub const VARIABLE: u16 = 1 << 2;
    pub const PERMANENT: u16 = 1 << 3;
    pub const PARAMETER: u16 = 1 << 4;
}

/// Exact byte size of one `hs_stack_frame` header inside `hs_thread + 0x2c..+0x52c`
/// (`0x1fe910`, `0x1fe9c0`, `0x1fea30`).
pub const HS_STACK_FRAME_SIZE: usize = 0x14;
/// Slot offset added to scenario global indices in `hs_globals` (`0x1fe0b2`: `0x5c3 = 1,475`).
pub const HS_SCENARIO_GLOBAL_SLOT_BIAS: usize = HS_EXTERNAL_GLOBAL_COUNT;

/// Exact `0x14`-byte HaloScript stack frame header pushed inside `hs_thread + 0x2c`
/// (`0x1fe910` push, `0x1fe9c0` pop, `0x1fea30` local allocation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct HsStackFrame {
    /// `+0x00`: Saved `hs_syntax_datum` PC handle (`0xFFFF_FFFF` when initialized).
    pub expression_index: u32,
    /// `+0x04`: Scenario script index (`-1` when not a script-call frame).
    pub script_index: i32,
    /// `+0x08`: Packed `hs_destination_pointer` (`0x1fe080`: low `i16` kind, high `i16` payload).
    pub destination: u32,
    /// `+0x0c`: Stack-relative byte offset of script parameter array (`-1` if none).
    pub parameters_offset: i16,
    /// `+0x0e`: Stack-relative byte offset of caller frame (`thread + 0x14` restored on pop).
    pub parent_frame_offset: i16,
    /// `+0x10`: Bytes allocated inside this frame by `hs_thread_stack_alloc` (`0x1fea30`).
    pub size: i16,
    /// `+0x12`: Alignment padding (`0` in `0x1fe984`).
    pub reserved: u16,
}

impl HsStackFrame {
    pub fn from_le_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HS_STACK_FRAME_SIZE {
            return None;
        }
        let u16at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
        let i16at = |o: usize| i16::from_le_bytes([bytes[o], bytes[o + 1]]);
        let u32at = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let i32at = |o: usize| i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        Some(Self {
            expression_index: u32at(0x00),
            script_index: i32at(0x04),
            destination: u32at(0x08),
            parameters_offset: i16at(0x0c),
            parent_frame_offset: i16at(0x0e),
            size: i16at(0x10),
            reserved: u16at(0x12),
        })
    }

    pub fn to_le_bytes(&self) -> [u8; HS_STACK_FRAME_SIZE] {
        let mut out = [0u8; HS_STACK_FRAME_SIZE];
        out[0x00..0x04].copy_from_slice(&self.expression_index.to_le_bytes());
        out[0x04..0x08].copy_from_slice(&self.script_index.to_le_bytes());
        out[0x08..0x0c].copy_from_slice(&self.destination.to_le_bytes());
        out[0x0c..0x0e].copy_from_slice(&self.parameters_offset.to_le_bytes());
        out[0x0e..0x10].copy_from_slice(&self.parent_frame_offset.to_le_bytes());
        out[0x10..0x12].copy_from_slice(&self.size.to_le_bytes());
        out[0x12..0x14].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }
}

/// Decoded return-value destination resolved by `hs_destination_pointer_resolve` (`0x1fe080`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HsDestinationTarget {
    /// `kind == 0`: discard return value (`nullptr`).
    Null,
    /// `kind == 1`: write to `thread + 0x2c + offset`.
    Stack { offset: i16 },
    /// `kind == 2`, bit 15 set: write to external global `index` (`0..1475`).
    ExternalGlobal { index: u16 },
    /// `kind == 2`, bit 15 clear: write to scenario global `index` at `hs_globals[index + 0x5c3]`.
    ScenarioGlobal { index: u16, table_slot: usize },
    /// `kind >= 3` or negative: write to `thread + 0x18` (thread result slot).
    ThreadResult,
}

/// Decodes a packed 32-bit `hs_destination_pointer` matching `0x1fe080..0x1fe0f2` bit-for-bit.
pub const fn decode_hs_destination(dest: u32) -> HsDestinationTarget {
    let kind = (dest & 0xffff) as i16;
    let payload = (dest >> 16) as u16;
    match kind {
        0 => HsDestinationTarget::Null,
        1 => HsDestinationTarget::Stack {
            offset: payload as i16,
        },
        2 => {
            let idx = payload & 0x7fff;
            if (payload & 0x8000) != 0 {
                HsDestinationTarget::ExternalGlobal { index: idx }
            } else {
                HsDestinationTarget::ScenarioGlobal {
                    index: idx,
                    table_slot: (idx as usize) + HS_SCENARIO_GLOBAL_SLOT_BIAS,
                }
            }
        }
        _ => HsDestinationTarget::ThreadResult,
    }
}

/// Walks a live `0x500`-byte `hs_thread` stack (`thread + 0x2c..+0x52c`) from `top_frame_offset`,
/// following `parent_frame_offset` (`+0x0e`) with bounds and cycle guards.
pub fn walk_hs_thread_stack(
    stack: &[u8; HS_THREAD_STACK_SIZE],
    top_frame_offset: i16,
) -> Vec<(u16, HsStackFrame)> {
    let mut frames = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let mut cur = top_frame_offset;
    while cur >= 0 {
        let off = cur as usize;
        if off + HS_STACK_FRAME_SIZE > HS_THREAD_STACK_SIZE || !visited.insert(off as u16) {
            break;
        }
        let Some(frame) = HsStackFrame::from_le_bytes(&stack[off..off + HS_STACK_FRAME_SIZE]) else {
            break;
        };
        frames.push((off as u16, frame));
        if frame.parent_frame_offset == cur {
            break;
        }
        cur = frame.parent_frame_offset;
    }
    frames
}

/// Traced offsets inside each `0x52c`-byte `hs_thread` (`TLS+0x360` / `TLS+0x350`).
pub mod hs_thread_offsets {
    pub const GENERATION: usize = 0x000;
    pub const SLEEP_UNTIL_TICK: usize = 0x00c;
    pub const STACK_OFFSET: usize = 0x014;
    /// Bit `0x40` = paused / terminated (`0x1fdb9b`).
    pub const FLAGS: usize = 0x021;
    pub const STACK_BASE: usize = 0x02c;
    pub const FLAG_PAUSED_OR_TERMINATED: u8 = 0x40;
    pub const TLS_NONDET_THREADS: usize = 0x350;
    pub const TLS_DET_THREADS: usize = 0x360;
    pub const TLS_HS_GLOBALS: usize = 0x2f0;
}

/// All 6 HaloScript script declaration types (`hs_script_type_names`, `0x9aa180`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HsScriptType {
    Startup = 0,
    Dormant = 1,
    Continuous = 2,
    Static = 3,
    CommandScript = 4,
    Stub = 5,
}

impl HsScriptType {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Startup),
            1 => Some(Self::Dormant),
            2 => Some(Self::Continuous),
            3 => Some(Self::Static),
            4 => Some(Self::CommandScript),
            5 => Some(Self::Stub),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::Dormant => "dormant",
            Self::Continuous => "continuous",
            Self::Static => "static",
            Self::CommandScript => "command_script",
            Self::Stub => "stub",
        }
    }
}

/// Which of the two `hs_thread` TLS pools owns a thread handle (`0x1fe100`, `0x1feca0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HsThreadPool {
    /// Bit 15 clear -> `det hs thread` (`TLS+0x360`, max 320).
    Deterministic,
    /// Bit 15 set (`0x8000`) -> `non-det hs thread` (`TLS+0x350`, max 4).
    NonDeterministic,
}

/// Decodes a 32-bit HaloScript thread handle exactly as `hs_return` (`0x1fe100`)
/// and `hs_arguments_evaluate` (`0x1feca0`) do: bit `15` (`0x8000`) selects
/// `non-det hs thread` (`TLS+0x350`) vs `det hs thread` (`TLS+0x360`), and the
/// low 15 bits give the slot index.
pub const fn decode_thread_handle(handle: i32) -> (HsThreadPool, u16) {
    let raw = handle as u32;
    if (raw & 0x8000) != 0 {
        (HsThreadPool::NonDeterministic, (raw & 0x7fff) as u16)
    } else {
        (HsThreadPool::Deterministic, (raw & 0xffff) as u16)
    }
}

/// Prefix matched by `hs_shell_execute` (`0x1f8710`) before calling `0x1f8b30`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellDeterminismPrefix {
    /// `"determinize "` (`0x81f3b8`, 12 bytes): forces deterministic execution.
    ForceDeterministic,
    /// `"undeterminize "` (`0x81f3c8`, 14 bytes): forces non-deterministic execution.
    ForceNonDeterministic,
    /// No prefix: uses global default `byte [dll+0x182d1d0]`.
    Default,
}

/// Models the case-insensitive prefix matcher at the head of `hs_shell_execute` (`0x1f8710`).
pub fn parse_shell_determinism_prefix(line: &str) -> (ShellDeterminismPrefix, &str) {
    if line.len() >= 12 && line.as_bytes()[..12].eq_ignore_ascii_case(b"determinize ") {
        (ShellDeterminismPrefix::ForceDeterministic, &line[12..])
    } else if line.len() >= 14 && line.as_bytes()[..14].eq_ignore_ascii_case(b"undeterminize ") {
        (ShellDeterminismPrefix::ForceNonDeterministic, &line[14..])
    } else {
        (ShellDeterminismPrefix::Default, line)
    }
}

/// One entry of the 69-type `hs_type_names` (`0x9aa1c0`) / `hs_formatters` (`0x81f760`) tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HsValueTypeSpec {
    pub id: u16,
    pub name: &'static str,
    /// Formatter RVA in `HaloSimulation_tag_release.dll`, or `0` if none.
    pub formatter_rva: u32,
}

/// All 69 CU4 HaloScript value types (`0..=68`) traced from `0x9aa1c0` and `0x81f760`.
pub const HS_VALUE_TYPES: [HsValueTypeSpec; HS_VALUE_TYPE_COUNT] = [
    HsValueTypeSpec { id: 0, name: "unparsed", formatter_rva: 0 },
    HsValueTypeSpec { id: 1, name: "special_form", formatter_rva: 0 },
    HsValueTypeSpec { id: 2, name: "function_name", formatter_rva: 0 },
    HsValueTypeSpec { id: 3, name: "passthrough", formatter_rva: 0 },
    HsValueTypeSpec { id: 4, name: "void", formatter_rva: 0 },
    HsValueTypeSpec { id: 5, name: "boolean", formatter_rva: 0x1fb830 },
    HsValueTypeSpec { id: 6, name: "real", formatter_rva: 0x1fb8d0 },
    HsValueTypeSpec { id: 7, name: "short", formatter_rva: 0x1fb8f0 },
    HsValueTypeSpec { id: 8, name: "long", formatter_rva: 0x1fb910 },
    HsValueTypeSpec { id: 9, name: "string", formatter_rva: 0x1fb930 },
    HsValueTypeSpec { id: 10, name: "script", formatter_rva: 0 },
    HsValueTypeSpec { id: 11, name: "string_id", formatter_rva: 0 },
    HsValueTypeSpec { id: 12, name: "unit_seat_mapping", formatter_rva: 0 },
    HsValueTypeSpec { id: 13, name: "trigger_volume", formatter_rva: 0x1fb9d0 },
    HsValueTypeSpec { id: 14, name: "cutscene_flag", formatter_rva: 0x1fbaa0 },
    HsValueTypeSpec { id: 15, name: "cutscene_camera_point", formatter_rva: 0x1fbb70 },
    HsValueTypeSpec { id: 16, name: "cutscene_title", formatter_rva: 0x1fbca0 },
    HsValueTypeSpec { id: 17, name: "insertion_point", formatter_rva: 0x1fbd70 },
    HsValueTypeSpec { id: 18, name: "device_group", formatter_rva: 0x1fbe40 },
    HsValueTypeSpec { id: 19, name: "ai", formatter_rva: 0x1fbf30 },
    HsValueTypeSpec { id: 20, name: "ai_command_list", formatter_rva: 0 },
    HsValueTypeSpec { id: 21, name: "ai_command_script", formatter_rva: 0x1fbfe0 },
    HsValueTypeSpec { id: 22, name: "ai_behavior", formatter_rva: 0 },
    HsValueTypeSpec { id: 23, name: "ai_line", formatter_rva: 0 },
    HsValueTypeSpec { id: 24, name: "user_interface_objective", formatter_rva: 0 },
    HsValueTypeSpec { id: 25, name: "starting_profile", formatter_rva: 0 },
    HsValueTypeSpec { id: 26, name: "player", formatter_rva: 0 },
    HsValueTypeSpec { id: 27, name: "zone_set", formatter_rva: 0 },
    HsValueTypeSpec { id: 28, name: "designer_zone", formatter_rva: 0 },
    HsValueTypeSpec { id: 29, name: "point_reference", formatter_rva: 0 },
    HsValueTypeSpec { id: 30, name: "style", formatter_rva: 0 },
    HsValueTypeSpec { id: 31, name: "object_list", formatter_rva: 0 },
    HsValueTypeSpec { id: 32, name: "folder", formatter_rva: 0 },
    HsValueTypeSpec { id: 33, name: "sound", formatter_rva: 0 },
    HsValueTypeSpec { id: 34, name: "effect", formatter_rva: 0 },
    HsValueTypeSpec { id: 35, name: "damage", formatter_rva: 0 },
    HsValueTypeSpec { id: 36, name: "looping_sound", formatter_rva: 0 },
    HsValueTypeSpec { id: 37, name: "animation_graph", formatter_rva: 0 },
    HsValueTypeSpec { id: 38, name: "object_definition", formatter_rva: 0 },
    HsValueTypeSpec { id: 39, name: "cinematic_definition", formatter_rva: 0 },
    HsValueTypeSpec { id: 40, name: "cinematic_scene_definition", formatter_rva: 0 },
    HsValueTypeSpec { id: 41, name: "any_tag", formatter_rva: 0 },
    HsValueTypeSpec { id: 42, name: "any_tag_not_resolving", formatter_rva: 0 },
    HsValueTypeSpec { id: 43, name: "game_difficulty", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 44, name: "team", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 45, name: "mp_team", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 46, name: "controller", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 47, name: "actor_type", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 48, name: "model_state", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 49, name: "event", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 50, name: "character_physics", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 51, name: "skull", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 52, name: "firing_point_evaluator", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 53, name: "damage_region", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 54, name: "actor_combat_status", formatter_rva: 0x1fb9a0 },
    HsValueTypeSpec { id: 55, name: "object", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 56, name: "unit", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 57, name: "vehicle", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 58, name: "weapon", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 59, name: "device", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 60, name: "scenery", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 61, name: "effect_scenery", formatter_rva: 0x1fc0b0 },
    HsValueTypeSpec { id: 62, name: "object_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 63, name: "unit_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 64, name: "vehicle_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 65, name: "weapon_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 66, name: "device_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 67, name: "scenery_name", formatter_rva: 0x1fc150 },
    HsValueTypeSpec { id: 68, name: "effect_scenery_name", formatter_rva: 0x1fc150 },
];

/// Descriptor for one of the 35 HaloScript special forms (`0..=34`, `flags = 0x2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HsSpecialFormSpec {
    pub opcode: u16,
    pub name: &'static str,
    pub return_type: u16,
    pub parse_rva: u32,
    /// Evaluator RVA, or `None` for `cond` (desugared at parse time by `0x349730`).
    pub evaluate_rva: Option<u32>,
}

/// All 35 CU4 HaloScript special forms (`indices 0..=34`) traced from `0x81ba20`.
pub const HS_SPECIAL_FORMS: [HsSpecialFormSpec; HS_SPECIAL_FORM_COUNT] = [
    HsSpecialFormSpec { opcode: 0, name: "begin", return_type: 3, parse_rva: 0x349110, evaluate_rva: Some(0x1f90f0) },
    HsSpecialFormSpec { opcode: 1, name: "begin_random", return_type: 3, parse_rva: 0x349110, evaluate_rva: Some(0x1f9830) },
    HsSpecialFormSpec { opcode: 2, name: "begin_count", return_type: 3, parse_rva: 0x349110, evaluate_rva: Some(0x1f9350) },
    HsSpecialFormSpec { opcode: 3, name: "begin_random_count", return_type: 3, parse_rva: 0x349110, evaluate_rva: Some(0x1f9350) },
    HsSpecialFormSpec { opcode: 4, name: "if", return_type: 3, parse_rva: 0x349310, evaluate_rva: Some(0x1f9be0) },
    HsSpecialFormSpec { opcode: 5, name: "cond", return_type: 3, parse_rva: 0x349730, evaluate_rva: None },
    HsSpecialFormSpec { opcode: 6, name: "set", return_type: 3, parse_rva: 0x3497e0, evaluate_rva: Some(0x1f9fa0) },
    HsSpecialFormSpec { opcode: 7, name: "and", return_type: 5, parse_rva: 0x3499d0, evaluate_rva: Some(0x1fa220) },
    HsSpecialFormSpec { opcode: 8, name: "or", return_type: 5, parse_rva: 0x3499d0, evaluate_rva: Some(0x1fa220) },
    HsSpecialFormSpec { opcode: 9, name: "+", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 10, name: "-", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 11, name: "*", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 12, name: "/", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 13, name: "%", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 14, name: "min", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 15, name: "max", return_type: 6, parse_rva: 0x349ab0, evaluate_rva: Some(0x1fa4f0) },
    HsSpecialFormSpec { opcode: 16, name: "=", return_type: 5, parse_rva: 0x349c90, evaluate_rva: Some(0x1fa950) },
    HsSpecialFormSpec { opcode: 17, name: "!=", return_type: 5, parse_rva: 0x349c90, evaluate_rva: Some(0x1fa950) },
    HsSpecialFormSpec { opcode: 18, name: ">", return_type: 5, parse_rva: 0x349db0, evaluate_rva: Some(0x1faaf0) },
    HsSpecialFormSpec { opcode: 19, name: "<", return_type: 5, parse_rva: 0x349db0, evaluate_rva: Some(0x1faaf0) },
    HsSpecialFormSpec { opcode: 20, name: ">=", return_type: 5, parse_rva: 0x349db0, evaluate_rva: Some(0x1faaf0) },
    HsSpecialFormSpec { opcode: 21, name: "<=", return_type: 5, parse_rva: 0x349db0, evaluate_rva: Some(0x1faaf0) },
    HsSpecialFormSpec { opcode: 22, name: "sleep", return_type: 4, parse_rva: 0x349f90, evaluate_rva: Some(0x1fb120) },
    HsSpecialFormSpec { opcode: 23, name: "sleep_forever", return_type: 4, parse_rva: 0x349f50, evaluate_rva: Some(0x1facc0) },
    HsSpecialFormSpec { opcode: 24, name: "sleep_until", return_type: 5, parse_rva: 0x34a0f0, evaluate_rva: Some(0x1fb760) },
    HsSpecialFormSpec { opcode: 25, name: "sleep_until_game_ticks", return_type: 5, parse_rva: 0x34a0f0, evaluate_rva: Some(0x1fb770) },
    HsSpecialFormSpec { opcode: 26, name: "wake", return_type: 4, parse_rva: 0x34a100, evaluate_rva: Some(0x1fb780) },
    HsSpecialFormSpec { opcode: 27, name: "cinematic_sleep", return_type: 4, parse_rva: 0x349f90, evaluate_rva: Some(0x1fb130) },
    HsSpecialFormSpec { opcode: 28, name: "inspect", return_type: 4, parse_rva: 0x34a1f0, evaluate_rva: Some(0x1fc220) },
    HsSpecialFormSpec { opcode: 29, name: "branch", return_type: 4, parse_rva: 0x34a2e0, evaluate_rva: Some(0x1fc560) },
    HsSpecialFormSpec { opcode: 30, name: "unit", return_type: 56, parse_rva: 0x34a290, evaluate_rva: Some(0x1fc3b0) },
    HsSpecialFormSpec { opcode: 31, name: "vehicle", return_type: 57, parse_rva: 0x34a290, evaluate_rva: Some(0x1fc3b0) },
    HsSpecialFormSpec { opcode: 32, name: "weapon", return_type: 58, parse_rva: 0x34a290, evaluate_rva: Some(0x1fc3b0) },
    HsSpecialFormSpec { opcode: 33, name: "device", return_type: 59, parse_rva: 0x34a290, evaluate_rva: Some(0x1fc3b0) },
    HsSpecialFormSpec { opcode: 34, name: "scenery", return_type: 60, parse_rva: 0x34a290, evaluate_rva: Some(0x1fc3b0) },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn syntax_node_layout_and_counts_match_cu4() {
        assert_eq!(size_of::<HsSyntaxNode>(), HS_SYNTAX_NODE_SIZE);
        assert_eq!(offset_of!(HsSyntaxNode, generation), 0x00);
        assert_eq!(offset_of!(HsSyntaxNode, opcode), 0x02);
        assert_eq!(offset_of!(HsSyntaxNode, value_type), 0x04);
        assert_eq!(offset_of!(HsSyntaxNode, flags), 0x06);
        assert_eq!(offset_of!(HsSyntaxNode, next_sibling), 0x08);
        assert_eq!(offset_of!(HsSyntaxNode, string_offset), 0x0c);
        assert_eq!(offset_of!(HsSyntaxNode, data), 0x10);
        assert_eq!(offset_of!(HsSyntaxNode, line_number), 0x14);

        assert_eq!(HS_FUNCTION_LIVE + HS_FUNCTION_STUBBED, HS_FUNCTION_COUNT);
        assert_eq!(HS_EXTERNAL_GLOBAL_BACKED + HS_EXTERNAL_GLOBAL_UNBACKED, HS_EXTERNAL_GLOBAL_COUNT);
        assert_eq!(HS_CONSOLE_TOTAL_ENTRIES, 0xc62);
        assert_eq!(hs_thread_offsets::STACK_BASE + HS_THREAD_STACK_SIZE, HS_THREAD_SIZE);
        assert_eq!(size_of::<HsStackFrame>(), HS_STACK_FRAME_SIZE);
        assert_eq!(offset_of!(HsStackFrame, expression_index), 0x00);
        assert_eq!(offset_of!(HsStackFrame, script_index), 0x04);
        assert_eq!(offset_of!(HsStackFrame, destination), 0x08);
        assert_eq!(offset_of!(HsStackFrame, parameters_offset), 0x0c);
        assert_eq!(offset_of!(HsStackFrame, parent_frame_offset), 0x0e);
        assert_eq!(offset_of!(HsStackFrame, size), 0x10);
        assert_eq!(offset_of!(HsStackFrame, reserved), 0x12);
    }

    #[test]
    fn thread_handle_bit15_and_shell_prefixes_match_trace() {
        assert_eq!(decode_thread_handle(0x1234_0005), (HsThreadPool::Deterministic, 5));
        assert_eq!(decode_thread_handle(0x1234_8002), (HsThreadPool::NonDeterministic, 2));

        assert_eq!(
            parse_shell_determinism_prefix("DETERMINIZE camera_control 1"),
            (ShellDeterminismPrefix::ForceDeterministic, "camera_control 1")
        );
        assert_eq!(
            parse_shell_determinism_prefix("undeterminize help"),
            (ShellDeterminismPrefix::ForceNonDeterministic, "help")
        );
        assert_eq!(
            parse_shell_determinism_prefix("game_save"),
            (ShellDeterminismPrefix::Default, "game_save")
        );
    }

    #[test]
    fn value_types_and_special_forms_are_contiguous() {
        assert_eq!(HS_VALUE_TYPES.len(), 69);
        for (i, t) in HS_VALUE_TYPES.iter().enumerate() {
            assert_eq!(t.id as usize, i);
        }
        assert_eq!(HS_SPECIAL_FORMS.len(), 35);
        for (i, sf) in HS_SPECIAL_FORMS.iter().enumerate() {
            assert_eq!(sf.opcode as usize, i);
        }
        assert_eq!(HS_SPECIAL_FORMS[5].evaluate_rva, None); // `cond` desugared at parse time
    }
}
