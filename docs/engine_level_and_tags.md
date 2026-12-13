# Level loading, tag runtime, and checkpoints

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` initializes its tag and string-id tables,
compresses 64-bit tag pointers into 32-bit offsets across a 16-segment
pre-biased arena, reads packaged tags from Unreal Engine 5's IoStore via
`ITagIoHandler` (with Win32 loose-file fallback), drives the 13-state launch
machine, loads scenarios, BSPs, and zone sets, handles `tag_reload_force`,
`tag_is_active`, and `tag_load_force`, and persists checkpoints/gamestate
through UE5. It consolidates and settles open questions from
[tag_table_and_string_ids.md](tag_table_and_string_ids.md),
[new_scenario_loading.md](new_scenario_loading.md), and
[halosimulation_tag_release.md](halosimulation_tag_release.md).

| | |
|---|---|
| Subsystem | Tag instance table (`0x182d1e8`), 16-segment pre-biased pointer arena (`0x2c2ccc0`), 137 tag groups (`0x9aa460`), 15 string-id namespaces (`0x81fca0`), `ITagIoHandler` bridge (`Host[37] +0x128`), 13-state launch machine (`0x13574e0`), `main_game_load_map` (`0x20d5d0`), `scenario_load` (`0x19bbd0`), zone sets (`0x1b0060`), and gamestate checkpoints (`0x19d730`/`0x19df80`) |
| Tag data | `globals\globals.globals` (`matg`), `scenario` (`scnr`), `scenario_structure_bsp` (`sbsp`), `scenario_zone_sets_pvs` (`spvs`), `scenario_zone_sets_audibility` (`saud`), `skeleton_model` (`skel`), and all 137 compiled tag groups (`0..=136`) |
| Simulation code | `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/runtime/` (`rvas.rs`, `tags.rs`, `level.rs`), `crates/blam-live/src/tagtable.rs`, `crates/blam-live/src/stringid.rs`, `crates/blam-pack/src/scenario.rs` |
| Tools | `cargo test -p blam-sim`, `mjolnir live tags`, `mjolnir live string-ids` |
| Status | Full CU4 static trace of tag table, 32-bit pre-biased segment pointer compression, all 137 tag groups, all 15 string-id namespaces, `ITagIoHandler` 13-slot IoStore vtable + loose-file fallback, `tag_is_active`/`tag_reload_force`/`tag_load_force`, 13-state launch machine, `main_game_load_map`, `scenario_load`, zone-set switching, and checkpoint storage; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Unlike classic Xbox Halo cache builds (`.map`), `HaloSimulation_tag_release.dll`
is a **tag build**: it loads individual Blam tag files on demand, resolving
every tag reference by path and fourCC through UE5's 13-slot `ITagIoHandler`
IoStore bridge (`Host[37] +0x128`) — or falling back seamlessly to Win32 loose
files under `<root>\tags\` whenever no UE5 handler is attached **[traced]**.
To preserve Halo Reach's 32-bit on-disk tag block descriptors (`s_tag_block`
with a 32-bit `address`) on x86-64 without rewriting tag schemas, the runtime
encodes every 64-bit tag pointer into a 32-bit word (`seg << 28 | word_offset`)
spanning up to **16 × 1 GiB aligned segments** (`0x2c2ccc0`), storing each
segment base pre-biased by `-(seg << 30)` so all 7,552 dereference sites in the
DLL resolve pointers in three instructions with zero bitmask **[traced]**.
Level transitions are driven by a **13-state launch machine** (`0x13574e0`,
callback table `0x839828`) triggered by UE5 shell command `0/0xb` (`0xf650`),
which validates game options (`0x206d70`), enters `main_game_load_map`
(`0x20d5d0`) and `scenario_load` (`0x19bbd0`), loads `globals\globals` and
required BSPs/zone sets, skips editor postprocess hooks when `run_mode == 2`,
and persists checkpoints through `Host[27]` (`+0xd8`) **[traced]**.

## The tag data

### All 137 registered tag groups (`dll+0x9aa460`, indices `0..=136`)

`Primary[2]` (`dll+0x7360`) iterates the static pointer array at `dll+0x9aa460`
(`0x88 + 1 = 137` valid entries; bytes at index `137+` are adjacent non-group
strings) **[traced]**. Notable properties:

- **3-level inheritance**: each `tag instance` entry stores its concrete group
  (`+0x04`), parent (`+0x08`), and grandparent (`+0x0c`), e.g.
  `bipd → unit → obje`, `weap → item → obje`, `mach → devi → obje`,
  `rmsh → rm  ` **[traced]**.
- **HCE-specific addition at index 136**: `skel` (`skeleton_model`, definition
  at `0xa13b20`), added after Reach's `spvs` (`134`) and `saud` (`135`)
  **[traced]**.
- **16 scenario split-resource groups (`78..=93`)**: `*cen`, `*ipd`, `*ehi`,
  `*qip`, `*eap`, `*sce`, `*fsc`, `dgr*`, `cin*`, `trg*`, `clu*`, `*rea`,
  `prf*`, `hsc*`, `ai**`, `/**/` **[traced]**.
- **Complete catalog**: all 137 groups (index, fourCC, parent fourCC, group
  name, definition RVA, flags) are encoded verbatim in
  `crates/blam-sim/src/runtime/tags.rs` (`TAG_GROUPS`).

### All 15 string-id namespaces (`dll+0x81fca0`)

Registered during `Primary[2]` via `dll+0x3bac0` **[traced]**:

| Set | Name | Set | Name | Set | Name |
|---:|---|---:|---|---:|---|
| 0 | `global` | 5 | `cui_animation` | 10 | `game_start` |
| 1 | `gui` | 6 | `cui_shader` | 11 | `saved_game` |
| 2 | `gui_alert` | 7 | `properties` | 12 | `ai_stimulus` |
| 3 | `gui_dialog` | 8 | `components` | 13 | `incident` |
| 4 | `cui` | 9 | `game_engine` | 14 | `input` |

Builtin string IDs live at `dll+0x82f0a0` (2,678 entries); runtime-loaded tags
append sequential IDs into the registry rooted at `dll+0x1357490..0x13574c0`
(64,293 names measured live in A30) **[traced, live]**.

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
| `dll+0x007360` | `Primary[2]` tag subsystem init: allocates `tag instance` datum array (`0x182d1e8`, stride `0x30`, max `32,767`), `tag names`, `constant pool`, string-id tables (`0x1357490..0x13574c0`), and initializes the 16-segment table. | traced |
| `dll+0x2c2ccc0` | `g_tag_segments[16]`: 16 pre-biased `u64` segment bases (`0x2c2ccc0..0x2c2cd40`), referenced by 7,552 sites across 2,022 functions. | traced |
| `dll+0x0437c0` / `0x0439e0` | Segment table writers: initializes upward static segments (`0x97c9f1`), reserves segment `15` (`0x2c2cd38`) for the DLL's own `.data` 1 GiB window, and dynamically registers downward heap 1 GiB windows from segment `14` (`0x97c9f0`, lock `0x182cc48`, count `0x2c2cc8c`). | traced |
| `dll+0x2014f0` | `tag_try_get_definition(group_fourcc, handle)`: checks salt (`+0x00`), rejects invalid flags `0x98` (`+0x02`), matches 3-level group hierarchy (`+0x04/+0x08/+0x0c` or `-1` wildcard), resolves `g_tag_segments[enc >> 28] + enc * 4`. | traced |
| `dll+0x203000` / `0x202f50` | `tag_load` / `tag_lookup_by_path`: hashes normalized path, walks same-path collision chains via entry `+0x24`, opens tag via `0x40ebd0..0x410bc0`, allocates blocks, resolves nested references, and runs postprocess. | traced |
| `dll+0x2034a0` | `tag_postprocess_hierarchy`: skips editor/tool postprocess (`vtable[0/1]`) when `g_run_mode == 2 && UE5 host attached`, and executes runtime postprocess (`vtable[2/3]`). | traced |
| `dll+0x200cb0` | `tags_dispose`: iterates `tag instance` allocation bitset (`[0x182d1e8]+0x58`), frees each tag via `0x202850`, and resets the table header. | traced |
| `dll+0x40ebd0..0x410bc0` | Tag I/O bridge: checks `Host[37]` (`+0x128`, `ITagIoHandler`); when present converts Blam path to UE package path via `ITagIoHandler[11]` (`+0x58`) and streams from IoStore, otherwise falls back to Win32 loose files (`0x74df40..0x750490`). | traced |
| `exe+0x0c163720` | UE5 `ITagIoHandler` (IoStore) vtable (13 slots `0..=12`, ctor `exe+0x7ba54c0`); loose-file variant at `exe+0x0c162248` (14 slots, ctor `exe+0x7ba5580`). | traced |
| `dll+0x1f1210` | `tag_is_active` console evaluator: tests bit `tag_handle` in the 4 KiB bitset at `0xb6cb68` (`tag_active_set` object at `0xb6cb50`, vtable `0x85f4c0`), also checked by `object_new` (`0x5a0fc0`, gated on `0x2c3de40`) and placement activation (`0x5f1140`). | traced |
| `dll+0x1efe80` | `tag_reload_force`: resolves loaded tag chain by path + group, re-reads tag via `0x320de0` in place (preserving handle), reloads scenario if group flag bit 2 is set, sets reload dirty byte `0xbd6298 = 1`. | traced, live |
| `dll+0x1b1bb0` | Shared evaluator for `tag_load_force` and `tag_unload_force`: compiled-out no-op returning `0`. | traced, live |
| `dll+0x13574e0` / `0x839828` | `g_launch_state` (`0..=12`) and its 13-entry × 24-byte callback table `{exit_fn, update_fn, enter_fn}`; helper `0x205390` runs `exit_fn` and resets state. | traced |
| `dll+0x00f650` | Shell command `0/0xb` (`LoadMap`): parses UE5's `0x170`-byte load payload, constructs default variant (`0x21c4f0`), writes pending options (`0x216300`), kicks launch state machine (`0x205440`). | traced, live |
| `dll+0x206d70` | `main_game_start` (7.2 KB): verifies options (`0x208cb0`), applies game/map variants, and notifies UE5 via `Host[10]` (`+0x50`). | traced |
| `dll+0x20d5d0` | `main_game_load_map` (3.6 KB): notifies UE5 (`Host[7]`, `Host[14]`, `Host[29]`, `Host[35]`, `Host[36]`), clears prior world, calls `scenario_load` (`0x19bbd0`), initializes subsystems; logs `"main_game_load_map failed for '%s'"` on failure. | traced |
| `dll+0x19bbd0` | `scenario_load` (3.6 KB): loads `globals\globals` (fallback `globals\globals_empty`), loads target `scnr`, loads BSPs (`"loading all bsps"`), initializes zone sets and placement palettes. | traced |
| `dll+0x20d1b0` | Map unload / cleanup: tears down active game state and notifies UE5 via `Host[12]` (`+0x60`) and `Host[15]` (`+0x78`). | traced |
| `dll+0x1e2b00` / `0x1b0060` | `switch_zone_set`: validates scenario (`0x10c3558`) and zone-set index (`0 <= idx < [scnr+0xd0]`), rejects already-active zone sets (`0x198d30`), queues pending switch at `0x1357071 = 1`, `0x1357084 = idx`, and signals `0x474450`. | traced |
| `dll+0x2ad2d0` | Game-engine zone-set reset handler: deletes/rebuilds map-variant objects on zone-set switch (patched at `0x2ad2e2` for converted MP maps). | traced, live |
| `dll+0x19d730` / `0x19df80` | Gamestate / checkpoint save and load: streams gamestate blobs through `Host[27]` (`+0xd8`, `exe+0xc150650`) and notifies `Host[28]` (`+0xe0`). | traced |
| `dll+0x324400` | `mapinfo` / campaign level scanner: enumerates `campaign` / `mapinfo` metadata through `Host[24]` (`+0xc0`). | traced |

### Pre-biased 16-segment 32-bit pointer compression (`0x2c2ccc0`)

Every tag block descriptor (`s_tag_block.address`), tag data block
(`s_tag_data.address`), and resident tag reference path pointer is stored as a
32-bit unsigned integer `enc` **[traced]**:

```text
bits [31:28] = segment index  seg   (0..=15, up to 16 distinct 1 GiB arenas)
bits [27: 0] = word offset    off   (4-byte aligned offset, covering 0..1 GiB)
```

When registering a 1 GiB aligned base `aligned_base = ptr & ~0x3FFF_FFFF` into
slot `seg`, the allocator (`dll+0x437c0` / `dll+0x43a3a`) pre-subtracts
`seg << 30`:

```text
g_tag_segments[seg] = aligned_base - (seg << 30)
```

Dereferencing any encoded 32-bit address `enc` anywhere in the engine then
requires **no bitmask** **[traced]**:

```text
decode(enc):
    seg = enc >> 28
    return g_tag_segments[seg] + (uint64_t(enc) * 4)
    // algebraically: (aligned_base - (seg << 30)) + ((seg << 30) + ((enc & 0x0FFF_FFFF) * 4))
    //              = aligned_base + ((enc & 0x0FFF_FFFF) * 4)
```

Segment slot assignment (**[traced]**):

- **Static arenas (`0..`)**: allocated upward from slot `0` (counter
  `dll+0x97c9f1`).
- **Segment `15` (`dll+0x2c2cd38`)**: permanently reserved at boot (`0x437df`)
  for the DLL's own `.data` 1 GiB window (`(0xaa0958 & ~0x3fff_ffff) - 0x3c0000000`)
  so static tag definition descriptors inside the DLL image are directly
  addressable by 32-bit encoded offsets.
- **Dynamic heap arenas (`14` downward)**: whenever a heap allocation lands in
  a new 1 GiB virtual address window, `0x439e0` scans existing dynamic slots
  for reuse; if absent, it decrements `dll+0x97c9f0` under lock `dll+0x182cc48`,
  stores the pre-biased base in `g_tag_segments[slot]`, and increments the
  active segment count at `dll+0x2c2cc8c`.

### `tag_try_get_definition` (`0x2014f0`) and `tag instance` (`0x182d1e8`)

Each `0x30`-byte entry in `[0x182d1e8] + 0x50` holds **[traced, live]**:

| Offset | Type | Field |
|---:|---|---|
| `+0x00` | `u16` | `salt` (upper 16 bits of handle `salt << 16 \| index`) |
| `+0x02` | `u8` | `flags` — bits `0x98` (`0x80 \| 0x10 \| 0x08`) mark invalid/unloaded/failed entries rejected by `0x2014f0`; bit `0x04` marks hidden/reloading entries skipped by `tag_reload_force` |
| `+0x04` | `u32` | `group_tag` (big-endian fourCC) |
| `+0x08` | `u32` | `parent_group_tag` (or `0xFFFFFFFF`) |
| `+0x0c` | `u32` | `grandparent_group_tag` (or `0xFFFFFFFF`) |
| `+0x10` | `const char*` | NUL-terminated tag path (backslashes, no extension) |
| `+0x18` | `u32` | root block element count (`1`) |
| `+0x1c` | `u32` | root block encoded data offset (`g_tag_segments` compressed pointer) |
| `+0x20` | `u32` | root block encoded definition offset |
| `+0x24` | `i32` | `next_collision_handle` (`-1` end of same-path hash chain, walked by `0x203000` and `0x1efe80`) |

### UE5 `ITagIoHandler` IoStore bridge (`Host[37] +0x128`)

Every tag open (`0x40ebd0`), directory scan (`0x40f780` / `0x40f820`), write
check (`0x40fb20`), existence check (`0x40fb80`), timestamp check (`0x40fc50`),
and streaming open (`0x410bc0`) branches on `Host[37]` (`exe+0x0c163720`, 13
slots `0..=12`, ctor `exe+0x7ba54c0`) **[traced]**:

| Slot | Offset | EXE RVA (IoStore) | Role | Label |
|---:|---:|---:|---|---|
| 0 | `+0x00` | `0x35380b0` | Returns `false` (unused / write-open disabled in IoStore). | traced |
| 1 | `+0x08` | `0x7b9f370` | `OpenTag(ue_path, mode, out_handle)`: opens packaged tag asset from UE5 IoStore. | traced |
| 2 | `+0x10` | `0x7b9fa70` | `CloseTag(handle)`: releases IoStore buffer and handle. | traced |
| 3 | `+0x18` | `0x7b9fb40` | `ReadTag(handle, dst, len)`: copies bytes from IoStore buffer and advances cursor. | traced |
| 4 | `+0x20` | `0x35380b0` | `WriteTag` — returns `false` (read-only IoStore). | traced |
| 5 | `+0x28` | `0x7b9fc70` | `SeekTag(handle, offset)`: bounds-checks against `[handle->buf + 0x60]` and sets `[handle + 8] = offset`. | traced |
| 6 | `+0x30` | `0x7b9fc90` | `GetTagSize(handle)`: returns `[handle->buf + 0x60]`. | traced |
| 7 | `+0x38` | `0x35380b0` | Returns `false`. | traced |
| 8 | `+0x40` | `0x3534530` | Returns `true` (is-read-only / supports-read-all probe). | traced |
| 9 | `+0x48` | `0x7b9fca0` | `ReadAllTag(handle, ...)`: bulk-reads tag payload. | traced |
| 10 | `+0x50` | `0x35380b0` | Returns `false`. | traced |
| 11 | `+0x58` | `0x7b9e720` | `ConvertBlamPathToUePath(blam_rel_path, out_buf, buf_len, flag)`: maps `a\b\c.<group>` to `/Game/Tags/a/b/c-<group>`. | traced |
| 12 | `+0x60` | `0x35380b0` | Returns `false`. | traced |

When `Host[37]` is null (standalone/tool mode), `0x40f3c0` prepends
`<shell_root>\tags` and every I/O function falls back to Blam's native Win32
file layer (`0x74df40..0x750490`). Note also that under UE5 (`Host[37] != null`),
directory enumeration (`0x40f780`), write-protection checks (`0x40fb20`), and
timestamp checks (`0x40fc50`) short-circuit to `false`, while existence check
`0x40fb80` calls `ITagIoHandler[11]` (`+0x58`) and returns `true` **[traced]**.

### Settling `tag_is_active`, `tag_reload_force`, and `tag_load_force`

Previously open questions in
[tag_table_and_string_ids.md](tag_table_and_string_ids.md) are now completely
settled **[traced]**:

- **`tag_is_active` (`dll+0x1f1210`)** does **not** query the `tag instance`
  loaded bitset (`[0x182d1e8] + 0x58`). It tests bit `(handle & 0x7fff)` inside
  the 4 KiB **active-tag-filter bitset** at `dll+0xb6cb68` (embedded in the
  `tag_active_set` object at `0xb6cb50`, vtable `0x85f4c0`, zeroed at startup
  by `0x13b0`). `object_new` (`0x5a0fc0`) only enforces that bitset when byte
  `dll+0x2c3de40` is non-zero; in normal gameplay `0x2c3de40` is `0` and
  `0xb6cb68` stays all-zero, which is why `tag_is_active` returned `false` even
  for loaded weapons!
- **`tag_load_force` and `tag_unload_force` (`dll+0x1b1bb0`)** share a single
  compiled-out stub that ignores its argument and returns `0`.
- **`tag_reload_force` (`dll+0x1efe80`)** is fully live: it normalizes the
  path, walks the `tag instance` collision chain (`+0x24`) matching group
  fourCC and skipping entries with flag bit `0x04`, invokes `0x320de0` to
  re-read and relocate the tag in place while keeping its handle intact,
  optionally reloads the active scenario (`0x9a14e4`) if the tag group carries
  flag bit `0x04`, and sets `0xbd6298 = 1`.

### 13-state launch state machine (`0x13574e0`, table `0x839828`)

The launch state integer at `dll+0x13574e0` indexes a 13-entry × 24-byte table
at `dll+0x839828` (`{exit_fn, update_fn, enter_fn}`) **[traced]**:

| State | `exit_fn` | `update_fn` | `enter_fn` | Traced role | Label |
|---:|---:|---:|---:|---|---|
| 0 | `0x0` | `0x0` | `0x0` | Idle / no launch in progress. | traced |
| 1 | `0x0` | `0x006130` | `0x0` | Ready / frontend idle (reset target of shell cmd `0/0` and `0/0xc`). | traced |
| 2 | `0x0` | `0x006130` | `0x0` | Pending launch handshake. | traced |
| 3 | `0x0` | `0x205cc0` | `0x006130` | Session & PlayFab platform pre-check (`Host[41] +0x148` slots `+0x40/+0x50`). | traced |
| 4 | `0x006130` | `0x205e50` | `0x0` | `main_game_launch_update`: verifies session state (`0xca3480 + 0x5b460`), advances to state `5` (join/start via `0x4f14e0`) or state `11` (host wait), or fails via `0x205390(0xb / 0xc)`. | traced |
| 5 | `0x0` | `0x206080` | `0x0` | Joining remote session (`0x4f1380`/`0x4f1460`), transitions to state `10` on completion. | traced |
| 6 | `0x0` | `0x2060f0` | `0x0` | Session mode setup: configures network session mode (`0x4c1c60..0x4c25f0`), advances to state `7`. | traced |
| 7 | `0x0` | `0x2062c0` | `0x0` | Pre-start game options & parameter push (`0x45a370..0x45bd60`), advances to state `8`. | traced |
| 8 | `0x0` | `0x006130` | `0x0` | Running / launched (hands off to `c_life_cycle_state_manager` → `main_game_start` `0x206d70` → `main_game_load_map` `0x20d5d0`). | traced |
| 9 | `0x0` | `0x206380` | `0x0` | Re-enter session setup (`0x45a370..0x45ac40`), transitions back to state `6`. | traced |
| 10 | `0x0` | `0x2063e0` | `0x0` | Join finalized (`0x4b6fb0`), clears state back to `0`. | traced |
| 11 | `0x0` | `0x206450` | `0x0` | Host session establishment wait (`0x4b6af0`), advances to state `6` once ready. | traced |
| 12 | `0x0` | `0x0` | `0x0` | Terminal launch-error state. | traced |

## What a writer must get right

1. **16-segment limit (`0..=15`) and 4-byte alignment** **[traced]**. Every tag
   allocation must be 4-byte aligned, and total distinct 1 GiB virtual address
   windows across static, DLL-image (segment `15`), and heap allocations can
   never exceed 16.
2. **Every string ID in a modified tag must already be registered** **[traced, live]**.
   The tag loader rejects a tag if any embedded string ID cannot resolve in the
   string-id registry (`0x13574c0`, seeded from `0x82f0a0`). Validate against
   `defs/hce/string-ids.json`.
3. **Never rely on `tag_is_active` to check whether a tag is loaded** **[traced, live]**.
   Read the `tag instance` table (`0x182d1e8`) or use the HaloScript compiler
   tag-literal check; `tag_is_active` only tests the `0xb6cb68` active-filter
   bitset.
4. **Refresh cached root pointers after `tag_reload_force`** **[traced, live]**.
   Reloading keeps the `tag instance` handle (`salt << 16 | index`) unchanged
   but allocates a fresh root block buffer at a new encoded offset.
5. **Preserve the 3-level group hierarchy on cloned tags** **[traced]**.
   Engine queries pass parent groups (`obje`, `unit`, `item`, `devi`, `rm  `) to
   `tag_try_get_definition` (`0x2014f0`), which validates against `+0x04`,
   `+0x08`, and `+0x0c`.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/runtime/`:

- `rvas.rs`: verified CU4 RVAs for tag tables, segment array, I/O bridge,
  console evaluators, launch state machine, scenario loader, zone sets, and
  gamestate checkpoints.
- `tags.rs`: all 137 CU4 tag groups (`TAG_GROUPS` `0..=136`), all 15 string-id
  namespaces (`STRING_ID_NAMESPACES` `0..=14`), `TagHandle` (`salt << 16 | index`),
  `TagInstanceFlags` (`0x98` invalid mask), and `SegmentTable` implementing the
  exact pre-biased `g_tag_segments[seg] = aligned_base - (seg << 30)` encoder
  and branchless decoder.
- `level.rs`: all 13 `LaunchState` states (`0..=12`) with their CU4 callback
  table (`0x839828`) and zone-set switch validation rules.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Hot-reloading modified tag bytes through IoStore at runtime (EXE handler
  traced; live swap pending)**:
  `tag_reload_force` (`0x1efe80`) is live and relocates tags cleanly, and we
  traced both the 13-slot IoStore `ITagIoHandler` (`exe+0x0c163720`, ctor
  `exe+0x7ba54c0`) and the 14-slot loose-file `ITagIoHandler`
  (`exe+0x0c162248`, ctor `exe+0x7ba5580`: `OpenTag` `0x7b9e150`, `CloseTag`
  `0x7b9e4c0`, `ReadTag` `0x7b9e550`, `SeekTag` `0x7b9e670`, `GetTagSize`
  `0x7b9e690`, `ReadAllTag` `0x7b9e6b0`, `ConvertBlamPathToUePath` `0x7b9e720`,
  selected when `-PakFile` is absent at `exe+0x7b2160f`) **[traced]**.
  *Why it matters:* instant live tag iteration without restarting the game.
  *How to settle:* test hooking `ITagIoHandler[1]` (`exe+0x7b9f370`) to fall
  through to `exe+0x7b9e150` for paths present in a local override folder,
  then invoking `tag_reload_force`.
- **Scenario zone-set streaming vs `scenario_load_all_tags`**: `hs_fn[1200]`
  (`scenario_load_all_tags` at `0x2c2ed92`) and `hs_fn[1206]`
  (`scenario_use_non_bsp_zones` at `0x2c2ed91`) are live globals. *Why it
  matters:* controls whether custom multi-BSP maps preload all zone sets at
  once or stream them on `switch_zone_set`. *How to settle:* probe both flags
  live on a multi-BSP campaign mission.

## History

- **2026-12-12**: Traced the full 14-slot loose-file `ITagIoHandler` vtable
  (`exe+0x0c162248`, `exe+0x7b9e150..0x7b9e720`) and `-PakFile` selection gate
  (`exe+0x7b2160f`); added `LOOSE_TAG_IO_SLOTS` in
  `crates/blam-sim/src/bridge/host.rs` **[traced]**.

- **2026-12-05**: Full CU4 static trace of the tag runtime, pre-biased
  16-segment pointer compression (`0x437c0`/`0x439e0`), all 137 tag groups, all
  15 string-id namespaces, UE5 `ITagIoHandler` IoStore vtable (`exe+0x0c163720`)
  and loose-file fallback, `tag_is_active` (`0xb6cb68`) vs `tag_load_force`
  (`0x1b1bb0`) vs `tag_reload_force` (`0x1efe80`), the 13-state launch state
  machine (`0x13574e0`/`0x839828`), `main_game_load_map`, `scenario_load`,
  `switch_zone_set`, and checkpoints; added `crates/blam-sim/src/runtime/`.
