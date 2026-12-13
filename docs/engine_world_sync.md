# World state, datum tables, and UE5 actor sync

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` stores live game state in thread-local Blam
data arrays (`d@t@`), defines all 14 world object classes and their datum
sizes, lays out `object_datum` and `player_datum` (`0x4b0` B), maps Blam types
to Unreal Engine 5's `Host[38]` type registry, and publishes every live entity
into UE5 each frame through the 20-slot `Host[29]` object-synchronization
pipeline (`0x11d20`, 13.7 KB), `Host[21]` per-player snapshot (`0x00ce50`),
`Host[31]` camera/HUD (`0x1abd0`), `Host[26]` world/lighting (`0x19f90`), and
`Host[45]` match state (`0x10420`). It formalizes and extends
[game_state_reader.md](game_state_reader.md) and pairs with
[UE5-to-Blam synchronization bridge](engine_ue5_bridge.md).

| | |
|---|---|
| Subsystem | Simulation TLS datum arrays (`0x650` B block, index `0xd72730`), `g_object_type_definitions` (`0x8ca850`, 14 classes), `object` (`TLS+0x20`), `players` (`TLS+0x30`), `Host[38]` type registry (`0x3b820`), and per-frame UE5 snapshot writers (`0x1af290`, `0x00ce50`, `0x11950`, `0x11d20`, `0x1bf50`, `0x1abd0`, `0x19f90`, `0x10420`) |
| Tag data | All 14 object tag groups (`bipd`, `vehi`, `weap`, `eqip`, `term`, `proj`, `scen`, `mach`, `ctrl`, `ssce`, `bloc`, `crea`, `gint`, `efsc`), `hlmt` model damage/shield sections, and `effe`/`snd!`/`lsnd`/`scmb`/`cine`/`drdf` registered in `Host[38]` |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/world/` (`rvas.rs`, `datums.rs`, `sync.rs`), `crates/blam-live/src/gamestate.rs`, `crates/blam-live/src/world.rs` |
| Tools | `cargo test -p blam-sim`, `mjolnir live arrays`, `mjolnir live objects`, `mjolnir live players` |
| Status | Full CU4 static trace of the `0x70`-byte `d@t@` header, all 74 data-array constructors, all 14 `g_object_type_definitions` (exact datum sizes & hierarchies), all 20 `Host[38]` UE5 type IDs, key `object_datum` / `player_datum` offsets, and all 20 `Host[29]` per-frame object sync vtable slots; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every dynamic runtime table in `HaloSimulation_tag_release.dll` — objects,
players, actors, squads, effects, Havok components, HaloScript threads, and
~50 more — is a Blam **`data_array`** (`0x70`-byte header carrying magic
`0x64407440` `'d@t@'`, element stride, max capacity, and an allocation bitset)
pointed to from the simulation worker thread's `0x650`-byte static TLS block
(`PE TLS AddressOfIndex` at `dll+0xd72730`) **[traced, live]**. World entities
belong to **14 concrete object classes (`0..=13`)** described by
`g_object_type_definitions` (`dll+0x8ca850`), ranging from `0x19c`-byte effect
scenery up to `0x0df8`-byte bipeds, `0x0dc0`-byte vehicles, and `0x3be0`-byte
giants **[traced]**. At startup, `0x3b820` registers **20 Blam-to-UE5 type IDs
across 7 categories** with `Host[38]` (`+0x130`), and on every 60 Hz tick
`0x1af290` → `0x00ce50` → `0x11950` walks every live object through `0x11d20`
(13.7 KB), pushing base transforms, skeleton matrices, damage/vitality, shader
permutations, and class-specific state (`Unit`, `Biped`, `Vehicle`, `Item`,
`Weapon`, `Equipment`, `Device`, `Machine`, `Control`, `Terminal`,
`Projectile`) into UE5's double-buffered `Host[29]` snapshot writer through a
20-slot virtual interface **[traced]**.

## The tag data

- **14 object classes (`g_object_type_definitions`, `dll+0x8ca850`)**: each
  object datum starts at `+0x00` with its resolved tag handle (`TagHandle`),
  linking live physics/AI/animation state back to its tag definition (`bipd`,
  `vehi`, `weap`, `eqip`, `term`, `proj`, `scen`, `mach`, `ctrl`, `ssce`,
  `bloc`, `crea`, `gint`, `efsc`) **[traced, live]**.
- **Damage & shield sections**: body health (`0x5b7e60`) reads damage section
  `0` from the datum's section records (`+0x174` size, `+0x176` offset, `0x18` B
  each, fractional vitality at `+0x10`); shield vitality (`0x5b8230` →
  `0x5b83b0`) follows `object_tag+0x60` (`model` `hlmt`) → `hlmt+0xf0` (`i16`
  shield section index — `2` on the Spartan) **[traced, live]**.
- **20 UE5 type registrations (`0x3b820` → `Host[38]`)**: besides the 14 world
  object fourCCs (category `0`), Blam registers 6 non-object asset groups for
  UE5 presentation: `effe` (cat `1`, id `0x0d`), `snd!` (cat `2`, id `0x0e`),
  `lsnd` (cat `3`, id `0x0f`), `scmb` (cat `4`, id `0x10`), `cine` (cat `5`,
  id `0x12`), and `drdf` (cat `6`, id `0x13`) **[traced]**.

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
| `0x0d72730` | PE TLS `AddressOfIndex` (`0x650`-byte per-thread simulation globals block at `TEB+0x58`). | traced, live |
| `0x08ca850` | `g_object_type_definitions[14]`: pointer table for all 14 world object classes (`0..=13`). | traced |
| `0x003b820` | `register_object_types_to_host`: pushes all 20 Blam→UE5 type IDs (`0x00..=0x13`, categories `0..=6`) to `Host[38]`. | traced |
| `0x059c520` | Object subsystem init: links all 14 `g_object_type_definitions` hierarchies and creates `object` (`0x18` × 2048), `lights` (`0xbc` × 600), and `recycling_group` (`0x14` × 128). | traced |
| `0x0181010` | Players subsystem init: constructs `players` (`0x4b0` × 16) at `TLS+0x30`. | traced, live |
| `0x01af290` | `publish_frame_snapshot`: orchestrates `Host[29]` double-buffered object/state publish, `Host[23]` VFX flush (`+0x78`), and `Host[26]` world/lighting publish (`0x19f90`). | traced |
| `0x000ce50` | `write_frame_snapshot`: reads input (`0x1a870`), walks objects (`0x11950` → `0x11d20` / `0x152b0`), writes FX/lights (`0x1bf50`), writes camera/HUD (`Host[31]` → `0x1abd0`), and packs `0x50`-byte observer/FOV snapshots sourced from `TLS+0x4e8` (stride `0x410` B) into `Host[21]` (`0x00cebc..0x00d093`). | traced |
| `0x0011950` | Live-object iterator (`0x5a9710`) invoking `0x11d20` per live object and `0x152b0` for removals. | traced |
| `0x0011d20` | **`snapshot_objects_units` (13,708 B)**: dispatches all 20 `Host[29]` object/class sync vtable slots across the 14 object types. | traced |
| `0x001bf50` | `snapshot_weapons_fx` (733 B): pushes active FX/beam/weapon-attachment state to `Host[29]` slots `+0xc0` and `+0xc8`. | traced |
| `0x001abd0` | `snapshot_camera_hud`: pushes camera and HUD state to `Host[31]` slots `+0x00`, `+0x48`, `+0x58`, `+0x60`. | traced |
| `0x0019f90` / `0x001a2e0` | `snapshot_world_batch` / `snapshot_lighting_batch`: pushes BSP/world (`Host[26]+0x10/+0x20`) and dynamic lighting batches (`Host[26]+0x18`). | traced |
| `0x0010420` | `snapshot_match_state` (3,115 B): pushes match/lobby/player-roster snapshot to `Host[45]` (`+0x168`, `vtable[0]`). | traced |

### Blam `data_array` header (`0x70` bytes) and key TLS arrays

Every Blam data array starts with a `0x70`-byte header (`magic = 0x64407440`
`'d@t@'` at `+0x28`), element stride (`u64` at `+0x20`), max count (`u32` at
`+0x2c`), `valid` byte (`+0x31`), high-water (`+0x44`), live count (`+0x48`),
next generation (`u16` at `+0x4c`), element pointer (`+0x50`), and bitset
pointer (`+0x58`) **[traced, live]**. Each array's initial generation counter
is deterministic from its name's first two ASCII bytes:
`((name[1] as u16) << 8 | (name[0] as u16)) | 0x8000` (e.g. `"object"` →
`0xE26F`, `"players"` → `0xEC70`, `"tag instance"` → `0xE174`) **[traced, live]**.

Core runtime arrays verified across the 74 `'d@t@'` constructors in CU4 **[traced, live]**:

| Array name | Element size | Max count | TLS slot / scope | Subsystem |
|---|---:|---:|---|---|
| `object` | `0x0018` | 2,048 | `TLS+0x020` | World object header table (`0x59d041`) |
| `actor` | `0x0d10` | 96 | `TLS+0x028` | AI actors (`0x7e931`) |
| `players` | `0x04b0` | 16 | `TLS+0x030` | Active players (`0x1810d5`) |
| `squad` | `0x00ec` | 512 | `TLS+0x058` | AI squads |
| `effect` | `0x00b0` | 920 | `TLS+0x090` | Active VFX (`0x25905e`) |
| `sim. object glue` | `0x000c` | 4,096 | `TLS+0x0c0` | Replication object glue (`0x4d68db`) |
| `fire team` | `0x00d4` | 16 | `TLS+0x138` | Co-op / Firefight fire teams (`0x2a231b`) |
| `collision hierarchy node headers` | `0x001c` | 6,144 | `TLS+0x140` | Spatial collision tree (`0x36f3d4`) |
| `lights` | `0x00bc` | 600 | `TLS+0x178` | Dynamic world lights (`0x59cd02`) |
| `cached object render states` | `0x01e8` | 1,024 | `TLS+0x218` | Render cache (`0x455ee1`) |
| `havok proxies` | `0x0050` | 16 | `TLS+0x268` | Character/vehicle Havok proxies (`0x37555b`) |
| `hs globals` | `0x0008` | 4,096 | `TLS+0x2f0` | HaloScript global slots (`0x1f4ff7`) |
| `ragdolls` | `0x01d4` | 7 | `TLS+0x338` | Active Havok ragdolls (`0x2dd618`) |
| `det hs thread` | `0x052c` | 320 | `TLS+0x360` | Deterministic HaloScript threads (`0x1f4e0b`) |
| `megalo_objects` | `0x0094` | 512 | `TLS+0x3a0` | Megalo tracked objects (`0x2ac8cb`) |
| `predicted data` | `0x0008` | 200 | `TLS+0x3b0` | Client prediction records (`0x334c37`) |
| `chud widgets[0]` / `[1]` | `0x0020` | 128 | `TLS+0x528` | CHUD widget instances (`0x468382`) |
| `havok components` | `0x00c0` | 1,500 | gamestate | Havok physics components (`0x2dd1dd`) |
| `havok contact points` | `0x0050` | 1,024 | gamestate | Active contacts (`0x2dd2c5`) |
| `script node` | `0x0018` | 64,512 | gamestate | Compiled HS AST nodes (`0x1f4b41`) |
| `simulation distributed view` | `0x14f38` | 16 | network | Distributed replication views (`0x4f66a4`) |

Non-array TLS singleton slots frequently dereferenced across the simulation:
`TLS+0x14` (gamestate-valid guard byte), `TLS+0x38` (`game_engine_globals`,
`0x8480` B), `TLS+0x60` (`game_options`, `0x1ebb0` B), `TLS+0x70`
(AI/Havok state), `TLS+0x98` (animation/time clock), `TLS+0x118` (local player
view mapping), `TLS+0x130` (AI allegiance matrices `+0x144`/`+0x184`),
`TLS+0x228` (`game_time_globals`), and `TLS+0x250` (`map_variant`, `0xd9c0` B)
**[traced]**.

### All 14 `g_object_type_definitions` (`dll+0x8ca850`)

| Id | FourCC | Name | Def RVA | Datum size | Class hierarchy | UE5 `Host[38]` ID |
|---:|---|---|---:|---:|---|---:|
| 0 | `bipd` | `biped` | `0xd6ed60` | `0x0df8` (3,576 B) | `object → motor → unit → biped` | `0x00` |
| 1 | `vehi` | `vehicle` | `0xd6ef70` | `0x0dc0` (3,520 B) | `object → motor → unit → vehicle` | `0x0b` |
| 2 | `weap` | `weapon` | `0xd6f180` | `0x0330` (816 B) | `object → item → weapon` | `0x0c` |
| 3 | `eqip` | `equipment` | `0xd6f390` | `0x0204` (516 B) | `object → item → equipment` | `0x05` |
| 4 | `term` | `terminal` | `0xd6fff0` | `0x01c0` (448 B) | `object → device → terminal` | `0x0a` |
| 5 | `proj` | `projectile` | `0xa51a80` | `0x024c` (588 B) | `object → projectile` | `0x08` |
| 6 | `scen` | `scenery` | `0xd6f5a0` | `0x01d0` (464 B) | `object → scenery` | `0x09` |
| 7 | `mach` | `machine` | `0xd6fde0` | `0x01c8` (456 B) | `object → device → machine` | `0x07` |
| 8 | `ctrl` | `control` | `0xd70200` | `0x01c4` (452 B) | `object → device → control` | `0x01` |
| 9 | `ssce` | `sound_scenery` | `0xd6f7b0` | `0x01a8` (424 B) | `object → sound_scenery` | `0x11` |
| 10 | `bloc` | `crate` | `0xd6f9c0` | `0x01a0` (416 B) | `object → crate` | `0x02` |
| 11 | `crea` | `creature` | `0xa51660` | `0x0294` (660 B) | `object → motor → creature` | `0x03` |
| 12 | `gint` | `giant` | `0xd70410` | `0x3be0` (15,328 B) | `object → motor → unit → giant` | `0x06` |
| 13 | `efsc` | `effect scenery` | `0xd70620` | `0x019c` (412 B) | `object → effect scenery` | `0x04` |

### Key `object_datum` and `player_datum` (`0x4b0` B) offsets

Traced across `0x11d20`, `0x5a5fe0`, `0x5f6c60`, `0x197560`, `0x2a0760`, and
[game_state_reader.md](game_state_reader.md) **[traced, live]**:

- **`object_datum` / `unit_datum` key offsets**:
  - `+0x00`: `definition_tag_handle` (`TagHandle`), `+0x04`: `object_flags` (bit `0` = hidden/in-limbo toggled by Megalo Action `106` `0x5a5fe0`), `+0x0c` next sibling, `+0x10` first child, `+0x14` parent handle, `+0x20` bounding sphere `(x, y, z, r)`, `+0x44` position, `+0x50` forward, `+0x5c` up, `+0x68` linear velocity, `+0x74` angular velocity, `+0x80` scale, `+0xcc` Havok physics index, `+0xdc` physics flags (`0x100` has Havok, `0x400` sleeping), `+0x108` max body vitality, `+0x10c` max shield vitality, `+0x128` damage/camo flags, `+0x174/+0x176` damage section size/offset, `+0x17e` shader/permutation block offset.
  - **Unit subclass**: `+0x1ac` AI actor handle, `+0x1ba` team pair `{i8 campaign_team, i8 mp_team}`, `+0x328` seated vehicle seat index (`-1` if not seated), `+0x383` aim/weapon state byte.
  - **Biped subclass**: `+0x9e4` ground collision surface, `+0x9e8` ground sector (`sector << 16 | bsp`), `+0x9ec` instanced geometry index (`-1` = BSP shell).
  - **Vehicle subclass**: `+0x9e8` suspension/wheel physics state (`0x630d20`/`0x630e10`), `+0xaa0` engine/boost scalar.
  - **Item / Device / Projectile**: Item `+0x198/+0x199` flags, `+0x1a4/+0x1a8` timers; Machine `+0x1c0` phase; Terminal `+0x1bc` bit `0`; Projectile `+0x1aa` flags.
- **`player_datum` (`0x4b0` bytes, `TLS+0x30`)**:
  - `+0x00`: `u16 generation` (`0xEC70` for player 0)
  - `+0x04`: `u32 player_flags` (bit `0x8000` dead/awaiting respawn, bit `0x800000` survival/game-over lockout set by `0x2a0760`)
  - `+0x28`: `u32 controlled_unit_handle`
  - `+0x34`: `u32 dead_or_previous_unit_handle`
  - `+0x38`: `[f32; 3] last_known_position`
  - `+0xac`: `i8 campaign_team` (`-1` in stock Megalo)
  - `+0xad`: `i8 multiplayer_team` (`0..=7` team, `8` neutral, `-1` none)
  - `+0x3f4`: `u32 spawn_vehicle_tag_handle` (`vehi`, written by Megalo Actions `104`/`105` `0x197560`)
  - `+0x4a4`: `u32 respawn_or_req_state` (written by `0x1975d0`)

### Per-frame UE5 `Host[29]` object synchronization protocol (`0x11d20`, 20 vtable slots)

On every simulation tick, `0x11950` iterates every live object handle and calls
`0x11d20(host29_buf, obj_handle)`. `0x11d20` pushes typed state blocks into
UE5's double-buffered snapshot object through 20 virtual slots **[traced]**:

| `Host[29]` vtable offset | Call site in `0x11d20` | Object filter | State pushed to UE5 |
|---:|---|---|---|
| `+0x10` | `0x12313` | All objects | Core object transform, bounds, flags, tag handle, sim time |
| `+0x18` | `0x1275b` | All objects | Skeleton / node transform matrix array (`0x2c2d8ee` scratch buffer) |
| `+0xd0` → `[0]` | `0x1276d` / `0x12921` | All objects | Animation, region permutations, and damage-state sub-buffer |
| `+0x20` | `0x12a39` | All objects | Vitality / health / shield / damage flags (`obj+0x128`, `0x5ab190`) |
| `+0xa0` | `0x12b17` | All objects | Shader / color / active camo / permutation state (`obj+0x17e`) |
| `+0x78` | `0x135f4` | Units (`mask 0x1003`: `bipd`, `vehi`, `gint`) | Unit team pair (`+0x1ba`), aim/weapon state (`+0x383`), flashlight, seat count |
| `+0x80` | `0x13813` | Units (`seat_count > 0`) | Per-seat / turret aim yaw-pitch array |
| `+0x88` | `0x1384a` | Seated units (`+0x328 != -1`) | Rider-to-parent vehicle seat link (`parent = obj+0x14`) |
| `+0x28` | `0x1429a` | `biped` (`type == 0`) | Biped locomotion, crouch, airborne, melee, and ability flags |
| `+0x90` | `0x14160` | `vehicle` (`1`) / `giant` (`12`) | Wheel/suspension/tread/boost physics (`+0x9e8`, `+0xaa0`, `0x630d20`) |
| `+0x58` | `0x14341` | Items (`type 2, 3`: `weap`, `eqip`) | Item ownership, stow flags (`+0x198/+0x199`), despawn timers (`+0x1a4/+0x1a8`) |
| `+0x98` | `0x14eb4` | `weapon` (`type == 2`) | Weapon heat, battery, ammo, firing, reload, zoom, barrel state |
| `+0x48` | `0x1450b` | `equipment` (`type == 3`) | Equipment deployed/active/energy flags (`0x5d8f00`, `0x5d8fe0`) |
| `+0x40` | `0x14fda` | Devices (`mask 0x190`: `term`, `mach`, `ctrl`) | Device power, position, and overlay functions (`0x11820` `0x17c/0x17d/0x17f`) |
| `+0x30` | `0x1508d` | `machine` (`type == 7`) | Machine door/elevator phase (`+0x1c0`) and movement flags |
| `+0x60` | `0x1513c` | `control` (`type == 8`) | Control switch state flags |
| `+0x70` | `0x15184` | `terminal` (`type == 4`) | Terminal active flag (`+0x1bc` bit `0`) |
| `+0x38` | `0x151fe` | `projectile` (`type == 5`) | Projectile flight/detonation flags (`+0x1aa`) |
| `+0xa8` | `0x1521c` | All objects | `EndObjectSync()`: finalizes per-object packet |

In addition, `0x00ce50` pushes active weapon/FX attachments via `Host[29]`
slots `+0xc0/+0xc8` (`0x1bf50`), camera/HUD state via `Host[31]` slots
`+0x00/+0x48/+0x58/+0x60` (`0x1abd0`), `0x50`-byte per-local-player observer
and profile-FOV snapshots sourced from `TLS+0x4e8` (stride `0x410` B) via
`Host[21]` (see [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md)),
world/lighting batches via `Host[26]` (`0x19f90`/`0x1a2e0`), and the
`0x1f7d8`-byte PGCR/match-stats snapshot via `Host[45]->slot_0` (`dll+0x10420`
→ `exe+0x7ba1a50`; `3,115` B is the machine-code size of `0x10420`) **[traced]**.

## What a writer or reader must get right

1. **Always resolve TLS arrays by scanning for `'d@t@'` + name when writing
   build-resilient tools** **[traced, live]**. While the CU4 TLS offsets above
   are exact, a game update can shift offsets inside the `0x650`-byte TLS block.
2. **Do not assert `object_header.host_index == slot_index` on multiplayer
   clients** **[live]**. On clients, `object_header + 0x0c` holds the host's
   object slot index, which differs from the local slot index.
3. **Remember UE5's `Host[38]` type IDs are NOT identical to Blam's `0..=13`
   `g_object_type_definitions` enum** **[traced]**. For example, `vehicle` is
   Blam type `1` but UE5 `Host[38]` ID `0x0b`; `sound_scenery` is Blam type `9`
   but UE5 ID `0x11`.
4. **Object transforms overwritten each tick**: writing `object_datum + 0x44`
   on a physics- or animation-driven object will be overwritten on the next
   simulation tick unless physics is frozen or teleported via the simulation
   thread **[live]**.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/world/`:

- `rvas.rs`: verified CU4 RVAs for TLS index, `g_object_type_definitions`,
  data-array constructors, and all per-frame snapshot writers.
- `datums.rs`: `DataArrayHeader` (`0x70` B, `#[repr(C)]`), `ObjectHeader`
  (`0x18` B, `#[repr(C)]`), `data_array_generation_seed(name)`, all 14
  `OBJECT_TYPE_SPECS` (`0..=13`), all 20 `UE5_TYPE_REGISTRATIONS`, and key
  `object_datum` / `player_datum` offset constants.
- `sync.rs`: complete 19-slot `HOST29_OBJECT_SYNC_SLOTS` catalog mapping every
  vtable offset in `0x11d20` to its Blam class bitmask (`0x1003` units,
  `0x190` devices, items, projectiles).

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

None remaining for the CU4 `Host[21]` / `Host[29]` / `Host[45]` snapshot contracts.
*(Note: `Host[45]` (`0x10420` → `exe+0x7ba1a50`) is now settled as a `0x1f7d8`-byte
PGCR/telemetry report with 56-bit skull mask, 4 player XUIDs, 20 general stats,
84 damage sources, and 38×8 AI carnage counts, modeled in
`crates/blam-sim/src/bridge/match_state.rs` **[traced]**.)*

## History

- **2026-12-12**: Settled the `Host[45]->slot_0` (`dll+0x10420` →
  `exe+0x7ba1a50`) `0x1f7d8`-byte PGCR/match-stats layout (`3,115` B was the
  code size of `0x10420`) and `Host[45]->slot_1` (`dll+0x55df50` →
  `exe+0x7ba3480`), plus UE5's `FBlamSyncDuringPhysicsTickFunction`
  (`exe+0x7b25450` → `exe+0x7a10340`) **[traced]**.
- **2026-12-05**: Settled the `Host[21]` snapshot layout (`0x50` B per local
  player sourced from `TLS+0x4e8`, stride `0x410` B) and linked to
  `engine_chud_profiles.md`.
- **2026-12-05**: Full CU4 static trace of all 14 `g_object_type_definitions`
  (`0x8ca850`), all 20 `Host[38]` UE5 type IDs (`0x3b820`), all 74 `'d@t@'`
  data-array constructors, `player_datum` (`0x4b0` B) key fields, and the
  complete 20-slot `Host[29]` per-frame object sync pipeline (`0x11d20`);
  added `crates/blam-sim/src/world/`.
