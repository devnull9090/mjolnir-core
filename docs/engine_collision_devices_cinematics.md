# Trigger volumes, devices, cinematics, and world geometry controls

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` tests scenario trigger volumes (`0x2e4600`),
toggles kill volumes (`TLS+0x340`) and soft ceilings (`TLS+0x430`), manages
devices (`term`/`mach`/`ctrl`) and `device groups` (`TLS+0x1a8`, `0x5b9940`),
and orchestrates campaign cinematics (`TLS+0x80`/`TLS+0xa8`/`TLS+0x348`,
`0x210f90`, `0x211830`, `0x211a50`). It pairs with
[World state, datum tables, and UE5 actor sync](engine_world_sync.md) and
[HaloScript VM and console runtime](engine_haloscript.md).

| | |
|---|---|
| Subsystem | Trigger volume point tester (`0x2e4600`, AABB `0x14f1f0`), kill-volume & soft-ceiling TLS bitsets (`TLS+0x340`, `TLS+0x430`), `device groups` (`TLS+0x1a8`, `0x5b9940`), device power/position runtime (`0x5bad40..0x5bafc0`), and cinematics (`0x210f90`, `0x211830`, `0x211a50`) |
| Tag data | `scnr` trigger volumes (`+0x27c`, stride `0x7c` = 124 B) & soft ceilings (`+0x248/+0x24c`, stride `12` B), `mach` (`0x1c8` B), `ctrl` (`0x1c4` B), `term` (`0x1c0` B), `cine` / `cisc` |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/geometry/` (`rvas.rs`, `volumes.rs`, `devices.rs`, `cinematics.rs`, `collision.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of `scenario_trigger_volume_test_point` (`0x2e4600`, Box & Sector branches + `±1e-4` scale guard), kill-volume & soft-ceiling bitsets & replication dirty masks, `device groups` `'d@t@'` array (`0x14` B × `0x600`, `TLS+0x1a8`), device power/position fields & `device_group_set` (`0x5bafc0`), all 3 cinematic TLS global blocks (`0x210f90`), `cinematic_start`/`cinematic_stop` (`0x211830`/`0x211a50`) including `Host[35]->slot_4` notification, and HaloScript audits (15/16 volume, 19/19 device, 106/110 cinematic live); clean-room Rust model implemented and tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Scenario scripting drives world interactivity through three compact TLS-backed
subsystems that all replicate to clients via the distributed world state
**[traced]**. **Trigger volumes** (`scnr+0x27c`, `0x7c` B per entry) test
object positions in local volume coordinates (`0x2e4600`) against either an
oriented bounding box (`type == 0`) or a broadphase AABB (`0x14f1f0`) plus
pre-triangulated 5-plane convex prisms (`type == 1`, `0x2e477a..0x2e48e6`),
while **kill volumes** (`TLS+0x340`, inverted disabled
bitset, dirty mask `0x3ff800`) and **soft ceilings** (`TLS+0x430`, enabled
bitset, dirty mask `0x1e_0000_0000`) gate level boundaries **[traced]**.
**Devices** (`term`, `mach`, `ctrl`, `DEVICE_TYPE_MASK = 0x190`) read their
target power (`+0x19c`) and position (`+0x1ac`) from the `device groups`
`'d@t@'` table (`TLS+0x1a8`, `0x14` B × 1,536), where `device_group_set`
(`0x5bafc0`) clamps values to `[0.0, 1.0]`, rejects pure clients
(`protocol == 4`), enforces one-shot lockouts (`flags & 3 == 3`), and wakes
dependent devices **[traced]**. **Cinematics** allocate three TLS blocks in
`0x210f90` (`cinematic globals` `0x40` B at `TLS+0xa8`, `cinematic globals non
deterministic` `0x10` B at `TLS+0x348`, and `cinematic new globals` `0x1a4c` B
at `TLS+0x80`); `cinematic_start` (`0x211830`) hides the HUD, pauses AI, and
replicates dirty mask `0x200`, while `cinematic_stop` (`0x211a50`) notifies UE5
via `Host[35]->slot_4` (`+0x20`) and restores AI **[traced]**.

## The tag data

- **Scenario trigger volumes (`scnr+0x27c`, stride `0x7c` = 124 B)**:
  - `+0x0c` (`i16`): `volume_type` (`0` = Bounding Box, `1` = Sector) **[traced]**.
  - `+0x50` (`i32`) / `+0x54` (`block`): `prism_count` and pre-triangulated `trigger_volume_triangle` convex prism array (stride `0x70` = 112 B; `+0x00..+0x50` holds 5 half-space planes `[nx, ny, nz, d]` tested by `0x2e477a..0x2e48e6`) **[traced]**.
  - `+0x5c..+0x74` (`6 × f32`): local-space AABB `[min_x, max_x, min_y, max_y, min_z, max_z]` tested by `0x14f1f0` **[traced]**.
  - `+0x78` (`i16`): `kill_volume_index` (`-1` if not linked to a kill volume), used by `kill_volume_enable` (`0x1b2440`) and `kill_volume_disable` (`0x1b2540`) **[traced]**.
- **Scenario soft ceilings (`scnr+0x248` count / `+0x24c` block, stride `12` B)**:
  - `+0x04` (`u32`): soft ceiling `string_id` name matched by `soft_ceiling_enable` (`0x1b4670`) **[traced]**.
- **Device object classes (`g_object_type_definitions` `0x8ca850`, `DEVICE_TYPE_MASK = 0x190`)**:
  - `[4] term` (`terminal`, datum size `0x1c0` = 448 B) **[traced]**.
  - `[7] mach` (`machine`, datum size `0x1c8` = 456 B; lifecycle/tick hooks at `0x6644c0`, `0x664350`, `0x664460`, `0x6645c0`, `0x664970`, `0x6651d0`) **[traced]**.
  - `[8] ctrl` (`control`, datum size `0x1c4` = 452 B; hooks at `0x66c590`, `0x66c650`) **[traced]**.
  - Shared device datum fields verified in `0x5bad40..0x5baea0`: `+0x19c` `power_group` (`u32` handle), `+0x1a0` `power` (`f32`), `+0x1ac` `position_group` (`u32` handle), `+0x1b0` `position` (`f32`) **[traced]**.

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
| `0x02e4600` | `scenario_trigger_volume_test_point(vol_idx, bsp_idx, &pt)`: transforms world point into volume-local space (`0x2e41c0`, `±1e-4` scale guard) and tests Box (`0x2e497b`) or Sector (`0x14f1f0` AABB + `0x2e477a..0x2e48e6` 5-plane convex prisms). | traced |
| `0x014f1f0` | Branchless SIMD 3D AABB containment test (`min_x <= x <= max_x`, etc.) for sector trigger volumes. | traced |
| `0x01b2440` / `0x01b2540` | `kill_volume_enable` / `kill_volume_disable`: clears/sets bit `kill_volume_index` in `TLS+0x340` and marks world-state replication dirty mask `0x3ff800` via `0x4d1d40`. | traced |
| `0x01b4670` | `soft_ceiling_enable`: matches `string_id` across `scnr+0x248/+0x24c`, toggles bit `i` in `TLS+0x430`, and replicates dirty mask `0x1e_0000_0000` via `0x4d1d40`. | traced |
| `0x05b9890` / `0x05b9940` | `device_groups_initialize`: allocates `'d@t@'` `"device groups"` (`0x14` B × `0x600` = 1,536, `0x7930` B total) and binds `TLS+0x1a8`. | traced |
| `0x05bad40` / `0x05bae30` | `device_set_position` (updates `+0x1ac` position group & sets object-changed bit `0x02` up parent chain) and `device_get_position` (reads `+0x1b0`). | traced |
| `0x05baea0` / `0x05bafc0` | `device_set_power` (writes `+0x1a0`, updates `+0x19c`, replicates `0x4000000`/`0x4100000` via `0x4d22d0`) and `device_group_set` (`[0.0, 1.0]` clamp, pure-client reject, one-shot lockout, wakes devices via `0x5bde50`). | traced |
| `0x0210f90` | `cinematic_initialize`: allocates `cinematic globals` (`0x40` B, `TLS+0xa8`), `cinematic globals non deterministic` (`0x10` B, `TLS+0x348`), and `cinematic new globals` (`0x1a4c` B, `TLS+0x80`). | traced |
| `0x0217970` | `director_and_scripted_camera_initialize`: allocates `director globals` (`0x6f0` B, `TLS+0x148`), `director scripting` (`1` B, `TLS+0x420`), and `scripted camera globals` (`0x108` B, `TLS+0x78`). | traced |
| `0x0211830` / `0x0211a50` | `cinematic_start` (hides HUD `[TLS+0x150]+0x14 = 0x0101`, pauses AI `[TLS+0x40]+0x48 = 0`, sets `[TLS+0xa8]+0x05 = 1`, dirty `0x200`) and `cinematic_stop` (notifies `Host[35]->slot_4` with `[TLS+0x80]+0x04`, restores AI). | traced |
| `0x01e36d0` | `cinematic_show_letterbox`: writes bool flag directly to `[TLS+0xa8] + 0x04`. | traced |

### Trigger volume test (`0x2e4600`) and `device_group_set` (`0x5bafc0`)

```text
const SCALE_EPS_POS = 0.0001   // 0x8f259c (0x38d1b717)
const SCALE_EPS_NEG = -0.0001  // 0x8f3018 (0xb8d1b717)

fn trigger_volume_test_point(vol, world_pt) -> bool:  // 0x2e4600
    (scale, basis_3x3, origin) = volume_get_matrix(vol)  // 0x2e41c0
    delta = world_pt - origin
    if scale != 1.0:
        s = if scale >= 0.0 { max(scale, SCALE_EPS_POS) } else { min(scale, SCALE_EPS_NEG) }
        delta = delta / s
    local = basis_3x3^T * delta
    if vol.volume_type == 0:  // Box (0x2e497b)
        return (0.0 < local.x <= vol.extents.x)
            && (0.0 < local.y <= vol.extents.y)
            && (0.0 < local.z <= vol.extents.z)
    else:                     // Sector (0x2e4669..0x2e48e6)
        if !aabb_contains(local, vol.bounds_at_0x5c):    // 0x14f1f0
            return false
        // vol + 0x50 = prism_count, vol + 0x54 = pre-triangulated prism array (stride 0x70 B)
        for i in 0..vol.prism_count:
            // 5 SIMD half-space planes [nx, ny, nz, d] at prism + 0x00, +0x10, +0x20, +0x30, +0x40
            if all 5 planes satisfy (nx*local.x + ny*local.y + nz*local.z - d <= 0.0):
                return true
        return false

fn device_group_set(group_handle, desired) -> bool:   // 0x5bafc0
    clamped = clamp(desired, 0.0, 1.0)
    if game_globals.network_protocol == 4:            // pure client blocked
        return false
    if group_handle == NONE:
        return false
    group = tls_device_groups[group_handle.index]     // TLS+0x1a8, stride 0x14
    if group.desired_value == clamped:
        return false
    if (group.flags & 0x03) == 0x03:                  // change_only_once & already_changed
        return false
    group.flags |= 0x02                               // mark changed
    group.desired_value = clamped
    replicate_device_group(group_handle, 3)           // 0x4d5d10
    wake_devices_in_group(group_handle, true)         // 0x5bde50
    return true
```

### HaloScript audit (volumes, devices, cinematics, and zone sets)

Across `hs_function_table` (`0x81ba20`, evaluator slot `+0x20`) and
`hs_external_globals` (`0x7ee540`) **[traced]**:

- **Trigger / kill / soft-ceiling volumes (15 live / 1 stubbed)**: `kill_volume_enable`,
  `kill_volume_disable`, `volume_test_object(s)`, `volume_test_players(_all)`,
  `volume_return_objects*`, `volume_teleport_players_not_inside`,
  `zone_set_trigger_volume_enable`, `soft_ceiling_enable`,
  `object_cannot_die_except_kill_volumes`, and `add_recycling_volume_by_type`
  are all **live**; only `ai_get_linked_bsp_volume_for_ai_area` is stubbed at
  `0x1b2430`.
- **Devices (19 live / 0 stubbed)**: every `device_*` and `device_group_*`
  command (`0x1be140..0x1beb90`) is **live**.
- **Cinematics & fades (106 live / 4 stubbed)**: `cinematic_start` (`0x1e3630`),
  `cinematic_stop` (`0x1e3650`), `cinematic_show_letterbox*`,
  `cinematic_set_shot`, `cinematic_object_create*`, `cinematic_in_progress`,
  `cinematic_sleep` (`0x1fb130`), and `fade_in`/`fade_out` are **live**
  (`cinematic_print` routes to no-op `0x1b1bb0`); only `cinematic_get_shot`,
  `cinematic_can_be_skipped`, `cinematic_reset`, and
  `ui_debug_show_title_safe_bounds` are stubbed at `0x1b2430`. Four cinematic
  globals (`0x9aa998` `cinematic_should_play`, `0x9e40e0`
  `cinematic_prediction_enable`, `0x2c3b8c5`
  `reduce_widescreen_fov_during_cinematics`, `0x2c2eec0`) are backed.
- **Zone-set & collision queries (7 live / 6 stubbed)**: `switch_zone_set`,
  `current_zone_set`, `current_zone_set_fully_active`,
  `prepare_to_switch_to_zone_set`, `zone_set_trigger_volume_enable`,
  `object_cinematic_collision`, and `cinematic_suppress_bsp_object_creation`
  are **live**; debug print/log commands (`collision_log_enable`,
  `scenario_print_zone_sets`, `switch_map_and_zone_set`) are stubbed.

## What a writer or hook must get right

1. **Kill-volume TLS bitset (`TLS+0x340`) is inverted (disabled mask)**
   **[traced]**. `kill_volume_enable` (`0x1b2440`) *clears* bit `i`
   (`and [r8], ~mask`), so `0` means active and `1` means disabled. Writing `1`
   to enable a kill volume disables it instead.
2. **Never call `device_group_set` on a pure client (`protocol == 4`)**
   **[traced]**. `0x5bafc0` immediately returns `false` when
   `[TLS+0x60]+0x11 == 4`; device state changes must run on the host and
   replicate via `0x4d5d10`.
3. **Preserve `cinematic_stop` AI restoration and `Host[35]->slot_4` teardown**
   **[traced]**. Aborting a cinematic without running `0x211a50` leaves AI
   frozen (`[TLS+0x40]+0x48 == 0`), the HUD hidden (`[TLS+0x150]+0x14 == 0x0101`),
   and UE5's cinematic audio/sound-environment state latched.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/geometry/`:

- `rvas.rs`: verified CU4 RVAs for trigger volumes (`0x2e4600`, `0x14f1f0`),
  kill-volume/soft-ceiling evaluators, `device groups` (`0x5b9940`), device
  power/position helpers (`0x5bad40..0x5bafc0`), and cinematics (`0x210f90`,
  `0x211830`, `0x211a50`).
- `volumes.rs`: `TriggerVolume` (`TriggerVolumeShape::Box`, `Sector`, and
  `SectorPrisms` with exact `0x2e4600` scale-guarded transform, `0x14f1f0` AABB
  test, and `0x2e4820..0x2e48e6` `0x70`-byte 5-plane `TriggerVolumePrism`
  half-space containment), `KillVolumeBitset` (`TLS+0x340` inverted mask), and
  `SoftCeilingBitset` (`TLS+0x430`).
- `devices.rs`: `DeviceGroup` (`0x14` B, `DEVICE_GROUP_MAX_COUNT = 1_536`,
  `TLS+0x1a8`), `DeviceGroupTable` with exact `device_group_set` semantics
  (`[0.0, 1.0]` clamp, client gate, one-shot lockout), and `DeviceState`
  (`mach`/`ctrl`/`term` smooth position & power stepping).
- `cinematics.rs`: `CinematicState` mirroring `TLS+0x80`/`TLS+0xa8`/`TLS+0x348`
  with `start()`, `stop()`, `set_letterbox()`, AI-pause flag, and HUD-hide flag.
- `collision.rs`: clean-room static world triangle-mesh BVH (`CollisionWorld`,
  `CollisionTriangle`, `Aabb`, `RayHit`) with Möller–Trumbore raycasting,
  segment line-of-sight occlusion (`has_line_of_sight`), and sphere-triangle
  contact depenetration (`resolve_sphere_contacts`) wired into `SimulationWorld`.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Exact `Host[35]->slot_4` (`+0x20`) UE5 receiver inside `HaloCampaignEvolved.exe`**:
  On the DLL side we traced all 5 called slots of `Host[35]` (`[launcher + 0x100]`
  → `exe+0x7ba17e0`: `slot 0` `0x1fd7a0` BSP/zone load, `slot 2` `0x1e35ef`
  sound environment, `slot 3` `0x211830` cinematic start, `slot 4` `0x211a50`
  cinematic stop, `slot 5` `0x019b10` acoustic/location probe, modeled in
  `HOST35_SLOTS`), while `[launcher + 0x100]` itself is populated outside
  `FBlamEngineLauncher::Initialize` (entry `exe+0x7b20a70` / shell-init
  `exe+0x7b20bf6`) by the runtime world/audio subsystem **[traced]**. *Why it matters:* ensuring custom UE5 cinematic hooks tear down
  audio mixes cleanly. *How to settle:* breakpoint or trace the runtime writer
  of `[launcher + 0x100]` in a live UE5 session.

## History

- **2026-12-12**: Mapped all 5 DLL-called `Host[35]` slots (`0, 2, 3, 4, 5`)
  into `crates/blam-sim/src/bridge/host.rs` (`HOST35_SLOTS`) and confirmed
  `[launcher + 0x100]` is bound post-`Initialize` in `HaloCampaignEvolved.exe` **[traced]**.

- **2026-12-05 (update 2)**: Settled exact `0x2e477a..0x2e48e6` Reach sector
  containment (pre-triangulated `0x70`-byte 5-plane convex triangular prisms at
  `vol + 0x50/+0x54`) and added `TriggerVolumePrism` +
  `TriggerVolumeShape::SectorPrisms` in `crates/blam-sim/src/geometry/volumes.rs`.
- **2026-12-05 (update)**: Added clean-room static world collision BVH
  (`CollisionWorld`: raycast, LOS occlusion, and sphere-triangle depenetration)
  in `crates/blam-sim/src/geometry/collision.rs`, wired into `SimulationWorld`.
- **2026-12-05**: Full CU4 static trace of `scenario_trigger_volume_test_point`
  (`0x2e4600`, `0x14f1f0`), kill-volume (`TLS+0x340`) & soft-ceiling
  (`TLS+0x430`) bitsets, `device groups` (`TLS+0x1a8`, `0x5b9940`), device
  power/position runtime (`0x5bad40..0x5bafc0`), all 3 cinematic TLS global
  blocks (`0x210f90`), `cinematic_start`/`cinematic_stop` (`0x211830`/`0x211a50`),
  and HaloScript audits; added `crates/blam-sim/src/geometry/`.
