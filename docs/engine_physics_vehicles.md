# Vehicles, bipeds, and Havok physics

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` runs rigid-body and character physics through
Havok, initializes and steps bipeds (`0x0df8` B) and vehicles (`0x0dc0` B),
dispatches all 15 Reach vehicle physics subclasses (`human_tank` through
`revenant`), manages the 16 shared motor programs (`g_motor_task_definitions`),
maintains global physics constants (`TLS+0x2a8`, default gravity
`4.1712594 wu/s²`), and handles `object_set_velocity` and water physics. It
formalizes [re/lift_push.md](re/lift_push.md) and pairs with
[World state, datum tables, and UE5 actor sync](engine_world_sync.md) and
[Combat: weapons, projectiles, damage, and equipment](engine_combat_weapons.md).

| | |
|---|---|
| Subsystem | Havok physics (`0x2dd05e`, `0x2e1510`), global `s_physics_constants` (`TLS+0x2a8`), biped (`0xd6ed60`) & vehicle (`0xd6ef70`) type definitions, 15 vehicle physics solvers (`0x624510` / `0x625fc0`), 16 motor programs (`0x8e6780`), and water physics cache (`0x317390`) |
| Tag data | `bipd` (`0x0df8` B datum), `vehi` (`0x0dc0` B datum, 15 vehicle physics blocks at `vehi_tag+0x4c0`), `phmo` (physics model), `coll` (collision model), and 27 Havok collision groups (`0x9f6830`) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/physics/` (`rvas.rs`, `constants.rs`, `vehicles.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of `s_physics_constants` (`TLS+0x2a8`), `physics_set_gravity` / `object_set_velocity` / `havok_set_velocity`, all 27 Havok collision groups (`0x9f6830`), all 15 vehicle physics blocks (`vehi_tag+0x4c0`, `0xa52860`) and `0x625fc0` jump targets (`0x627678`), all 16 `g_motor_task_definitions` (`0x8e6780`), Havok/water TLS arrays, and the physics/vehicle HaloScript audit (81 live, 13 stubbed); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every dynamic world object with physical presence attaches to Havok through a
`havok components` datum (`0xc0` B, max 1,500), interacting across **27
collision groups** (`0x9f6830`) under global constants stored at `TLS+0x2a8`
(default gravity **`4.1712594 wu/s²`**, water density `1.0`, air density
`0.0011`, walkable slope cosine `0.819152` ≈ `cos(35°)`) **[traced, live]**.
Bipeds (`0x0df8` B) and vehicles (`0x0dc0` B) share the `motor → unit` class
hierarchy and execute per-tick locomotion through a **16-entry motor program
table** (`g_motor_task_definitions` at `dll+0x8e6780`, with vehicles activating
program `11`) **[traced]**. Each vehicle tag selects one of **15 Reach vehicle
physics solvers** by populating exactly one of 15 consecutive tag blocks
starting at `vehi_tag+0x4c0` (`human_tank` through `revenant`), which
`vehicle_get_type` (`0x624510`) scans linearly and `vehicle_physics_update`
(`0x625fc0`) dispatches through a 15-entry jump table (`0x627678`) **[traced]**.

## The tag data

- **15 vehicle physics blocks (`vehi_tag+0x4c0`, schema `0xa52860`)**: every
  `vehi` tag contains 15 consecutive 12-byte Blam tag-block headers starting at
  offset `+0x4c0` (`0x4c0..0x574`) **[traced]**:

| Index | `vehi` tag offset | Schema field | Tag block | `0x625fc0` jump target |
|---:|---:|---|---|---:|
| 0 | `+0x4c0` | `type-human_tank` | `human_tank_block` | `0x62607c` |
| 1 | `+0x4cc` | `type-human_jeep` | `human_jeep_block` | `0x6261bb` |
| 2 | `+0x4d8` | `type-human_plane` | `human_plane_block` | `0x6266a9` |
| 3 | `+0x4e4` | `type-wolverine` | `wolverine_block` | `0x6263c7` |
| 4 | `+0x4f0` | `type-alien_scout` | `alien_scout_block` | `0x626762` |
| 5 | `+0x4fc` | `type-alien_fighter` | `alien_fighter_block` | `0x626998` |
| 6 | `+0x508` | `type-turret` | `turret_block` | `0x6269f8` (shared) |
| 7 | `+0x514` | `type-mantis` | `mantis_block` | `0x6269f8` (shared) |
| 8 | `+0x520` | `type-vtol` | `vtol_block` | `0x626a00` |
| 9 | `+0x52c` | `type-chopper` | `chopper_block` | `0x626d17` |
| 10 | `+0x538` | `type-guardian` | `guardian_block` | `0x6269f8` (shared) |
| 11 | `+0x544` | `type-jackal-glider` | `jackal_glider_block` | `0x626814` |
| 12 | `+0x550` | `type-boat` | `boat_block` | `0x626fb5` |
| 13 | `+0x55c` | `type-space-fighter` | `space_fighter_block` | `0x62718d` |
| 14 | `+0x568` | `type-revenant` | `revenant_block` | `0x6271ed` |

- **27 Havok collision groups (`dll+0x9f6830`)**: `0: everything`,
  `1: environment`, `2: environment only`, `3: small crate`, `4: crate`,
  `5: huge crate`, `6: item`, `7: projectile`, `8: machine`,
  `9: early mover machine`, `10: creature`, `11: biped`, `12: dead biped`,
  `13: super collidable ragdoll`, `14: ragdoll`, `15: vehicle`,
  `16: vehicle friction points`, `17: forge dynamic scenary` (engine spelling),
  `18: small expensive plant`, `19: expensive plant`, `20: proxy`,
  `21: huge vehicle`, `22: behemoth`, `23: character posture`,
  `24: item blocker`, `25: user00`, `26: user01` **[traced]**.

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
| `0x0d6ed60` | `g_object_type_definitions[0]` (`bipd`, `0x0df8` B): `new=0x615ad0`, `delete=0x6159b0`, `update=0x617a80`, `move=0x617de0`, `0x615be0`, `0x6190d0`, `0x61ef90`, `0x621690`. | traced |
| `0x0d6ef70` | `g_object_type_definitions[1]` (`vehi`, `0x0dc0` B): `new=0x6242f0`, `delete=0x624140`, `update=0x624600`, `physics=0x625fc0`, `init_type=0x6241e0`, `0x625330`, `0x625570`. | traced |
| `0x08e6780` | `g_motor_task_definitions[16]`: 16 motor/locomotion program descriptors (`0xd71680..0xd71f50`); vehicle motor is index `11` (`0xd71d10`: init `0x6bbdd0`, update `0x6bcab0`, physics `0x6c05f0`). | traced |
| `0x0624510` | `vehicle_get_type(object_handle)`: scans the 15 tag blocks at `vehi_tag+0x4c0` (`stride 12`) and returns the first non-empty index `0..=14` (or `-1`). | traced |
| `0x0625fc0` | `vehicle_physics_update` (4,207 B): reads embedded physics state at `vehicle_datum+0x9e8`, calls `0x624510`, and jumps through the 15-entry table at `0x627678`. | traced |
| `0x0630d20` | Vehicle suspension/wheel/boost runtime helper also queried by `Host[29]` object sync (`0x14160` in `0x11d20`). | traced |
| `0x09f6830` | `havok_collision_groups[27]`: string table for all 27 Havok collision layers. | traced |
| `0x02dd05e` | Havok subsystem init: allocates `havok gamestate` (`TLS+0x438`), `havok components` (`0xc0` × 1,500), `havok contact points` (`0x50` × 1,024), and `ragdolls` (`0x1d4` × 7, `TLS+0x338`, constructor `0x2dd587`). | traced |
| `0x03754a0` | Constructs `havok proxies` (`0x50` × 16, `TLS+0x268`). | traced |
| `0x0317390` | Constructs `water physics cache` (`0x9c` × 96). | traced |
| `0x01b8fe0` | `physics_constants_reset` HS evaluator: resets all 8 fields of `s_physics_constants` at `TLS+0x2a8`. | traced |
| `0x01b9060` | `physics_set_gravity` HS evaluator: writes `scale * 4.1712594f` (`0x8f2cc4`) to `[TLS+0x2a8]+0x00`; on change calls `0x2ddf70` (update Havok gravity) and `0x2dda30` (wake bodies). | traced |
| `0x01b9110` | `physics_set_velocity_frame` HS evaluator: writes `(vx, vy, vz)` to `[TLS+0x2a8]+0x0c..+0x17`. | traced |
| `0x01b9190` | `physics_disable_character_ground_adhesion_forces` HS evaluator: clamps duration to `[0.0, 5.0]` s, converts via `0x210840` (`seconds_to_ticks`), adds current tick `[TLS+0x98]+0x0c`, writes `[TLS+0x2a8]+0x18`. | traced |
| `0x0663b90` | `object_set_velocity(obj, fwd, left, up)` (called by HS `0x1b6320` 2-arg and `0x1b64f0` 4-arg): transforms local impulse by object basis (`+0x50..+0x64`), writes world velocity (`+0x68`), calls `0x2e1510`, wakes via `0x5a5eb0`/`0x59f470`/`0x5aa740`. | traced, live |
| `0x02e1510` | `havok_set_velocity`: reads Havok component handle at `object_datum+0xcc`, tests flag `0x400` at `+0xdc`, rejects near-zero vectors below `1e-8` (`0x8f24f0`), and pushes linear/angular velocity to the Havok rigid body. | traced, live |

### Global `s_physics_constants` (`TLS+0x2a8`, `0x20` bytes)

Reset by `physics_constants_reset` (`0x1b8fe0`) and updated by the live
`physics_*` HaloScript evaluators **[traced]**:

```text
struct s_physics_constants { // TLS+0x2a8, 0x20 bytes
    +0x00: f32      gravity;                                  // default 4.1712594 wu/s^2 (0x40857af5)
    +0x04: f32      water_density;                            // default 1.0f (0x3f800000)
    +0x08: f32      air_density;                              // default 0.0011f (0x3a902de0)
    +0x0c: [f32; 3] velocity_frame;                           // default (0.0, 0.0, 0.0)
    +0x18: i32      character_ground_adhesion_disabled_until; // absolute sim tick (0 = active)
    +0x1c: f32      walkable_slope_cosine;                    // default 0.819152f (0x3f51b3f3 ~= cos(35 deg))
}
```

Four backed HaloScript float globals further tune Havok activation and water
drag **[traced]**:

| HS Global | RVA | Default | Meaning |
|---|---:|---:|---|
| `minimum_havok_object_acceleration` | `0xa57f94` | `0.05` | Minimum acceleration threshold for generic Havok objects |
| `minimum_havok_biped_object_acceleration` | `0xa57f90` | `0.30` | Minimum acceleration threshold for biped Havok bodies |
| `water_physics_velocity_minimum` | `0x9e2b64` | `0.50` | Lower velocity bound for water drag/buoyancy response |
| `water_physics_velocity_maximum` | `0x9e2b60` | `3.00` | Upper velocity clamp for water physics response |

### Havok and water TLS tables

All six Havok and water physics runtime structures traced on CU4 **[traced]**:

| Array / block | Element size | Max count | TLS slot / scope | Constructor |
|---|---:|---:|---|---:|
| `havok gamestate` | `0x08` | singleton | `TLS+0x438` | `0x2dd05e` |
| `havok components` | `0xc0` (192 B) | 1,500 | gamestate | `0x2dd148` |
| `havok contact points` | `0x50` (80 B) | 1,024 | gamestate | `0x2dd24c` |
| `havok proxies` | `0x50` (80 B) | 16 | `TLS+0x268` | `0x3754a0` |
| `ragdolls` | `0x1d4` (468 B) | 7 | `TLS+0x338` | `0x2dd587` |
| `water physics cache` | `0x9c` (156 B) | 96 | gamestate | `0x317390` |

### `vehicle_new` (`0x6242f0`) and `physics_set_gravity` (`0x1b9060`) behavior

Both entry points follow the traced CU4 sequences below **[traced]**:

```text
fn vehicle_new(object_handle, placement_data):
    datum = object_get_datum(object_handle)       // 0x0dc0 B
    resolve vehi tag and hlmt model tag
    clear runtime seat/trick handles (+0xb44..+0xd60, 0x200 B at +0xb60)
    vehicle_init_type(object_handle)              // 0x6241e0: initializes physics block at +0x9e8
    motor_off = *(u16*)(datum + 0x1a2)
    prev_program = *(i32*)(datum + motor_off)
    if prev_program != -1:
        call g_motor_task_definitions[prev_program]->exit(object_handle)
    *(i32*)(datum + motor_off) = 11               // 0xb: vehicle motor program (0xd71d10)
    call g_motor_task_definitions[11]->enter(object_handle)

fn physics_set_gravity(scale: f32):
    new_g = scale * 4.1712594f                    // 0x8f2cc4
    if new_g != tls_physics_constants.gravity:
        tls_physics_constants.gravity = new_g
        g_havok_gravity_dirty = true              // 0xbd2a35
        havok_update_world_gravity()              // 0x2ddf70
        havok_wake_all_bodies()                   // 0x2dda30
```

### HaloScript audit (physics and vehicles)

Across `hs_function_table` (`0x81ba20`) and `hs_external_globals` (`0x7ee540`)
**[traced]**:

- **81 live / 13 stubbed functions**: `object_set_velocity` (`0x1b6320` /
  `0x1b64f0`), `object_wake_physics` (`0x1b5950`), `object_set_physics`
  (`0x1b5e70`), `physics_constants_reset` (`0x1b8fe0`), `physics_set_gravity`
  (`0x1b9060`), `physics_set_velocity_frame` (`0x1b9110`),
  `physics_disable_character_ground_adhesion_forces` (`0x1b9190`),
  `unit_enter_vehicle*`, `unit_exit_vehicle`, `vehicle_load_magic`,
  `vehicle_unload`, `vehicle_driver`, `vehicle_gunner`, and `biped_morph` are
  all **live**; all 11 `havok_debug_*` / `havok_profile_*` /
  `havok_dump_world*` / `havok_reset_allocated_state` commands plus
  `cheat_all_vehicles` and `debug_spawning_moving_vehicle` are **stubbed** at
  `0x1b2430`.
- **8 backed / 107 unbacked globals**: the 4 float constants above plus
  `disable_expensive_physics_rebuilding` (`0x9e75f2`) and 3 water render flags
  are backed; all `havok_collision_tolerance` / `havok_thread_count` /
  `havok_debug_mode` globals are unbacked (`nullptr`).

## What a writer or hook must get right

1. **Populate exactly one vehicle physics block at `vehi_tag+0x4c0`**
   **[traced]**. `vehicle_get_type` (`0x624510`) returns the *first* non-empty
   block in index order `0..=14`. Setting two blocks causes the lower-indexed
   type to win silently; leaving all 15 empty returns `-1` and skips vehicle
   physics entirely.
2. **Use `object_set_velocity` (`0x663b90`), not raw writes to `object+0x68`**
   **[traced, live]**. Writing velocity to the datum without updating Havok
   (`0x2e1510`) and waking the rigid body (`0x5a5eb0`/`0x59f470`/`0x5aa740`)
   gets overwritten by Havok on the next 60 Hz step.
3. **Remember `object_set_velocity` expects object-local `(fwd, left, up)` in
   `wu/s`** **[traced, live]**. `0x663b90` projects inputs through the object's
   orientation vectors (`+0x50..+0x64`) before writing world velocity (`+0x68`);
   1 world unit equals `3.048 m` (`10 ft`), and default gravity `4.1712594 wu/s²`
   equals `12.714 m/s²` (`1271.4 cm/s²`).
4. **Update Havok when changing gravity** **[traced]**. Writing `[TLS+0x2a8]`
   directly without calling `0x2ddf70` + `0x2dda30` leaves existing Havok
   bodies sleeping under the old gravity vector.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/physics/`:

- `rvas.rs`: verified CU4 RVAs for `biped`/`vehicle` definitions, all 16
  `g_motor_task_definitions`, `vehicle_get_type`, `vehicle_physics_update`,
  Havok constructors, `object_set_velocity`/`havok_set_velocity`, and backed
  physics float globals.
- `constants.rs`: `#[repr(C)]` `PhysicsConstants` (`0x20` B, `TLS+0x2a8`),
  exact `DEFAULT_GRAVITY_WU_S2` (`4.1712594f32`), `set_gravity_scale`,
  `disable_ground_adhesion` (clamped `[0.0, 5.0]` s), `local_to_world_velocity`,
  and all 27 `HavokCollisionGroup` variants (`0x9f6830`).
- `vehicles.rs`: all 15 `VehiclePhysicsType` variants (`0..=14`) with exact
  `vehi_tag+0x4c0` offsets and `0x627678` jump targets, `select_vehicle_type`,
  all 16 `MOTOR_TASK_SPECS` (`0x8e6780`), and clean-room 4-point raycast
  suspension (`VehicleSuspensionSpec` with Warthog and Ghost presets,
  `VehicleStepResult`, and `step_vehicle_suspension` wired into
  `SimulationWorld`).

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Per-type Havok constraint setup inside the 15 vehicle solvers**: we traced
  every entry point in the `0x627678` jump table, not the per-wheel raycast and
  suspension force math inside `human_jeep` (`0x6261bb`) or `alien_scout`
  (`0x626762`). *Why it matters:* tuning custom H1/H2 vehicles ported to CU4
  (`docs/custom_vehicles.md`). *How to settle:* trace `0x6261bb..0x6263c6` and
  `0x626762..0x626813` against `vehicle_suspension_block`.
- **Motor program names for slots `0..=15` without embedded strings**: slots
  `2` (`biped_relaxation_pose_rebuild`), `8` (`biped_ground_hoist`), `11`
  (vehicle motor), and `14`/`15` (creature/giant) have clear anchors, while
  several biped sub-motors (jump/airborne/melee/climbing) rely only on callback
  behavior. *Why it matters:* clean-room biped locomotion state machine. *How to
  settle:* trace `biped_update` (`0x617a80`) and `0x635910` transitions into
  `0x8e6780`.

## History

- **2026-12-05 (update)**: Added clean-room 4-point raycast vehicle suspension,
  steering, throttle, and lateral grip (`VehicleSuspensionSpec`,
  `step_vehicle_suspension`) in `crates/blam-sim/src/physics/vehicles.rs`,
  wired into `sim_core::SimulationWorld`.
- **2026-12-05**: Full CU4 static trace of `s_physics_constants` (`TLS+0x2a8`),
  all 15 `vehi_tag+0x4c0` vehicle physics blocks and `0x627678` jump table, all
  16 `g_motor_task_definitions` (`0x8e6780`), all 27 Havok collision groups
  (`0x9f6830`), Havok/water TLS arrays, and physics/vehicle HS audit; added
  `crates/blam-sim/src/physics/`.
