# MJOLNIR Core Hook Catalog and Integration Guide

| | |
|---|---|
| **Subsystem** | MJOLNIR Core native hooks & runtime patch catalog (DLL + EXE) |
| **Tag data** | None directly; consumes loaded CU4 runtime globals, `game_options`, `map_variant`, and `game_variant` |
| **Game code** | `HaloSimulation_tag_release.dll` (base `0x180000000`) & `HaloCampaignEvolved.exe` (base `0x140000000`), CU4 |
| **Our code & tools** | `crates/blam-sim/src/hooks.rs`, `native/include/blam_cu4_abi.h`, `mjolnir sim hooks` |
| **Status** | Complete CU4 hook & threading safety catalog across all 11 subsystems (44 verified entries) |

## The idea in one paragraph

Modding Halo: Campaign Evolved without breaking deterministic simulation state,
fireteam network replication, or Unreal Engine 5 synchronization requires
knowing **where** each subsystem crosses between UE5 and Blam and **which
thread** is permitted to mutate each structure **[traced]**. This guide unifies
all 44 primary hook targets and byte-patch addresses across
`HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe` into one single
source of truth (`crates/blam-sim/src/hooks.rs` +
`native/include/blam_cu4_abi.h`), classifying every entry by threading safety
(`read-only-observe`, `thread-safe-queue`, `sim-thread-only`, `patch-bytes-only`)
so MJOLNIR modules share verified RVAs, ABI structs, and safety guards instead
of duplicating magic offsets **[traced, inferred]**.

## The tag data

The hook layer does not introduce new tag groups; instead, hooks interact with
runtime state hydrated from:

- `multiplayer_globals` (`mulg`), `multiplayer_object_type_list` (`motl`),
  `game_engine_settings_definition` (`wezr`), and `megalo_string_id_table`
  (`msit`) for custom/Forge/Survival modes **[traced, data]**.
- `scenario` (`scnr`) and `scenario_structure_bsp` (`sbsp`) via
  `main_game_load_map` (`dll+0x20d5d0`) and `scenario_load` (`dll+0x19bbd0`) **[traced]**.
- `game_variant` (`0xfc04` B at `game_options+0x15f0`) and `map_variant`
  (`0xd9c0` B at `TLS+0x250`) for runtime mode, Forge palette/budget, and
  Survival/Megalo execution **[traced]**.

## How the simulation uses it

### Build pins

| Binary | Relative path | Size | Base VA | Label |
|---|---|---|---|---|
| Simulation DLL | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` | 14,668,560 B | `0x180000000` | CU4 **[data]** |
| UE5 Host EXE | `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` | 230,866,704 B | `0x140000000` | CU4 **[data]** |

- PE timestamps (Simulation DLL): Steam `0x6a7a740a`, Game Pass `0x6a7a741d` **[data]**.

### Threading & safety rules

Every MJOLNIR hook belongs to one of four safety classes **[traced, inferred]**:

1. **`read-only-observe`**: inspects arguments, snapshots, or delegate callbacks
   without mutating simulation datums or TLS blocks (`FBlamSyncDuringPhysicsTickFunction::ExecuteTick`,
   `BlamSavedFilm::OnOpenedForRead`, `BlamRawInput::ReadInput`).
2. **`thread-safe-queue`**: pushes commands into lock-free SLIST queues
   (`Embedded[1]` Category 0 `dll+0x00e140`, `Embedded[4]` Category 3 `dll+0x00e510`),
   safe from UE5 game/UI threads because `dll+0x00e670` drains them on the sim thread.
3. **`sim-thread-only`**: must run strictly inside the 60 Hz worker thread
   (`TEB+0x58` TLS block at `0x650` B), covering Forge requests (`0x4074c0`),
   Megalo execution (`0x399110`), HaloScript eval (`0x1f8710`), physics (`0x663b90`),
   and replication (`0x4c7d00`).
4. **`patch-bytes-only`**: startup/idle byte or `u32` data patches (e.g.,
   `LAUNCH_ENGINE_BYTE` `0x00f6dd`, `AI_PLACE_MODE_GATE_JE` `0x00fd83d`,
   `CFG_MAX_FORGE_PLAYERS` `0x1252a68`).

### Verified CU4 Hook Catalog (44 entries)

#### UE5 ↔ Blam Bridge (`ue5-bridge`) **[traced]**

| ID | Module | RVA | Symbol | Safety | MJOLNIR use & hazard guard |
|---|---|---|---|---|---|
| `bridge_create_shell` | DLL | `0x006980` | `CreateBlamEngineShell` | `read-only-observe` | Capture `IBlamEngineHost*` + `IBlamEngineShell*` (`0x5a0` B). |
| `bridge_launcher_init` | EXE | `0x7b20a70` | `FBlamEngineLauncher::Initialize` | `read-only-observe` | Override `BlamEngineStartupOptions` cleanly at boot. |
| `bridge_sync_during_physics` | EXE | `0x7b25450` | `FBlamSyncDuringPhysicsTickFunction::ExecuteTick` | `read-only-observe` | Game-thread consumer of `Host[29]` & `Host[23]`. |
| `bridge_loose_tag_io_open` | EXE | `0x7b9e150` | `LooseTagIoHandler::Open` | `read-only-observe` | Unpacked loose-file tag/map/variant overrides outside IoStore. |
| `bridge_queue_push_cat0` | DLL | `0x00e140` | `EmbeddedQueue::PushCategory0Lifecycle` | `thread-safe-queue` | Enqueue Category 0 lifecycle/map/pause commands (`0x00..=0x10`). |
| `bridge_queue_push_cat3_console` | DLL | `0x00e510` | `EmbeddedQueue::PushCategory3Console` | `thread-safe-queue` | Safe async HaloScript/console eval without TLS spoofing. |
| `bridge_quit_mode_check_patch` | DLL | `0x00ef18` | `cat0_quit_mode_check_jne` | `patch-bytes-only` | Required alongside `0x00f6dd` so MP/Megalo quits cleanly. |
| `bridge_snapshot_match_state` | DLL | `0x010420` | `snapshot_match_state` | `sim-thread-only` | Tap `0x1f7d8` B PGCR/roster snapshot pushed to `Host[45]`. |

#### Multiplayer & Replication (`multiplayer`, `replication`) **[traced]**

| ID | Module | RVA | Symbol | Safety | MJOLNIR use & hazard guard |
|---|---|---|---|---|---|
| `mp_session_idle` | DLL | `0x4bc900` | `c_network_session::idle` | `sim-thread-only` | Observe 12-state session lifecycle & migration. |
| `mp_lifecycle_transition` | DLL | `0x5597e0` | `c_life_cycle_state_manager::transition_to_state` | `sim-thread-only` | Track pre-game/in-game/post-game transitions (`0..=8`). |
| `mp_pregame_start_status` | DLL | `0x55a2a0` | `c_life_cycle_state_handler_pre_game::get_game_start_status` | `sim-thread-only` | Inspect/override the 22 pre-game readiness blockers. |
| `mp_forge_player_cap_patch` | DLL | `0x1252a68` | `g_network_configuration.max_forge_players` | `patch-bytes-only` | Raise Forge cap `8 -> 16` (16-slot engine tables ready; 4 local cams, `0.25` inactivity = 4 stalled peers). |
| `mp_campaign_flow_subsystem` | EXE | `0x7b41a30` | `UBlamCampaignFlowGameSubsystem` | `read-only-observe` | Audit UE5 map-transition sequencing around `main_game_load_map`. |
| `rep_gateway_receive_oob` | DLL | `0x52fa90` | `c_network_message_gateway::receive_oob` | `sim-thread-only` | Inspect out-of-band connect/negotiation packets. |
| `rep_channel_dispatch_msg` | DLL | `0x4c7d00` | `c_network_channel::dispatch_message` | `sim-thread-only` | Hook in-channel messages (`2..=47`); consume exact bit count. |
| `rep_view_kill` | DLL | `0x50d050` | `c_simulation_view::kill` | `sim-thread-only` | Capture `ViewKillReason` before fireteam drops. |
| `rep_control_view_sandbox` | DLL | `0x565d90` | `c_replication_control_view::write_sandbox_transform` | `sim-thread-only` | Client→host 21-bit pos + 20b/14b Forge held transforms (`player+0x32c..+0x33c`). |

#### Megalo & Forge (`megalo`, `forge`) **[traced]**

| ID | Module | RVA | Symbol | Safety | MJOLNIR use & hazard guard |
|---|---|---|---|---|---|
| `megalo_action_execute` | DLL | `0x399110` | `megalo_action_execute` | `sim-thread-only` | Hook/extend actions `1..=106`; guard Action 101 subtable `0x39bde4` slot `10` (NULL crash hole). |
| `megalo_emit_incident` | DLL | `0x406560` | `megalo_emit_incident` | `sim-thread-only` | Intercept 28-byte kill/medal payloads before `Host[23]+0xb8`. |
| `megalo_hot_reload_round_reset` | DLL | `0x2ad560` | `megalo_round_reset_hot_reload` | `sim-thread-only` | Reload `.mglo` (`<= 0x5000` B) on round reset with `0x3f8a8d` patch. |
| `megalo_launch_engine_byte` | DLL | `0x00f6dd` | `cat0_load_map_launch_engine_byte` | `patch-bytes-only` | Switch engine byte (`03` Campaign → `01` Forge / `02` Megalo / `04` Survival). |
| `megalo_main_game_load_map` | DLL | `0x20d5d0` | `main_game_load_map` | `sim-thread-only` | Verify `0x20f530`/`0x198fe0`/`0x20f8a0` zone & reset state on Megalo swaps. |
| `megalo_zone_set_reset_patch` | DLL | `0x2ad2e2` | `game_engine_zone_set_reset_branch` | `patch-bytes-only` | Preserve map-variant spawned objects across zone-set activation. |
| `forge_editor_request_dispatch` | DLL | `0x4074c0` | `sandbox_editor_request_dispatch` | `sim-thread-only` | Queue Requests `0..=14`; pack Request 5 props at `+0x08`, `snap_index <= 5`. |
| `forge_apply_properties` | DLL | `0x3071e0` | `sandbox_apply_object_properties` | `sim-thread-only` | Host property write without grab; pair with `0x4d1b70(entry, 1)`. |
| `forge_grab_impl` | DLL | `0x306890` | `sandbox_grab_object_impl` | `sim-thread-only` | Null-guard Havok-less scenery markers (`object+0xcc` deref). |
| `forge_player_cursor_hold` | DLL | `0x301510` | `player_update_forge_cursor_and_hold` | `sim-thread-only` | Reads `player+0x32c..+0x33c` before `0x186856` clears it. |
| `forge_map_variant_mark_dirty` | DLL | `0x4d1b70` | `map_variant_mark_entry_dirty` | `sim-thread-only` | Replicate map-variant diffs (`1` props, `2` xform, `4` quota, `7` spawn/del). |

#### Survival/AI, Theater, Camera, Console, World Sync & Physics **[traced]**

| ID | Module | RVA | Symbol | Safety | MJOLNIR use & hazard guard |
|---|---|---|---|---|---|
| `survival_variant_init` | DLL | `0x21c4f0` | `game_engine_variant_initialize` | `sim-thread-only` | Build `0x9d0` B Survival (`4`) or `0xf890` B Sandbox (`1`) variants. |
| `survival_ai_place_internal` | DLL | `0x0fd810` | `ai_place_internal` | `sim-thread-only` | Monitor AI spawning vs `havok proxies` 16-entry cap (`TLS+0x268`). |
| `survival_ai_place_gate_patch` | DLL | `0x0fd83d` | `ai_place_mode_gate_je` | `patch-bytes-only` | Patch `74 22 -> eb 22` to permit `ai_place` under `mode == 3`. |
| `survival_ai_perception_update` | DLL | `0x07ade0` | `ai_perception_update` | `sim-thread-only` | Synchronize MP team bits with `campaign_team` (`unit+0x1ba`). |
| `theater_open_file` | DLL | `0x214320` | `saved_film_open_file` | `sim-thread-only` | Open `.film` (`0x1f9b8` B header) for Theater playback + `Host[43]`. |
| `theater_live_recorder` | DLL | `0x4d7570` | `saved_film_live_recorder` | `sim-thread-only` | Record `%s\\%s_%s.temp` live match film (`game_options+0x1da = 3`). |
| `theater_host43_opened_for_read` | EXE | `0x7a1dfe0` | `BlamSavedFilm::OnOpenedForRead` | `read-only-observe` | Observe UE5 delegate duration push when `.film` opens. |
| `camera_director_set_mode` | DLL | `0x219b90` | `c_director::set_camera_mode` | `sim-thread-only` | Select any of 13 cameras (`Flying=2`, `Authored=7`, `SandboxEditor=11`). |
| `camera_observer_collide` | DLL | `0x233640` | `observer_collide` | `sim-thread-only` | Override frustum/sphere camera pull-in for machinima. |
| `camera_host32_read_input` | EXE | `0x7b29220` | `BlamRawInput::ReadInput` | `read-only-observe` | Gate/capture UE5 `0x134` B raw input (always use deadman failsafe). |
| `hs_shell_execute` | DLL | `0x1f8710` | `hs_shell_execute` | `sim-thread-only` | Evaluate console/HS expressions (`"determinize "` prefix aware). |
| `hs_compile_and_evaluate` | DLL | `0x1f8b30` | `hs_compile_and_evaluate` | `sim-thread-only` | Capture typed HS result & compiler error (`0x18327f0`). |
| `world_snapshot_objects_units` | DLL | `0x011d20` | `snapshot_objects_units` | `sim-thread-only` | Stream 2,048 Blam objects & bone matrices to UE5 `Host[29]`. |
| `world_sync_objects_dispatch` | EXE | `0x7a10340` | `BlamSync::SyncObjectsDispatch` | `read-only-observe` | Observe Blam→UE5 `UBlam`/`AActor` lifecycle mapping. |
| `physics_object_set_velocity` | DLL | `0x663b90` | `object_set_velocity` | `sim-thread-only` | Deterministic velocity impulse (note `1e-8` wake guard in `0x2e1510`). |
| `physics_vehicle_update` | DLL | `0x625fc0` | `vehicle_physics_update` | `sim-thread-only` | Inspect/tune the 15 Reach vehicle physics solvers. |

## What a writer or native mod must get right

1. **Always pull RVAs and struct layouts from `native/include/blam_cu4_abi.h` or `blam-sim::hooks`** **[traced]**:
   never hand-copy RVA literals across C mods (`mjolnir sim hooks --json` exports the catalog directly).
2. **Never invoke `sim-thread-only` functions from the UE5 game thread** **[traced]**:
   use `Embedded[1..5]` (`0x00e140` / `0x00e510`) for cross-thread commands; only run inside TLS-owning Blam hooks (`TEB+0x58` populated) otherwise.
3. **Always enforce input-lock deadman timers when hooking `Host[32]::ReadInput` (`exe+0x7b29220`)** **[live, inferred]**:
   native UI panels that swallow keyboard/gamepad input must auto-release within `<= 2.5 s` if Lua/UMG stops heartbeating.
4. **Guard Action `101` button index `!= 10`** **[traced]**:
   whether authoring `.mglo` bytecode or hooking `0x399110`, reject slot `10` on `0x39bde4`.

## Our implementation and how to run it

- `crates/blam-sim/src/hooks.rs`: `HookModule`, `HookCategory`, `HookSafety`, `HookEntry`, `MJOLNIR_HOOKS` (44 entries), query helpers, and single-source parity tests.
- `native/include/blam_cu4_abi.h` + `crates/blam-sim/tests/native_abi_crosscheck.rs`: single-source C11/MSVC `/W4 /WX` header verified directly against `blam-sim`.
- `mjolnir sim hooks [--category <slug>] [--module <dll|exe>] [--json]`: CLI query tool inside `crates/blam-cli/src/sim.rs`.

Verify with:

```powershell
cargo test -p blam-sim hooks
cargo test -p blam-sim --test native_abi_crosscheck
cargo run -p blam-cli -- sim hooks --category forge
```

## Open questions

- **Multi-build RVA signature database (`native/signatures/` + CU5+ porting)**:
  we currently pin every hook statically to CU4 RVAs with explicit PE timestamp
  and size validation (`0x6a7a740a` / `0x6a7a741d`) **[traced, data]**. *Why it matters:*
  eliminates manual RVA re-basing across game updates. *How to settle:* map each
  of the 44 `HookEntry::id` anchors to masked byte patterns verified by
  `native/signatures/port_rvas.py` **[inferred]**.

## History

- **2026-12-12**: Authored the unified 44-entry CU4 MJOLNIR hook catalog (`crates/blam-sim/src/hooks.rs`), single-source C ABI header (`native/include/blam_cu4_abi.h`), and formal hook integration guide **[traced]**.
