# Forge (Sandbox engine): editor requests, properties, physics and replication

Part of the [engine reference](engine_reference.md). This page documents Halo:
Campaign Evolved's built-in Forge subsystem (`HaloSimulation_tag_release.dll`,
game engine `1`, *sandbox*): the tag schemas it consumes, every editor request
(`0` through `14`), the complete `0x1c`-byte Forge property block, the 32
vtable slots that distinguish sandbox from Megalo, the `0xf890`-byte sandbox
variant and editor traits, held-object physics and 3-axis rotation/snapping,
and the full host↔client replication layer.

| | |
|---|---|
| Subsystem | Sandbox game engine (engine index `1`, Halo Reach's Forge), live map variant (`0xd9c0` bytes), editor request protocol (`0..14`), and multiplayer replication |
| Tag data | `scenario` → `map variant palettes` (`+0x214`/`+0x218`), `object` → `multiplayer object properties` (`+0x124`/`+0x128`, 60 bytes), `multiplayer_globals` runtime (`editor biped`, `editor helper`, `sandbox effect`), `globals` (`+0xe8/+0xec` color table), `game_engine_settings_definition` → `sandbox variant` |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim` (clean-room Rust Forge model, codecs, physics/snap/quota logic), `crates/blam-megalo` (`.mvar` file codec), `native/forge/mjolnir_forge.c`, `mods/MJOLNIRForge/` |
| Tools | `cargo test -p blam-sim`, `cargo run -p blam-megalo --example mvar_summary -- <file.mvar>`, `mjolnir live engine`, `mjolnir live objects` |
| Status | All 15 editor requests, the `0x1c` properties codec, all 32 differing sandbox vtable slots, the sandbox variant tail + 44-byte `EditorTraits`, 3-axis rotation/snapping, settling tracker, and host↔client replication traced in CU4 (2026-12-05). Verified live on PC3 (Blood Gulch & Crossline): native Request `5` (`req + 0x08`) across all 19 property/shape fields (including batched zero-sleep edits), Request `4` drop-fixed, Request `6` quota edit, Request `7` new round, Request `8` multi-label delete-all, Request `11` 3-axis nudges & rotation reset, Request `13` Megalo triggers, Request `14` Global/Local axes, all 7 live Sandbox Variant options, the Halo Reach-style Create Object Browser (`browser.lua`) with atomic `select_palette(idx, place_now)`, the revamped visual 5-tab Forge Inspector (`menu.lua` + `ui_theme.lua`) with swatches/toggle pills/progress bars/amber confirm & native Wwise UI audio, the Live 3-Axis Pose Telemetry Pill, the 3D holographic plasma boundary visualizer (`shapes.lua`), and native Xbox Controller exports (`poll_ui_events`, `set_ui_capture`, `set_pad_preset`, `notify_kbm`). Two-PC fireteam client wire testing remains open. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Forge in Halo: Campaign Evolved is not a separate executable or Unreal plugin:
it is **game engine `1` (*sandbox*)** inside `HaloSimulation_tag_release.dll`,
inheriting directly from the Megalo engine (`2`) and overriding 32 of its 114
vtable slots **[traced]**. Every editable object on a map belongs to a single
in-memory **map variant** (`0xd9c0` bytes, up to `651` entries and `256`
palette quotas) **[traced, live]**. Players toggle between their biped and the
flying `monitor_editor` biped, and every edit — placing, grabbing, releasing,
deleting, duplicating, changing properties, editing run-time min/max quotas,
bulk-deleting by type or category, resetting the round, setting exact 3-axis
coordinates, changing rotation snap or axes mode, or enabling live Megalo
scripts — is an explicit **`0x40`-byte editor request (`0..14`)** dispatched
through `0x4074c0` **[traced]**. The host applies requests to the map variant
and replicates changes through 31 fixed map-variant replication entities
(`31 × 21 = 651` entries, 3 dirty bits each) plus an extended `0x2b4`-byte
sandbox globals entity **[traced]**. The shipping Unreal host never draws
Reach's Forge menus and never feeds the editor's gamepad/keyboard control
slots, so MJOLNIR drives the simulation's own request and state interfaces
directly **[traced, live]**.

## The tag data

All schemas below were measured on shipped CU4 tag definitions
(`defs/hce/tag-definitions.json`) and cross-checked against the simulation's
tag readers **[data, traced]**.

### Scenario palettes (`scenario` `+0x214` count, `+0x218` block handle)

A scenario declares at most **16** palettes (4 bits in Request 0) and at most
**256** total entries across all palettes (9-bit quota count `<= 256` in
`.mvar`, 8-bit flat index) **[traced, data]**.

| Block | Element size | Key fields |
|---|---|---|
| `map_variant_palette_block` | `0x14` (20 B) | `+0x00` `name` (string id), `+0x04` `flags` (bit 0 = `hidden`: excluded from cursor editing and Request 9 category delete), `+0x06` `minimum thorage version` (`i16`), `+0x08` `entries` block (`count`, `handle`) **[traced, data]** |
| `map_variant_palette_entry_block` | `0x1c` (28 B) | `+0x00` `name` (string id), `+0x04` `variants` block (`count`, `handle`), `+0x10` `maximum allowed` (`i32`; `0` = uncapped by palette), `+0x14` `price per instance` (`i32`), `+0x18` `minimum thorage version` (`i16`) **[traced, data]** |
| `map_variant_object_variant_block` | `0x18` (24 B) | `+0x00` `display name` (string id), `+0x04` `object` tag reference (datum index at `+0x10`), `+0x14` `variant name` (string id) **[traced, data]** |

### Object multiplayer data (`object` `+0x124` count, `+0x128` block handle)

Any object tag placed or created by Forge must have at least one
`multiplayer_object_block` (`60` bytes) **[traced, data]**.

| Offset | Field | Type / values |
|---|---|---|
| `+0x00` | `game engine flags` | `u8` flags: `none`, `sandbox`, `megalogamengine`, `campaign`, `survival` **[data]** |
| `+0x01` | `type` | `u8` enum (`0..=27`, 28 multiplayer object types; see table under properties) **[data, traced]** |
| `+0x02` | `teleporter passability` | `u8` flags: bit 0 `disallow players`, bit 1 `allow light land vehicles`, bit 2 `allow heavy land vehicles`, bit 3 `allow flying vehicles`, bit 4 `allow projectiles` **[data, traced]** |
| `+0x04..+0x13` | `boundary` dims | 4 × `f32`: `width/radius`, `box length`, `+height`, `-height` **[data, traced]** |
| `+0x14` | `boundary shape` | `u8` enum: `0` unused, `1` sphere, `2` cylinder, `3` box **[data, traced]** |
| `+0x15` | `spawn timer type` | `u8` enum: `0` starts on death, `1` starts on disturbance **[data]** |
| `+0x16` | `default spawn time` | `i16` (low byte copied into new entry `+0x12` by `0x32eff0`) **[traced, data]** |
| `+0x18` | `default abandonment time` | `i16` **[data]** |
| `+0x1a` | `flags` | `u16` flags: bit 0 `only visible in editor`, bit 1 `phased physics in forge` (skips `0x2cf130` free-space check in `0x3049e0` and seeds saved physics bits `0xc0` in `0x32eff0`), bit 2 `valid initial player spawn`, bit 3 `fixed boundary orientation`, bit 4 `candy monitor should ignore`, bit 5 `inherit owning team color`, bit 6 `boundary volume doesn't kill immediately` **[traced, data]** |

### Supporting Forge tags shipped in CU4

| Tag / field | Role | Label |
|---|---|---|
| `multiplayer\multiplayer_globals` runtime `+0x0c` (`editor biped`) | `objects\characters\monitor\monitor_editor` (bipd). Shipped model pairs a 4-node skeleton with 5-node `monitor` anim/coll/phmo and fails `object_new`; pointing its `skeleton model` at `monitor` fixes spawning. | traced, data, live |
| `multiplayer\multiplayer_globals` runtime (`editor helper`) | `objects\ui\editor_gizmo\editor_gizmo` (scen) | data |
| `multiplayer\multiplayer_globals` runtime → constants `+0xe8` (`sandbox effect`) | `multiplayer\sandbox\cursor_impact` (effe), cached in `0x9de808` at new-map (`0x300ce0`) and spawned at `cursor_point - 0.1 * aim_forward` each tick (`0x301510`) | traced, data |
| `globals\simulation_interpolation\forge_monitor_editor` | Monitor interpolation profile | data |
| `globals\globals` (`matg` `+0xe8`/`+0xec`) | RGB color lookup table used by `0x32b980(color_index)` for Forge `primary_change_color` (`0..7`) | traced |
| `multiplayer\game_variant_settings\Sandbox\editor_traits*` | 11 settings definitions describing the monitor's 29 editor traits | data |

## How the simulation uses it

### Build pin

| | |
|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` |
| Game build | CU4 (`config/hce-build.lock.json`) |
| Size | `14,668,560` bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` |
| MD5 | `E42F3F342CA816CA3A24AA0DEDA5581E` |
| PE Timestamp | `0x6a7a740a` (Steam), `0x6a7a741d` (Game Pass) |
| Image base | `0x180000000` (addresses below are RVAs) |

### Core globals and memory layout

| Address / Offset | Structure / meaning | Label |
|---|---|---|
| `0xbd5210` | Game engine table; slot `1` points to sandbox engine instance `0xbd52d0` with vtable `0x85d740` (114 slots) | traced, live |
| `0x83c470` | Sandbox game-variant vtable (engine type `1`, total size `0xf890`, tail `+0xf860..+0xf890`) | traced |
| `0x2c33ab0` | Pointer (`c_game_engine_sandbox_variant *`) to the active sandbox variant written by new-map (`0x300ce0`) and dereferenced by `0x303f10` / `0x2fe470` / `0x2fe5f0` | traced |
| `0x85dad0` | 6-entry `i32` rotation snap angle table (degrees): `[0, 90, 45, 30, 15, 5]` | traced |
| `0xc79ce0` | 20-bit unit-vector cube-map entry (`0xc79c40 + 20 * 8`): `face_stride = 174762` (`0x2aaaa`), `grid_stride = 417` (`0x1a1`) | traced |
| `[TLS+0x38]` (`G`) | Game-engine globals. Per-player editor state: `G + 0x17a4 + p * 300` (`p = 0..15`). Settling list: `G + 0x2a64` (`32 × u32` object datums), `G + 0x2ae4` (`32 × [f32; 3]` reference points), `G + 0x2c64` (`i32` count, max 32). `G + 0x2c69` (`u8`): `megalo_triggers_enabled`. | traced |
| `[TLS+0x60]` | Game options: `+0x10` mode (`3` = multiplayer/sandbox), `+0x11` network role (`4` = remote client), `+0x15f0` live `c_game_variant` (`+0x00` engine type, `+0x04` variant payload) | traced, live |
| `0x32b600()` | Returns live `MapVariant*` (`([TLS+0x250] + 0x30b) & ~3`, `0xd9c0` bytes) in mode `3` | traced, live |

### Complete code map

#### Sandbox engine vtable (`0x85d740` — all 32 slots differing from Megalo `0x85dae8`)

| Slot | Sandbox RVA | Megalo RVA | Behaviour in sandbox | Label |
|---:|---:|---:|---|---|
| 0 | `0x006970` | `0x047d60` | Returns engine index `1`. | traced |
| 4 | `0x3044e0` | `0x400660` | Populates sandbox HUD state (`+0x688` crosshair `0`=default/`1`=editable/`2`=holding/`3`=forbidden, `+0x68c` budget ratio, `+0x690` budget, `+0x694` spent, `+0x698` axes `0`=global/`1`=local). | traced |
| 7 | `0x067550` | `0x3ef910` | "Enough teams" check: returns `true` so a solo session runs. | traced, live |
| 8 | `0x300ce0` | `0x3fd550` | New map: runs Megalo new-map, stores active sandbox variant pointer in `0x2c33ab0`, resets all 16 player editor states, clears settling list (`G+0x2a64..0x2ae4`, `G+0x2c64`) and `G+0x2c68`/`0x2c69`, caches cursor effect in `0x9de808`. | traced, live |
| 9 | `0x300cb0` | `0x3fd710` | Dispose: clears TLS-backed state at `+0x3a0`. | traced |
| 10 | `0x300f60` | `0x3fd740` | New round: runs Megalo new-round, recounts budget (`0x32e300`) and marks budget dirty (`bit 46`), hides editor-only objects (`0x3304a0(mv, 0)`), clears all 16 editor states and settling list, marks editor-mode bitmask dirty (`bit 44`). | traced |
| 15 | `0x006130` | `0x3f0260` | No-op in sandbox. | traced |
| 16 | `0x301230` | `0x006130` | Player leaving: on host, exits monitor (`0x300240(..., 0)`), releases any held object (`0x3070e0`), and deletes any parked biped (`0x3059a0` → `0x5a2c30`). | traced |
| 19 | `0x303010` | `0x006130` | On host, releases player's held object if any (`0x3070e0`). | traced |
| 21 | `0x301130` | `0x006130` | Player spawn/respawn: on host, if `editor.is_editor == 1`, spawns monitor (`0x3054f0`), falling back to `0x300240(..., 0)` on failure. | traced |
| 23 | `0x301110` | `0x006130` | Refreshes map-variant bounds/palette state (`0x32cb70`). | traced |
| 29 | `0x303060` | `0x3fdad0` | Per-tick world update: reapplies transforms for active entries (`0x32e870`), corrects drifted client fixed/phased objects (`0x32ed40`), and on remote clients interpolates/dampens velocities of objects held by other players. | traced |
| 30 | `0x302260` | `0x3f09b0` | Per-player tick: calls cursor/hold update (`0x301510`), reads native editor controls (`0x4d`, `0x52`, `0x53`, `0x5a`, actions `0x2b`/`0x2c`/`0x2f`) and dispatches requests `1`, `2`, `3`, `4`, `10`, `11`, `14`; on host keeps parked biped hidden/detached. | traced, live |
| 32 | `0x303f10` | `0x3ff1b0` | Apply player traits: when `is_editing(player)` is true, overlays all valid fields from sandbox variant `+0xf864..+0xf890` (`editor_traits`). | traced |
| 39 | `0x304470` | `0x401c00` | Pickup permission: denies weapon/item pickup if the object is currently held by any editor (`0x2fe8e0(obj) != -1`). | traced |
| 42 | `0x2fe470` | `0x4011d0` | Megalo object filter (by tag/properties): returns `true` unconditionally if sandbox variant `flags & 0x02` (`requires_all_objects`) is set; otherwise matches Megalo filter table (`+0xe4e4`). | traced |
| 43 | `0x2fe5f0` | `0x401300` | Megalo object filter (by placement data): same `flags & 0x02` bypass, else matches placement filter table. | traced |
| 50 | `0x300a90` | `0x401470` | Object deleted: clears any player's cursor (`+0x08`) or held (`+0x04`) reference to it (marking `bit 45`), removes from settling list (`0x304eb0`), and captures final pose if not deleted by reset. | traced |
| 56 | `0x303760` | `0x3f1650` | Tail-calls `0x2b4a80(0x10b)` (sandbox engine metric/stat bucket). | traced |
| 62 | `0x3046e0` | `0x3fea10` | Incident handler: records killer/victim/incident state in `G+0x1dc..0x1e6` and awards points for cross-team kills (`0x680000`). | traced |
| 64 | `0x304930` | `0x3fe6a0` | Object death: if a player-controlled biped/vehicle dies, calls `0x3011a0` to drop held object and delete parked biped. | traced |
| 66 | `0x304670` | `0x006130` | Zeroes caller's out-u32 when the object is currently held by an editor (`0x2fe8e0 != -1`). | traced |
| 72 | `0x2feeb0` | `0x006130` | On game event `2` (e.g. round transition), every editing player on host releases their held object. | traced |
| 73 | `0x300b80` | `0x01e700` | Round-end check: counts active teams; ends round only if `< 1` active team remains. | traced |
| 74 | `0x300c70` | `0x067550` | Round timer gate: returns `G + 0x2c69` (`megalo_triggers_enabled`), so the round timer pauses while Megalo triggers are off. | traced |
| 77 | `0x006960` | `0x006970` | Returns `0` (vs Megalo's `1`). | traced |
| 79 | `0x304190` | `0x403260` | Host migration: creates missing map-variant replication entities (`0..30`), deletes and recreates all variant objects (`0x32f710`/`0x32f6a0`), resends all 651 entries (`0x4d1b70(i, 4)`), exits all editors cleanly, clears all holds, and cleans up orphaned hidden bipeds. | traced |
| 86 | `0x303770` | `0x401e20` | Sandbox globals replication entity initializer (`0x2b4` bytes: `0x228` base + `0x8c` sandbox fields). | traced |
| 87 | `0x303920` | `0x401ee0` | Sandbox globals replication diff/build (`bits 44..47`). | traced |
| 88 | `0x303bd0` | `0x4022b0` | Sandbox globals replication client apply (`bits 44..47`). | traced |
| 103 | `0x01e700` | `0x067550` | "Require ≥ 2 teams/players": returns `false`. | traced, live |
| 113 | `0x3036f0` | `0x3fe520` | Megalo script tick wrapper: invokes Megalo tick `0x3fe520` only when `G + 0x2c69 != 0`. (MJOLNIRForge swaps this slot.) | traced, live |

#### Request pipeline, properties, map variants, physics and replication

| RVA | Role | Label |
|---|---|---|
| `0x4074c0` | Send/dispatch `0x40`-byte editor request: packs into local event queue kind `0xb` (`0x500910`) and/or sends net event `0x3e` (`0x5135c0`) on clients. | traced, live |
| `0x407860` | Extracts object datum at `req + 0x00` for types `1, 3, 4, 5, 10, 11` (returns `0xffffffff` otherwise). | traced |
| `0x4078c0` / `0x407c50` | Bitstream encoder / decoder for all 15 editor requests (`0..14`). | traced |
| `0x4cd900` | Local simulation event-queue consumer (kind `0xb`): reads 32-bit object datum, decodes via `0x407c50`, restores `req + 0x00`, calls `0x305a90`. | traced, live |
| `0x305a90` | Local request applier; 15-entry relative RVA jump table at `0x30621c`. | traced, live |
| `0x5745f0` / `0x574600` / `0x574620` | Host-side net event `0x3e` encoder, decoder, and applier (15-entry jump table at `0x574e60`; vtable at `0x8c3a08`). | traced |
| `0x306260` / `0x306550` / `0x306730` | Place from palette (`0`), duplicate eligibility/palette lookup (`10`), delete single object (`1`). | traced, live |
| `0x306d30` / `0x306890` / `0x3070e0` / `0x306d80` / `0x307090` | Grab wrapper, grab implementation (Havok body drag), release wrapper, release implementation (fixed/phased/settling), client-side release. | traced, live |
| `0x3071e0` / `0x307390` / `0x3079a0` | Apply `0x1c` properties (`5`), permission check (editing + map-variant object + unheld or held by caller), find holder of object's map-variant entry. | traced, live |
| `0x300240` / `0x3054f0` / `0x3059a0` | Toggle monitor (`2`), spawn `monitor_editor` and park Spartan, find parked Spartan. | traced, live |
| `0x2fe740` / `0x2fe810` / `0x2fe8e0` | Per-player editor state pointer, `is_editing`, `find_holder_of_object`. | traced, live |
| `0x2fe9f0` / `0x2feb20` / `0x2fec80` | Resolve physics state (`0..3`), apply live object `+0xdc` flags & rebuild Havok body, check settling flag (`mp_data+0x12 & 0x2000`). | traced, live |
| `0x2feff0` / `0x2ff820` / `0x307400` / `0x256d30` | 3-axis analog rotation (global/local), per-tick hold integrator & snapper, 3-axis Euler angle snapper, Euler→matrix builder. | traced |
| `0x3012c0` / `0x301510` / `0x307630` | Cursor raycast (`0x2c5960`), per-player cursor/hold/effect/boundary tick, forbidden/kill-volume containment check. | traced, live |
| `0x304b90` / `0x304eb0` / `0x305250` | Host settling-object tick (32 slots), remove object from settling list, capture object pose to map variant & mark dirty bit `2`. | traced, live |
| `0x3049e0` / `0x32cd50` / `0x32ce10` / `0x32cef0` | Can-create check (mp data, free space, quota, budget), tag→flat index, `(palette, entry)`→flat index, flat index→palette entry. | traced, live |
| `0x32ff40` / `0x330230` / `0x686440` / `0x686520` / `0x686840` | Forge `0x1c` properties wire encode/decode, boundary shape encode/decode, 11-bit dimension quantizer (`0..200.0` wu). | traced, data |
| `0x32cfb0` / `0x32d810` / `0x330da0` / `0x3f57d0` / `0x2aaea0` / `0x2ab000` | Full `MapVariant` bitstream encode/decode, 20-bit unit-vector + 14-bit yaw orientation encode/decode, tangent-frame helpers. | traced, data |
| `0x32eff0` / `0x32f450` / `0x32f780` / `0x32f940` / `0x32fcd0` / `0x32ea10` / `0x32e870` | Create entry, spawn live object, fill placement data (incl. color `0x32b980`), apply properties to live object, refresh entry's objects, recursive parent-relative transform, reapply transform. | traced, live |
| `0x32e300` / `0x32e3b0` / `0x32e580` / `0x3304a0` | Recount spent budget, recount single quota & clamp min/max, delete entry (and recursively delete children), toggle visibility of editor-only objects (`mv+0x2e8`). | traced, live |
| `0x398070` / `0x398100` / `0x398450` / `0x398550` | Sandbox variant default init, validator, bitstream encoder, bitstream decoder. | traced |
| `0x4d1b70` / `0x579350` | Mark map-variant entry replication dirty (`entry / 21`, 3 bits per slot), client replication update receiver. | traced |

### Finding it again (update anchors)

- **Sandbox vtable**: find the constant table `[0, 90, 45, 30, 15, 5]` (`00000000 5a000000 2d000000 1e000000 0f000000 05000000` — at `0x85dad0` in CU4); its sole code xref is `0x2ff820`, and the sandbox vtable sits immediately before it (`0x85d740`).
- **Editor request codec**: find string `"player_editor_request"` (`0x8c32d8`) or net event type `0x3e` passed to `0x5135c0`; `0x4078c0`/`0x407c50` are called from both the local queue (`0x4074c0`/`0x4cd900`) and net event `0x3e` (`0x5745f0`/`0x574600`).
- **Forge properties codec**: search for the 11-bit shape dequantization float `0.09775171f` (`0x3dc83127`) and `200.0f` (`0x43480000`) in `0x686520`, whose caller is `0x330230`.
- **Map variant entry loops**: search for stride `0x4c` multiplied by loop bound `0x28b` (`651`), offset `0x14fc` (entry table), and `0xd640` (quota table).

### All 15 editor requests (`0..14`)

Every request is a `0x40`-byte struct: `payload` at `+0x00..+0x38`, `player_index`
(`i32`, `0..15` or `-1`) at `+0x38`, and `type` (`u16`, `0..14`) at `+0x3c`.
On the wire (`0x4078c0`/`0x407c50`), the request begins with a 4-bit `type`,
followed by a 1-bit `player_absent` flag and (if `0`) a 4-bit `player_index`.
In local event queue kind `0xb` (`0x4074c0`/`0x4cd900`), a raw 32-bit object
datum from `0x407860` is prepended *before* the 4-bit `type` **[traced]**.

| Type | Name | Struct payload offsets | Wire bitstream (`0x4078c0`) | Client routing (`0x4074c0`) | Host action (`0x305a90` / `0x574620`) |
|---:|---|---|---|---|---|
| `0` | Place from palette | `+0x00` `u32 palette`, `+0x04` `u32 entry`, `+0x08` `u32 variant`, `+0x0c` `[f32; 3] pos` | 4b palette, 8b entry, 5b variant, 16-bit world point | Local + net `0x3e` | Clears `grab_offset`; host calls `0x306260` (create entry, spawn, grab, recount quota, dirty bit `4`). Emits HUD `0x680032` (budget/quota/room) or `0x680031` (spawn failed). |
| `1` | Delete object | `+0x00` `u32 object` (lifted) | (none — object lifted) | Net `0x3e` only | `0x306730`: permission check `0x307390`, clears all holds, detaches beam, removes entry + children (`0x32e580`), deletes live object (`0x5a2c30`), dirty bit `4`. |
| `2` | Toggle editor | `+0x00` `u8 want_monitor` | 1b bool | Net `0x3e` only | `0x300240`: swaps Spartan ↔ `monitor_editor`, updates `editor.is_editor`, marks globals `bit 44`, toggles editor-only object visibility (`0x3304a0`). |
| `3` | Grab object | `+0x00` `u32 object` (lifted) | (none — object lifted) | Local + net `0x3e` | Stores `grab_offset = cursor - obj_center`; host calls `0x306d30` → `0x306890` (attaches Havok body drag, marks `bit 45`). |
| `4` | Release object | `+0x00` `u32 object` (lifted), `+0x04` `u8 freeze_fixed` | 1b `freeze_fixed` | Net `0x3e` only | `0x3070e0` → `0x306d80`: deletes if forbidden (`0x307630`); if `freeze_fixed` or Phased (`0x80`), ORs `0x40` and freezes; else adds Normal object to 32-slot settling list. |
| `5` | Set object properties | `+0x00` `u32 object` (lifted), **`+0x08`** `ForgeObjectProperties` (`0x1c` B) | `0x32ff40` (variable bits) | Net `0x3e` only | `0x3071e0`: permission check `0x307390`, writes `0x1c` block to entry `+0x30`, clears built-in flag, calls `0x32fcd0` (physics/props refresh) + `0x32e870` (transform) + `0x4d1b70(entry, 1)`. |
| `6` | Edit quota (min/max) | `+0x00` `u32 object_tag`, `+0x04` `u32 min_count`, `+0x08` `u32 max_count` | networked `obje` tag (`0x515e40`), 8b min, 8b max | Net `0x3e` only | Looks up flat index (`0x32cd50`); checks `(new_max - old_max) * price + spent < budget`; clamps `max` to `[placed, entry.max_allowed]` and `min` to `[0, placed]`; calls `0x4d1b70(flat, 4)`, `0x32e300`, marks globals `bit 46`. |
| `7` | Start new round | (none) | (none) | Net `0x3e` only | Calls `0x2afa70(-1, 0, 0x16)` (resets round and map variant). |
| `8` | Delete all of type | `+0x00` `i32 flat_index`, `+0x04` `i32 variant`, `+0x08` `i32 label` | opt 8b flat, opt 5b variant, opt 8b label | Net `0x3e` only | Requires `is_editing` and `flat_index != -1`; deletes every entry matching all three (`flat_index`, `variant`, and `label`, where `-1` matches unlabelled) via `0x32e580`. |
| `9` | Delete all in palette | `+0x00` `u32 palette_name_sid` | 32b string id | Net `0x3e` only | Requires `is_editing` and `sid != 0 && sid != -1`; deletes every entry whose owning scenario palette has `name == sid` and `(flags & 1) == 0` (not hidden). |
| `10` | Duplicate object | `+0x00` `u32 source_object` (lifted), `+0x04` `[f32; 3] pos` | 16-bit world point | Local + net `0x3e` | Checks `0x306550` (refuses if settling count `G+0x2c64 > 31` or over quota/budget); releases source if held; host places duplicate with source's `forward`/`up` (`0x306260`) and copies all `0x1c` properties via `0x3071e0`. |
| `11` | Set held transform | `+0x00` `u32 object` (lifted), `+0x04` `f32 scale`, `+0x08` `forward`, `+0x14` `left`, `+0x20` `up`, `+0x2c` `pos` | 21-bit world point, opt 20b `up` + 14b `yaw` (`0x330da0`) | Local only | Validates `0x307390` and `editor.held_object == object`; writes `forward/left/up` to `snap_reference_basis` (`+0x70`) and full transform to `hold_transform` (`+0x3c..+0x70`), clamping `pos` to map bounds. Used for Edit Coordinates & Reset Rotation. |
| `12` | Set rotation snap | `+0x00` `u8 snap_index` | 3b index (`0..=5`) | Local only | Zeroes `snap_reference_basis` (`+0x70..+0x94`) and stores `snap_index` at `editor + 0xc8`. Applier does **not** reject `6` or `7`; callers must validate `<= 5`. |
| `13` | Toggle Megalo triggers | `+0x00` `u8 enabled` | 1b bool | Net `0x3e` only | Requires `is_editing`; writes `G + 0x2c69 = enabled` and marks globals `bit 47` (`0x8000_0000_0000`). Enables live Megalo rules and round timer in Forge. |
| `14` | Set rotation axes mode | `+0x00` `u8 axes_mode` | 1b (`0` global, `1` local) | Local + net `0x3e` | Requires `is_editing`; stores `axes_mode` at `editor + 0x38`. |

#### Root cause of the Request 5 event-queue corruption (resolved 2026-12-05)

Earlier notes recorded that sending Request 5 through `0x4074c0` shifted
`respawn_time` (`+0x12`) into `flags` (`+0x16`) with preceding fields zeroed.
Full disassembly of all four Request 5 sites — `0x4078c0` (`0x407a6b`),
`0x407c50` (`0x407d1a`), `0x305a90` (`0x305c81`), and net event `0x3e`
`0x574620` (`0x5748f1`) — proves the engine's encoder, decoder, and appliers
are exact mirrors **[traced]**. All four compute the property block address as
`((uintptr_t)req + 9) & ~1`, which for any even-aligned `req` is **`req + 0x08`**
(leaving a 4-byte gap at `+0x04..+0x07` after the `u32 object` at `+0x00`).
Packing the `0x1c` properties at `+0x0c` instead of `+0x08` causes the encoder
to read 4 zero bytes before the block, shifting `+0x12` by `+4` into `+0x16`
with everything before `+0x16` zero. Placing `object` at `+0x00` and
`properties` at **`+0x08`** makes Request 5 valid over both the local event
queue and net event `0x3e` for fireteam clients **[traced]** (needs live
two-PC confirmation).

### Complete `ForgeObjectProperties` (`0x1c` = 28 bytes at entry `+0x30`)

Serialized by `0x32ff40` and deserialized by `0x330230` (both inside `.mvar`
files and inside Request 5) **[traced, data]**:

| Offset | Size | Field | Wire encoding (`0x32ff40` / `0x330230`) | Runtime effect (`0x32f780` / `0x32f940`) |
|---|---:|---|---|---|
| `+0x00` | 4 | `shape_width_or_radius` (`f32`) | 11-bit quant (`0..200.0` wu) when shape is Sphere/Cylinder/Box | Boundary shape width (Box) or radius (Sphere/Cylinder) |
| `+0x04` | 4 | `shape_length` (`f32`) | 11-bit quant when shape is Box only | Boundary box length |
| `+0x08` | 4 | `shape_top` (`f32`) | 11-bit quant when shape is Cylinder or Box | Boundary `+height` |
| `+0x0c` | 4 | `shape_bottom` (`f32`) | `fabsf(val)` → 11-bit quant when shape is Cylinder or Box | Boundary `-height` |
| `+0x10` | 1 | `shape_type` (`u8`) | 2 bits: `0` None, `1` Sphere, `2` Cylinder, `3` Box | Sets `mp_data + 0x10`; highlights boundary when nonzero (`0x66b900`) |
| `+0x11` | 1 | `spawn_order` (`i8`) | 8 bits (`s8`, "Spawn Sequence" / User Data) | Copied to `mp_data + 0x1a` |
| `+0x12` | 1 | `respawn_time` (`u8`) | 8 bits (seconds, `0..255`) | Copied to `mp_data + 0x20` (`u16`) |
| `+0x13` | 1 | `object_type` (`u8`) | 5 bits (`0..=27`, `MultiplayerObjectType`) | Picks wire extras below (`1`, `12..=14`, `19`) |
| `+0x14` | 2 | `label` (`i16`) | 1-bit `is_none` (`-1`), else 8-bit label index (`0..255`) | Copied to `mp_data + 0x84`; indexes `mv` label table |
| `+0x16` | 1 | `flags` (`u8`) | 8 bits (all 8 bits decoded below) | Maps to live `mp_data + 0x12`, symmetry `+0x17`, and physics `0x2fe9f0` |
| `+0x17` | 1 | `team` (`i8`) | 4 bits stored as `team + 1` (`-1`→`0`, `0..7` red..pink, `8` neutral→`9`) | Passed to `0x66af70` |
| `+0x18` | 1 | `extra_0` (`u8`/`i8`) | Type `1`: 8b `spare_clips`. Types `12..=14`: 5b `teleporter_channel` (`0..31`). Type `19`: 8b `location_name + 1` (`-1` none). Other types: 0 bits. | Type `1`: weapon ammo `(spare_clips + 1) * mag_size` via `0x5c7e90`. Types `12..=14`: `mp_data + 0x15`. Type `19`: `mp_data + 0x1d` (`0x36bef0` string id). |
| `+0x19` | 1 | `extra_1` (`u8`) | Types `12..=14`: 5b `teleporter_passability`. Other types: 0 bits. | Types `12..=14`: `mp_data + 0x16` |
| `+0x1a` | 1 | `color` (`i8`) | 1-bit `is_none` (`-1`), else 3-bit index (`0..7`) | Placement `change_color` RGB from `0x32b980(color)` (`matg + 0xe8/+0xec`) |
| `+0x1b` | 1 | `_pad` (`u8`) | Not serialized (0) | Padding |

#### All 8 bits of `ForgeObjectProperties::flags` (`+0x16`) **[traced, data]**

| Bit | Mask | Name | Mapping in `0x32f780` / `0x32f940` / `0x2fe9f0` |
|---:|---|---|---|
| 0 | `0x01` | `unique_spawn` | `placement_mp + 0x2b` bit 0 (`0x01`), live `mp_data + 0x12` bit 7 (`0x0080`) |
| 1 | `0x02` | `not_initially_placed` | `placement_mp + 0x2b` bit 1 (`0x02`), live `mp_data + 0x12` bit 8 (`0x0100`). Inverted in UI as **Place at Start**. |
| 2 | `0x04` | `symmetry_symmetric` | Combined with bit 3 into `symmetry` (`mp_data + 0x17`): `0x0c` or `0x00` → `0` (**Both**), `0x04` → `1` (**Symmetric** only), `0x08` → `2` (**Asymmetric** only). Default new entries set `0x0c`. |
| 3 | `0x08` | `symmetry_asymmetric` | See bit 2 above. |
| 4 | `0x10` | `is_shortcut_object` | `placement_mp + 0x2b` bit 3 (`0x08`), live `mp_data + 0x12` bit 9 (`0x0200`) |
| 5 | `0x20` | `hide_unless_megalo_required` | `placement_mp + 0x2b` bit 2 (`0x04`), live `mp_data + 0x12` bit 10 (`0x0400`). UI label: **Game-Specific**. |
| 6 | `0x40` | `physics_fixed` | `0x2fe9f0`: held → state `1`, released → state `3` (fixed Havok body motion type `5`). |
| 7 | `0x80` | `physics_phased` | `0x2fe9f0`: overrides bit 6; held → state `2` (phased), released → state `3`. Release (`0x306d80`) ORs `0x40`, so `0x80 → 0xc0`. |

#### 11-bit shape dimension quantization (`0x686840` / `0x686520`) **[traced]**

- Valid range: `0.0..=200.0` world units (clamped on encode; `shape_bottom` uses `fabsf`).
- Encode (`0x686840`): `0.0 → 0`, `200.0 → 2047 (0x7ff)`, else `clamp(1 - (val * -10.23) as i32, 1, 2046)` (note `2046 / 200.0 = 10.23`).
- Decode (`0x686520`): `0 → 0.0`, `2047 → 200.0`, else `((raw - 1) as f32 + 0.5) * 0.09775171` (`200.0 / 2046.0`).

### Sandbox variant tail (`+0xf860..+0xf890`, `0x398070` / `0x398450` / `0x398550`)

A sandbox game variant extends the `0xf860`-byte Megalo variant by `0x30` bytes
to `0xf890` total bytes **[traced]**:

| Offset (inside variant) | Wire bits | Field | Default (`0x398070`) & range (`0x398100`) |
|---|---:|---|---|
| `+0xf860` | 2 | `flags` | `0x01` (`bit 0` = `open_channel_voice`, `bit 1` = `requires_all_objects`, bypassing Megalo filters in slots 42/43) |
| `+0xf861` | 2 | `edit_mode` | `0` (`0` = All players, `1` = Only Leader; checked by toggle input gate in slot 30) |
| `+0xf862` | 6 | `respawn_time` (`u16`) | `5` seconds (`0..=60`) |
| `+0xf864..+0xf890` | sub-codecs | `editor_traits` (`0x2c` B) | 5 trait blocks overlaid onto editing players in slot 32 (`0x303f10`), validated by `0x398100`: vitality (`0x21cb20`, `+0x00..+0x0c`: 4b damage resistance `0..=12`, 3b health mult `0..=6`, 4b health regen `0..=14`, 3b shield mult `0..=6`, 4b shield regen `0..=14`, 4b overshield regen `0..=14`, 2b headshot immunity, 3b vampirism, 2b assassination immunity, 2b cannot die), weapons (`0x21d0a0`, `+0x0c..+0x18`: 4b damage mult, 4b melee mult, 2b grenade regen, 2b weapon pickup, 4b grenade count, 2b infinite ammo, 2b ability usage, 2b abilities drop, 2b infinite ability, 8b primary/secondary/ability signed `-3` unchanged), movement (`0x21d450`, `+0x18..+0x20`: 5b movement speed `0..=17`, 4b gravity `0..=13`, 4b vehicle usage `0..=8`, 2b double jump, 1b+9b optional jump height `-1`..`400`), appearance (`0x21d7f0`, `+0x20..+0x28`: 3b active camo, 2b waypoint, 2b gamertag, 3b aura `0..=4`, 4b forced color, 3 pad bytes), sensors (`0x21da20`, `+0x28..+0x2c`: 3b radar state `0..=4`, 3b radar range `0..=7`, 2b directional damage indicator `0..=2`). |

### Physics, 3-axis rotation, snapping and settling

1. **Per-tick hold & cursor (`0x301510`, `0x2feff0`, `0x2ff820`)** **[traced]**:
   - Cursor raycast (`0x3012c0` → `0x2c5960`) casts along aim up to `max(grab_distance, 5.0)` wu.
   - While holding an object, `grab_distance` is adjusted by `-0.3 * player[+0x330]` and clamped to `[min_d, min(min_d * 5.0, 22.0)]` where `min_d = max(2.0, bounding_radius + 0.4)` (`2.0` when `grab_offset != 0`).
   - Analog 3-axis rotation (`0x2feff0`) reads `(yaw, pitch, roll)` from `player + 0x338`, `+0x33c`, `-(+0x334)` when `player + 0x32c != 0`, applies a quadratic response (`v * |v| * 5.0` rad/s) around either Global world axes (`editor+0x38 == 0`) or Local object axes (`editor+0x38 == 1`) aligned to the camera view, and composes into `editor + 0x3c..+0x70`.
   - Monitor crouch/precision bit (`unit+0x1c8 & 1`) slows held-object translation from `4.0` to `0.4` wu/s (scaled by zoom factor).
   - If `rotation_snap_index != 0` (`editor + 0xc8`, indexing `0x85dad0 = [0, 90, 45, 30, 15, 5]°`), `0x2ff820` snaps the relative orientation around `snap_reference_basis` (`editor + 0x70`) using `0x307400` (extracts Euler angles via `asin`/`atan2`, rounds all 3 axes to nearest `step_radians`, rebuilds orthonormal basis via `0x256d30`):
     - Global (`+0x38 == 0`): `snap(current * inv(ref)) * ref`
     - Local (`+0x38 == 1`): `ref * snap(inv(ref) * current)`
   - Every 5 ticks when the object is clear of kill/forbidden volumes (`0x307630 == 0`), `0x2ff820` snapshots the Havok body transform to `editor + 0x94..+0xc8`. If the object enters a forbidden zone while held, motion is clamped back toward the last safe position; releasing while forbidden deletes it (`0x306d80` → `0x306730`).
2. **Post-release settling list (`0x306d80`, `0x304b90`, `0x304eb0`)** **[traced]**:
   - Releasing a Normal-physics object adds it to `G + 0x2a64` (`G + 0x2c64 < 32`) and sets runtime `mp_data + 0x12 |= 0x2000`, keeping it in physics state `1` (`0x2fec80`) while `0x304b90` continuously records its pose (`0x305250`) until it sleeps (`+0xdc & 0x400`) or leaves valid BSP clusters. While `G + 0x2c64 > 31`, `0x306550` refuses duplication.

### Multiplayer replication architecture

| Channel / Entity | Direction | Layout & dirty bits |
|---|---|---|
| Net event `0x3e` (`0x5745f0` / `0x574600` / `0x574620`) | Client → Host | Same `0x40`-byte editor request bitstream (`0x4078c0`/`0x407c50`) for all types except `11` and `12`. **[traced]** |
| Player control stream (`player + 0x32c..+0x33c`) | Client → Host | `c_replication_control_view` (`dll+0x565d90`) conditionally encodes Sandbox-only 21-bit world position (`dll+0x50e990(..., 0x15, ...)`) + `dll+0x3310e0` (20-bit unit vector + 14-bit roll). On the host, `player + 0x32c..+0x33c` (`active`, `push_pull`, `pitch`, `yaw`, `roll`) is cleared in `player_update` (`dll+0x186856` inside `0x185b80`) and consumed in `player_update_forge` (`dll+0x301510` -> `0x2feff0` -> `0x1a4940`). **[traced]** |
| 31 Map-Variant Entities (`mv + 0xd940[0..31]`, `0x4d1b70` / `0x579350`) | Host → Clients | Each entity replicates **21 (`0x15`) entries** (`group = idx / 21`, `slot = idx % 21`), using 3 bits per slot (`63` bits of the `u64` update mask): **`bit 0` (`mask 1`)** = entry identity (`flat_index`, `variant`) + `0x1c` properties; **`bit 1` (`mask 2`)** = transform (`pos`, `forward`, `up`, `parent`, flag bit 1); **`bit 2` (`mask 4`)** = quota (`min`, `max`, `placed`). **[traced]** |
| Sandbox Globals Entity (`0x303770` / `0x303920` / `0x303bd0`, `0x2b4` B) | Host → Clients | Extends Megalo's `0x228`-byte entity (`SandboxEngineGlobalsDelta`, `dll+0x56ec10`): **`bit 44` (`0x1000_0000_0000`)** = `is_editor` 16-bit player mask (`u32` at `+0x22c`, bits `0..15`); **`bit 45` (`0x2000_0000_0000`)** = **16 × 8-byte** `(object_datum, sim_entity_handle)` held-object refs (`+0x230..+0x2b0`); **`bit 46` (`0x4000_0000_0000`)** = `budget_spent` (`+0x228`); **`bit 47` (`0x8000_0000_0000`)** = `megalo_triggers_enabled` (`+0x2b0`). All core Forge/Sandbox tables (`players` `16 × 0x4b0` B, `sandbox` `0x2b4` B, 651 entries `0x32eee0`) already allocate 16 slots **[traced]**. |

## What a writer, hook or UI must get right

1. **Request 5 alignment**: always place `object_datum` at `req + 0x00`, leave `req + 0x04..+0x07` zero, and write the `0x1c`-byte `ForgeObjectProperties` at **`req + 0x08`** on an even-aligned buffer **[traced]**.
2. **Request 12 bounds**: always validate `snap_index <= 5` before sending; the applier does not clamp `6` or `7` and would read past `0x85dad0` **[traced]**.
3. **Marker grab guard**: `0x306890` dereferences `object + 0xcc` → physics table `*0x10ccc90` → `+0x30` → `+0x40` → `+0x170` without a null check. Never send Request `0` (which calls grab), `3`, or `10` for objects lacking a Havok rigid body (e.g. CE scenery markers); place and carry them via `0x32eff0` + `0x32f450` + `0x32e3b0` + `0x4d1b70(entry, 7)` **[traced, live]**.
4. **Dirty mask meanings**: use `mask = 1` after property edits, `mask = 2` after transform edits, `mask = 4` after quota edits, and `mask = 7` on creation or deletion **[traced]**.
5. **`.mvar` encoding version**: CU4 initializes live variants at version `32` with a zero map GUID, which `0x32d810` rejects on decode; save as version `31` (or write a non-zero GUID) **[traced, live]**.
6. **Parent-relative entries**: deleting a parent entry (`0x32e580`) recursively deletes all children whose `parent_entry_index` (`entry + 0x2c`) points to it; `0x32f6a0` only auto-spawns root entries (`parent == -1`) **[traced]**.

### MJOLNIR Forge capability coverage matrix (as of 2026-12-05)

| Engine capability | Native path | MJOLNIRForge status | Remaining verification |
|---|---|---|---|
| Monitor toggle, grab, release, push/pull, delete, duplicate, multi-variant palette place (`0..31`) | Requests `0, 1, 2, 3, 4, 10` | **Wired** (hotkeys + HUD + `mjolnir_forge.dll` v2) | Two-PC fireteam verification |
| Drop frozen as Fixed | Request `4` (`freeze_fixed = 1`) | **Wired** (`=` key + Inspector `COORDS` tab) | Live verification in game |
| All 9 Teams + None, all Map Labels, Respawn (`0..255` s), Spawn Order (`-128..127`), Physics (`Normal/Fixed/Phased`), Primary Change Color (`Default, 0..7`) | Request `5` (`req + 0x08`) | **Wired** (hotkeys + Inspector `PROPERTIES` tab + `lua_channel.h`) | Two-PC fireteam wire test for Request `5` over net event `0x3e` |
| Symmetry (`Both/Symmetric/Asymmetric`), Place at Start, Game-Specific, Unique Spawn, Shortcut | Request `5` (`flags` bits `0..5`) | **Wired** (Inspector `PROPERTIES` tab) | Live verification in game |
| Weapon Spare Clips, Teleporter Channel (`0..31`) & all 5 Passability flags (bit 0 inverted), Named Location (`-1..254`) | Request `5` (`+0x18`, `+0x19`) | **Wired** (type-sensitive rows in `PROPERTIES` tab) | Live verification in game |
| Boundary Shape volumes (Sphere / Cylinder / Box: width, length, top, bottom `0..200` wu) + Unreal wireframe/holographic preview | Request `5` (`+0x00..+0x10`) + pooled UE actor (`shapes.lua`) | **Wired** (Inspector `SHAPE` tab + pooled Unreal shape visualizer) | Live visual check in game |
| Exact Coordinates (X/Y/Z), 3-Axis Pitch/Yaw/Roll, Snap-to-Step / Zero-Axis, Reset Orientation, Global vs Local Rotation Axes, Rotation Snap (`0..5`), Release Grid | Requests `11`, `12`, `14` + `apply_target_transform` + `finish_grid_drop` | **Wired** (`-`, `F4`, `F10`, Inspector `COORDS` tab) | Live verification in game |
| Run-Time Minimum & Maximum Quotas & Map Budget | Request `6` (`0x305cc8`) | **Wired** (Inspector `QUOTAS` tab + budget/clamp validation) | Live verification in game |
| Bulk Delete All of Type (optional match label), Delete All in Category, Start New Round | Requests `8`, `9`, `7` | **Wired** (Inspector `TOOLS` tab with 2-press confirmation) | Live verification in game |
| Live Megalo Scripts (Test Mode) & Live Sandbox Variant options (Edit Mode, Monitor Respawn, Open Voice, Require All Objects, Monitor Invulnerability / Speed / Radar) | Request `13` (`G+0x2c69`), sandbox variant tail (`0x2c33ab0` + `[TLS+0x60]+0x15f4`) | **Wired** (Inspector `TOOLS` tab; host-gated variant edits) | Live verification in game |
| Native Xbox Controller Support (`Hybrid` + `Reach Classic`), `LT + RS` 3-Axis Analog Rotate with camera lock, Create Object Browser (`F1`/`Y`/`B`), Visual Inspector (`M`/`X`), Live 3-Axis Telemetry Pill & Wwise UI audio | Dynamic XInput (`forge_gamepad.h`), safe `ReadInput` vtable capture (2.5 s deadman), Request `11` continuous analog rotation, `lua_channel.h` UI ring (`poll_ui_events`, `set_ui_capture`, `set_pad_preset`, `notify_kbm`), atomic `select_palette(idx, place_now)` | **Wired & verified live on PC3** (`mjolnir_forge.dll` + `ui_theme.lua`, `browser.lua`, revamped `menu.lua`, adaptive `hud.lua`) | Physical Xbox pad end-to-end feel check |

## Our implementation and how to run it

- **Clean-room Rust simulation model (`crates/blam-sim`)**: encodes the CU4
  build pin (`blam_sim::build_pin`), verified CU4 Forge RVAs and anchors
  (`blam_sim::sandbox::rvas`), exact `#[repr(C)]` layout structs with size and
  offset assertions (`ForgeObjectProperties`, `EditorRequestRaw`,
  `PlayerEditorState`, `MapVariantEntry`, `QuotaEntry`, `SandboxVariantTail`,
  `EditorTraits`), and pure-Rust implementations of the traced algorithms:
  - Full `0..14` editor request bitstream encoder/decoder and local event-queue
    framing (`blam_sim::sandbox::request`)
  - Complete `0x1c` Forge properties codec, 11-bit shape quantization, all 8
    flag bits, all 28 object types, and 5 teleporter passability flags
    (`blam_sim::sandbox::properties`), cross-checked against real MCC Halo Reach
    `.mvar` files (`crates/blam-sim/tests/mvar_properties_crosscheck.rs`)
  - Complete 44-byte `EditorTraits` (`0x21cb20..0x21da20`) bitstream codec and
    validator (`0x398100`) (`blam_sim::sandbox::traits`)
  - 20-bit cube-map unit-vector + 14-bit yaw orientation codec (`0x330da0` /
    `0x3f57d0` / `0x2aaea0` / `0x2ab000`) and 3-axis Euler angle snapper
    (`0x307400` / `0x256d30`, global and local composition modes)
    (`blam_sim::sandbox::orientation`)
  - Physics state resolver and release transitions (`0x2fe9f0`, `0x2feb20`,
    `0x306d80`), palette/quota/budget engine (`0x3049e0`, `0x305cc8`,
    `0x32e300`, `0x32e3b0`), and replication dirty-mask math (`0x4d1b70`)
    (`blam_sim::sandbox::physics`, `blam_sim::sandbox::quota`,
    `blam_sim::sandbox::replication`).
- **Run tests**:
  ```powershell
  cargo test -p blam-sim
  .\native\forge\build.ps1
  .\native\forge\test-pack-bindings.ps1
  ```
- **In-game native hook & UI**: `native/forge/mjolnir_forge.c` (+ portable headers
  `forge_properties.h`, `forge_requests.h`, `forge_actions.h`, `forge_gamepad.h`) and
  `mods/MJOLNIRForge/Scripts/{main,hud,ui_theme,browser,menu,shapes}.lua` (see [forge.md](forge.md)).
- **`.mvar` file codec**: `crates/blam-megalo` (277/277 MCC Reach files
  round-trip bit-for-bit; see [re/map_variant_format.md](re/map_variant_format.md)).

## Open questions

| Question | Why it matters | How to settle it |
|---|---|---|
| Does Request `5` with `properties` at `+0x08` succeed over net event `0x3e` from a fireteam client to host? | Confirms multi-player property editing works end-to-end over the wire now that `mjolnir_forge.c` packs `req + 0x08`. | Test on two PCs in a fireteam Forge session, checking the host's map-variant entry and client replication callback `0x579350`. |
| Does `0x301510`'s client→host `player + 0x32c..+0x33c` rotation/push-pull stream replicate cleanly under HCE's UE5 input bridge? **[settled]** | `c_replication_control_view` (`dll+0x565d90`) encodes Sandbox-only 21-bit world position (`0x50e990(..., 0x15, ...)`) + `0x3310e0` (20-bit unit vector + 14-bit roll); host `player_update` (`0x186856`) clears `player+0x32c..+0x33c` (`active`, `push_pull`, `pitch`, `yaw`, `roll`) and `player_update_forge` (`0x301510` -> `0x2feff0` -> `0x1a4940`) applies it **[traced]**. | Verify live fireteam client rotation over real UE5 input alongside Request `11` **[inferred]**. |
| How does Unreal render `monitor_editor` to *other* players, and can `editor_gizmo` / `cursor_impact` be bound natively in addition to `shapes.lua`? | Adds visual feedback for other Monitors and 3-axis rotation gizmos alongside the pooled boundary visualizer **[inferred]**. | Check Unreal's `BlamSynchronization` actor factory for `monitor_editor` and `editor_gizmo` bindings **[inferred]**. |

## History

- 2026-12-12: Traced `c_replication_control_view` (`0x565d90`) Sandbox-only 21-bit world position (`0x50e990`) + 20b/14b orientation (`0x3310e0`), `player+0x32c..+0x33c` clear (`0x186856`) & consume (`0x301510`), and 16-slot Forge table safety (`SandboxEngineGlobalsDelta` `0x56ec10` flag `45`) **[traced]**.
- 2026-10-24: Sandbox engine `1` verified live in CU4 (`docs/re/forge_engine.md`); `monitor_editor` skeleton fix, basic editor requests, palettes, and `.mvar` codec (`docs/re/map_variant_format.md`).
- 2026-11-01 – 2026-11-02: Layouts (save/load/revert), host-side property edits, marker carry/recreate workaround, native physics modes (`F3`), position grid (`F4`), and rotation snap (`F10`) shipped in MJOLNIRForge.
- 2026-12-05 (UI/UX + Controller Revamp): Added portable C11 XInput gamepad state machine (`forge_gamepad.h`) with **Hybrid (Zero-Conflict)** and **Reach Classic** presets, smooth `LT + Right Stick` 3-axis analog rotation + `LB`/`RB` roll, safe `ReadInput` capture hook (2.5 s deadman) for camera lock and menu navigation, atomic `select_palette(idx, place_now)`, and 4 controller `lua_channel.h` exports (`set_ui_capture`, `poll_ui_events`, `set_pad_preset`, `notify_kbm`). Built `ui_theme.lua` (Halo VISR rounded-glass UMG theme, color swatches, adaptive Xbox/KB+M glyphs, native Halo Wwise UI audio), `browser.lua` (Halo Reach-style Create Object Browser with category pills, quotas, and map budget bar), revamped visual per-row `menu.lua` Inspector + Live 3-Axis Pose Telemetry Pill, and adaptive controller glyphs in `hud.lua`.
