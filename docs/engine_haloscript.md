# HaloScript VM and console runtime

Part of the [engine reference](engine_reference.md). This page documents the
CU4 runtime architecture of **HaloScript (HSC)** and the Blam console inside
`HaloSimulation_tag_release.dll`: the complete 1,695-entry function table
(`0x81ba20`, 1,270 live / 425 stubbed), the complete **1,475-entry external
globals table** (`0x7ee540`, 197 backed / 1,278 unbacked — whose sum `1,695 +
1,475 = 3,170 = 0xc62` is the exact command list `Primary[5]` exports to UE5),
all 69 HS value types (`0x9aa1c0`) and formatters (`0x81f760`), all 6 script
types (`0x9aa180`), the dual deterministic/non-deterministic thread arrays
(`det hs thread` `TLS+0x360` and `non-det hs thread` `TLS+0x350`, discriminated
by handle bit `15`), `hs_shell_execute` (`0x1f8710`), and
`hs_compile_and_evaluate` (`0x1f8b30`). It formalizes the CU4 runtime backing
[blam_script.md](blam_script.md), [blam_console.md](blam_console.md), and
[re/restored_cheats.md](re/restored_cheats.md).

| | |
|---|---|
| Subsystem | `hs_function_table` (`0x81ba20`, 1,695 entries), `hs_external_globals` (`0x7ee540`, 1,475 entries), `hs_type_names` (`0x9aa1c0`, 69 types), `hs_formatters` (`0x81f760`), `script node` (`0x10c36e0`, `0x18` × 64,512), `det hs thread` (`TLS+0x360`, `0x52c` × 320), `non-det hs thread` (`TLS+0x350`, `0x52c` × 4), `hs globals` (`TLS+0x2f0`, `0x8` × 4,096), `hs_shell_execute` (`0x1f8710`), and `hs_compile_and_evaluate` (`0x1f8b30`) |
| Tag data | Scenario `scripts` (`+0x3c8`, max 2048), `globals` (`+0x3d4`, max 512), `references` (`+0x3e0`), `source files` (`+0x3ec`), `hs syntax datums` (`+0x498`, `0x18` B × max 64,512), and `script string data` (with `0x1000` B runtime reserve) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/haloscript/` (`rvas.rs`, `vm.rs`, `eval.rs`, `bytecode.rs`), `crates/blam-hsc/`, `native/blam_console/mjolnir_blam_console.c` |
| Tools | `cargo test -p blam-sim`, `mjolnir script`, `mjolnir console`, `mods/MJOLNIRBlamConsole` |
| Status | Full CU4 static trace of all 69 value types, all 6 script types, exact `hs_function_definition` and `hs_global_external` layouts, all 35 special forms (`0..=34`), exact 1,270/425 live/stub function counts and 197/1,278 backed/unbacked external global counts (settling `Primary[5]`'s `0xc62` = 3,170 total), bit-15 thread-handle dispatch, `0x52c`-byte thread layout, and `"determinize "`/`"undeterminize "` shell routing; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

HaloScript in `HaloSimulation_tag_release.dll` is a stack-based S-expression
virtual machine executing `0x18`-byte AST nodes (`script node`, max `64,512` at
`0x10c36e0`) across **two separate `0x52c`-byte thread pools** discriminated by
bit `15` (`0x8000`) of the thread handle: **320 deterministic scenario threads**
(`det hs thread` at `TLS+0x360`, bit 15 clear) and **4 non-deterministic
interactive/console threads** (`non-det hs thread` at `TLS+0x350`, bit 15 set),
each carrying a `0x500`-byte evaluation stack (`+0x2c..+0x52c`) **[traced]**.
The engine's compiled symbol table consists of **1,695 functions** at `0x81ba20`
(**1,270 live**, **425 compiled out** to shared stub `0x1b2430`, plus 38 stubs
at `0x1b1c10` and 15 no-ops at `0x1b1bb0`) and **1,475 external globals** at
`0x7ee540` (**197 backed** by live storage, **1,278 unbacked**) — totaling
`3,170` (`0xc62`) entries, the exact count `Primary[5]` (`0x008b00`) hands to
UE5's `IConsoleManager` **[traced]**. Console lines arrive via Category `3/1`
or `3/2` (`hs_shell_execute` `0x1f8710`, supporting `"determinize "` and
`"undeterminize "` prefixes) or `MJOLNIRBlamConsole`'s direct call to
`hs_compile_and_evaluate` (`0x1f8b30`), while Megalo Action `100` (`0x3ea800`)
invokes scenario scripts by `string_id` **[traced, live]**.

## The tag data

Scenario tags store compiled HaloScript directly alongside verbatim `.hsc`
source (measured across all 13 campaign scenarios on CU4 in
[blam_script.md](blam_script.md)) **[data, traced]**:

- **`hs_syntax_datum_block` (`scnr+0x498`, `0x18` B × max `64,512`)**:
  `+0x00` `u16 generation`, `+0x02` `u16 opcode`, `+0x04` `u16 value_type`,
  `+0x06` `u16 flags` (`1` primitive, `2` script_index, `4` variable, `8`
  permanent, `16` parameter), `+0x08` `u32 next_sibling`, `+0x0c`
  `u32 string_or_source_offset`, `+0x10` `u32 data_or_first_child`, `+0x14`
  `u16 line_number`, `+0x16` `u16 reserved` **[traced, data]**.
- **`script string data`**: ends with a `0x1000`-byte (4,096 B) reserve used by
  runtime console compilation **[data]**.
- **6 script types (`hs_script_type_names`, `0x9aa180`)**: `0` `startup`,
  `1` `dormant`, `2` `continuous`, `3` `static`, `4` `command_script`, `5`
  `stub` **[traced]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` |
| Game build | CU4 (`config/hce-build.lock.json`) |
| Size | 14,668,560 bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` |
| Image base | `0x180000000` (all addresses below are RVAs) |

### Code map

| RVA | Role | Label |
|---|---|---|
| `0x081ba20` | `hs_function_table[1695]`: pointers to `hs_function_definition` (`1,270` live, `425` stubbed to `0x1b2430`). | traced, live |
| `0x07ee540` | `hs_external_globals[1475]`: pointers to `hs_global_external` (`197` backed by storage, `1,278` null-backed). `1,695 + 1,475 = 3,170` (`0xc62`). | traced |
| `0x09aa1c0` | `hs_type_names[69]`: ASCII names for all 69 HS value types (`0..=68`). | traced, live |
| `0x081f760` | `hs_formatters[69]`: per-type `void (*)(i16 type, i32 value, char* buf, i32 size)` table (`0x1fb830..0x1fc150`). | traced, live |
| `0x09aa180` | `hs_script_type_names[6]`: `"startup"`, `"dormant"`, `"continuous"`, `"static"`, `"command_script"`, `"stub"`. | traced |
| `0x01f4a9c` | `hs_initialize`: allocates `script node` (`0x18` × 64,512 → `0x10c36e0`), `object list header` (`0xc` × 48), `det hs thread` (`0x52c` × 320 → `TLS+0x360`), `non-det hs thread` (`0x52c` × 4 → `TLS+0x350`), and `hs globals` (`0x8` × 4,096 → `TLS+0x2f0`). | traced |
| `0x01f8710` | `hs_shell_execute`: checks `"determinize "` (`0x81f3b8`) and `"undeterminize "` (`0x81f3c8`) prefixes (default `byte [0x182d1d0]`), then invokes `0x1f8b30`. | traced |
| `0x01f8b30` | `hs_compile_and_evaluate` (inner): normalizes input (`0x1f8470`), clears compiler error globals (`0x18327f0` msg, `0x18327f8` offset), parses (`0x34b330`), evaluates on a thread, and writes result/type out-params. Hooked/called by `mjolnir_blam_console.c` (with capture buffer `0x2c2ef18` / size `0x2c2ef14`). | traced, live |
| `0x01fde10` | `hs_evaluate(thread, expr, dest, out)`: pushes a `0x14`-byte `hs_stack_frame` (`0x1fe910`), stores `dest` in parent `+0x08`, and sets saved PC handle at `+0x00`. | traced |
| `0x01fe080` | `hs_destination_pointer_resolve(thread, dest)`: resolves packed `hs_destination_pointer` (`Null`, `Stack`, `ExternalGlobal`/`ScenarioGlobal` biased by `0x5c3`, or `thread + 0x18`). | traced |
| `0x01fe100` | `hs_return(i32 thread_handle, i32 value)`: selects `non-det` (`TLS+0x350`) if `thread_handle & 0x8000 != 0` else `det` (`TLS+0x360`), writes resolved destination (`0x1fe080`), and pops frame (`0x1fe9c0`). | traced, live |
| `0x01fe910` / `0x01fe9c0` | `hs_stack_push` (allocates `0x14`-byte frame header inside `+0x2c..+0x52c`, setting `flags |= 0x40` on overflow) and `hs_stack_pop` (restores `parent_frame_offset`). | traced |
| `0x01feca0` | `hs_arguments_evaluate(i32 thread, u16 count, u16* types, bool init) -> i32*`: allocates stack space (`0x1fea30`) and evaluates child arguments; returns `NULL` while child expressions are still evaluating. | traced, live |
| `0x01b2430` | Shared 425-function compiled-out stub: `mov ecx, edx; xor edx, edx; jmp hs_return`. | traced, live |
| `0x01b1c10` / `0x01b1bb0` | Additional shared stubs: `0x1b1c10` (38 functions) and `0x1b1bb0` (15 functions, including `tag_load_force`/`tag_unload_force`). | traced |
| `0x01fdb27` | Thread scheduler/tick loop: skips threads where `sleep_until` (`thread+0x0c`) is negative or `> game_time+0x0c`, or where `byte [thread+0x21] & 0x40 != 0`. | traced |

### Struct layouts (`hs_function_definition`, `hs_global_external`, `hs_thread`)

- **`hs_function_definition`** (variable length `0x3a + formal_parameter_count * 2` B, pointed to by `0x81ba20[i]`) **[traced, live]**:
  - `+0x00`: `u16 return_type` (`0..=68`)
  - `+0x08`: `const char* name`
  - `+0x10`: `u32 flags` (`0x2` = special form `0..=34`, `0x1` = command-script `cs_*`, `0x0` = standard)
  - `+0x18`: `parse_fn` (`0x3504a0` for 1,660 standard functions; custom parsers `0x349110..0x34a2e0` for the 35 special forms)
  - `+0x20`: `evaluate_fn(i16 func_idx, i32 thread_handle, bool initialize)` (`0x1b2430` when compiled out; `NULL` for `cond` `[5]`, which is desugared at parse time by `0x349730`)
  - `+0x28`: `const char* documentation` (null in release)
  - `+0x30`: `const char* usage_params`
  - `+0x38`: `u16 formal_parameter_count`
  - `+0x3a`: `u16 formal_parameters[formal_parameter_count]`
- **`hs_global_external`** (`0x18` B, pointed to by `0x7ee540[i]`) **[traced]**:
  - `+0x00`: `const char* name`
  - `+0x08`: `u16 value_type` (`0..=68`)
  - `+0x10`: `void* storage_ptr` (`NULL` for the 1,278 unbacked globals; non-null `.data`/`.bss` address for the 197 backed globals such as `camera_fov` `0x9e56a0`, `CameraObserverAllowNonrecorderFirstPerson` `0x2c34938`, `survival_performance_mode` `0x2c2f718`, `breakable_surfaces` `0x9ae8c8`, `guardian_kills_awarded_to_most_damage` `0x2c33a90`, `NetSavedFilmBypassSimulation` `0x172c1c9`, `cinematic_should_play` `0x9aa998`).
- **`hs_thread`** (`0x52c` B, in `TLS+0x360` × 320 or `TLS+0x350` × 4) **[traced]**:
  - `+0x00`: `u16 generation`
  - `+0x0c`: `i32 sleep_until` (game tick; `< 0` = sleeping forever / inactive)
  - `+0x14`: `i16 stack_offset` (offset into `+0x2c..+0x52c`)
  - `+0x18`: `i32 result` (thread result slot written when `destination.kind >= 3`)
  - `+0x21`: `u8 flags` (`0x40` = paused/terminated; set on stack overflow by `0x1fe9b2` and `0x1feb3d`)
  - `+0x2c..+0x52c`: `0x500`-byte (1,280 B) evaluation stack containing linked `0x14`-byte **`hs_stack_frame`** headers (`0x1fe910` push / `0x1fe9c0` pop / `0x1fea30` alloc):
    - `+0x00`: `u32 expression_index` (saved PC `hs_syntax_datum` handle, initialized to `0xffff_ffff`)
    - `+0x04`: `i32 script_index` (`-1` when not a scenario script call)
    - `+0x08`: `u32 destination` (packed `hs_destination_pointer` resolved by `0x1fe080`: low `i16` kind `0` = `Null`, `1` = `Stack` at `thread + 0x2c + (i16)(dest >> 16)`, `2` = `Global` with bit 15 selecting external global vs scenario global at `hs_globals[idx + 0x5c3]`, else `thread + 0x18`)
    - `+0x0c`: `i16 parameters_offset` (stack-relative offset to script argument words, `-1` if none)
    - `+0x0e`: `i16 parent_frame_offset` (previous `thread + 0x14` restored by `0x1fe9c0`)
    - `+0x10`: `i16 size` (bytes allocated inside this frame by `0x1fea30`)
    - `+0x12`: `u16 reserved` (`0` alignment padding).

### All 69 HaloScript value types (`0x9aa1c0`) and 35 special forms (`0..=34`)

Value types divide cleanly into six ranges **[traced]**:

- **`0..=4` Meta**: `unparsed`, `special_form`, `function_name`, `passthrough`, `void`.
- **`5..=12` Primitives**: `boolean` (`0x1fb830`), `real` (`0x1fb8d0`), `short` (`0x1fb8f0`), `long` (`0x1fb910`), `string` (`0x1fb930`), `script`, `string_id`, `unit_seat_mapping`.
- **`13..=32` Scenario refs**: `trigger_volume`, `cutscene_flag`, `cutscene_camera_point`, `cutscene_title`, `insertion_point`, `device_group`, `ai`, `ai_command_list`, `ai_command_script`, `ai_behavior`, `ai_line`, `user_interface_objective`, `starting_profile`, `player`, `zone_set`, `designer_zone`, `point_reference`, `style`, `object_list`, `folder`.
- **`33..=42` Tag refs**: `sound`, `effect`, `damage`, `looping_sound`, `animation_graph`, `object_definition`, `cinematic_definition`, `cinematic_scene_definition`, `any_tag`, `any_tag_not_resolving`.
- **`43..=54` Enums** (shared formatter `0x1fb9a0`): `game_difficulty`, `team`, `mp_team`, `controller`, `actor_type`, `model_state`, `event`, `character_physics`, `skull`, `firing_point_evaluator`, `damage_region`, `actor_combat_status`.
- **`55..=61` Object handles** (shared formatter `0x1fc0b0`): `object`, `unit`, `vehicle`, `weapon`, `device`, `scenery`, `effect_scenery`.
- **`62..=68` Object names** (shared formatter `0x1fc150`): `object_name`, `unit_name`, `vehicle_name`, `weapon_name`, `device_name`, `scenery_name`, `effect_scenery_name`.

Special forms `0..=34` (`flags = 0x2`) implement control flow (`begin`,
`begin_random`, `begin_count`, `begin_random_count`, `if`, `cond`, `branch`),
variables (`set`, `inspect`), boolean/math/comparison ops (`and`, `or`, `+`,
`-`, `*`, `/`, `%`, `min`, `max`, `=`, `!=`, `>`, `<`, `>=`, `<=`), scheduling
(`sleep`, `sleep_forever`, `sleep_until`, `sleep_until_game_ticks`, `wake`,
`cinematic_sleep`), and object casts (`unit`, `vehicle`, `weapon`, `device`,
`scenery`) **[traced]**.

## What a writer or hook must get right

1. **Always invoke `hs_compile_and_evaluate` (`0x1f8b30`) on the simulation
   worker thread** **[traced, live]**. Evaluating from the UE5 game thread
   dereferences an unpopulated TLS block and crashes; hook `Embedded[0]`
   (`0xe670`) as `mjolnir_blam_console.c` does or enqueue Category `3/2`
   (`0xe510`).
2. **Restoring a stubbed HS function only requires swapping `+0x20` (`evaluate`)
   on its `.rdata` definition** **[traced, live]**. Check that `+0x20 == 0x1b2430`
   and `+0x08` matches the expected name before patching (as done for
   `cheat_all_weapons` `[333]`, `cheat_all_vehicles` `[334]`, and `drop_safe`
   `[339]`).
3. **Preserve the `0x1000`-byte trailing reserve in `script string data`**
   **[data]**. Runtime console compilation writes temporary strings into that
   tail.
4. **Check bit `15` (`0x8000`) when resolving any `hs_thread` handle**
   **[traced]**. Mask with `0x7fff` into `TLS+0x350` when bit `15` is set, or
   index `TLS+0x360` when clear.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/haloscript/`:

- `rvas.rs`: verified CU4 RVAs for function/global/type/formatter tables, VM
  entry points, compiler error & output globals, and shared stubs.
- `vm.rs`: `#[repr(C)]` `HsSyntaxNode` (`0x18` B), `#[repr(C)]` `HsStackFrame`
  (`0x14` B, `0x1fe910`/`0x1fe9c0`/`0x1fea30`), `HsDestinationTarget` +
  `decode_hs_destination` (`0x1fe080`, `0x5c3` scenario global bias),
  cycle-safe `walk_hs_thread_stack`, `HsScriptType` (`0..=5`),
  `HsValueTypeSpec` (all 69 value types `0..=68`), `HsSpecialFormSpec` (all 35
  special forms `0..=34`), `HsThreadPool` + `decode_thread_handle(i32)`,
  `parse_shell_determinism_prefix(&str)`, and `HS_CONSOLE_TOTAL_ENTRIES`
  (`1695 + 1475 == 3170 == 0xc62`).

- `eval.rs`: executable S-expression parser (`parse_hs_program`,
  `parse_hs_command`), typed `HsValue`, and cooperative `HsVm` supporting
  `begin`/`if`/`cond`/`set`/`and`/`or`/`not`/`sleep`/`sleep_until`/`wake`/math,
  globals, named scripts, and `HsExternHost` integration with `SimulationWorld`.
- `bytecode.rs`: compiled CU4 binary `HsSyntaxNode` (`0x18` B) table parser
  (`HsSyntaxTable::from_raw_bytes`), generation & `0xBABA` free-slot checks,
  cycle-safe AST decoder (`decode_expr`), and `load_scripts_into_vm` loader.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Per-function runtime side-effects across the 1,270 live HS built-ins**: we
  traced the full VM dispatch, `0x14`-byte `hs_stack_frame`, `0x1fe080`
  destination pointer, all 35 special forms, and the core world/device/volume/AI/
  cinematic/theater/sandbox built-ins, leaving niche campaign-only built-ins
  (e.g., mission-specific dialogue/HUD helpers) to be wired into `HsExternHost`
  on demand. *Why it matters:* running full retail campaign missions headlessly
  in `blam-sim`. *How to settle:* add `HsExternHost` handlers as individual
  campaign scenarios require them.

## History

- **2026-12-05 (update 3)**: Settled exact `0x14`-byte `hs_stack_frame` header
  (`0x1fe910`/`0x1fe9c0`/`0x1fea30`) and `hs_destination_pointer` (`0x1fe080`,
  `0x5c3` scenario global bias); added `HsStackFrame`, `decode_hs_destination`,
  and `walk_hs_thread_stack` in `crates/blam-sim/src/haloscript/vm.rs`.
- **2026-12-05 (update 2)**: Added compiled CU4 `HsSyntaxNode` (`0x18` B) binary
  table loader and cycle-safe `HsExpr` decoder (`HsSyntaxTable`) in
  `crates/blam-sim/src/haloscript/bytecode.rs`.
- **2026-12-05 (update)**: Added executable S-expression parser and cooperative
  `HsVm` in `crates/blam-sim/src/haloscript/eval.rs` wired into `SimulationWorld`.
- **2026-12-05**: Promoted HaloScript VM and Console runtime to a formal CU4
  engine reference article; traced all 69 value types, all 6 script types, all
  35 special forms, exact `hs_function_definition` and `hs_global_external`
  layouts, the full 1,475-entry external globals table (`0x7ee540`, proving
  `1,695 + 1,475 = 3,170 = 0xc62`), bit-15 thread pool dispatch, and
  `"determinize "`/`"undeterminize "` shell routing; added
  `crates/blam-sim/src/haloscript/`.
