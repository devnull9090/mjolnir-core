# Clean-room Rust simulation core (`blam-sim`)

Part of the [engine reference](engine_reference.md). This capstone article
summarizes how all traced CU4 subsystems of `HaloSimulation_tag_release.dll`
and `HaloCampaignEvolved.exe` compose inside the clean-room Rust crate
`crates/blam-sim`: a deterministic, headless, 60 Hz simulation engine featuring
`'d@t@'` datum tables, physics, combat/weapons/projectiles/64-object area
damage, Reach armor abilities, cooperative HaloScript and Megalo VMs, Forge
sandbox editing, Firefight wave/lives state machines, `jmad` skeleton pose
evaluation, and bit-packed Host↔Client network replication.

| | |
|---|---|
| Subsystem | Full clean-room Rust runtime (`sim_core`, `haloscript::{eval,bytecode}`, `megalo::executor`, `replication::{engine,motion}`, `combat::runtime`, `survival::runtime`, `animation::pose`, `geometry::{volumes,devices,cinematics,collision}`, `physics::vehicles`, `camera::observer`, `ai::command_scripts`, `audio_fx::effects`) |
| Tag data | All 137 CU4 tag groups, `scnr` trigger volumes/soft ceilings/`hs_syntax_datum`, `jmad` codecs `0..=9` (incl. `_curve_codec` WANG), `jpt!` flags, `eqip` flags, `vehi` physics blocks, `char` behavior masks, `.mvar` / `.mglo` / `.film` streams |
| Simulation code | `HaloSimulation_tag_release.dll` & `HaloCampaignEvolved.exe`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/` (21 subsystem modules + 12 integration test suites) |
| Tools | `cargo test -p blam-sim`, `cargo clippy -p blam-sim --no-deps --all-targets -- -D warnings` |
| Status | Complete clean-room Rust implementation covering every traced CU4 runtime subsystem and combining them into an executable 60 Hz deterministic simulation core (`SimulationWorld` + `CollisionWorld` + `BlamHost` + `HsVm`/`HsSyntaxTable`/`HsStackFrame` + `MegaloVm` + `ReplicationViewSession`/`PlayerMotionUpdate` + `FirefightRuntime` + `step_vehicle_suspension` + `ObserverCamera` + `CommandScriptState` + `RumbleState`); verified by 170 unit & integration tests across 12 integration test suites with zero warnings. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

`crates/blam-sim` turns every CU4 static trace in this reference into an
executable, dependency-light Rust library that runs without loading the
proprietary simulation DLL **[traced]**. At the center sits
`sim_core::SimulationWorld`, which allocates live entities inside exact
name-seeded `'d@t@'` slab tables (`DataArray<T>`), steps at CU4's fixed 60 Hz
cadence (`1/60` s), drives cooperative HaloScript S-expression threads (`HsVm`)
and Megalo gametype triggers (`MegaloVm`), integrates gravity/ballistics,
powered devices, weapons/projectiles, 64-object area damage, Reach equipment
abilities, and kill volumes, evaluates `jmad` skeletal poses (`animation::pose`)
and Firefight waves (`survival::runtime`), synchronizes worlds across peers via
MSB-first bit-packed packets (`replication::engine`), and publishes frame
snapshots to any host engine (UE5, headless server, or test harness) through
the clean-room `BlamHost` trait mirroring `IBlamEngineHost` **[traced]**.

## The tag data

`blam-sim` consumes and models the exact binary formats and runtime limits
measured across CU4 shipped tags and containers **[traced, data]**:

- **Datum tables & handles**: `0x70`-byte `'d@t@'` header with name-seeded
  16-bit generation counters (`"object"` 2,048, `"players"` 16, `"actor"` 96,
  `"squad"` 512, `"det hs thread"` 320, `"device groups"` 1,536, `"havok
  proxies"` 16).
- **Variant & script streams**: MSB-first 64-bit cache bitstream (`bitstream`),
  `0x1c`-byte Forge object properties and 31×21 (651) map-variant entries
  (`sandbox`), 106 Megalo actions + 17 conditions (`megalo`), and 1,695
  HaloScript functions + 1,475 external globals (`haloscript`).
- **Animation, combat, & world data**: 10 `jmad` codecs (`0xc79890`, `i16/32767`
  quaternions + `FrameInfoType` root deltas), 16 `jpt!` damage flags, 24 `eqip`
  armor-ability flags, 15 `vehi` physics blocks, 221 AI behaviors (`0x992bc0`),
  and `0x7c`-byte `scnr` trigger volumes (`0x2e4600`).

## How the simulation uses it

### Build pin

| | `HaloSimulation_tag_release.dll` | `HaloCampaignEvolved.exe` |
|---|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` | `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` |
| Game build | CU4 (`config/hce-build.lock.json`) | CU4 (`config/hce-build.lock.json`) |
| Size | 14,668,560 bytes | 230,866,704 bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` | `EB1DACA659207F2B5C8A6FD922917195AE9C8AE19E771E396E08906282A4B152` |
| Image base | `0x180000000` (all RVAs below are DLL RVAs) | `0x140000000` |

### Code map

| RVA | Role | Clean-room Rust counterpart | Label |
|---|---|---|---|
| `0x01af6e0` / `0x01af290` | 60 Hz main simulation frame & tick step | `sim_core::SimulationWorld::step_with_vms` | traced |
| `0x0011d20` / `0x000cebc` | `Host[29]` object sync & `Host[21]` `0x50`-byte observer snapshot | `sim_core::BlamHost` + `RecordingHost` | traced |
| `0x01f8710` / `0x01fdb27` | HaloScript shell & cooperative VM thread scheduler | `haloscript::eval::HsVm` | traced |
| `0x0399110` / `0x039f120` | Megalo action/condition/trigger VM | `megalo::executor::MegaloVm` | traced |
| `0x050c770` / `0x0549330` | Distributed simulation view, inactivity drops, & `0x4c`-byte player motion codec | `replication::engine::ReplicationViewSession` + `replication::motion` | traced |
| `0x05b8cb0` / `0x064ce90` | LCG damage roll, projectiles, & 64-object area damage | `combat::runtime` + `SimulationWorld::apply_area_damage` | traced |
| `0x029edf0` / `0x02a0760` | Firefight waves, shared lives, skulls, & dirty bits 38/39 | `survival::runtime::FirefightRuntime` | traced |
| `0x03d74d0` / `0x03b5690` | `jmad` Codec 1/2/3 & `_curve_codec` (WANG) Hermite spline poses | `animation::pose` + `SkeletonDef` | traced |

### Clean-room 60 Hz tick pipeline (`SimulationWorld::step_with_vms`)

```text
fn step_with_vms(world, host, hs_vm, megalo_vm):
    ticks = resolve_saved_film_tick_count(world.film, world.film_speed)  // 0, 1, or up to 3 at 3.0x
    for _ in 0..ticks:
        world.tick += 1
        host.on_tick_begin(world.tick)
        step_haloscript_threads(world, hs_vm)                            // sleep / sleep_until / wake
        step_megalo_triggers(world, host, hs_vm, megalo_vm)              // MainTick + inline 99 + HS 100
        step_weapons_equipment_devices_physics_shields(world, 1/60)      // JetPack, Armor Lock, gravity
        step_projectiles_and_64_object_area_damage(world, host)          // #526 candidate cap preserved
        step_cinematic_fade_and_kill_volumes(world)                      // units/creatures only
        expire_chud_medals_and_flush_cinematic_stops(world, host)        // Host[35]->slot_4 mirror
    publish_host29_object_syncs(world, host)
    publish_host21_observer_snapshots(world, host)
    host.on_effects_flush(world.tick)                                    // Host[23]->slot_15
```

## What a writer or hook must get right

1. **Always step at fixed `SIM_TICK_DT = 1.0 / 60.0` seconds** **[traced]**.
   All CU4 timers (shield recharge delay `240` ticks = 4 s, weapon ROF,
   Saved Film speed accumulator `[0.0, 3.0]`, and Firefight wave delays) assume
   60 Hz fixed ticks.
2. **Keep host and client `ReplicationViewSession` on `Established` (`5`)**
   **[traced]**. `build_delta_packet` and `apply_packet` enforce CU4's
   `0x50c770` view-mode ladder and reject stale out-of-order sequences or
   non-finite floats before mutating client world state.
3. **Honor `network_protocol == 4` (pure client) authority boundaries**
   **[traced]**. Pure clients cannot mutate `device groups` (`0x5bafc0`) or
   originate authoritative sound replication events (`0x2d42f0`).

## Our implementation and how to run it

All 21 modules live under `crates/blam-sim/src/`:

- **Core runtime & ABI**: `build_pin`, `hooks` (44-entry CU4 MJOLNIR hook catalog), `bitstream`, `bridge`, `runtime`, `world`, `sim_core` (plus crate-root `SimError` / `Result`).
- **Gameplay & scripting**: `sandbox`, `megalo` (`executor.rs`), `haloscript` (`eval.rs`, `bytecode.rs`), `survival` (`runtime.rs`, `SurvivalBootConfig`), `combat` (`runtime.rs`), `geometry` (`volumes.rs`, `devices.rs`, `cinematics.rs`, `collision.rs`).
- **Physics, presentation, & networking**: `physics` (`vehicles.rs` + `contacts.rs` sequential-impulse rigid-body contact solver), `audio_fx` (`XInputSetState` rumble pipeline), `chud`, `camera` (`observer.rs` quintic minimum-jerk camera + `ObserverCamera::collide`), `theater` (`TheaterBootConfig`), `animation` (`pose.rs`), `ai` (`command_scripts.rs` + `0x993320` behavior taxonomy), `multiplayer`, `replication` (`engine.rs`, `motion.rs`, `biped_codec.rs`, `vehicle_codec.rs`, `game_engine_codec.rs`).

Verify the entire crate and CLI tooling (`mjolnir sim hooks`, `decode-match-state`, `run-scenario`):

```powershell
cargo test -p blam-sim
cargo test -p blam-cli
cargo clippy -p blam-sim -p blam-cli --no-deps --all-targets -- -D warnings
```

## Open questions

- **Multi-body Havok rigid-body contact solver [settled for spheres/worlds]**:
  `physics::contacts` now provides an iterative projected Gauss-Seidel
  sequential-impulse contact solver (`solve_contacts`, Coulomb friction,
  restitution, and Baumgarte stabilization) wired into `SimulationWorld` over
  dynamic objects and `CollisionWorld` BVH triangles (`bipeds` default `0.0`
  restitution; crates/vehicles default `0.2`) **[inferred]**. Extending beyond
  bounding spheres to arbitrary convex polytope rotational inertia tensors
  remains future work **[inferred]**.
- **Direct `scnr` / `sbsp` runner wiring into `blam-sim` [settled]**:
  `mjolnir sim run-scenario`, `mjolnir sim hooks`, and `mjolnir sim decode-match-state`
  (`crates/blam-cli/src/sim.rs`) now feed `.scenario`/placement descriptors and
  `ce` / `pack16` BSP collision geometry directly into `SimulationWorld`
  with zero external runtime dependencies in `blam-sim` **[inferred]**.

## History

- **2026-12-12**: Added `physics::contacts` sequential-impulse rigid-body solver
  wired into `SimulationWorld`, `ObserverCamera::collide` BSP sweep/sphere
  pushout, `hooks.rs` (44 CU4 hooks across DLL & EXE), `native/include/blam_cu4_abi.h`,
  and `mjolnir sim hooks` / `decode-match-state` / `run-scenario` CLI
  subcommands **[traced, inferred]**.
- **2026-12-05 (update 3)**: Settled AI `g_behavior_definitions` (`0x993320`:
  81 impulses, 27 composites, 80 leaf actions, 7 `@`-substate decorators, 26
  dividers) and the 33-opcode, 4-channel `cs_atom` command-script runtime
  (`ai::command_scripts`, `0x7d5080`, `0x08e7a0`), implemented the 6-group
  13-DOF CU4 quintic minimum-jerk `ObserverCamera` (`camera::observer`,
  `0x233370`, `0x234720..0x235840`), and settled the Rumble -> `XInputSetState`
  (`0x1a8e20`, `0x1a9610`, `0x1a9750`) + profile haptic byte pipeline
  (`audio_fx::effects`, `chud::profiles`); verified by 170 unit & integration
  tests across 12 integration test suites.
- **2026-12-05 (update 2)**: Settled Reach 5-plane sector trigger prisms
  (`geometry::volumes::TriggerVolumePrism`, `0x2e4820`) and `0x14`-byte
  `hs_stack_frame` / `0x1fe080` destination pointer (`haloscript::vm`), and
  added clean-room 4-point raycast vehicle suspension (`physics::vehicles`)
  wired into `SimulationWorld`; verified by 159 unit & integration tests across
  11 integration test suites.
- **2026-12-05 (update)**: Added Codec `9` (`_curve_codec` WANG) 6-byte
  quaternion & cubic Hermite spline decoding (`animation::pose`),
  `c_replication_control_view` `0x4c`-byte player motion bitstream codec
  (`replication::motion`), compiled binary `.hsc` `HsSyntaxNode` loader
  (`haloscript::bytecode`), and static triangle-mesh `CollisionWorld` BVH wired
  into `SimulationWorld` (`geometry::collision`); verified by 156 tests.
- **2026-12-05**: Added capstone `blam-sim` runtime architecture reference
  covering the complete 21-module clean-room Rust simulation engine (`sim_core`,
  `haloscript::eval`, `megalo::executor`, `replication::engine`,
  `combat::runtime`, `survival::runtime`, `animation::pose`, and `geometry`).
