# Combat: weapons, projectiles, damage, and equipment (armor abilities)

Part of the [engine reference](engine_reference.md). This page documents the
CU4 combat loop inside `HaloSimulation_tag_release.dll`: the **weapon**
(`0x330` B datum, firing/barrels/heat/ammo/reload), **projectile** (`0x24c` B
datum, ballistics and detonation), **damage application** (`0x220`-byte
`damage_data`, deterministic LCG damage roll, all 16 `jpt!` damage-effect flags
at `0xa6a930`, and shield/body/headshot/death resolution), and **equipment /
Reach armor abilities** (`0x204` B datum and all **24 compiled
`global_equipment_type_flags`** at `0xa510d0`, including `jet_pack`,
`invincibility_mode` / Armor Lock, `sprint`, `special_move` / Evade,
`hologram`, `spawner` / Drop Shield, `health_pack`, `laser_designation`, and
`flashlight`). It pairs with [Area damage](engine_area_damage.md) and
[World state, datum tables, and UE5 actor sync](engine_world_sync.md).

| | |
|---|---|
| Subsystem | `weapon` (`0xd6f180`, `0x5beab0`/`0x5c1090`/`0x5cf8fa`), `projectile` (`0xa51a80`, `0x645450`/`0x645950`/`0x646f53`/`0x64ce90`), `damage` (`0x65cf00`/`0x5b8cb0`/`0x66f1f0`/`0x672ed0`/`0x679560`), and `equipment` (`0xd6f390`, `0x5d7cd0`/`0x5d8160`/`0x5da390`/`0x5daa90`) |
| Tag data | `weapon` (`weap`), `projectile` (`proj`), `damage_effect` (`jpt!`, 16 flags at `0xa6a930`), `equipment` (`eqip`, 24 `global_equipment_type_flags` at `0xa510d0` and `equipment_type_*_block` definitions at `0x8c60a0..0x8c8020`), and `model` (`hlmt`) damage sections |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/combat/` (`rvas.rs`, `damage.rs`, `equipment.rs`, `runtime.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of `weapon`/`projectile`/`equipment` object-type callback tables, `0x220`-byte `damage_data_new` (`0x65cf00`), exact deterministic LCG damage roll in `object_cause_damage` (`0x5b8cb0`), all 16 `jpt!` damage-effect flags (`0xa6a930`), weapon barrel → projectile → impact → damage call graph, and all 24 compiled Reach equipment / armor-ability flag bits (`0xa510d0`) + live `equipment_has_active_type` (`0x5da390`); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Combat in `HaloSimulation_tag_release.dll` runs as a deterministic 4-stage
chain **[traced]**: (1) **`weapon_update` (`0x5c1090`, 8.1 KB)** updates heat,
age/battery, magazines, and triggers, calling **`weapon_barrel_fire`
(`0x5cf8fa`, 10.2 KB)** to spawn `proj` datums (`0x5ee570` + `0x5a0fc0`) or
apply direct area blasts (`0x679560`); (2) **`projectile_update` (`0x645950`,
3.6 KB)** steps ballistic motion and collision via **`projectile_move_and_collide`
(`0x646f53`, 16.2 KB)** and invokes **`projectile_impact_detonate` (`0x64ce90`,
7.6 KB)**; (3) damage flows through **`damage_data_new` (`0x65cf00`, `0x220` B)**
→ **`object_cause_damage` (`0x5b8cb0`)** (which checks active game engine
`slot 65`, rolls Blam's deterministic LCG `[TLS+0x4b0]` between `jpt!` lower
and upper bounds, blends with minimum damage, and scales) →
**`object_cause_damage_internal` (`0x66f1f0`)** → **`damage_apply_core`
(`0x672ed0`, 6.0 KB)**; and (4) Reach's entire **24-bit Equipment / Armor
Ability framework** (`global_equipment_type_flags` at `eqip_tag+0x230`,
queried via `0x5da390` across 21 live callers including UE5 snapshot sync)
remains compiled in CU4 **[traced]**.

## The tag data

- **`damage_effect` (`jpt!`)**: `+0x20` `damage_minimum` (`f32`), `+0x24`
  `damage_lower_bound` (`f32`), `+0x28` `damage_upper_bound` (`f32`), `+0x98`
  additive bonus (`f32`), plus the **16-bit `damage_effect_flags`** table at
  `0xa6a930` (`does not hurt owner` through `forces hard ping always`)
  **[traced]**.
- **`equipment` (`eqip`)**: `eqip_tag + 0x230` stores the **24-bit
  `global_equipment_type_flags`** (`0xa510d0`), backed by 24 compiled Reach
  `equipment_type_*_block` definitions (`0x8c60a0..0x8c8020`) and
  `equipment_deactivated_by_flags` (`reload`, `melee`, `weapons`, `grenades`,
  `crouch`) **[traced]**.
- **`weapon` (`weap`) & `projectile` (`proj`)**: `weap` defines trigger/barrel/
  magazine blocks (`weap_tag+0x220` heat threshold, `+0x23c` age threshold)
  synced every tick to UE5 via `Host[29]` slot `+0x98` (`0x14550..0x14eb4`)
  **[traced]**.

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
| `0x05beab0` / `0x05c1090` | `weapon_new` (673 B) and `weapon_update` (8,076 B) from `g_object_type_definitions[2]` (`0xd6f180` `+0x060`/`+0x088`). | traced |
| `0x05c3020` / `0x05cf8fa` | `weapon_fire_update` (5,074 B) and `weapon_barrel_fire` (10,203 B): spawns projectiles via `0x5ee570`/`0x5a0fc0` and triggers area damage via `0x679560`. | traced |
| `0x0645450` / `0x0645950` | `projectile_new` (1,168 B) and `projectile_update` (3,617 B) from `g_object_type_definitions[5]` (`0xa51a80`). | traced |
| `0x0646f53` / `0x064ce90` | `projectile_move_and_collide` (16,215 B) and `projectile_impact_detonate` (7,620 B): builds `damage_data` (`0x65cf00`) and applies impact/AoE damage. | traced |
| `0x065cf00` | `damage_data_new(DamageData* out, u32 jpt_tag_handle)`: initializes `0x220`-byte damage packet (`+0x54/+0x58/+0x5c = 1.0f`, `+0x20 = -1`, `+0x11c..+0x21b` zeroed). | traced, live |
| `0x05b8cb0` | **`object_cause_damage`**: queries engine `vtable[+0x208]` (`slot 65`), executes deterministic LCG damage roll (`[TLS+0x4b0]`), blends with `jpt!+0x20`, adds optional `+0x98` bonus, scales by `+0x5c`, and calls `0x66f1f0`. | traced, live |
| `0x066f1f0` / `0x0672ed0` | `object_cause_damage_internal` (walks parent hierarchy unless `flags & 0x305`) and `damage_apply_core` (6,018 B: shields, damage sections, headshots, EMP, death). | traced |
| `0x0679560` / `0x067a3f0` | `area_damage` (64-object sphere cap via `0x3e3d10`) and per-object AoE handler (see [Area damage](engine_area_damage.md)). | traced, live |
| `0x05d7cd0` / `0x05d8160` | `equipment_new` (326 B) and `equipment_update` (613 B) from `g_object_type_definitions[3]` (`0xd6f390`). | traced |
| `0x05da390` | `equipment_has_active_type(eqip_handle, bit_index)`: tests `(eqip_tag->flags_230 >> bit_index) & 1 && equipment_is_active(0x5d9840)` (21 live callers). | traced |
| `0x05d8e20` / `0x05d8f00` / `0x05d8fe0` | Live equipment ability queries: `0x5d8e20` (bit 5 `invincibility_mode` / bit 4 `showme`), `0x5d8f00` (bit 6 `treeoflife`), `0x5d8fe0` (bit 19 `special_weapon`). | traced |
| `0x05da200` / `0x05da8d0` / `0x05daa90` / `0x05db1a0` | Equipment ability runtime handlers (`0x5da200` bits 9/10 `ai_trait_field`/`repulsor_field`, `0x5da8d0`/`0x5db1a0` bit 20 `special_move` / Evade, `0x5daa90` 1,793 B `equipment_activate`). | traced |
| `0x0a6a930` / `0x0a510d0` | `.rdata` string tables for all 16 `damage_effect_flags` (`jpt!`) and all 24 `global_equipment_type_flags` (`eqip`). | traced |

### Deterministic damage roll (`object_cause_damage` `0x5b8cb0`)

Exact behavior traced from `0x5b8cb0..0x5b8da8` **[traced]**:

```text
if game_engine != null && !game_engine->vtable[65](target_object):
    return
jpt = tag_get(damage_data.jpt_handle)
base = jpt.damage_lower_bound             // +0x24
if jpt.damage_lower_bound != jpt.damage_upper_bound:   // +0x28
    rng_seed = *(u32*)[TLS + 0x4b0]
    rng_seed = rng_seed * 0x0019660D + 0x3C6EF35F
    *(u32*)[TLS + 0x4b0] = rng_seed
    roll = float(rng_seed >> 16) * (1.0 / 65536.0)     // dll+0x8f255c
    base += (jpt.damage_upper_bound - jpt.damage_lower_bound) * roll

scale = damage_data.damage_scale          // +0x54 (default 1.0)
dmg   = jpt.damage_minimum * (1.0 - scale) + base * scale
if damage_data.apply_bonus_byte != 0:     // +0x68
    dmg += jpt.bonus_damage               // +0x98
final_damage = dmg * damage_data.modifier_scale        // +0x5c (default 1.0)
object_cause_damage_internal(damage_data, final_damage, target, ...) // 0x66f1f0
```

### All 16 `jpt!` `damage_effect_flags` (`0xa6a930`)

| Bit | Mask | Flag |
|---:|---:|---|
| 0 | `0x0001` | `does not hurt owner` |
| 1 | `0x0002` | `can cause headshots` (insta-kill headshots) |
| 2 | `0x0004` | `ignores headshot obstructions` (arms, held weapons, attachments) |
| 3 | `0x0008` | `pings resistant units` |
| 4 | `0x0010` | `does not hurt friends` |
| 5 | `0x0020` | `does not ping units` |
| 6 | `0x0040` | `detonates explosives` |
| 7 | `0x0080` | `only hurts shields` (EMP / plasma overcharge) |
| 8 | `0x0100` | `causes flaming death` |
| 9 | `0x0200` | `damage indicators always point down` |
| 10 | `0x0400` | `skips shields` (direct body damage) |
| 11 | `0x0800` | `only hurts one infection form` |
| 12 | `0x1000` | `infection form pop` |
| 13 | `0x2000` | `ignore seat scale for dir. dmg` |
| 14 | `0x4000` | `forces hard ping if body dmg` |
| 15 | `0x8000` | `forces hard ping always` |

### All 24 compiled Reach equipment / armor-ability flags (`0xa510d0`, `eqip_tag+0x230`)

| Bit | Mask | Name | Bit | Mask | Name |
|---:|---:|---|---:|---:|---|
| 0 | `0x000001` | `multiplayer_powerup` | 12 | `0x001000` | `laser_designation` |
| 1 | `0x000002` | `spawner` (Drop Shield / Bubble / Turret) | 13 | `0x002000` | `super_jump` |
| 2 | `0x000004` | `proximity_mine` | 14 | `0x004000` | `ammo_pack` |
| 3 | `0x000008` | `motion_tracker_noise` | 15 | `0x008000` | `power_fist` |
| 4 | `0x000010` | `showme` | 16 | `0x010000` | `health_pack` |
| 5 | `0x000020` | `invincibility_mode` (Armor Lock) | 17 | `0x020000` | `jet_pack` |
| 6 | `0x000040` | `treeoflife` | 18 | `0x040000` | `hologram` |
| 7 | `0x000080` | `shapeshifter` | 19 | `0x080000` | `special_weapon` |
| 8 | `0x000100` | `player_trait_field` | 20 | `0x100000` | `special_move` (Evade) |
| 9 | `0x000200` | `ai_trait_field` | 21 | `0x200000` | `engineer_shields` |
| 10 | `0x000400` | `repulsor_field` | 22 | `0x400000` | `sprint` |
| 11 | `0x000800` | `daddy` | 23 | `0x800000` | `flashlight` |

### Key `weapon_datum` (`0x330` B) and `projectile_datum` (`0x24c` B) runtime offsets

Traced from `weapon_new` (`0x5beab0`), `0x11d20` (`0x14550..0x14eb4`), and
`projectile_new` (`0x645450`) **[traced]**:

- **`weapon_datum` (`0x330` B)**: `+0x1b8` weapon flags (bit `0x02` overheated, bit `0x10` state), `+0x1c1` barrel/reload byte, `+0x1d0` `f32 heat`, `+0x1e8` `f32 age/battery`, `+0x1f4` trigger state records (`2 × 0x1c` B), `+0x29d` magazine/reload flags, `+0x2b4` ammo/clip count, `+0x2f0` fire/charge ticks, `+0x2f4` attached/tracked object handle.
- **`projectile_datum` (`0x24c` B)**: `+0x198` projectile flags (`bit 1` initialized by `0x6454fe`), `+0x1a6` material/response index, `+0x1a8..+0x1b3` flight/detonation metadata (`+0x1aa` synced by `0x11d20`), `+0x1c0` target/homing handles (`-1` init).

## What a writer or hook must get right

1. **Always initialize `DamageData` via `0x65cf00` (`0x220` B) before calling
   `object_cause_damage` (`0x5b8cb0`) or `area_damage` (`0x679560`)**
   **[traced, live]**. Zeroing scales (`+0x54`/`+0x5c`) silently drops damage
   to `jpt.damage_minimum` or `0.0`.
2. **Preserve deterministic LCG ordering (`[TLS+0x4b0]`) in multiplayer**
   **[traced]**. Calling `object_cause_damage` when `lower != upper` advances
   the shared simulation RNG; injecting host-only damage rolls without
   replication desyncs deterministic state.
3. **Custom Reach armor abilities can be authored purely via `eqip` tag blocks
   and `eqip_tag+0x230` flags** **[traced]**. All 24 `equipment_type_*_block`
   tag definitions and the live `0x5da390` bit queries remain active in CU4.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/combat/`:

- `rvas.rs`: verified CU4 RVAs for weapon, projectile, damage, and equipment
  callbacks, data tables (`0xa6a930`, `0xa510d0`), and core combat functions.
- `damage.rs`: `DAMAGE_DATA_SIZE` (`0x220` B), `DamageEffectFlag` (all 16 `jpt!`
  flags), `BlamLcg` (`0x0019_660d` / `0x3c6e_f35f`), `compute_damage_roll`
  matching `0x5b8cb0` bit-for-bit, and key `weapon_datum` / `projectile_datum`
  offsets.
- `equipment.rs`: `EquipmentTypeFlag` (all 24 Reach equipment / armor-ability
  flags `0..=23` from `0xa510d0`), `EQUIPMENT_TYPE_SPECS`, and
  `EquipmentDeactivationFlags`.
- `runtime.rs`: executable `WeaponSlotState` (battery/heat/ammo/ROF/reload
  state machine with Assault Rifle and Rocket Launcher presets),
  `ActiveProjectile` ballistic/collision/expiration/splash stepping,
  `EquipmentLoadout` (JetPack, Sprint, and Armor Lock energy/activation
  runtime), and `evaluate_area_damage_candidates` preserving CU4's 64-object
  shortlist cap.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Per-ability runtime verification for Reach Armor Abilities in UE5**: we
  proved all 24 `equipment_type_*_block` definitions and `eqip_tag+0x230` bit
  queries (`0x5da390`, `0x5d8e20`, `0x5d8f00`, `0x5d8fe0`, `0x5da200`,
  `0x5da8d0`, `0x5daa90`, `0x5db1a0`) are compiled into CU4, but have not yet
  tested spawning custom `jet_pack`, `invincibility_mode` (Armor Lock),
  `hologram`, or `sprint` `eqip` tags in a live UE5 match. *Why it matters:*
  confirms which Reach armor abilities work out-of-the-box for custom
  multiplayer modes without UE5-side VFX shims. *How to settle:* build test
  `eqip` tags with each block enabled and equip them in-game.

## History

- **2026-12-05 (update)**: Added executable weapon, projectile, 64-object area
  damage shortlist, and Reach armor-ability runtime in
  `crates/blam-sim/src/combat/runtime.rs`, wired into `sim_core::SimulationWorld`.
- **2026-12-05**: Full CU4 static trace of `weapon`, `projectile`, `damage`,
  and `equipment` subsystems (`0xd6f180`, `0xa51a80`, `0xd6f390`), `damage_data_new`
  (`0x65cf00`), deterministic LCG damage roll (`0x5b8cb0`), all 16 `jpt!` flags
  (`0xa6a930`), and all 24 Reach `global_equipment_type_flags` (`0xa510d0`);
  added `crates/blam-sim/src/combat/`.
