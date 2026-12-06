# AI behavior tree, squads, orders, and command scripts

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` organizes its compiled Reach-era AI runtime:
the **221-entry behavior tree catalog** (`dll+0x992bc0`, 26 category dividers +
195 non-divider entries — 188 concrete `behavior_definition` structs plus 7
`@`-qualified substate decorators — covering Covenant, UNSC, Flood, Sentinels,
Engineers, Scarab, Flying, Vehicles, and LOD), character behavior-mask resolution
(`0x16e470`), all **35 named AI TLS tables and globals** allocated in `ai_initialize`
(`0x07e5f0`, including `actor` `0xd10` × 96, `squad` `0xec` × 512, `prop` /
`prop_ref`, `stimulus-data` / `stimulus-ref`, `task records` `0x2ee00` B, and
`command scripts` `0x1ec` B), and the 421 live AI/command-script HaloScript
functions. It complements [AI pathfinding](engine_ai_pathfinding.md) and
[Survival (Firefight) and multiplayer AI](engine_survival_and_ai.md).

| | |
|---|---|
| Subsystem | AI behavior catalog (`0x992bc0`, 221 entries), character behavior mask resolver (`0x16e470`), `ai_initialize` (`0x07e5f0`, 35 TLS tables/globals), `ai_reset` (`0x07ff1e`), and AI combat/prop/task runtime (`0x09f1ca`, `0x0a1920`, `0x0d1430`, `0x0e9ff0`) |
| Tag data | `char` (character definition + behavior list at `+0x50`), `scnr` squads / squad groups / objectives / tasks / firing positions / flocks, `aigl` (AI globals), `styl` (style behavior mask) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/ai/` (`rvas.rs`, `behaviors.rs`, `command_scripts.rs`, `tables.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of all 221 behavior entries & 26 category dividers (`0x992bc0..0x9932a8`), `character_resolve_behavior_tree` (`0x16e470`, 256-bit mask), all 35 named AI TLS structures & exact TLS offsets from `0x07e5f0`, key AI runtime entry points, and the AI/command-script HaloScript audit (421 live / 30 stubbed, 73 backed globals); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every AI actor (`TLS+0x28`, `0xd10` B, max 96) evaluates a compiled **221-slot
behavior tree** (`dll+0x992bc0..0x9932a8`: 26 category dividers and 195
non-divider entries — 188 concrete definitions plus 7 `@`-substate decorators —
from `root`, `engage`, `fight`, `melee_charge`, and `retreat`
through full `VEHICLE`, `SWARMS`, `PUREFORMS`, `SCARAB`, `FLYING`, and `LOD`
subtrees) filtered per `char` tag by a **256-bit (`32`-byte) behavior enable
mask** resolved at `0x16e470` **[traced]**. All 35 named AI runtime tables —
actors, squads (`TLS+0x58`, max 512), props & prop references
(`TLS+0x70`/`TLS+0x50`), stimuli (`TLS+0xd0`/`TLS+0x290`), objectives
(`TLS+0x1e8`) & `0x2ee00`-byte task records (`TLS+0x4c0`), dynamic firing
points (`TLS+0x288`), formations (`TLS+0x310`), command scripts (`TLS+0x88`),
vocalizations, and flocks — are constructed in a single 6.3 KB initializer
(`0x07e5f0`) and exposed to scenario scripts through **421 live `ai_*` / `cs_*`
HaloScript functions** **[traced]**.

## The tag data

- **Character (`char`) & Style (`styl`) behavior filters**: `0x16e470` reads
  the character's tag block at `char_tag+0x50` (`stride 0x20` per named
  behavior rule), matches each name against the 221-entry `g_behavior_names`
  table (`0x992bc0`), and writes a 256-bit mask (`32` bytes) controlling which
  tree nodes that character may run **[traced]**.
- **26 compiled behavior categories (`dll+0x992bc0..0x9932a8`)**:
  `GENERAL` (16), `BROKEN` (8), `ENGAGE` (20), `BERSERK` (6), `PRESEARCH` (6),
  `LEADER` (1), `SEARCH` (3), `SELF-DEFENSE` (15), `RETREAT` (14), `AMBUSH` (5),
  `VEHICLE` (24), `POSTCOMBAT` (5), `ALERT` (1), `IDLE` (5), `BUGGERS` (1),
  `SWARMS` (5), `COMBATFORMS` (2), `SENTINELS` (2), `ENGINEER` (7),
  `PUREFORMS` (18), `SCARAB` (7), `FLYING` (10), `LOD` (3), `ATOMS` (1),
  `ACTIVITIES` (3), and `SPECIAL` (7) — **26** `------*------` divider headers
  plus **195** non-divider entries (**188** concrete definitions + **7**
  `@`-qualified substate decorators) = **221 (`0xdd`)** total entries **[traced]**.
- **Task status and evaluator constants (`0x97ca20..0x97ca28`)**: backed HS
  globals expose 5 task statuses (`never`, `occupied`, `empty`, `inactive`,
  `exhausted`) and 3 evaluator combination modes (`preference`, `avoidance`,
  `sum`) **[traced]**.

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
| `0x007e5f0` | `ai_initialize` (`6,363` B): constructs all 35 named AI TLS data arrays and gamestate global blocks in sequence. | traced |
| `0x007ff1e` | `ai_reset_for_new_map` (`3,273` B): clears and re-initializes AI tables for a new scenario/round. | traced |
| `0x0992bc0` | `g_behavior_names[221]`: pointer table (`0x992bc0..0x9932a8`, `0xdd` entries) of all 26 category dividers and 195 non-divider behavior entries (188 concrete definitions + 7 `@`-substate decorators). | traced |
| `0x0993320` | `g_behavior_definitions[221]`: `221 × 0x18`-byte descriptor table (`+0x00` definition ptr, `+0x08` datum size & flags, `+0x0c` default-enabled flag, `+0x10` min combat status): 81 impulses (`btype=0`), 27 composites (`btype=1`), 80 leaf actions (`btype=2`), 7 `@`-substate decorators (null ptr), 26 dividers. | traced |
| `0x099e858` | Descriptor wrapper referencing `g_behavior_names` (`0x992bc0`). | traced |
| `0x016e470` | `character_resolve_behavior_tree` (`933` B): scans `char_tag+0x50` (`stride 0x20`) against all 221 (`0xdd`) entries of `0x992bc0` to build a 256-bit (`32`-byte) behavior enable mask. | traced |
| `0x01f7950` | `hs_autocomplete_behaviors`: iterates all 221 (`0xdd`) entries of `0x992bc0` for console/script behavior-name completion. | traced |
| `0x07d5080` | `cs_atom` metadata table (`33 × 12` B for opcodes `0..=0x20`): `{ opcode, channel (0..=3), movement_lock_flag }`. | traced |
| `0x008e7a0` | `cs_push_atom(cs_index, opcode, blocking)`: validates `opcode <= 0x20`, maps channel `0..=3` via `0x7d5080`, and writes a `0x2c`-byte `cs_atom` slot at `cs_script_data + 0x24 + ch * 0x2c`. | traced |
| `0x008e990` / `0x008ea50` | `cs_alloc_script` (prepend) and `cs_queue_script` (append) linking `0x1ec`-byte `command scripts` (`TLS+0x88`) onto `actor+0xcf0`. | traced |
| `0x0098438` | Command-script execution switch jump table dispatched at `0x097e70`. | traced |
| `0x009f1ca` / `0x00a1920` | Core AI actor/combat evaluation loops (`4,328` B and `8,848` B — largest AI function in CU4). | traced |
| `0x00d1430` / `0x00e9ff0` | AI vehicle/movement solver (`5,620` B) and prop/perception/task evaluator (`6,388` B). | traced |
| `0x0ff3108` / `0x0ff310c` / `0x0ff3110` | Backed HS context globals `ai_current_actor`, `ai_current_squad`, and `ai_current_performance`. | traced |
| `0x099d298` | Backed HS global `ai_max_path_traverse_iterations`. | traced |

### AI runtime TLS structures allocated in `ai_initialize` (`0x07e5f0`)

All core AI data arrays and singleton blocks traced directly from `0x07e5f0`
**[traced]**:

| Name | Kind | Element / block size | Max count | TLS offset |
|---|---|---:|---:|---:|
| `ai globals` | block | `0x09a0` (2,464 B) | 1 | `TLS+0x040` |
| `character properties cache` | `d@t@` | `0x0688` (1,672 B) | 40 | `TLS+0x390` |
| `ai player state globals` | block | `0x01e0` (480 B) | 1 | `TLS+0x188` |
| `actor` | `d@t@` | `0x0d10` (3,344 B) | 96 | `TLS+0x028` |
| `ai_reference_frame` | block | `0x04b0` (1,200 B) | 1 | `TLS+0x368` |
| `swarm` | `d@t@` | `0x0034` (52 B) | 32 | `TLS+0x1d0` |
| `swarm_spawner` | block | `0x0258` (600 B) | 1 | `TLS+0x2d8` |
| `spawner_globals` | block | singleton | 1 | `TLS+0x450` |
| `prop` | `d@t@` | `0x00b0` (176 B) | 256 | `TLS+0x070` |
| `prop_ref` | `d@t@` | `0x0040` (64 B) | 1,024 | `TLS+0x050` |
| `tracking` | `d@t@` | `0x00ec` (236 B) | 100 | `TLS+0x298` |
| `prop_search` | `d@t@` | `0x0424` (1,060 B) | 32 | `TLS+0x2c8` |
| `stimulus-data` | `d@t@` | `0x0058` (88 B) | 256 | `TLS+0x0d0` |
| `stimulus-ref` | `d@t@` | `0x0020` (32 B) | 1,024 | `TLS+0x290` |
| `path_influence` | `d@t@` | `0x2738` (10,040 B) | 2 | `TLS+0x2b0` |
| `squad` | `d@t@` | `0x00ec` (236 B) | 512 | `TLS+0x058` |
| `squad group` | block | `0x0024` (36 B) | — | `TLS+0x230` |
| `ai_cue` | block | `0x000c` (12 B) | — | `TLS+0x308` |
| `objectives` | block | `0x0018` (24 B) | — | `TLS+0x1e8` |
| `task records` | block | `0x2ee00` (192,000 B) | — | `TLS+0x4c0` |
| `clump` | block | `0x010c` (268 B) | — | `TLS+0x0a0` |
| `joint state` | block | `0x00ac` (172 B) | — | `TLS+0x110` |
| `dynamic firing points` | block | `0x0544` (1,348 B) | — | `TLS+0x288` |
| `ai directives` | block | `0x00ac` (172 B) | — | `TLS+0x100` |
| `squad_patrol` | block | `0x06c4` (1,732 B) | — | `TLS+0x270` |
| `formations` | block | `0x0294` (660 B) | — | `TLS+0x310` |
| `performance` | block | `0x0188` (392 B) | — | `TLS+0x0c8` |
| `performance_runtime_definition` | block | `0x03c0` (960 B) | — | `TLS+0x400` |
| `ai_sync_action_arranger` | block | `0x01d4` (468 B) | — | `TLS+0x210` |
| `command scripts` | block | `0x01ec` (492 B) | — | `TLS+0x088` |
| `vocalization timers` | block | `0x0fb8` (4,024 B) | — | `TLS+0x3f8` |
| `vocalization records` | block | `0x0060` (96 B) | — | `TLS+0x180` |
| `flocks` | block | `0x00fc` (252 B) | — | `TLS+0x0b0` |
| `boids` | block | `0x0040` (64 B) | — | `TLS+0x0e0` |
| `encounter remix globals` | block | `0x0814` (2,068 B) | — | `TLS+0x4b8` |

### Character behavior mask resolution (`0x16e470`)

`character_resolve_behavior_tree` maps a `char` tag's string behavior rules
into a compact 256-bit mask (`4 × u64`) indexed by `0..221` **[traced]**:

```text
fn character_resolve_behavior_tree(char_tag_handle) -> [u64; 4]: // 0x16e470
    char_def = tag_get(char_tag_handle)                          // 0x201480
    mask = [0u64; 4]                                             // 32 B @ [rbp-0x28..rbp-0x08]
    count = *(i32*)(char_def + 0x50)
    if count <= 0:
        return mask
    rules = decompress_block_ptr(*(u32*)(char_def + 0x54))       // 0x2c2ccc0 segment arena
    for i in 0..count:
        rule_name = rules[i * 0x20]
        for behavior_idx in 0..221:                              // 0xdd = 221 entries
            if ascii_eq(rule_name, g_behavior_names[behavior_idx]):
                set_bit(mask, behavior_idx)
                break
    return mask
```

### HaloScript audit (AI and command scripts)

Across `hs_function_table` (`0x81ba20`) and `hs_external_globals` (`0x7ee540`)
**[traced]**:

- **421 live / 30 stubbed functions**: `ai_enable` (`0x1bec70`), `ai_place*`,
  `ai_allegiance*`, `ai_grenades`, `ai_lod_full_detail_actors`, `ai_get_squad`,
  `ai_get_unit`, and virtually all `cs_*` command-script actions (`cs_go_to`,
  `cs_shoot`, `cs_play_sound`, `cs_vehicle_boost`, etc.) are **live**; debug
  render/dump commands (`ai_debug_dump_behavior_tree`, `ai_render_paths_all`,
  `ai_render_evaluations_*`, `dump_cs_path_debug`, `ai_dialogue_log_dump`,
  `editor_behavior`) are **stubbed** at `0x1b2430`.
- **73 backed / 300 unbacked globals**: `ai_current_actor` (`0xff3108`),
  `ai_current_squad` (`0xff310c`), `ai_current_performance` (`0xff3110`),
  `ai_max_path_traverse_iterations` (`0x99d298`), task status enum constants
  (`0x97ca20..0x97ca28`), and pathfinding flags (`0x99c178..0x99c179`,
  `0x2c2e850..0x2c2e851`) are backed.

## What a writer or hook must get right

1. **Behavior indices are 0..220 inclusive of the 26 divider headers**
   **[traced]**. `0x16e470` indexes the 256-bit behavior mask directly by the
   slot index in `g_behavior_names[221]` (`0x992bc0`), so index `0` is
   `------GENERAL------`, index `1` is `root`, index `29` is `engage`, and
   index `30` is `fight`. Stripping dividers shifts every subsequent bit index.
2. **Respect hard AI table budgets** **[traced]**. CU4 caps active AI at **96
   actors** (`TLS+0x28`), **512 squads** (`TLS+0x58`), **256 props** / **1,024
   prop_refs**, **256 stimuli** / **1,024 stimulus-refs**, and **40 cached
   character property blocks** (paired with the **16 `havok proxies`** budget
   in [Survival (Firefight) and multiplayer AI](engine_survival_and_ai.md)).
3. **Multiplayer AI still requires the `0xfd83d` / `0x1c37ba` gates**
   **[traced, live]**. Placing squads in Multiplayer (`mode == 3`) via
   `ai_place` requires the stock gate patch documented in
   [Survival (Firefight) and multiplayer AI](engine_survival_and_ai.md).

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/ai/`:

- `rvas.rs`: verified CU4 RVAs for `ai_initialize`, `ai_reset_for_new_map`,
  `g_behavior_names[221]` (`0x992bc0`), `g_behavior_definitions[221]`
  (`0x993320`), `character_resolve_behavior_tree`, core AI loops, command-script
  atom helpers (`0x7d5080`, `0x08e7a0`, `0x08e990`, `0x08ea50`), and backed AI
  HS globals.
- `behaviors.rs`: complete 221-entry `AI_BEHAVIOR_NAMES` array (`0x992bc0`),
  `g_behavior_definitions` (`0x993320`) taxonomy (`188` concrete definitions:
  `81` impulses `btype=0`, `27` composites `btype=1`, `80` leaf actions
  `btype=2`, plus `7` `@`-qualified substate decorators with null definition
  pointers and `26` category dividers) **[traced]**, `AI_COMPOSITE_BEHAVIORS`,
  `select_top_level_behavior`, `AiBehaviorMask` (256-bit `[u64; 4]` mask
  matching `0x16e470`), `AiTaskStatus`, and `AiEvaluatorMode`.
- `command_scripts.rs`: exact CU4 `0x1ec`-byte `cs_script_data` offsets
  (`TLS+0x88`), `33`-entry `CS_ATOM_SPECS` (`0..=0x20` from `0x7d5080`),
  `#[repr(C)] CsAtomSlot` (`0x2c` B across 4 parallel channels at `+0x24`,
  `+0x50`, `+0x7c`, `+0xa8`), and executable `CommandScriptState` (`cs_push_atom`
  `0x08e7a0` blocking/non-blocking semantics, duration countdown, and
  `cs_abort_on_*` triggers) **[traced]**.
- `tables.rs`: complete 35-entry `AiTlsTableSpec` catalog (`AI_TLS_TABLE_SPECS`)
  with exact element/block sizes, capacities, and verified TLS offsets from `0x07e5f0`.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Per-behavior C++ callback bodies across all 188 concrete entries in
  `g_behavior_definitions` (`0x993320`)**: we traced the full `221 × 0x18`-byte
  descriptor table (`0x993320`: `+0x00` definition pointer, `+0x08` datum size
  & flags, `+0x0c` default-enabled flag, `+0x10` min combat status), confirmed
  the exact 81 impulse / 27 composite / 80 leaf action / 7 `@`-substate
  decorator / 26 divider split, and extracted parent links (`+0x30`) and
  callback pointers (`+0x10..+0x28`) **[traced]**, leaving individual
  leaf-action C++ implementations (e.g., grenade-throw trajectory heuristics) to
  be ported on demand. *Why it matters:* matching edge-case Legendary combat
  timing in headless campaign runs. *How to settle:* trace individual leaf
  callbacks from `0x993320` as specific encounters require them.
- **Unmapped `cs_atom` opcodes (`0x0d`, `0x11`, `0x16`, `0x1f`, `0x20`)**: we
  traced the full `33`-entry `0x7d5080` channel/lock table (`4` parallel
  `0x2c`-byte slots at `+0x24/+0x50/+0x7c/+0xa8`), `cs_push_atom` (`0x08e7a0`),
  and `28` of `33` opcode-to-`cs_*` evaluator mappings (`0x00` `cs_pause`,
  `0x01..=0x07` ground movement, `0x08` `cs_grenade`, `0x09` `cs_use_equipment`,
  `0x0a` `cs_go_to_vehicle`, `0x0b..=0x0c` jump, `0x0e` `cs_action`, `0x0f`
  `cs_vocalize`, `0x10` `cs_die`, `0x12..=0x15` fly, `0x17` `cs_approach`,
  `0x18` `cs_deploy_turret`, `0x19` `cs_custom_animation`, `0x1a`
  `cs_play_sound`, `0x1b..=0x1c` melee/smash, `0x1d..=0x1e` swarm) **[traced]**,
  leaving 5 internal/rare opcodes without direct `cs_*` HS callers. *Why it
  matters:* complete serialization of rare command-script states. *How to
  settle:* inspect the `cs_atom` performer switch in `0x08f000..0x098438` for
  those 5 cases.

## History

- **2026-12-05 (update)**: Settled `g_behavior_definitions` (`0x993320`, `221 ×
  0x18` B: 81 impulses, 27 composites, 80 leaf actions, 7 `@`-substate
  decorators, 26 dividers) and the 33-opcode, 4-channel `cs_atom` command-script
  table (`0x7d5080`, `0x08e7a0`, `0x2c`-byte slots at `+0x24/+0x50/+0x7c/+0xa8`
  inside `0x1ec`-byte `cs_script_data`) **[traced]**; added `ai::command_scripts`
  and `select_top_level_behavior`.
- **2026-12-05**: Full CU4 static trace of all 221 AI behaviors & 26 category
  headers (`0x992bc0..0x9932a8`), `character_resolve_behavior_tree` (`0x16e470`),
  all 35 named AI TLS structures and offsets in `ai_initialize` (`0x07e5f0`), core AI
  runtime functions, and AI/command-script HS audit (421 live / 30 stubbed);
  added `crates/blam-sim/src/ai/`.
