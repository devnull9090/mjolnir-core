//! Verified CU4 RVAs for the AI behavior tree (`0x992bc0`), character behavior
//! mask resolver (`0x16e470`), `ai_initialize` (`0x07e5f0`), and core AI loops
//! in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).

/// Constructs all 35 named AI TLS data arrays and global blocks (`6,363` B).
pub const AI_INITIALIZE: u32 = 0x0007_e5f0;
/// Clears/resets AI runtime tables for a new map (`3,273` B).
pub const AI_RESET_FOR_NEW_MAP: u32 = 0x0007_ff1e;

/// `g_behavior_names[221]` (`0xdd` entries: 26 category dividers + 195 behavior entries).
pub const G_BEHAVIOR_NAMES: u32 = 0x0099_2bc0;
/// `g_behavior_definitions[221]` (`221 × 0x18` B: 188 concrete definition pointers,
/// 26 category dividers, and 7 `@`-qualified substate decorators with null pointers).
pub const G_BEHAVIOR_DEFINITIONS: u32 = 0x0099_3320;
/// Descriptor wrapper pointing to `g_behavior_names`.
pub const G_BEHAVIOR_NAMES_WRAPPER: u32 = 0x0099_e858;
/// Resolves `char_tag+0x50` behavior rules against `0x992bc0` into a 256-bit mask.
pub const CHARACTER_RESOLVE_BEHAVIOR_TREE: u32 = 0x0016_e470;
/// HaloScript console autocomplete iterator over all 221 behavior names.
pub const HS_AUTOCOMPLETE_BEHAVIORS: u32 = 0x001f_7950;

/// Command-script (`TLS+0x88`, `0x1ec` B stride) atom metadata table (`33 × 12` B:
/// `{ opcode, channel (0..=3), movement_lock_flag }`).
pub const CS_ATOM_TABLE: u32 = 0x007d_5080;
/// `cs_push_atom(cs_index, atom_opcode, blocking)` writing a `0x2c`-byte slot at `+0x24 + ch*0x2c`.
pub const CS_PUSH_ATOM: u32 = 0x0008_e7a0;
/// Allocates and prepends a `0x1ec`-byte command script entry to `actor+0xcf0`.
pub const CS_ALLOC_SCRIPT: u32 = 0x0008_e990;
/// Appends a queued `0x1ec`-byte command script entry to `actor+0xcf0`.
pub const CS_QUEUE_SCRIPT: u32 = 0x0008_ea50;
/// Command-script execution switch jump table (`0x097e70`).
pub const CS_EXEC_SWITCH_TABLE: u32 = 0x0009_8438;

/// Core AI combat, vehicle/movement, and prop/perception evaluation functions.
pub const AI_COMBAT_EVAL_A: u32 = 0x0009_f1ca;
pub const AI_COMBAT_EVAL_B: u32 = 0x000a_1920;
pub const AI_VEHICLE_MOVEMENT_SOLVER: u32 = 0x000d_1430;
pub const AI_PROP_PERCEPTION_EVAL: u32 = 0x000e_9ff0;

/// Backed AI HaloScript globals.
pub const GLOBAL_AI_CURRENT_ACTOR: u32 = 0x00ff_3108;
pub const GLOBAL_AI_CURRENT_SQUAD: u32 = 0x00ff_310c;
pub const GLOBAL_AI_CURRENT_PERFORMANCE: u32 = 0x00ff_3110;
pub const GLOBAL_AI_MAX_PATH_TRAVERSE_ITERS: u32 = 0x0099_d298;
pub const GLOBAL_AI_TASK_STATUS_BASE: u32 = 0x0097_ca20;
