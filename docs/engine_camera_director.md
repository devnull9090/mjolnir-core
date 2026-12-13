# Camera, observer, and director system

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` manages local-user viewports through its
**Director** (`0..=6`), **Camera** (`0..=12`, 17-slot vtables), and
**Observer** (`0x1050` B TLS smoothing state) hierarchy, how live HaloScript
camera commands (`camera_set_mode`, `camera_set_flying_cam_at_point`,
`camera_set_orbiting_cam_at_target_relative_point`,
`player_machinima_camera_enable_toggle`) switch cameras directly on CU4, how
camera and HUD state cross to Unreal Engine 5 via `Host[31]` (`0x1abd0`), and
how `MJOLNIRFlycam` locks simulation input at `Host[32]` (`exe+0x7b29220`). It
settles the Theater camera open question in
[Saved Film and Theater engine](engine_theater.md) and pairs with
[UE5-to-Blam synchronization bridge](engine_ue5_bridge.md).

| | |
|---|---|
| Subsystem | `director globals` (`TLS+0x148`, `0x6f0` B), `director scripting` (`TLS+0x420`, 1 B), `scripted camera globals` (`TLS+0x78`, `0x108` B), `observer globals` (`TLS+0x4e8`, `0x1050` B), `observer gamestate globals` (`TLS+0x440`, `0xc` B), `Host[31]` snapshot (`0x1abd0`), and `Host[32]` `ReadInput` (`exe+0x7b29220`) |
| Tag data | `camera_track` (`trak`), `camera_shake` (`csdt`), scenario `cutscene camera points` (`0x3c`-byte entries at `scnr+0x414`), and unit/weapon/vehicle third-person camera offsets |
| Simulation code | `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/camera/` (`rvas.rs`, `director.rs`, `observer.rs`), `native/flycam/mjolnir_flycam.c` |
| Tools | `cargo test -p blam-sim`, `mods/MJOLNIRFlycam` |
| Status | Full CU4 static trace of all 6 live director subclasses (`0, 1, 2, 3, 5, 6`; slot `4` unused), all 13 camera subclasses (`0..=12`, including `c_flying_camera` mode `2`, `c_authored_camera` mode `7`, and Forge `c_sandbox_editor_camera` mode `11`), all 5 TLS globals, `c_director::set_camera_mode` (`0x219b90`), 32/47 live camera HS evaluators, `Host[31]` camera/HUD sync (`0x1abd0`), and `Host[32]` `RawInput` vtable (`exe+0xc14b958`); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every local viewport (`output_user 0..=3`) owns a `0x1ac`-byte **`c_director`**
slot inside `director globals` (`TLS+0x148`, `0x6f0` B) containing an embedded
**`c_camera`** instance at `+0x08` **[traced]**. Six concrete director classes
(`c_game_director` `0`, `c_saved_film_director` `1`, `c_observer_director` `2`,
`c_debug_director` `3`, `c_editor_director` `5`, and `c_player_orbit_director`
`6`; mode `4` is unused) govern mode selection and input routing, while **13
camera subclasses (`0..=12`)** compute desired position, forward vector, and
FOV each tick — including `Following` (`0`), `Orbiting` (`1`), `Flying` (`2`),
`FirstPerson` (`3`), `Dead` (`4`), `Static` (`5`), `Scripted` (`6`), Theater
`Authored` (`7`), and Forge's `SandboxEditor` (`11`, reading
`s_sandbox_editor_state`) **[traced]**. Each camera writes into the per-user
`0x410`-byte **`observer globals`** slot (`TLS+0x4e8`) which smooths
transitions (`+0x154` position, `+0x17c` forward, `+0x194` FOV), and
`snapshot_camera_hud` (`0x1abd0`) publishes the result across `Host[31]` into
UE5 **[traced]**. Because Blam polls its own copy of keyboard/mouse input
through `Host[32]` slot `1` (`ReadInput`, `exe+0x7b29220`), Unreal-side flycams
must blank that `0x134`-byte input block to freeze the Spartan while flying
**[traced, live]**.

## The tag data

- **Scenario `cutscene camera points` (`scnr+0x414`)**: `0x3c`-byte records
  (`+0x24` position `[f32; 3]`, `+0x30..+0x38` orientation Euler/angles) read
  directly by `camera_set_flying_cam_at_point` (`0x1f01e0`) and `camera_set`
  (`0x3561e0`) **[traced]**.
- **Unit & vehicle camera specs**: `0x603d10` resolves the active seat/unit
  camera block used by `Following` (`0`), `UnitMarker` (`9`),
  `TrackedTarget` (`10`), and `UnitTagCamera` (`12`) **[traced]**.
- **Backed camera console globals**: `camera_fov` (`0x9e56a0`, `real`),
  `CameraObserverAllowNonrecorderFirstPerson` (`0x2c34938`, `boolean`), and
  `render_first_person_fov_scale` (`0xa2d0d0`, `real`) are all backed by live
  storage in CU4 **[traced]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| Simulation DLL | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` (14,668,560 bytes, SHA-256 `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7`, Image base `0x180000000`) |
| Host EXE | `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` (230,866,704 bytes, SHA-256 `EB1DACA659207F2B5C8A6FD922917195AE9C8AE19E771E396E08906282A4B152`, Image base `0x140000000`) |
| Game build | CU4 (`config/hce-build.lock.json`) |

### Code map

| Address | Role | Label |
|---|---|---|
| `dll+0x217970` | `director_initialize`: allocates `director globals` (`0x6f0` B at `TLS+0x148`), `director scripting` (`1` B at `TLS+0x420`), and `scripted camera globals` (`0x108` B at `TLS+0x78`), then calls `0x217b40`. | traced |
| `dll+0x217b40` | `director_reset_for_new_map`: restores director (`0x217e14`) and camera (`0x217e30`) vtables across all 4 local users (`0..=3`). | traced |
| `dll+0x218880` | `camera_control(bool)`: writes `TLS+0x420` (`director scripting`), installs `c_scripted_camera` (`0x865c48`, mode `6`) when enabled. | traced |
| `dll+0x218a80` | `director_set_mode`: constructs any of the 6 concrete `c_director` subclasses into `director_globals + user*0x1ac` and caches `director_mode` at `+0x6b0 + user*12`. | traced |
| `dll+0x219b90` | **`c_director::set_camera_mode(dir, mode, blend_time, force)`**: dispatches across all 13 camera modes via jump table `0x21a304` (38 direct callers across gameplay, Theater, Forge, and HS). | traced |
| `dll+0x232f30` | `observer_initialize`: allocates `observer globals` (`0x1050` B at `TLS+0x4e8`, `4 × 0x410` B) and `observer gamestate globals` (`0xc` B at `TLS+0x440`). | traced |
| `dll+0x233370` | `observer_update(dt)`: stores frame `dt` at `[TLS+0x4e8]`, runs the 6-group quintic minimum-jerk pipeline (`0x235840` -> `0x234720` -> `0x234a80` -> `0x235010` -> `0x2352b0`), decrements 6 timers (`+0xf0`), and invokes `observer_collide` (`0x233640`). | traced |
| `dll+0x233640` | `observer_collide`: near-plane frustum-sphere camera pull-in (`tan(0.5 * fov)`). | traced |
| `dll+0x234720` / `0x234a80` / `0x235010` / `0x2352b0` / `0x235840` / `0x235a60` | Quintic minimum-jerk observer solver: displacements (`+0x3dc`), boundary-value coefficients `c5..c0` (`+0x2a4..+0x3dc`), accelerations `P''(T-dt)` (`+0x270`), velocities `P'(T-dt)` (`+0x23c`), polynomial evaluation (`+0x1c8`), and 3-DOF axis-angle basis rotation (`0x235a60`). | traced |
| `dll+0x840488` / `0x840498` | `.rdata` `i16[6]` group width tables: storage `(3, 3, 2, 1, 1, 6)` = 16 floats and polynomial `(3, 3, 2, 1, 1, 3)` = 13 floats (`0x34` B). | traced |
| `dll+0x233b60` | `observer_get_camera(user)`: returns active smoothed camera result (`+0x00` position, `+0x28` forward) read by `c_flying_camera` init. | traced |
| `dll+0x01abd0` | `snapshot_camera_hud`: reads `director_globals` (`TLS+0x148`) and local player mapping (`TLS+0x118`) and pushes camera/HUD state to `Host[31]` slots `+0x00`, `+0x10`, `+0x48`, `+0x58`, `+0x60`. | traced |
| `dll+0x1f0070` / `0x1f01e0` / `0x1f0430` / `0x1f05a0` | Live HaloScript evaluators for `camera_set_mode` (`[1452]`), `camera_set_flying_cam_at_point` (`[1453]` → mode `2`), `camera_set_target` (`[1454]` → `c_camera::slot 4`), and `camera_set_orbiting_cam_at_target_relative_point` (`[1455]` → mode `1`). | traced |
| `dll+0x1f4a00` | Live HaloScript evaluator for `player_machinima_camera_enable_toggle` (`[1692]`): toggles `[TLS+0xb8]+0x9c8` and `+0x9ca`. | traced |
| `exe+0x0c14b958` | UE5 `Host[32]` (`RawInput`) 6-slot vtable: `[0] 0x7b29060`, **`[1] 0x7b29220` (`ReadInput`, `0x134` B block — hooked by `mjolnir_flycam.c`)**, `[2] 0x7b29510`, `[3] 0x553ccb0`, `[4] 0x7b295f0`, `[5] 0x7b29bf0`. | traced, live |

### All 6 Director subclasses (`director_reset_jtbl` `0x217e14`)

Each local user `0..=3` occupies `0x1ac` bytes at `[TLS+0x148] + user * 0x1ac`
(`+0x00` `c_director` vtable, `+0x08` embedded `c_camera`, `+0x180`
`output_user_index`, `+0x190..+0x1ab` subclass state); the cached mode table at
`[TLS+0x148] + 0x6b0 + user * 12` holds `{ director_mode, camera_state,
camera_mode }` **[traced]**:

| Mode | Vtable RVA | Slots | `slot[1]` update | Class & behavior |
|---:|---:|---:|---:|---|
| `0` | `0x85e5b8` | 11 | `0x30f180` | **`c_game_director`**: live gameplay; queries `sandbox_player_is_editor` (`0x2fedc0`), switches FP (`3`), Following (`0`), Dead (`4`), Static (`5`), and UnitTag (`12`). |
| `1` | `0x882028` | 12 | `0x38ded0` | **`c_saved_film_director`**: Theater replay director; checks `game_options+0x1da` (`SavedFilmMode != 0`), inherits from `c_observer_director` (`0x3a0910`), cycles FP (`3`), Following (`0`), Orbiting (`1`), Flying (`2`), and Static (`5`). |
| `2` | `0x882140` | 12 | `0x3a0cd0` | **`c_observer_director`**: multiplayer/Firefight spectator camera; switches Following (`0`), Orbiting (`1`), FP (`3`), Dead (`4`). |
| `3` | `0x8820e0` | 11 | `0x3a0620` | **`c_debug_director`**: developer flycam; starts in `c_flying_camera` (`2`) with no-clip flag (`or [dir+0x40], 4`). |
| `4` | — | — | — | Unused (`0x217e14[4] == 0`). |
| `5` | `0x83c630` | 11 | `0x21bfc0` | **`c_editor_director`**: editor free-fly director; starts in `c_flying_camera` (`2`) and scales fly speed via `0x9aa9d8`. |
| `6` | `0x8821b0` | 11 | `0x3a2770` | **`c_player_orbit_director`**: player-tracking orbit director; starts in `c_orbiting_camera` (`1`) with `byte [dir+0x194] = 1`. |

### All 13 Camera subclasses (`0..=12`, 17-slot vtables, `0x21a304`)

Base `c_camera` (`0x83c588`) returns `-1` from `slot[0]` (`get_type`). Key
virtual slots verified from callers: `slot[0]` (`+0x00`) `get_type`, `slot[1]`
(`+0x08`) `get_perspective`, `slot[2]` (`+0x10`) `update`, `slot[3]` (`+0x18`)
`get_target`, `slot[4]` (`+0x20`) `set_target` (`camera_set_target`), `slot[5]`
(`+0x28`) `set_position` (`camera_set_flying_cam_at_point`), `slot[6]`
(`+0x30`) `set_forward` **[traced]**:

| Mode | Vtable RVA | `slot[2]` update | Class & behavior |
|---:|---:|---:|---|
| `0` | `0x882208` | `0x3a2ba0` | **`Following`**: 3rd-person follow (vehicles, turrets, heavy weapons, spectator). |
| `1` | `0x882290` | `0x3a5470` | **`Orbiting`**: 360° orbit camera (`camera_set_orbiting_cam_at_target_relative_point` `0x1f0783`). |
| `2` | `0x882318` | `0x3a5db0` | **`Flying`**: free-flying pan-cam (`camera_set_flying_cam_at_point` `0x1f03ac`, `c_debug_director`, `c_editor_director`). |
| `3` | `0x8823a0` | `0x3a6f70` | **`FirstPerson`**: standard Spartan first-person view. |
| `4` | `0x882428` | `0x3a7f10` | **`Dead`**: death/respawn camera reading `player+0x28`/`+0x2c`. |
| `5` | `0x8824b0` | `0x3a84e0` | **`Static`**: frozen snapshot copied from `observer_globals + 0x154/+0x17c/+0x194`. |
| `6` | `0x865c48` | `0x359240` | **`Scripted`**: HaloScript `camera_control 1` / cutscene camera (`0x218880`). |
| `7` | `0x882538` | `0x3a8650` | **`Authored`**: Theater authored camera reading Saved Film globals `0x13d4430..0x13d4454`. |
| `8` | `0x8825c0` | `0x3a8920` | **`FollowingObject`**: tracks either units (`0x1003`) or arbitrary objects via bounding sphere `+0x20`. |
| `9` | `0x882648` | `0x3a9f60` | **`UnitMarker`**: marker-attached animated camera (`0x603d10` + `0x5a43d0`). |
| `10` | `0x8826d0` | `0x3aa3e0` | **`TrackedTarget`**: tracks unit's aligned `+0x2d0` (`0x1c` B stride) assassination/melee target. |
| `11` | `0x882758` | `0x3aa910` | **`SandboxEditor`**: Forge monitor/object camera — calls `0x2fe740` (`[TLS+0x38] + 0x17a4 + player*0x12c` = `s_sandbox_editor_state`). |
| `12` | `0x8827e0` | `0x3ab320` | **`UnitTagCamera`**: tag-driven custom unit camera (`0x30f97e` in `c_game_director`). |

### HaloScript camera coverage in CU4 (`defs/hce/console.json`)

Of **47 camera/director/observer HS functions**, **32 are LIVE** (including
`camera_control`, `camera_set`, `camera_set_first_person`,
`camera_set_field_of_view`, `camera_pan`, `camera_set_spline_point`,
`player_camera_control`, `camera_set_mode`, `camera_set_flying_cam_at_point`,
`camera_set_target`, `camera_set_orbiting_cam_at_target_relative_point`, and
`player_machinima_camera_enable_toggle`) and **15 are stubbed** (`debug_camera_*`,
`director_debug_camera`, `director_cycle_debug_camera`, `cheat_teleport_to_camera`)
**[data, traced]**.

## What a writer or hook must get right

1. **Drive Theater or native free-cam via `c_director::set_camera_mode` (`0x219b90`)
   or live HS `camera_set_mode`** **[traced]**. Passing mode `2` (`Flying`),
   `1` (`Orbiting`), `0` (`Following`), or `3` (`FirstPerson`) works directly on
   the simulation thread without needing the stubbed `director_debug_camera`
   command.
2. **Blank `Host[32]::ReadInput` (`exe+0x7b29220`) bytes `+0x04..+0x133` when
   running a UE5-side flycam** **[traced, live]**. Leave byte `+0x00..+0x03`
   (device ID) intact and maintain a watchdog heartbeat (3 s in
   `mjolnir_flycam.c`) so an interrupted mod never leaves the player frozen.
3. **Never write `director_globals` from the UE5 game thread** **[traced]**.
   All 5 TLS camera blocks (`TLS+0x78`, `+0x148`, `+0x420`, `+0x440`, `+0x4e8`)
   live on the 60 Hz simulation worker thread (`0x9e60`).

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/camera/`:

- `rvas.rs`: verified CU4 RVAs for both `HaloSimulation_tag_release.dll`
  (directors, cameras, observers including the quintic interpolator pipeline
  `0x233370`, `0x234720`, `0x234a80`, `0x235010`, `0x2352b0`, `0x235840`,
  `0x235a60`, width tables `0x840488`/`0x840498`, live HS camera evaluators,
  and `camera_fov`) and `HaloCampaignEvolved.exe` (`Host[32]` `RawInput` vtable
  + `ReadInput`).
- `director.rs`: `DirectorMode` (`0..=6`), `DIRECTOR_MODE_SPECS` (all 6 live
  directors + unused slot `4`), `CameraMode` (`0..=12`), `CAMERA_MODE_SPECS`
  (all 13 camera classes), `director_tls_offsets`, full `observer_user_offsets`
  (`+0x18` flags through `+0x3dc..+0x410` displacements), and
  `raw_input_block_offsets` (`0x134` B).
- `observer.rs`: executable 6-group, 13-DOF CU4 quintic minimum-jerk camera
  interpolator (`ObserverCamera`, `ObserverPose`, `ObserverGroup`,
  `QuinticCoeffs`, `ObserverCollisionResult`) matching `0x234720..0x235840`
  (`[3, 3, 2, 1, 1, 6]` storage widths, `[3, 3, 2, 1, 1, 3]` polynomial widths,
  `f64` boundary-value solver, full `SO(3)` orientation interpolation, exact
  re-parameterization invariance, and `collide` / `step_and_collide` world BSP
  arm pull-in + corner sphere pushout matching `0x233640`) **[traced, inferred]**.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **`observer_collide` (`0x233640`) multi-ray frustum pull-in tuning [settled]**:
  we settled the full `0x410`-byte `observer globals` layout (`+0x18` flags,
  `+0x1c` 16-float target state, `+0x5c` target velocity, `+0xf0` 6 per-group
  timers, `+0x1c8` current positions, and nine consecutive `0x34`-byte 13-DOF
  blocks `+0x23c..+0x410` for `v`, `a`, `c5..c0`, and `d`), implemented the
  exact quintic minimum-jerk solver (`0x234720..0x235840`) **[traced]**, and
  wired `ObserverCamera::collide` / `step_and_collide` into `CollisionWorld`
  (`segment_cast` arm pull-in + `resolve_sphere_contacts` corner bevel pushout)
  **[inferred]**.

## History

- **2026-12-12**: Implemented `ObserverCamera::collide` and `step_and_collide`
  (`ObserverCollisionResult`) against `CollisionWorld` BVH in
  `crates/blam-sim/src/camera/observer.rs` **[inferred]**.
- **2026-12-05 (update)**: Settled the complete `0x410`-byte `s_observer`
  (`TLS+0x4e8`) quintic minimum-jerk camera layout and equations (`0x233370`,
  `0x234720..0x235840`, width tables `0x840488` / `0x840498`) **[traced]**;
  added `crates/blam-sim/src/camera/observer.rs`.
- **2026-12-05**: Full CU4 static trace of all 6 live director classes, all 13
  camera classes (including Forge `SandboxEditor` mode `11` and Theater
  `Authored` mode `7`), all 5 TLS camera/observer blocks, `c_director::set_camera_mode`
  (`0x219b90`), 32/47 live camera HS functions, `Host[31]` (`0x1abd0`), and
  `Host[32]` (`exe+0xc14b958`); added `crates/blam-sim/src/camera/`.
