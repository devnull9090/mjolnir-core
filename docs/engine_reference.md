# Engine reference

A knowledge base on how the game's simulation works: what each subsystem does,
which tag fields drive it, where its code lives in the simulation DLL, and how
we know. It is written for two readers: a person who wants to understand or
change something, and an AI agent that has to get a fact right without
rediscovering it.

The game is Halo: Campaign Evolved. Its rules run in a **Blam simulation**
(`HaloSimulation_tag_release.dll`, a descendant of the Reach engine that reads
Halo 1 content), and Unreal Engine draws the result. Most "how does the game
decide X" questions are questions about the simulation and the tags it reads.

## How to read an article

Every article follows the same shape, so a fact is always in the same place:

1. **Header table**: the subsystem, its tag data, its code, our code and tools,
   and its status.
2. **The idea in one paragraph.**
3. **The tag data**: blocks, fields, sizes, limits, and what shipped maps
   actually put there.
4. **How the simulation uses it**: a build pin, a code map (address, role,
   evidence), and the behaviour as pseudocode in our own words.
5. **What a writer must get right**: the rules a tool has to follow.
6. **Our implementation and how to run it.**
7. **Open questions**, each with why it matters and how to settle it.
8. **History.**

Every claim carries an evidence label:

| Label | Meaning |
|---|---|
| **traced** | Read from the simulation's code in a disassembler. |
| **data** | Measured on shipped tags, with a tool anyone can run again. |
| **live** | Seen in the running game. |
| **inferred** | Fits everything else, but has not been tested on its own. |

Addresses are **RVAs in one named build**. Add the image base (`0x180000000`)
for Ghidra. An address without a build is worth nothing, because the game
updates; each article's build pin says which file it means, and
[build_lock.md](build_lock.md) says which build is current.

[How to research and verify](engine_research_method.md) has the method: the
Ghidra setup, how to anchor a function so it can be found again, how to census
shipped data, and what may and may not be committed.

## Articles

Written to the standard above:

| Article | Covers |
|---|---|
| [AI behavior tree, squads, orders, and command scripts](engine_ai_behavior.md) | All 221 compiled AI behaviors & 26 category headers (`0x992bc0`), 256-bit character behavior mask (`0x16e470`), all 35 named AI TLS tables & globals from `ai_initialize` (`0x07e5f0`, including `actor` 96, `squad` 512, `prop`, `stimulus`, `task records`, `command scripts`), and 421 live AI/command-script HS functions. |
| [AI pathfinding](engine_ai_pathfinding.md) | Sectors, links, refs and hints; how a ground contact becomes a sector; the instance policy gate; the pathfinding generator. |
| [Animation graph, codecs, IK, and render state cache](engine_animation.md) | All 10 compiled `jmad` compression codecs (`0xc79890`, stride `0x58`, including `_curve_codec` `0x3b3040`), exact `i16 / 32767` unit-normalized quaternion decode (`0x3d74d0`, `0x3dca50`), `animation_type`/`frame_info`/`ik_chain` enums, `cached object render states` (`TLS+0x218`, `0x1e8` × 1,024), and 64 live animation HS functions. |
| [Area damage](engine_area_damage.md) | How an explosion finds what it hurts: the sphere search, its 64-object cap, and why an object's bounding radius decides who is left out (#526). |
| [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md) | Two-level `Host[20]` `BlamAudio` Wwise dispatch (32 `0x00cdc0` sites: 30 calls across 17 inner slots + 2 caching helpers), `sound_impulse_start` (`0x2d42f0`) & net sound events `0x16..=0x18`, UE5 audio role providers, all 15 called `Host[23]` `BlamEffect` slots (`0, 2..=15` of 16), all 5 `Host[35]` sound-environment slots, `effect`/`lights` TLS arrays, and `rumble` (`TLS+0x278`, `0x7ac` B). |
| [Camera, observer, and director system](engine_camera_director.md) | All 6 live director classes (`0, 1, 2, 3, 5, 6`), all 13 camera classes (`0..=12`, including `Flying` `2`, Theater `Authored` `7`, and Forge `SandboxEditor` `11`), all 5 TLS camera/observer blocks, `c_director::set_camera_mode` (`0x219b90`), 32/47 live camera HS functions, `Host[31]` sync (`0x1abd0`), and `Host[32]` `ReadInput` (`exe+0x7b29220`). |
| [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md) | CHUD TLS blocks (`0x4682b0`), settled `0x50`-byte `Host[21]` observer/FOV snapshot (`0x00cebc..0x00d093`) & `observer_get_default_fov_radians` (`0x233be0`), unconditional `Host[23]` incident delivery + 4-slot medal FIFO (`0x406560..0x406fe0`, `ingd`/`gmeg`/`igpd`), `g_player_profiles[4]` (`0x171fea0`), `Host[30]`/`Host[33]` control bindings & look inversion, and `preferences.dat` (`Host[25]`). |
| [Clean-room Rust simulation core (`blam-sim`)](engine_sim_core.md) | Architecture and 60 Hz tick pipeline of the complete 21-module clean-room Rust simulation engine: `SimulationWorld`, `BlamHost`, `HsVm`, `MegaloVm`, bit-packed Host↔Client `ReplicationViewSession`, weapons/projectiles/64-object area damage & equipment, `FirefightRuntime`, and `jmad` skeleton pose evaluation. |
| [Combat: weapons, projectiles, damage, and equipment](engine_combat_weapons.md) | Weapon (`0x5c1090`/`0x5cf8fa`), projectile (`0x645950`/`0x646f53`/`0x64ce90`), `0x220`-byte `damage_data_new` (`0x65cf00`), exact deterministic LCG damage roll (`0x5b8cb0`), all 16 `jpt!` damage-effect flags (`0xa6a930`), and all 24 compiled Reach equipment / armor-ability flags (`0xa510d0`, `eqip_tag+0x230`). |
| [Death report](engine_death_report.md) | Who damaged a unit and how much (four attacker records, 5 s), how a player's death becomes the HUD's "KILLED BY" panel, and the mode test that keeps it out of multiplayer matches (CU5 `0x28afb9`). |
| [Forge (Sandbox engine)](engine_forge.md) | All 15 editor requests, the `0x1c` Forge properties block, all 32 differing sandbox vtable slots, sandbox variant options, 3-axis rotation/physics, and host↔client replication. |
| [HaloScript VM and console runtime](engine_haloscript.md) | All 1,695 HS functions (`0x81ba20`, 1,270 live / 425 stubbed at `0x1b2430`), all 1,475 external globals (`0x7ee540`, 197 backed / 1,278 unbacked; `1,695 + 1,475 = 3,170 = 0xc62`), all 69 value types (`0x9aa1c0`) & formatters (`0x81f760`), all 6 script types, dual `det`/`non-det` thread arrays (handle bit `15`), and `hs_shell_execute` / `hs_compile_and_evaluate`. |
| [Level loading, tag runtime, and checkpoints](engine_level_and_tags.md) | All 137 tag groups (`0x9aa460`), 15 string-id namespaces (`0x81fca0`), the 16-segment pre-biased compressed pointer arena (`0x2c2ccc0`), UE5 `ITagIoHandler` IoStore bridge (`exe+0x0c163720`) + loose-file fallback, `tag_is_active`/`tag_reload_force`/`tag_load_force`, 13-state launch machine (`0x13574e0`), `scenario_load`, zone sets, and checkpoints. |
| [Megalo and custom game engine](engine_megalo.md) | Complete 114-slot 4-engine vtable hierarchy (Sandbox, Megalo, Campaign, Survival), all 106 Megalo actions (including traced MCC/HCE actions `99..=106` and 6 no-ops), all 17 conditions, 6 trigger execution modes, 7 entry points, and the 28-byte UE5 incident channel (`Host[23]`). |
| [MJOLNIR Core hook catalog and integration guide](engine_mjolnir_hooks.md) | Unified 44-entry CU4 hook & byte-patch catalog across `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe` (`crates/blam-sim/src/hooks.rs`, `native/include/blam_cu4_abi.h`), threading/TLS safety classes, and hazard guards across all 11 subsystems. |
| [Multiplayer (Sessions & life-cycle)](engine_multiplayer.md) | The 12-state session machine, 17-peer / 16-player membership, all 37 session parameters, all 9 life-cycle states, matchmaking/CGB audit, all 22 game-start errors, per-mode caps, all-Distributed protocol, host migration, and UE5 shell bridge. |
| [Network drops](engine_network_drops.md) | Why the simulation lets a machine go: channel close reasons, view kill reasons, the world's drop to joining, and the `fireteam.log` lines that name them (#488, #498). |
| [Replication and transport](engine_replication.md) | All 48 network messages, out-of-band vs in-channel dispatch, channels and 5-state congestion control, simulation views (`0..4` / `0..5`), distributed scheduler subobjects, all 30 simulation entities, and all 71 simulation events. |
| [Saved Film and Theater engine](engine_theater.md) | Live CU4 Saved Film stack on both sides of the bridge: UE5 `/Script/BlamSavedFilm` (`Host[43]`, `exe+0xc14c340` 4-slot vtable), `game_options+0x1da` mode enum (`0..=3`), `0x385000..0x38c000` `.film` I/O and keyframe seek (`0x38a2e0`), `0x4d7570` live recorder, `3.0f` max speed clamp, Category-4 controls (`0..=2`), and live vs stubbed `saved_film_*` console audit. |
| [Survival (Firefight) and multiplayer AI](engine_survival_and_ai.md) | All 18 `c_survival_game_engine` (`g_game_engines[4]`, `0x845388`) vtable overrides, the `0x19c`-byte Survival globals block (`[TLS+0x38]+0x1bc`), `team_lives[8]`, built-in dirty-bit `38`/`39` network replication, 15-bit skull mask (`0x14f7428`), live `survival*`/`ai_place*`/`ai_allegiance*` console audit, and exact multiplayer AI gates (`0xfd810`, `0x1c3790`, `0x5f87bf`, `0x7ade0`). |
| [Trigger volumes, devices, cinematics, and world geometry controls](engine_collision_devices_cinematics.md) | `scenario_trigger_volume_test_point` (`0x2e4600`, Box & Sector + `0x14f1f0` AABB + `±1e-4` scale guard), inverted kill-volume bitset (`TLS+0x340`) & soft ceilings (`TLS+0x430`), `device groups` (`TLS+0x1a8`, `0x14` B × 1,536, `0x5bafc0`), `term`/`mach`/`ctrl` fields, all 3 cinematic TLS global blocks (`0x210f90`), `cinematic_start`/`cinematic_stop` (`0x211830`/`0x211a50`), and live HS audits. |
| [UE5-to-Blam synchronization bridge](engine_ue5_bridge.md) | Complete bi-directional ABI between `HaloCampaignEvolved.exe` and `HaloSimulation_tag_release.dll`: `CreateBlamEngineShell`, `BlamEngineStartupOptions`, Primary/Embedded/RuntimeInstance vtables, Categories `0..=4` + all 17 Category-0 commands, all 47 `IBlamEngineHost` slots & 23 `FBlamEngineLauncher` sub-interfaces, and per-frame double-buffered snapshots. |
| [Vehicles, bipeds, and Havok physics](engine_physics_vehicles.md) | `s_physics_constants` (`TLS+0x2a8`, default gravity `4.1712594 wu/s²`), all 15 Reach vehicle physics solvers (`vehi_tag+0x4c0`, `0x624510` / `0x625fc0` / `0x627678`), all 16 `g_motor_task_definitions` (`0x8e6780`), all 27 Havok collision groups (`0x9f6830`), `object_set_velocity` (`0x663b90` → `0x2e1510`), Havok/water TLS arrays, and physics HS audit. |
| [World state, datum tables, and UE5 actor sync](engine_world_sync.md) | TLS data-array architecture (`0x70`-byte `d@t@` header, 74 constructors), all 14 `g_object_type_definitions` (`0x8ca850`, `bipd` through `efsc` with exact datum sizes & hierarchies), all 20 `Host[38]` UE5 type registrations (`0x3b820`), and all 20 `Host[29]` per-frame object/unit/item/device/projectile sync slots inside `0x11d20` (13.7 KB). |

## The rest of what we know, by subsystem

These are older notes. They are accurate about what they measured, but they are
working logs rather than reference articles: some carry superseded turns, and
their addresses are for the build named at their top. Each is a candidate for
rewriting to the standard. The one-line summaries below were written from each
note's opening, not from a full read.

### The simulation itself

| Doc | Covers |
|---|---|
| [halosimulation_tag_release.md](halosimulation_tag_release.md) | Early CU2 shell notes (superseded on CU4 by [UE5-to-Blam synchronization bridge](engine_ue5_bridge.md) and [Level loading & tag runtime](engine_level_and_tags.md)). |
| [game_state_reader.md](game_state_reader.md) | External process reader for the object and player TLS tables (paired with [World state, datum tables, and UE5 actor sync](engine_world_sync.md)). |
| [tag_table_and_string_ids.md](tag_table_and_string_ids.md) | How the simulation indexes loaded tags and string ids. |
| [live_tag_locating.md](live_tag_locating.md), [guobjectarray_reader.md](guobjectarray_reader.md) | Finding a loaded tag's data in the running game. |
| [blam_console.md](blam_console.md) | `MJOLNIRBlamConsole` mod architecture and usage (CU4 runtime formalized in [HaloScript VM and console runtime](engine_haloscript.md)). |
| [blam_script.md](blam_script.md) | Scenario `.hsc` syntax datums, decompiler, and corpus census (CU4 VM runtime formalized in [HaloScript VM and console runtime](engine_haloscript.md)). |
| [re/ce_map_scripts.md](re/ce_map_scripts.md) | Custom Edition map scripts on this engine. |

### Level geometry and collision

| Doc | Covers |
|---|---|
| [re/collision_bsp/README.md](re/collision_bsp/README.md) | How the simulation resolves collision BSP data at runtime, and why a resized collision table crashes it. |
| [ce_terrain_collision.md](ce_terrain_collision.md) | Halo CE terrain as this engine's collision. |
| [heightfield_collision.md](heightfield_collision.md) | Master heightfields for large terrain and the collision prototype built from them. |
| [ce_native_support.md](ce_native_support.md) | Which CE tag data the engine reads natively. |
| [new_scenario_loading.md](new_scenario_loading.md) | What a brand-new scenario needs before the game will start it. |

### AI

| Doc | Covers |
|---|---|
| [engine_ai_pathfinding.md](engine_ai_pathfinding.md) | Where an AI can walk (the reference article). |
| [re/ai_in_multiplayer.md](re/ai_in_multiplayer.md) | Early investigation of `ai_place` in multiplayer (formalized on CU4 in [Survival (Firefight) and multiplayer AI](engine_survival_and_ai.md)). |
| [bots.md](bots.md) | Squads, firing positions and characters generated for converted maps. |
| [pwr_ai_feasibility.md](pwr_ai_feasibility.md) | Covenant AI on a 2 km map: budgets, dropships, objectives. |

### Game rules and multiplayer

| Doc | Covers |
|---|---|
| [re/megalo_engine.md](re/megalo_engine.md), [re/reach_game_engine.md](re/reach_game_engine.md) | Working history for the Megalo engine (formalized on CU4 in [Megalo and custom game engine](engine_megalo.md)). |
| [re/megalo_variant_format.md](re/megalo_variant_format.md), [re/variant_network_safety.md](re/variant_network_safety.md) | The game variant bitstream, and what is safe to send to clients. |
| [game_modes.md](game_modes.md), [custom_game_types.md](custom_game_types.md) | Which modes run, and writing new ones. |
| [engine_forge.md](engine_forge.md) | Forge / sandbox engine (the reference article; supersedes the working notes in [re/forge_engine.md](re/forge_engine.md), paired with [re/map_variant_format.md](re/map_variant_format.md)). |
| [re/medals.md](re/medals.md), [re/restored_cheats.md](re/restored_cheats.md), [re/lift_push.md](re/lift_push.md), [re/client_sound_roles.md](re/client_sound_roles.md) | Smaller mechanisms, each traced once (medals, lift push, and client sound roles are formalized on CU4 in [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md), [Vehicles, bipeds, and Havok physics](engine_physics_vehicles.md), and [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md)). |
| [re/world_listener_guard.md](re/world_listener_guard.md) | The BlamEngine world tracker's listener set, the joiner crash at `exe+0x7b8516a` (#262) and the guard against it. |

### Tags and files

| Doc | Covers |
|---|---|
| [tag_data_pipeline.md](tag_data_pipeline.md) | Where tag data lives in the game's packages. |
| [tag_body_format.md](tag_body_format.md) | The layout section that describes a tag's blocks and fields. |
| [jmad_format.md](jmad_format.md) | Animation graph frames. |
| [iostore_packaging.md](iostore_packaging.md) | Getting an edited tag back into the game. |
| [wwise_audio_format.md](wwise_audio_format.md) | Where the audio lives. |
| [mcc_engine_deltas.md](mcc_engine_deltas.md) | Multi-game MCC engine deltas (Halo 1 through Halo 4 & H2A MP), unified DLL ABI, verified v13 header/tag-table layouts, and dual-path UE5 conversion IR (`stage_ir.json`). |

## Facts that keep coming up

| Fact | Label | Source |
|---|---|---|
| One world unit is 3.048 m. Unreal's coordinates are world units x 304.8 with y negated. | data | `crates/blam-cli/src/level_navmesh.rs` |
| Pathfinding link and vertex indices are unsigned 16-bit, `0xFFFF` for none. | data | [AI pathfinding](engine_ai_pathfinding.md) |
| A tag-data address inside the simulation is a 32-bit value `x`; the pointer is `segment_table[x >> 28] + x * 4`, with the segment table at RVA `0x2c2ccc0` (CU4). | traced | seen in every pathfinding reader |
| An `instanced geometry instances` element is 148 bytes; its definition index is the short at `+0x34`, its pathfinding policy the byte at `+0x7c`. | traced, data | [AI pathfinding](engine_ai_pathfinding.md) |
| `generate_pathfinding` is a stub, so the shipped simulation cannot regenerate pathfinding. The release build points 425 script functions at one shared return-false handler. | traced | [AI pathfinding](engine_ai_pathfinding.md), [re/restored_cheats.md](re/restored_cheats.md) |
| AI is not placed in a multiplayer game by the stock script functions. | traced, live | [re/ai_in_multiplayer.md](re/ai_in_multiplayer.md) |
| An explosion considers only the first 64 objects whose bounding spheres reach it. An undamageable object with a large `bounding radius` takes a place in every nearby blast's list. | traced, live | [Area damage](engine_area_damage.md) |
| Forge editor Request `5` (set properties) reads the `0x1c`-byte property block at `(req + 9) & ~1` = `req + 0x08` (leaving a 4-byte gap after `object_datum` at `+0x00`), in both the local queue and net event `0x3e`. | traced | [Forge](engine_forge.md) |
| Map-variant replication uses 31 entities of 21 entries (`31 × 21 = 651`), 3 bits per slot: `1` = identity + properties, `2` = transform + parent, `4` = quota (`min`/`max`/`placed`). | traced | [Forge](engine_forge.md) |
| Each `g_tag_segments[seg]` (`0x2c2ccc0`, 16 × 1 GiB) stores `aligned_base - (seg << 30)` so `g_tag_segments[x >> 28] + x * 4` decodes 32-bit tag offsets with zero bitmask; segment `15` holds the DLL's own `.data` window. | traced | [Level loading & tags](engine_level_and_tags.md) |
| `tag_is_active` (`0x1f1210`) tests a 4 KiB active-tag filter bitset at `0xb6cb68` (not the loaded-tag bitset `[0x182d1e8]+0x58`); `tag_load_force`/`tag_unload_force` share a compiled-out no-op at `0x1b1bb0`. | traced | [Level loading & tags](engine_level_and_tags.md) |
| Megalo actions `99..=106` are live MCC/HCE extensions: `99` inline trigger, `100` execute HaloScript by `string_id`, `101` button-pressed read, `102..103` no-op, `104..105` player/team spawn vehicle (`vehi`), `106` hide/unhide object. Incidents flow to UE5 via `Host[23]` (`+0xb8`) slot `4`. | traced | [Megalo](engine_megalo.md) |
| All 14 `g_object_type_definitions` (`0x8ca850`, `bipd`..`efsc`) are registered with UE5 `Host[38]` alongside 6 auxiliary types (`effe`, `snd!`, `lsnd`, `scmb`, `cine`, `drdf`) and synced each tick across 20 `Host[29]` vtable slots inside `0x11d20` (unit bitmask `0x1003`, device bitmask `0x190`). | traced | [World state & UE5 actor sync](engine_world_sync.md) |
| `c_survival_game_engine` (`g_game_engines[4]`, `0x845388`) ships intact with 18 overrides, `0x19c` B Survival globals at `[TLS+0x38]+0x1bc`, built-in dirty-bit `38`/`39` network replication (`0x29fc7b`), and 56/57 live `survival*` functions; `ai_place` (`0xfd810`) and `ai_allegiance` (`0x1c3790`) accept Campaign (`1`) or Survival (`2`) natively, blocking only Megalo/Forge (`3`). | traced | [Survival & multiplayer AI](engine_survival_and_ai.md) |
| Saved Film / Theater ships live on both sides of the ABI (`Host[43]` `/Script/BlamSavedFilm` at `exe+0xc14c340` and `dll+0x385000..0x38c000` / `0x213678..0x2161c0`), clamps playback speed to `[0.0, 3.0]` (`0x8f2c54`), and dispatches Category-4 subtype `2` (`0x214d50`) to keyframe tick seek (`0x38a2e0` → `0x13d4420`). | traced | [Saved Film & Theater](engine_theater.md) |
| Local viewports use 6 director classes (`0, 1, 2, 3, 5, 6` at `TLS+0x148`, `0x1ac` B/user) and 13 camera classes (`0..=12` via `c_director::set_camera_mode` `0x219b90`), including `Flying` (`2`), Theater `Authored` (`7`), and Forge `SandboxEditor` (`11`, reading `s_sandbox_editor_state`). | traced | [Camera, observer & director](engine_camera_director.md) |
| The 3,170 (`0xc62`) commands `Primary[5]` registers in UE5 are `1,695` HaloScript functions (`0x81ba20`, 1,270 live / 425 stubbed at `0x1b2430`) plus `1,475` external globals (`0x7ee540`, 197 backed / 1,278 unbacked); HS thread handle bit `15` selects `non-det hs thread` (`TLS+0x350`, 4) vs `det hs thread` (`TLS+0x360`, 320). | traced | [HaloScript VM & console](engine_haloscript.md) |
| `object_cause_damage` (`0x5b8cb0`) rolls Blam's LCG `[TLS+0x4b0]` (`* 0x19660d + 0x3c6ef35f`) across `jpt!` lower/upper bounds, and all 24 Reach `global_equipment_type_flags` (`0xa510d0`, `eqip_tag+0x230`: `jet_pack`, `invincibility_mode`, `sprint`, `hologram`, `special_move`, `spawner`, etc.) remain compiled in CU4. | traced | [Combat, weapons & equipment](engine_combat_weapons.md) |
| Default world gravity is `4.1712594 wu/s²` (`0x8f2cc4`, `TLS+0x2a8`), all 15 Reach vehicle solvers live at `vehi_tag+0x4c0` (`0x627678`), and `Host[20]` dispatches Wwise through a 2-level vtable (`Host[20]->slot_0()` → 17 inner slots) while networked impulse sounds use events `0x16` (attached 3D), `0x17` (non-positional 2D), and `0x18` (unattached 3D). | traced | [Vehicles & physics](engine_physics_vehicles.md), [Audio, effects & rumble](engine_audio_effects.md) |
| `Host[21]` fills a `0x50`-byte orthonormalized observer/FOV snapshot from `TLS+0x4e8` (`78.0°` base / profile FOV clamped `[1°, 150°]`), `Host[33]` provides Input & Control Settings / Bindings (not rumble), and medals queue through a 4-slot FIFO (`0x406560..0x406fe0`) backed by unconditional `Host[23]` incident delivery. | traced | [CHUD, medals & profiles](engine_chud_profiles.md) |
| All 10 `jmad` compression codecs live at `0xc79890` (`stride 0x58`, including `_curve_codec` `0x3b3040` / `0x3b43b0` → `0x3b5690` → `0x3aeac0`) with `i16 / 32767` unit-normalized quaternion decoding (`0x3d74d0`, `0x3dca50`), and all 221 AI behaviors (`0x992bc0`, 26 dividers + 195 behaviors) map directly into a 256-bit character enable mask (`0x16e470`) alongside 35 named AI TLS structures (`0x07e5f0`). All traced subsystems are combined in the clean-room 60 Hz Rust core at `crates/blam-sim/src/sim_core/`. | traced | [Animation & codecs](engine_animation.md), [AI behavior tree](engine_ai_behavior.md) |
| Kill volumes use an inverted disabled bitset at `TLS+0x340` (`0x3ff800` dirty mask), soft ceilings use `TLS+0x430` (`0x1e_0000_0000`), `device groups` (`TLS+0x1a8`, `0x14` B × 1,536) reject pure clients (`protocol == 4`) and enforce one-shot lockouts (`flags & 3 == 3`), and `cinematic_start`/`stop` (`0x211830`/`0x211a50`) toggle HUD/AI and notify UE5 via `Host[35]->slot_4`. | traced | [Trigger volumes, devices & cinematics](engine_collision_devices_cinematics.md) |

## Adding an article

1. Name it `engine_<subsystem>.md` in `docs/` and list it under the `engine`
   section of `docs/site.json`, or the docs sync fails.
2. Follow the eight-part shape above. Start from
   [AI pathfinding](engine_ai_pathfinding.md).
3. Put a label on every claim, and a build pin above every address.
4. Give each open question a way to settle it. An article that says what is
   not known is worth more than one that reads as finished.
5. Add a row to the article table here, and move the old note's row out of the
   "rest of what we know" tables once the article replaces it.

## For AI agents

- Start here, then read the one article for the subsystem you are changing.
  The header table tells you which crate and which tools to open.
- Trust the labels. **traced** and **data** claims can be built on. Treat
  **inferred** as a hypothesis and test it before a design depends on it.
- Before using an address, check the article's build pin against
  `config/hce-build.lock.json`. If they differ, use the article's "finding it
  again" anchors instead of the address.
- When you learn something new, put it in the article, with its label, not
  only in a commit message or a session note.
- Decompiler output never goes in the repository. Describe behaviour in your
  own words and pseudocode ([how to research](engine_research_method.md)).
