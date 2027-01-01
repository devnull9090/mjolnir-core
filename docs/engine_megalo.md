# Megalo and the custom game engine

Part of the [engine reference](engine_reference.md). This page documents the
four-engine game-engine hierarchy inside `HaloSimulation_tag_release.dll` and
the surviving Halo Reach / MCC **Megalo** virtual machine: all 114 vtable slots
across Sandbox, Megalo, Campaign, and Survival; all 106 Megalo action handlers
(including full CU4 proof of MCC/HCE-era actions `99..=106` and the 6 stubbed
slots); all 17 conditions; the 6 trigger execution modes and 7 entry points; the
Megalo-to-UE5 incident channel (`Host[23] +0xb8`); and the runtime patches and
`.mglo` hot-reload pipeline that drive multiplayer modes. It formalizes and
extends the working notes in [re/megalo_engine.md](re/megalo_engine.md) and
[re/reach_game_engine.md](re/reach_game_engine.md); for the exact bitstream
encoding grammar see [re/megalo_variant_format.md](re/megalo_variant_format.md),
and for Sandbox/Forge specifics see [Forge (Sandbox engine)](engine_forge.md).

| | |
|---|---|
| Subsystem | `c_game_engine` 4-engine table (`0xbd5210`), `c_megalo_game_engine` (`0xc7a7b8`, vtable `0x85dae8`), Megalo VM (`0x399110`, `0x39e640`, `0x39ed40`, `0x423a70`, `0x404530`), `megalo_objects` (`TLS+0x3a0`), and incident dispatch (`0x406560` → `Host[23]`) |
| Tag data | `multiplayer_globals` (`mulg`), `multiplayer_object_type_list` (`motl`), `game_engine_settings_definition` (`wezr`), `megalogamengine_sounds` (`mgls`), `megalo_string_id_table` (`msit`), `incident_globals_definition` (`ingd`), `game_medal_globals` (`gmeg`), and `.mglo` variant streams |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/megalo/` (`rvas.rs`, `engines.rs`, `vm.rs`, `executor.rs`), `crates/blam-megalo/`, `crates/blam-cli/src/megalo.rs`, `native/map_registry/` |
| Tools | `cargo test -p blam-sim`, `mjolnir megalo write`, `mjolnir megalo read`, `mjolnir live engine` |
| Status | Full CU4 static trace of all 114 vtable slots across all 4 engines, all 106 action handlers (settling MCC/HCE actions `99..=106` as `[traced]`), all 17 condition handlers, all 6 trigger execution modes (`0x39f120`), all 7 entry points, and the 28-byte UE5 incident payload (`0x406560` → `Host[23]->vtable[4]`); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

`HaloSimulation_tag_release.dll` ships with the **entire four-engine Halo
Reach / MCC game-engine layer intact**: Sandbox/Forge (`1`), Megalo/Custom
(`2`), Campaign (`3`), and Survival/Firefight (`4`), dispatched through a
shared 112-to-114-slot C++ vtable hierarchy (`0xbd5210`) where all four engines
select the Distributed (`2`) simulation protocol at slot `99` **[traced]**.
Megalo (`c_megalo_game_engine`, `0xc7a7b8`) runs data-driven multiplayer modes
from a compiled script embedded inside the `0xf860`-byte game variant: a
bytecode interpreter evaluating **17 conditions** (`0x39e640`), **106 action
opcodes** (`0x399110`, 100 live + 6 compiled-out no-ops, including MCC/HCE-era
additions for inline triggers, HaloScript execution, button-press reading,
spawn-vehicle overrides, and object hiding), **6 trigger iteration modes**
(`0x39ed40`), and **7 lifecycle entry points** (`0x404530`) **[traced]**. Every
scoring, medal, announcer, and round-over event flows out of Megalo through
`0x406560` directly into Unreal Engine 5 via `Host[23]` (`+0xb8`, `BlamEffect`)
slot `4` (`+0x20`), enabling full UE5 HUD, announcer, and Blueprint reactions
without touching the simulation's rules **[traced, live]**.

## The tag data

Megalo reads seven tag groups plus the binary game/map variants **[traced, data]**:

- `multiplayer_globals` (`mulg`, index 96) — default multiplayer rules,
  universal assets, and respawn parameters.
- `multiplayer_object_type_list` (`motl`, index 97) — maps Megalo numeric
  object/weapon/vehicle type indices (including Forge/map-variant palette IDs
  and custom additions such as CTF flag index `18`) to tag references.
- `game_engine_settings_definition` (`wezr`, index 98) — variant presets and
  base game-engine configuration blocks.
- `megalogamengine_sounds` (`mgls`, index 99) — 95-slot announcer/event sound
  table (94 of 95 slots are empty in shipped HCE content).
- `megalo_string_id_table` (`msit`, index 129) — string IDs indexed directly by
  Megalo bytecode operands (such as Action `100` script names and incident
  names).
- `incident_globals_definition` (`ingd`, index 117) and `game_medal_globals`
  (`gmeg`, index 126) — map emitted incident string IDs to medals, killfeed
  entries, and audio cues.
- **Game variant (`0xfc04` B in `game_options + 0x15f0`)**: 4-byte engine ID
  followed by the engine-specific variant union (`0xf890` Sandbox, `0xf860`
  Megalo, `0x838` Campaign, `0x9d0` Survival); the Megalo script sits at
  `game_options + 0x79e8` (`variant_object + 0x63f4`), returned by `0x404660`
  **[traced, live]**.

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
| `0x180e70` | `current_game_engine()`: reads active engine index from `[TLS+0x38] + 0x846c` and indexes `g_game_engines[0..4]` (`0xbd5210`). | traced, live |
| `0x2ac210` / `0x2aca30` | Game-engine subsystem init (allocates `0x8480` globals, `0xdce8` local globals, `0xe38` render globals, and 512 × `0x94` `megalo_objects` at `TLS+0x3a0`) and new-map engine activation. | traced, live |
| `0x399110` / `0x39bc3c` | Megalo **action executor** (11.5 KB): reads 1-based opcode `u8` at `[action + 0x10]`, bounds-checks `1..=106` (`dec eax; cmp eax, 0x69`), dispatches via jump table `0x39bc3c` (100 live handlers + 6 empty no-ops at `0x39bbe4`). | traced |
| `0x39e640` / `0x39ecf4` | Megalo **condition evaluator**: reads 1-based opcode `u8` at `[cond + 0xc]`, dispatches all **17 conditions** (`1..=17`) via jump table `0x39ecf4`. | traced |
| `0x423a70` | Condition/action sequencer: evaluates `0x10`-byte condition groups (OR-sequences and action-offset bounds) and executes matching actions through `0x399110`. | traced |
| `0x39ed40` / `0x39f120` | Megalo **trigger runner**: reads `u8 execution_mode` at `[trigger + 8]`, dispatches **6 execution modes (`0..=5`)** via jump table `0x39f120`, populating TLS `+0x38` iterators (`+0x1bc` object, `+0x1c0` player, `+0x1c4` team). | traced |
| `0x404530` | `run_entry_point_trigger(engine, script, ctx, entry_idx)`: acquires lock `0x10c35ec`, sets script context frame at `[ctx + 0xd8]`, runs 12-byte trigger header at `script + 8 + entry_idx * 12` via `0x39ed40`. | traced |
| `0x404620` / `0x404660` | `megalo_globals_get()` (holds label object linked-lists at `+0x13a0 + label*4`) and `megalo_script_get()` (`[TLS+0x60] + 0x79e8`). | traced, live |
| `0x3902d0` / `0x392a40` | Megalo script bitstream encoder / decoder (per-action codec `0x39be20` / `0x39cf20`, 7-bit action type). | traced |
| `0x403260` | Megalo engine slot `79`: replicates Megalo global/player/team/object variables and timers over the simulation bitstream. | traced |
| `0x406560` | **Megalo incident emitter**: resolves incident metadata, checks `dll+0x00cdc0`, packs 28-byte payload, and pushes directly to UE5 via `Host[23]` (`+0xb8`, `BlamEffect`) → `vtable[4]` (`+0x20`). | traced, live |
| `0x2ad560` / `0x3f8bb0` | Round-reset `.mglo` hot-reload loader: reads name at `0x152a7c0` (`0x100` B), loads up to `0x5000` B from `%LOCALAPPDATA%\Meteorite\Saved\BlamData\HotReload\<name>.mglo` (`0xc79d40`), decodes and validates (`0x40a310`). | traced, live |

### The four game engines and 114-slot vtable architecture

All four engine singletons live in `g_game_engines` (`dll+0xbd5210`, slot 0
null) **[traced, live]**:

| Index | Engine | Singleton RVA | Vtable RVA | Slots | Variant size | Slot 0 (`get_type`) | Slot 99 (`sim_protocol`) |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1 | Sandbox (Forge) | `0xbd52d0` | `0x85d740` | 114 | `0xf890` | `0x006970` (`1`) | `0x047d60` (`2` Distributed) |
| 2 | Megalo (Custom) | `0xc7a7b8` | `0x85dae8` | 114 | `0xf860` | `0x047d60` (`2`) | `0x047d60` (`2` Distributed) |
| 3 | Campaign | `0x9cbdc0` | `0x855b48` | 112 | `0x838` | `0x0a91c0` (`3`) | `0x047d60` (`2` Distributed) |
| 4 | Survival (Firefight) | `0x9b1f78` | `0x845388` | 112 | `0x9d0` | `0x034870` (`4`) | `0x047d60` (`2` Distributed) |

Cross-engine vtable comparison across all 114 slots (`0..=113`) **[traced]**:

- **43 slots are `ALL_EQUAL`** across all four engines (shared `c_game_engine`
  base behavior, including slot `99 = 0x047d60` returning `2` = Distributed
  simulation protocol).
- **39 slots are `MP_SHARED`** (identical between Sandbox and Megalo, differing
  from Campaign/Survival — multiplayer scoring, player-traits application,
  round/match timers, map-variant/object management, and Megalo variable
  serialization helpers, including MP-only slot `112 = 0x400c50`).
- **16 slots are `SANDBOX_OVERRIDE`** where Sandbox diverges from Megalo while
  Campaign and Survival match each other (Forge editor hooks, budget/quota,
  monitor mode, and Forge replication).
- **16 slots are `DISTINCT`** across the hierarchy, including core lifecycle
  ticks (`slot 0` `get_type`, `slot 4` `initialize_for_new_map`, `slot 8`
  `update`, `slot 9` `post_update`, `slot 10` `initialize_for_new_round`,
  `slot 30`, `slot 32`, `slot 42/43`, `slot 62`, `slot 73`, `slot 77`,
  `slot 86/87/88` encode/decode/update variant, and MP-only `slot 113`
  `0x3036f0` vs `0x3fe520`). Together, `SANDBOX_OVERRIDE` (16) + `DISTINCT`
  (16) = **32 slots** where Sandbox differs from Megalo, matching
  [Forge (Sandbox engine)](engine_forge.md).

### All 106 Megalo action handlers (`0x399110`, jump table `0x39bc3c`)

The action executor reads the 1-based opcode `op = [action + 0x10]`. `op == 0`
or `op > 106` returns immediately; otherwise `idx = op - 1` (`0..=105`) indexes
the jump table at `dll+0x39bc3c` **[traced]**:

- **100 live action handlers** cover Reach's full 99-action baseline plus 5
  live MCC/HCE extensions.
- **6 compiled-out / empty no-op actions** all jump to `0x39bbe4`: **1-based
  opcodes `18`, `26`, `32`, `88`, `102`, and `103`** (0-based table indices
  `17`, `25`, `31`, `87`, `101`, `102`) **[traced]**.

#### Traced proof of MCC / HCE-era actions `99..=106` (0-based indices `98..=105`)

Previously inferred in [re/megalo_engine.md](re/megalo_engine.md); now fully
traced on CU4 **[traced]**:

| 1-based Op | Table Idx | Handler RVA | Callees | Traced behavior | Label |
|---:|---:|---:|---|---|---|
| **99** | 98 | `0x39b965` | `0x4046a0`, `0x423a70` | **Call nested / inline trigger** (resolves subroutine trigger via `0x4046a0` and executes condition/action sequencer `0x423a70`). | traced |
| **100** | 99 | `0x39b97e` | `0x36c1a0`, `0x1f6b60`, `0x2040e0`, `0x1fcf30` | **Execute HaloScript by `string_id`**: resolves script name string from `msit`/string-id table (`0x36c1a0`), looks up scenario script index (`0x1f6b60`), and wakes/runs the HaloScript thread (`0x1fcf30`)! | traced |
| **101** | 100 | `0x39ba03` | `0x41f4e0`, `0x421260` | **Read player button/input pressed**: uses 13-entry sub-jump-table (`0x39bde4`) to read button state globals (`0x14311e8..0x143122c`) for the target player and writes boolean `0/1` into a numeric variable (`0x421260`). | traced |
| **102** | 101 | `0x39bbe4` | — | Empty / no-op. | traced |
| **103** | 102 | `0x39bbe4` | — | Empty / no-op. | traced |
| **104** | 103 | `0x39bb21` | `0x421b80`, `0x41f4e0`, `0x197560` | **`player_set_spawn_vehicle(player, vehi_tag)`**: `0x197560` resolves player entry in `TLS+0x30` (stride `0x4b0`), verifies `tag.group_tag == 'vehi'` (`0x76656869`) or `-1`, and writes the vehicle tag handle into `player + 0x3f4`. | traced |
| **105** | 104 | `0x39bb3f` | `0x421b80`, `0x41fb90`, `0x444e0`, `0x197560` | **`team_set_spawn_vehicle(team, vehi_tag)`**: iterates all active players belonging to the resolved team and calls `0x197560(player, vehi_tag)`. | traced |
| **106** | 105 | `0x39bbcc` | `0x421c90`, `0x5a5fe0` | **`object_set_hidden(object, bool)`**: `0x5a5fe0` looks up object datum in `TLS+0x20`, toggles bit `0` of `[obj_datum + 4]` (hidden/limbo flag), and updates world visibility/physics via `0x5a61c0`, `0x5b4b80`, and `0x5a3cb0`. | traced |

### All 17 Megalo conditions (`0x39e640`, jump table `0x39ecf4`)

Condition evaluation reads the 1-based opcode at `[cond + 0xc]` (`1..=17`) and
returns a boolean (optionally inverted by the condition's negate flag)
**[traced]**:

| 1-based Op | Handler RVA | Key callees | Traced / Reach condition role | Label |
|---:|---:|---|---|---|
| 1 | `0x39e685` | `0x423fc0` | Numeric / handle comparison (`<`, `>`, `==`, `<=`, `>=`, `!=`) | traced |
| 2 | `0x39e695` | `0x421c90`, `0x66b900`, `0x5a69b0`, `0x66b610` | `object_in_boundary` (shape/volume containment test) | traced |
| 3 | `0x39e80f` | `0x41f4e0` | `player_killer_type` (death-type bitmask: guardians/suicide/kill/betrayal/quit) | traced |
| 4 | `0x39e8ac` | `0x41fb90` | `team_has_alliance_status` | traced |
| 5 | `0x39e910` | `0x4231b0`, `0x4235e0` | `timer_is_zero` | traced |
| 6 | `0x39e945` | `0x421c90`, `0x421b80` | `object_is_of_type` (checks object against `motl` type index) | traced |
| 7 | `0x39e9ab` | `0x41fb90` | `team_has_players` | traced |
| 8 | `0x39ea21` | `0x424150` | `object_is_out_of_bounds` | traced |
| 9 | `0x39ea31` | `0x41f4e0` | `player_is_fireteam_leader` | traced |
| 10 | `0x39ea3e` | `0x41f4e0` | `player_assisted_kill_of` | traced |
| 11 | `0x39ead3` | `0x421c90`, `0x424460` | `object_has_label` | traced |
| 12 | `0x39eb54` | `0x41f4e0` | `player_is_not_respawning` | traced |
| 13 | `0x39ebb1` | `0x421c90`, `0x11880` | `equipment_in_use` | traced |
| 14 | `0x39ec23` | `0x41f4e0`, `0x187980` | `player_is_spartan` | traced |
| 15 | `0x39ec46` | `0x41f4e0`, `0x187980` | `player_is_elite` | traced |
| 16 | `0x39ec66` | `0x41f4e0`, `0x2fedc0` | `player_is_monitor` (Forge monitor state) | traced |
| 17 | `0x39ec84` | `0x180e70`, `0x2b5520` | `in_forge_mode` / `game_is_sandbox` | traced |

### Trigger execution modes (`0x39ed40`) and entry points (`0x404530`)

`0x39ed40` dispatches on the `u8 execution_mode` byte at `[trigger + 8]` across
**6 live cases (`0..=5`, jump table `0x39f120`)**, populating the current
iteration cursor in the game-engine globals (`TLS + 0x38`) before calling the
condition/action sequencer `0x423a70` **[traced]**:

| Mode | Handler RVA | Iterator source | TLS `+0x38` cursor written |
|---:|---:|---|---|
| `0` | `0x39ef25` | `Normal` (runs once) | — |
| `1` | `0x39ed79` | `ForEachPlayer` (`TLS+0x30` via `0x1895f0`) | `+0x1c0` (`current_player`) |
| `2` | `0x39ee0b` | `ForEachPlayerRandomly` (shuffled active players) | `+0x1c0` (`current_player`) |
| `3` | `0x39efe5` | `ForEachTeam` (`0..9`, 8 player teams + neutral `8`) | `+0x1c4` (`current_team`) |
| `4` | `0x39ef32` | `ForEachObject` (`TLS+0x20` via `0x5a9710`, mask `0x5cf`, skips flag `0x20`) | `+0x1bc` (`current_object`) |
| `5` | `0x39f03b` | `ForEachObjectWithLabel` (label index `[trigger+0xa]` → `[megalo_globals + label*4 + 0x13a0]`) | `+0x1bc` (`current_object`) |

Entry-point triggers are stored as 12-byte headers starting at `script + 8` and
invoked via `0x404530(engine, script, ctx, entry_idx)` (`entry_idx` `0..=6`:
`init`, `local_init`, `host_migration`, `double_host_migration`, `object_death`,
`local`, `pregame`) from Megalo engine vtable slots `8`, `10`, `64`, `79`, and
`113` **[traced]**.

### Megalo incident channel → UE5 (`0x406560` → `Host[23]`)

When Megalo (or core combat/round logic) raises an incident through `0x406560`,
it resolves `get_active_host_for_sync()` (`dll+0x00cdc0`) and, if attached,
invokes **`Host[23]` (`+0xb8`, `BlamEffect`) → `vtable[4]` (`+0x20`)** with a
28-byte payload and the simulation time pointer (`[TLS+0x228]+0x10`) **[traced]**:

```c
struct BlamIncidentPayload {
    uint32_t incident_string_id;   // +0x00 (e.g. player_spawn, round_over, game_over, kill, ...)
    int32_t  cause_player_index;   // +0x04 (0..15 or -1)
    uint32_t cause_object_handle;  // +0x08 (validated via 0x5a96a0, else 0xFFFFFFFF)
    int32_t  effect_player_index;  // +0x0c (0..15 or -1)
    uint32_t effect_object_handle; // +0x10 (validated via 0x5a96a0, else 0xFFFFFFFF)
    int32_t  value;                // +0x14 (numeric payload / streak count)
    uint16_t flags;                // +0x18
    uint8_t  cause_team;           // +0x1a
    uint8_t  effect_team;          // +0x1b
};
```

In UE5, these arrive at `BPC_MeteoriteIncidentHandlerComponent_C:OnIncident_Event`
**[live]**.

## What a writer must get right

1. **CU4 runtime patches for Megalo matches under the shipping UE5
   host** **[traced, live]**:
   - `dll+0xf6dd` (`03 → 02`): request Megalo engine (`2`) instead of Campaign (`3`) in `0xf650`.
   - `dll+0x55af5a`, `0x45b1a7` (`18 → 08`) and `0x55e8c7` (`74 31 → 74 34`): lift the missing map-variant gate when launching from the campaign UI flow.
   - `dll+0x2ad2e2` (`74 36 → EB 36`): skip the post-load zone-set map-variant reset so placed weapons/spawns persist.
   - `dll+0x3f8a8d` (15 B): bypass the closed-handle `0x74f410` size query so `.mglo` hot-reload succeeds under UE5's `Host[24]` filesystem.
   - `dll+0x209b5e` lets a client run the round reset to decode the variant.
   - `dll+0x2f79cd` restricts the [empty respawn search](re/reach_game_engine.md#spawning) to initial player starts.
   - `dll+0xef18` (`0f 85 0d 05 00 00 → 66 0f 1f 44 00 00`): allow shell command `0/7` quit-to-desktop when `game_options.mode == 2`.
2. **Never emit opcodes `18`, `26`, `32`, `88`, `102`, or `103`** **[traced]**.
   Those six slots are compiled-out no-ops (`0x39bbe4`) in CU4.
3. **Action `100` unlocks direct Megalo → HaloScript calls** **[traced]**.
   Any script function compiled into the loaded scenario (`scnr`) whose name is
   present in the variant's `msit` / string-id table can be triggered directly
   from Megalo triggers without native hooks.
4. **Spawn points require `multiplayer object` type `15` and a non-null `model`**
   **[traced, live]**. Under Megalo, players never spawn at campaign
   `player starting locations`; they spawn only at map-variant palette scenery
   with type `15` (*player spawn location*). CE uses the same points for
   openings and deaths, all with `valid initial player spawn`.
5. **`.mglo` buffer ceiling is `0x5000` bytes (20,480 B)** **[traced, live]**.
   The hot-reload loader (`0x3f8a00`) allocates a fixed `0x5000`-byte read
   buffer.

## Our implementation and how to run it

- `crates/blam-sim/src/megalo/` (`rvas.rs`, `engines.rs`, `vm.rs`, `executor.rs`): clean-room
  CU4 catalog of all 4 engines, vtable slot diff matrix, all 106 action opcode
  descriptors (marking the 6 no-ops and MCC/HCE `99..=106`), all 17 condition
  descriptors, 6 trigger execution modes, 7 entry points, Action `101`'s 14-slot
  `MEGALO_BUTTON_SLOTS` / `MegaloButtonIndex` safety descriptor (guarding the NULL
  slot `10` crash hazard), `#[repr(C)] BlamIncidentPayload` (28 B), and the
  executable clean-room `MegaloVm` (`MegaloTrigger`, `MegaloCondition`,
  `MegaloAction`, `MegaloWorldBridge`, including multi-round Slayer/CTF/Oddball/
  Infection/Territories integration tests `megalo_multi_round_gametype_scenarios`).
- `crates/blam-megalo/`: full `.mglo` bitstream compiler/decompiler (`Variant::slayer`,
  CTF, Assault, Oddball, KOTH, Juggernaut, Race, Warfare, etc.).
- `native/map_registry/`: applies the build's runtime patches and stages `.mglo`
  files into `HotReload\`.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Action `101` 14-slot jump table (`dll+0x39ba30..0x39babd`, table `dll+0x39bde4`) [settled]**:
  the switch table contains **14 `u32` RVA entries (`0..=13`)** with **no bounds
  check** on `[rsi+3]` **[traced]**. Slots `0..=9` read per-player latched input
  flags at `dll+0x14311e8..+0x143120c` (`+0x00..+0x24`), **slot `10` (`0x0a`) is
  `0x00000000` (a NULL crash hole jumping to `0x180000000`)**, and slots `11..=13`
  read `dll+0x1431224..+0x143122c` (`+0x3c..+0x44`) **[traced]**. `dll+0x331fb0`
  copies 14 input bytes per player from `dll+0x14305d5..+0x14305e2` into `0x14311e8`
  (stride `0x7e0` B = `0x1f8` dwords per player), and `dll+0x333da0` marks bit `0`
  of `0x14310eb` **[traced]**. Always validate slot `!= 10` and `< 14` in any
  compiler, `.mglo` emitter, or hook (`MegaloButtonIndex`) **[inferred]**.
- **In-match map transition under Megalo (`BlamCampaignFlowGameSubsystem` `exe+0x7b41a30`) [settled]**:
  `main_game_load_map` (`dll+0x20d5d0`) loops over `g_object_type_definitions[0..14]`
  (`dll+0x8ca850`) to spawn scenario placements **only** when `dll+0x20f530(game_options)`
  succeeds (`dll+0x198fe0(bsp_index)` respecting any non-zero `dll+0x1357088` map-variant
  zone override) and `dll+0x20f8a0` / `dll+0x13763fc` reset completes **[traced]**. Under
  a direct Megalo→Megalo transition (`mode == 3`), skipping `dll+0x209a70` / `dll+0x13763fc`
  teardown or leaving stale `dll+0x1357088` / view state active bypasses or clears
  object placement spawning, producing **0 objects** on the destination map **[traced]**.

## History

- **2026-12-12**: Settled Action `101`'s 14-slot jump table (`0x39bde4`, including the
  NULL slot `10` hazard, `0x331fb0`, and `0x333da0`) and the `main_game_load_map`
  (`0x20d5d0`/`0x20f530`/`0x198fe0`/`0x209a70`) + `exe+0x7b41a30` zero-object transition
  root cause **[traced]**; added `MegaloButtonIndex` / `MEGALO_BUTTON_SLOTS` in `vm.rs`
  and multi-round gametype tests in `executor.rs`.
- **2026-12-05 (update)**: Added executable clean-room `MegaloVm` in
  `crates/blam-sim/src/megalo/executor.rs` wired into `SimulationWorld`.
- **2026-12-05**: Promoted Megalo & custom game engine documentation to the
  formal CU4 engine reference; completed full 114-slot 4-engine vtable matrix,
  proved MCC/HCE actions `99..=106` (`0x39b965..0x39bbcc`), mapped all 17
  conditions (`0x39ecf4`), 6 trigger execution modes (`0x39f120`), and the
  28-byte UE5 incident payload (`0x406560` → `Host[23] +0xb8`); added
  `crates/blam-sim/src/megalo/`.
