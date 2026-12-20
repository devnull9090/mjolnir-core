# Survival (Firefight) engine and multiplayer AI

Part of the [engine reference](engine_reference.md). This page documents the
fourth game engine compiled into `HaloSimulation_tag_release.dll` —
**Survival / Firefight** (`g_game_engines[4]`, `0x9b1f78`, vtable `0x845388`)
— together with the simulation's **multiplayer AI gates** (`ai_place`,
`ai_allegiance`, team-pair assignment, perception rules, `havok proxies`, and
biped capsule collision). It formalizes and extends the live multiplayer bot
findings in [re/ai_in_multiplayer.md](re/ai_in_multiplayer.md) and pairs with
[Megalo and custom game engine](engine_megalo.md) and
[AI pathfinding](engine_ai_pathfinding.md).

**Version note.** The engine research below predates CU5. For the shipped
maps and changed wave schema see [Firefight in CU5](cu5_firefight.md).
The [AI director](firefight_ai.md) and [HUD events](firefight_hud.md)
cover revision 1174353.

| | |
|---|---|
| Subsystem | `c_survival_game_engine` (`0x9b1f78`, vtable `0x845388`, 112 slots), `c_game_engine_survival_variant` (`0x9d0` B, `0x2c2f710`), Survival runtime globals (`[TLS+0x38]+0x1bc`, `0x19c` B), active skulls (`0x14f7428`), `fire team` array (`TLS+0x138`), and AI placement/allegiance/team gates (`0xfd810`, `0x1c3790`, `0x5f87bf`) |
| Tag data | `survival_mode_globals` (`smdt`, index 116), `wave_template` (`wave`, index 77), `squad_template` (`sqtm`, index 75), `character` (`char`, index 70), `skull_globals` (`skug`, index 62), `firefight levels` (`0x322eff`, 64 max) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/survival/` (`rvas.rs`, `engine.rs`, `ai_gates.rs`, `runtime.rs`), `native/lobby/mjolnir_lobby.c` |
| Tools | `cargo test -p blam-sim`, `mjolnir live objects`, `mjolnir live arrays` |
| Status | Full CU4 static trace of all 18 Survival-specific vtable methods, the `0x19c`-byte Survival globals block (`team_lives[8]`, waves/sets, 16-player state, score multiplier, 2-team Generator Defense/Versus records), 2-bit Survival network replication (`0x29fc7b`), 56/57 live `survival_mode_*` HaloScript functions, 11/11 live `ai_place*` functions, and all MP AI gates; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Halo Reach's entire **Survival (Firefight)** game engine survives intact inside
`HaloSimulation_tag_release.dll` as `g_game_engines[4]` (`0x9b1f78`, 112-slot
vtable `0x845388`, `0x9d0`-byte variant) — complete with **56 out of 57
`survival_mode_*` HaloScript functions live**, **11/11 `ai_place*` functions
live** (including `ai_place_wave`), a `0x19c`-byte Survival globals block
(`team_lives[8]`, 16-player state, score multiplier, 15-skull bitmask, and
two-team Firefight Versus / Generator Defense slots), Distributed (`2`)
multiplayer simulation protocol at slot `99`, and built-in network replication
of Survival state on dirty bits `38` and `39` **[traced]**. Crucially, both
`ai_place` (`0xfd810`) and `ai_allegiance` (`0x1c3790`) natively accept
`game_options.mode == 1` (Campaign) **and** `game_options.mode == 2`
(Survival/Firefight), blocking only `mode == 3` (Megalo/Forge) — which is why
bots in Megalo require patching `0xfd83d` and mapping campaign/multiplayer team
pairs (`0x5f87bf`), whereas a true Firefight launch supports AI waves, squads,
lives, and allegiances natively **[traced, live]**.

## The tag data

Survival and multiplayer AI consume six core tag groups plus the scenario's
AI blocks **[traced, data]**:

- `survival_mode_globals` (`smdt`, index 116) — global Firefight wave timers,
  HUD/announcer triggers, and medal/scoring parameters.
- `wave_template` (`wave`, index 77) — wave squad definitions (`survival_wave_squad_block`,
  `survival_wave_properties_flags`, `survival_wave_squad_advance_type_enum`).
- `squad_template` (`sqtm`, index 75), `character` (`char`, index 70),
  `ai_globals` (`aigl`, index 25), and `skull_globals` (`skug`, index 62).
- **Scenario AI requirements**: a scenario placing AI requires at least one
  element in `ai user hint data` (`0x16d020` dereferences `[0]` unchecked) and
  valid `ai pathfinding data` (`scpf` / BSP sectors, see
  [AI pathfinding](engine_ai_pathfinding.md)) **[traced, live]**.
- **Firefight level table**: `0x322eff` allocates a 64-entry `firefight levels`
  data array (`0x274` B stride) alongside `campaign levels` (64) and
  `multiplayer levels` (50) **[traced]**.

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
| `0x09b1f78` / `0x0845388` | `c_survival_game_engine` singleton (`g_game_engines[4]`) and 112-slot vtable (slot `0 = 0x034870` returns `4`; slot `99 = 0x047d60` returns `2` Distributed). | traced |
| `0x2c2f710` | Global pointer to active `c_game_engine_survival_variant` (`0x9d0` B), bound in `slot 8` (`0x29ea50`) and cleared in `slot 9` (`0x29ead0`). | traced |
| `0x029eb00` | `survival_reset_globals`: zeroes and initializes the `0x19c`-byte Survival globals block at `[TLS+0x38] + 0x1bc` and updates the 15-bit skull mask at `0x14f7428`. | traced |
| `0x02a0830` | `survival_globals_get()`: returns `[TLS+0x38] + 0x1bc`. | traced |
| `0x02a0320` | `survival_team_lives_get(team)`: validates `team <= 7` (`0..=7`) and returns `i32` at `[TLS+0x38] + 0x1bc + team*4`. | traced |
| `0x02a0760` | `survival_update_player_respawn_lockout(player)`: checks `game_over` (`+0x22c`), `team_lives` (`0x2a0320`), and `[variant + 0x739] & 1` (infinite/shared lives) to toggle `player+4` bits `0x8000` / `0x800000`. | traced |
| `0x029fc30` / `0x029fc7b` / `0x029fee8` | Survival replication entity state encode/copy/update (`slots 86/87/88`): extends the 38-bit base (`0x3f3120`) with dirty bit `38` (`0x40_0000_0000`, `0x28` B two-team block `+0x330`) and dirty bit `39` (`0x80_0000_0000`, `0x70` B core Survival state `+0x1bc..+0x22b`). | traced |
| `0x029edf0` | `Survival::slot 32` (1,520 B): per-tick wave/round/lives/scoring processor. | traced |
| `0x029f990` | `Survival::slot 62` (566 B): player death / scoring / lives deduction handler. | traced |
| `0x14f7428` | Active Firefight / Campaign skulls bitmask (`u16`, 15 primary/secondary skulls masked with `0x7fff`). | traced |
| `0x02a2260` | `fire team` data array constructor (`0xd4` B × 16, stored at `TLS+0x138`). | traced, live |
| `0x00fd810` | `ai_place_internal`: checks `game_options.mode == 1` (Campaign) OR `mode == 2` (Survival with `[opts+0] || [opts+1]`); returns early in `mode == 3` (Megalo/Forge) unless patched at `0x00fd83d` (`74 22 → eb 22`). | traced, live |
| `0x01c3790` | `ai_allegiance` evaluator: shares the exact same `mode == 1 || mode == 2` gate as `ai_place_internal`. | traced, live |
| `0x05f87bf` | Unit tick team-pair write for AI units: writes `unit+0x1ba = (actor+0x2c) | 0xff00` (campaign team + `mp_team = -1`) every tick. | traced, live |
| `0x007ade0` / `0x026b920` | AI perception record (`0xb0` B at `TLS+0x70`) and campaign-team hostility test (reads `[TLS+0x130]+0x144` friend / `+0x184` allied 16×16 bit matrices; ignores `mp_team`). | traced, live |
| `0x026b670` / `0x026b710` | Global friend/enemy team tests: delegate to engine `vtable[+0x1b8]` (`0x3ff050` in Megalo) when both units have `mp_team != -1`. | traced, live |

### Survival runtime globals (`[TLS+0x38] + 0x1bc`, `0x19c` bytes)

Initialized by `0x29eb00`, returned by `0x2a0830`, and replicated by `0x29fc7b` **[traced]**:

| Offset from `+0x1bc` | Offset from `TLS+0x38` | Type | Replication bit | Traced role |
|---:|---:|---|---:|---|
| `+0x000` | `+0x1bc` | `[i32; 8]` | Bit 39 | `team_lives[0..8]` (read by `0x2a0320`) |
| `+0x020` | `+0x1dc` | `i32` | Bit 39 | Active wave/set index (`-1` init) |
| `+0x024` | `+0x1e0` | `i32` | Bit 39 | Secondary round/wave counter (`-1` init) |
| `+0x028` | `+0x1e4` | `[i32; 16]` | Bit 39 | Per-player survival state (`-1` init, 16 players) |
| `+0x068` | `+0x224` | `f32` | Bit 39 | Score / set multiplier (`1.0f` init) |
| `+0x06c` | `+0x228` | `u32` | Bit 39 | Survival runtime flags (`0` init) |
| `+0x070` | `+0x22c` | `u8` | — | `all_dead` / game-over lockout flag (`0x2a0760`) |
| `+0x074` | `+0x230` | `[u32; 16]` | — | Per-player survival timers/stats |
| `+0x174` | `+0x330` | `[[u32; 5]; 2]` | Bit 38 | Two-team Firefight Versus / Generator Defense records (`0x28` B = 2 × 20 B; `+0x00` initialized to `-1`) |

### Survival HaloScript coverage in CU4 (`defs/hce/console.json`)

Of **57 `survival*` functions** in CU4's HaloScript table, **56 are LIVE**
(including `survival_mode_lives_get/set`, `survival_mode_respawn_dead_players`,
`survival_mode_set_get`, `survival_mode_round_get`, `survival_mode_wave_get`,
`survival_mode_waves_per_round`, `survival_mode_rounds_per_set`,
`survival_mode_set_multiplier_get/set`, `survival_mode_bonus_multiplier_get/set`,
`survival_mode_get_wave_squad`, `survival_mode_current_wave_is_initial/boss/bonus/last_in_set`,
`survival_mode_begin_new_set/wave`, `survival_mode_end_set/wave`, and
`survival_mode_award_hero_medal`) **[data, traced]**. Only `game_survival` and
`incidents_force_firefight` are stubbed. All **11 `ai_place*` functions**
(including `ai_place_wave` and `ai_place_wave_in_limbo`) and all **5
`ai_allegiance*` functions** are live **[data, traced]**.

### Multiplayer AI team & physics rules

Running AI in a `mode == 3` (Megalo/Forge) match obeys four traced rules
**[traced, live]**:

1. **Placement & allegiance gate (`0xfd810`, `0x1c3790`)**:
   ```text
   allowed = (game_options.mode == 1)
          || ((game_options.flag0 != 0 || game_options.flag1 != 0) && game_options.mode == 2)
   ```
   In `mode == 2` (Survival/Firefight), `ai_place` and `ai_allegiance` work
   with zero patches; in `mode == 3` (Megalo), `0xfd83d` must be patched
   (`74 22 → eb 22`).
2. **Dual-team mismatch (`0x5f87bf` + `0x7ade0`)**:
   - Every tick, `0x5f6c60` copies a player's `(campaign_team, mp_team)` from
     `player+0xac/+0xad` into `unit+0x1ba`, while `0x5f87bf` overwrites every
     AI unit's `unit+0x1ba` with `(actor+0x2c, -1)`.
   - Damage/friendly-fire checks (`0x26b670`/`0x26b710`) use `mp_team` when
     both sides have one, whereas AI target perception (`0x7ade0` / `0x26b920`)
     uses **only `campaign_team`** and treats `-1` as universally hostile.
   - Therefore, allied bots in Team Slayer require BOTH mapping `actor+0x2c → mp_team`
     (patching `0x5f87bf`) AND writing each player's matching `campaign_team`
     into `player+0xac` (`mjolnir_bots_teams`).
3. **`havok proxies` 16-slot cap (`TLS+0x268`, `0x50` B × 16)**: every live
   biped and vehicle consumes a Havok proxy slot (`0x37555b`). Hosting more
   than `16 - (players + vehicles)` simultaneous AI bipeds exceeds the array
   ceiling.
4. **Biped collision capsule (`bipd+0x604`)**: standing/crouching Havok
   `hkpCapsuleShape` blocks are built at load from `height standing` and
   `radius`; `crouchable` (`0x400`) pathfinding sector flags are never read by
   AI stance logic (`0x9bb40`).

## What a writer or hook must get right

1. **Launching Survival (`g_game_engines[4]`) vs patching Megalo (`mode == 3`)**
   **[traced]**: Survival runs under `game_options.mode == 2` and engine `4`
   (`0x21c4f0(&variant, 4)`), which automatically enables `ai_place`,
   `ai_place_wave`, `ai_allegiance`, `team_lives`, and Survival replication
   bits `38`/`39` without patching `0xfd83d`.
2. **Always keep `ai user hint data[0]` non-empty on AI scenarios** **[traced, live]**.
   `0x16d020` reads index `0` without checking block count.
3. **Never write `mp_team` to an AI unit without patching `0x5f87bf`** **[traced, live]**.
   The unit update loop resets `unit+0x1bb` to `0xff` (`-1`) every tick.
4. **Keep `players + vehicles + live AI bipeds <= 16` for Havok proxy safety**
   **[traced, live]**.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/survival/`:

- `rvas.rs`: verified CU4 RVAs for the Survival engine, 18 vtable overrides,
  `0x19c` globals, active skulls, and MP AI gates.
- `engine.rs`: `SURVIVAL_VTABLE_OVERRIDES` (all 18 overrides),
  `SurvivalGlobalsHeader` offsets (`0x19c` B), replication dirty bits `38`/`39`,
  and `allows_survival_respawn(game_over, team_lives, infinite_lives)` matching
  `0x2a0760`.
- `ai_gates.rs`: `GameOptionsMode` (`Campaign = 1`, `Survival = 2`,
  `Multiplayer = 3`), `allows_ai_place_in_stock_cu4`, `UnitTeamPair`
  (`#[repr(C)]`), and `evaluate_ai_perception_hostility` matching `0x7ade0`.
- `runtime.rs`: executable `FirefightRuntime`, `FirefightConfig`,
  `SurvivalBootConfig`, `FirefightPhase`, and `SurvivalSkull` wave/round/set/bonus-round
  state machine with `team_lives[8]`, `allows_survival_respawn`, dirty bits `38`/`39`,
  and MSB-first `BitWriter`/`BitReader` replication encode/apply.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Boot path & TLS allocation to launch Survival (Firefight) under UE5 [partially settled]**:
  `dll+0x21c4f0(&variant, type)` constructs game variants across all 4 engines
  (`1 -> 0x304/0xf890` Sandbox, `2 -> 0x303/0xf860` Megalo, `3 -> 0x101/0x838`
  Campaign, `4 -> 0x206/0x9d0` B Survival), `dll+0x29ea50` binds Survival TLS to
  `0x2c2f710`, and `dll+0x375470` (`0x37555b`) allocates the `havok proxies` `d@t@`
  array (`0x574`-byte header + elements at `TLS+0x268`) **[traced]**. Modeling
  `SurvivalBootConfig` captures these exact CU4 boot invariants, though a live
  end-to-end UE5 launch patching `dll+0xf6dd` (`03 → 04`) with `game_options.mode = 2`
  on a scenario carrying `survival_mode_globals` and wave squads has not yet been
  run in-game **[inferred]**.
- **Exact behavior when `havok proxies` (16 max) saturates**: we know the cap
  is 16 (`0x37555b`) and header size is `0x574` B at `TLS+0x268` **[traced]**,
  not whether the 17th biped falls back cleanly or fails physics initialization.
  *Why it matters:* sets the safe AI cap for Firefight waves and bot lobbies.
  *How to settle:* trace `havok_proxy_new` callers and spawn 17+ bipeds in a live
  test **[inferred]**.

## History

- **2026-12-12**: Traced Survival boot allocation paths (`0x21c4f0` variant
  table `1->0x304/0xf890`, `2->0x303/0xf860`, `3->0x101/0x838`, `4->0x206/0x9d0` B;
  `0x29ea50` Survival TLS binding; `0x375470`/`0x37555b` `0x574`-byte `havok proxies`
  header at `TLS+0x268`) **[traced]** and added `SurvivalBootConfig` in
  `crates/blam-sim/src/survival/runtime.rs`.
- **2026-12-05 (update)**: Added executable Firefight wave/round/set/skull
  state machine and dirty-bit `38`/`39` bitstream sync in
  `crates/blam-sim/src/survival/runtime.rs`.
- **2026-12-05**: Promoted Survival (Firefight) and Multiplayer AI to a formal
  CU4 engine reference article; traced all 18 Survival vtable overrides, the
  `0x19c`-byte Survival globals block, dirty bits `38`/`39` network
  replication, 56/57 live `survival_mode_*` script functions, and exact
  `ai_place` / `ai_allegiance` mode gates; added `crates/blam-sim/src/survival/` **[traced]**.
