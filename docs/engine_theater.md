# Saved Film and Theater engine

Part of the [engine reference](engine_reference.md). This page documents the
complete Halo Reach **Saved Film / Theater** recording and deterministic
playback engine surviving inside `HaloSimulation_tag_release.dll` **and** its
live Unreal Engine 5 host counterpart (`/Script/BlamSavedFilm`, `Host[43]`
`exe+0xc14c340`). Even though the shipping game exposes no Theater UI menu,
both the Blam simulation stack (`0x213678..0x2161c0`, `0x385000..0x38c000`,
`0x4d7570`) and UE5's `BlamSavedFilm` delegate bridge remain compiled and
connected in CU4.

| | |
|---|---|
| Subsystem | Saved Film manager (`0x13d3858`, `0x385000..0x38c000`), Theater playback controller (`0x214320..0x215e70`), film recorder (`0x4d7570`), Category-4 shell commands (`Embedded[5]` `0xe5f0`), and UE5 `/Script/BlamSavedFilm` (`Host[43]` `exe+0xc14c340`) |
| Tag data | No dedicated tag group; films store serialized `game_options` (`0x1ebb0` B including game/map variants), deterministic per-tick simulation input streams, `game_event` markers, and keyframe/chapter snapshots inside `%s.film`, `sf_snippet.film`, and `sf_history.blob` |
| Simulation code | `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/theater/` (`rvas.rs`, `film.rs`, `stream.rs`, `runner.rs`), `crates/blam-sim/src/bridge/` (`commands.rs`, `host.rs`), `crates/blam-cli/src/sim.rs` (`mjolnir sim replay synth/inspect/pack/play`) |
| Tools | `cargo test -p blam-sim`, `cargo test -p blam-cli`, `mjolnir sim replay` |
| Status | Full CU4 static trace of both sides of the Theater ABI (`game_options+0x1da`, speed clamping, keyframe seek, `Host[43]` `/Script/BlamSavedFilm`) **plus** the complete `.film` BLF header (`0x1f9b8` B, `game_options` at `0x08e8`), Jenkins `lookup3` (`0x2f0d10`) gamestate hash, 2-bit stream record framing, `c_simulation_update` / `player_action` bitstreams, `c_simulation_queue` (`0x500858`) codecs, live CU4 auto-record hook & `.temp` → `.film` finalization verification on Blood Gulch, and clean-room `SimulationWorld` execution (`mjolnir sim replay play/synth`). |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Both halves of Halo Reach's **Saved Film / Theater** system remain compiled
into Halo: Campaign Evolved CU4 **[traced]**. Inside
`HaloSimulation_tag_release.dll`, the saved-film manager (`0x385000..0x38c000`,
90 functions) writes `"reach saved film"` `.film` files, temporary recording
buffers (`%s\\%s_%s.temp` in `0x4d7570`, 7.1 KB), film snippets
(`sf_snippet.film` in `0x38b810`), and recent-film history (`sf_history.blob`
in `0x213724` via `Host[25]`), while the playback controller
(`0x214320..0x215e70`) drives deterministic replay gated on `game_options+0x1da`
(`0 = None`, `1 = LocalPlayback`, `2 = NetworkPlayback`, `3 = Recording`)
**[traced]**. Unreal Engine 5 still ships the **`/Script/BlamSavedFilm`**
plugin module in `HaloCampaignEvolved.exe`, wiring three live lifecycle
delegates through `Host[43]` (`exe+0xc14c340`: `OnSavedFilmOpenedForReadDelegate`,
`OnSavedFilmOpenedForWriteDelegate`, `OnSavedFilmClosedDelegate`) and driving
playback speed (`0.0..=3.0x`), pause/step, and keyframe tick-seeking through
the lock-free Category-4 shell queue (`Embedded[5]` `0xe5f0`) **[traced]**.

## The tag data

Saved films do not require custom tag groups; they wrap the engine's existing
deterministic simulation state **[traced]**:

- **Header & `game_options`**: `0x385f30` (2,928 B) writes the
  `"reach saved film"` header, session metadata, and the full `game_options`
  payload (scenario path, difficulty, game variant, map variant, players).
- **Files on disk**:
  - `%s.film` (`0x214320`, `0x387cd0`): primary saved film container, opened
    with internal `'filo'` (`0x66696c6f`) file reference at `0x13d3a20`.
  - `%s\\%s_%s.temp` (`0x4d7570`, finalized via `0x4d9150` -> `0x4dc920` -> `0x214960`): live match recording written inside **`%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave`** (`Host[25]->slot_20` at `exe+0x7ae1210 -> 0x7ae1530`), then renamed to `.film` when the match closes.
  - `sf_snippet.film` (`0x38b810`, 2,688 B): short clip/snippet export via
    `Host[25]` (`+0xc8`).
  - `sf_history.blob` (`0x213724`, 929 B): rolling film history index stored
    through `Host[25]` (`+0xc8`, User Storage).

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
| `dll+0x20a730` | `is_saved_film_active()`: returns `true` when `game_options` (`TLS+0x60`) is valid and `byte [opts + 0x1da] != 0` (playback or recording). | traced |
| `dll+0x215de0` | `is_saved_film_playback_controllable()`: verifies `0x13d4410 == 0`, `opts+0x1da` is `1` or `2` (not `0` or `3`), `0x13d4412 == 0`, and current tick `0x13b3c68 >= seek_target 0x13d4428` (when set). | traced |
| `dll+0x215100` | `is_local_saved_film_playback()`: requires `opts+0x1ebc0 != 0`, `opts+0x00 == 0`, `opts+0x01 != 0`, `opts+0x1da == 1`, `0x13b3e88 == 0`, and `0x13d4412 == 0`. | traced |
| `dll+0x00e5f0` | `Embedded[5]` (Category `4` Theater queue): enqueues `0` set speed (`0x2149f0`), `1` toggle pause/step (`0x215050`), and `2` seek to tick (`0x214d50`). | traced |
| `dll+0x2149f0` | `saved_film_set_playback_speed(f32)`: clamps speed to `[0.0, 3.0]` (`dll+0x8f2c54 = 3.0f`) and stores into `dll+0x13d440c`. | traced |
| `dll+0x214d50` | `saved_film_seek_to_tick(i32 target_tick)`: validates a reachable keyframe via `0x38a2e0(target_tick)` (`!= -1`) and writes `dll+0x13d4420 = target_tick`. | traced |
| `dll+0x215050` / `0x215af0` | `saved_film_toggle_pause_step()`: verifies playback active (`opts+0x1ebc0 != 0`, `opts+0x1da` in `{1, 2}`), sets pause flag `0x13d4410 = 1`, records timestamp, and dispatches step/pause event via `0x4f9080`. | traced |
| `dll+0x214320` | `saved_film_open_file` (1,350 B): formats `%s.film` (or direct path containing `\`), opens stream into `0x13d3858` (`0x41a4e0`), initializes `'filo'` handle (`0x13d3a20`), sets `0x13b3e88 = 0`, and notifies `Host[43]` slot `1` (`+0x08`). | traced |
| `dll+0x213724` | `sf_history.blob` reader/writer (929 B) using `Host[25]` (`+0xc8`, User Storage). | traced |
| `dll+0x213fd5` | Saved film `game_event` stream encoder/decoder (791 B). | traced |
| `dll+0x385f30` | `"reach saved film"` header builder & file initializer (2,928 B). | traced |
| `dll+0x387cd0` | `.film` container reader/writer (2,769 B). | traced |
| `dll+0x38a2e0` | Keyframe / chapter snapshot lookup (1,159 B): scans valid keyframe ticks `<= current_tick` (`0x13b3c68`) to resolve seek targets. | traced |
| `dll+0x38b810` | `sf_snippet.film` clip exporter (2,688 B) using `Host[25]` (`+0xc8`). | traced |
| `dll+0x4d7570` / `0x83a648` | `simulation_initialize_for_new_map` (`g_game_systems` slot `0x83a648`): tests `game_globals + 0x1db` (`game_options + 0x1cb`, `record_saved_film`) at `0x4d7a05`, resolves `BlamData\autosave` via `0x3731e0` (`Host[25]`), opens `%s\\%s_%s.temp`, and notifies `Host[43]` slot `2` (`+0x10`). | traced |
| `dll+0x4d9150` / `0x83a650` | `simulation_dispose_from_old_map` (`g_game_systems` slot `0x83a650`): calls `0x4dc920` (`simulation_close_saved_film`) -> `0x214960` (`saved_film_close_file`) to flush and rename `.temp` -> `.film` on match end. | traced |
| `exe+0x0c14c340` | UE5 **`Host[43]`** (`SavedFilmStorage`) 4-slot vtable inside `/Script/BlamSavedFilm`: `[0] 0x7b38400` destructor, `[1] 0x7a1dfe0` `OnSavedFilmOpenedForRead` (enqueues type `0` `{FString name, float duration}`), `[2] 0x7a1e160` `OnSavedFilmOpenedForWrite` (enqueues type `1` `{FString name}`), `[3] 0x7a1e2d0` `OnSavedFilmClosed` (enqueues type `2`). | traced |

### Saved film mode enum (`game_options + 0x1da`) and runtime globals

| Value at `game_options + 0x1da` | Mode | `0x20a730` active? | `0x215de0` controllable? |
|---:|---|---|---|
| `0` | `None` | `false` | `false` |
| `1` | `LocalPlayback` | `true` | `true` |
| `2` | `NetworkPlayback` (co-op Theater) | `true` | `true` |
| `3` | `Recording` (live match capture) | `true` | `false` |

Key saved-film globals in CU4 **[traced]**:

| RVA | Type | Role |
|---:|---|---|
| `0x08f2c54` | `f32` | Maximum Theater playback speed (`3.0f`) |
| `0x13b3c68` | `i32` | Current playback tick |
| `0x13b3e88` | `i32` | Active film state (`-1` = closed, `0` = open) |
| `0x13d3858` | struct | Saved film stream controller |
| `0x13d3a20` | `0x118` B | Active film `'filo'` (`0x66696c6f`) file reference |
| `0x13d440c` | `f32` | Active playback game speed (`0.0..=3.0`) |
| `0x13d4410` | `u8` | Playback paused/blocked flag |
| `0x13d4412` | `u8` | Playback seeking/transition flag |
| `0x13d4420` | `i32` | Requested keyframe seek target tick (`0x214d50`) |
| `0x13d4428` | `i32` | Playback gate/end tick (`-1` = none) |
| `0x13d4460` | `u8` | Saved film open options flag |

### UE5 `/Script/BlamSavedFilm` and console command status

- **UE5 reflected symbols (`HaloCampaignEvolved.exe`)**:
  `/Script/BlamSavedFilm` registers `SavedFilmName`, `MaxSavedFilmFileCount`,
  `RequestEndSavedFilm`, `BlamAlertSavedFilmPlaybackEnded`,
  `BlamAlertSavedFilmPlaybackError`, `OnSavedFilmOpenedForReadDelegate`,
  `OnSavedFilmOpenedForWriteDelegate`, and `OnSavedFilmClosedDelegate`
  **[traced]**.
- **Console commands (`defs/hce/console.json`)**: **2 are LIVE**
  (`saved_film_set_playback_game_speed`, `saved_film_set_repro_mode`), while
  **9 are stubbed** (`saved_film_play`, `saved_film_play_last`,
  `saved_film_disable_version_checking`, `saved_film_toggle_debug_saving`,
  `saved_films_show_timestamp`, `saved_film_seek_to_film_tick`,
  `saved_film_seek_to_film_timestamp`, `saved_film_insert_marker`,
  `saved_film_seek_to_marker`) **[data]**. Because the underlying C++ entry
  points (`0x214320`, `0x2149f0`, `0x214d50`, `0x215050`) and UE5 `Host[43]`
  callbacks are live, Theater controls can be driven directly through Category
  `4` shell commands (`Embedded[5]` `0xe5f0`) or native simulation-thread calls.

## What a writer or hook must get right

1. **Speed is clamped to `0.0..=3.0` (`dll+0x8f2c54`)** **[traced]**. Negative
   speeds clamp to `0.0` (pause); fast-forward caps at `3.0x` unless
   `0x8f2c54` is raised.
2. **Seeking (`0x214d50`) requires a valid keyframe entry from `0x38a2e0`**
   **[traced]**. Deterministic Blam films replay from the nearest keyframe
   snapshot `<= target_tick` and fast-forward ticks to the target.
3. **Both `game_options+0x1da` (`1` or `2`) and `game_options+0x1ebc0` (`!= 0`)
   must be set for local playback controls** **[traced]**. Setting `0x1da = 3`
   enters recording mode where playback speed/pause/seek controls are locked
   out (`0x215de0` returns `false`).
4. **Always issue Category-4 commands through `Embedded[5]` (`0xe5f0`) or the
   simulation worker thread** **[traced]**.
5. **Auto-recording gate (`game_globals + 0x1db` = `game_options + 0x1cb`)**:
   `game_options_validate` (`dll+0x208d5e`) rejects `record_saved_film != 0` when
   `saved_film_playback_mode != 0` (`game_globals + 0x1da`), so an auto-record
   hook on `0x83a648` (`0x4d7570`) must only set `game_globals + 0x1db = 1`
   when `film_mode == 0` and `game_mode` (`game_globals + 0x10`) is playable
   (`1` Campaign, `2` Survival, `3` Multiplayer) **[traced]**.

## Binary `.film` container & bitstream format (CU4 traced)

CU4 `.film` files wrap an uncompressed `0x1f9b8`-byte BLF envelope followed by
self-delimited stream records terminated by an `_eof` chunk padded to a 16-byte
boundary **[traced]**:

1. **BLF header chunks (`0x0000..0x1f9b8`, initialized by `0x205af0` / `0x205c20` / `0x385f30`)**:
   - `_blf` (`0x0000..0x0030`): big-endian size `0x30`, BOM `0xfeff`, ASCII `"reach saved film"` at `0x000e`.
   - `chdr` (`0x0030..0x02f0`): big-endian size `0x02c0`, content type `u8` at `0x0040`, `_eof` offset `u32 LE` at `0x0044`, game engine `u8` at `0x006a`, `map_id` `i32 LE` at `0x006c`, duration seconds `u32 LE` at `0x02c0`.
   - `athr` (`0x02f0..0x0340`): big-endian size `0x50`.
   - `flmh` (`0x0340..0x1f970`): big-endian size `0x1f630`, build string `0x0350..0x0370`, flags (`is_networked` `0x03d0`, `has_gamestate` `0x03d1`, `is_snippet` `0x03d2`), session ID `0x03d4..0x0454` (`"UNINIT_SESSIONID"` default), `length_in_ticks` `i32 LE` at `0x045c`, `32 × 0x24` B markers `0x0464..0x08e4`, and full **`game_options` (`0x1ebb0` B) at `0x08e8..0x1f498`** (`tick_rate` at `0x08ee`, `scenario_path` at `0x092c`, `saved_film_mode` at `0x0ac2`, `game_engine` at `0x1ec8`, validated by `0x208cb0`).
   - `ssig` (`0x1f970..0x1f9a8`): big-endian size `0x38`.
   - `flmd` (`0x1f9a8..0x1f9b8`): PC CU4 stores `stream_bytes + 0x0c` as **little-endian `u32`** at `0x1f9ac` (`0x3880c1` / `0x3888c6`).
2. **Stream records (`0x1f9b8 .. _eof`)**: each record starts with a little-endian `u32` header `(type << 30) | (size & 0x3fffffff)` unless `&bytes[pos..pos+4] == b"_eof"` (`0x386aa0` / `0x385b60` / `0x386e90` / `0x385d2b` / `0x3874f2`) **[traced]**:
   - `0` (`SimulationUpdate`, `1..=0x10000` B): MSB-first packed `c_simulation_update` bitstream (`0x510ca0` / `0x511170`).
   - `1` (`GamestateHeader`, `size == 0x0c`): `{ payload_size: u32 LE, hash: u32 LE, tick: u32 LE }` + raw snapshot bytes hashed with **Bob Jenkins `lookup3::hashlittle(payload, 0xffff_ffff)`** (`0x2f0d10`).
   - `2` (`GamestateFooter`, `size == 0x1c`): 28-byte footer carrying auxiliary buffer indices (`+0x14`, `+0x18`).
   - `3` (`GamestateAuxBuffer`, `size == 4`): `buffer_index: u32 LE`.
   - `_eof` trailer (`0x387d52..0x387fe0`): `0x11`-byte chunk with `_eof` offset `u32 LE`, padded with zeros to 16-byte alignment.
3. **`c_simulation_update` & `player_action` bitstream (`0x511170`, `0x511a40`, `0x50fca0`, `0x5122c0`, `0x27b470`, `0x565d90`)**:
   - Encodes optional machine descriptors/action masks/per-player prediction (`0x565d90`, `0x9c`-byte prediction state per active slot), `17`-bit `machine_update_flags`, optional camera override (`0x510bf0`), `4` extension slots, `update_number` (`32b`), `flags` (`5b`), active `player_mask` (`16b`) × [`PlayerAction`] (`51b` control flags, `31b` action flags, `13b` yaw `0x8f25d8`, `12b` pitch `0x8f2614`/`0x8f318c`, `5b` quantized X/Y/analog throttle `0x5122c0`, `5b` primary/secondary triggers, weapon/grenade/zoom selectors, `3 × 4b` action requests, aim-assist tail `0x27b470`), plus both `bookkeeping_queue` and `game_queue` carrying `1..=15` `c_simulation_queue` element kinds (`0x500858`: `1` `SimulationEvent`, `2` `EntityCreation`, `3` `EntityUpdate`, `9` `PlayerConfiguration` via `0x4ff5da` -> `0x514190`/`0x514e00`/`0x515190`/`0x514590` carrying UTF-16 gamertag/XUID/service tag/colors/team, `11` Forge `EditorRequest`, etc.) **[traced]**.

## Our implementation and how to run it

The clean-room Rust implementation lives in `crates/blam-sim/src/theater/`
and `crates/blam-cli/src/sim.rs`:

- `rvas.rs`: verified CU4 RVAs for `HaloSimulation_tag_release.dll`,
  `HaloCampaignEvolved.exe` (`Host[43]`), `.film` record I/O, and
  `c_simulation_update` codecs.
- `film.rs`: `SavedFilmMode` (`0..=3`), `SavedFilmControlState`,
  `TheaterBootConfig`, `clamp_playback_speed` (`0.0..=3.0`), `HOST43_SAVED_FILM_SLOTS`,
  `SAVED_FILM_CONSOLE_COMMANDS`, `ReplayUploadPolicy`, `inspect_saved_film_header`
  (reading BLF `0x08e8` `game_options` offsets), and `ReplayBookmarkSet`.
- `stream.rs`: pure-Rust `jenkins_hashlittle` (`0x2f0d10`), `SavedFilmHeader`,
  `PlayerAction`, `SimulationUpdate`, `SimulationQueueElement`, and
  `SavedFilmDocument::parse` / `encode`.
- `runner.rs` + `SimulationWorld::{apply_player_action, dispatch_film_queue_element}`:
  replays decoded `.film` inputs, `c_simulation_queue` Forge edits (`0xb`), and
  simulation events through `SimulationWorld::step_with_vms`, plus
  `build_synthetic_demo_film` for offline testing without a captured `.film`.
- `mjolnir sim replay`: `synth`, `inspect`, `pack`, and `play [--staging <dir>] [--verify-determinism] [--json]`.
- Companion guide: [Theater and match replays](theater_replays.md) covering
  `native/theater/mjolnir_theater.dll`, `mods/MJOLNIRTheater`, Hub
  `/matches/replays`, and `mjolnir://replay/<id>`.

Verify with:

```powershell
cargo test -p blam-sim
cargo test -p blam-cli
cargo run -p blam-cli -- sim replay synth demo.film
cargo run -p blam-cli -- sim replay play demo.film --verify-determinism
```

## Open questions

- **Live recording trigger & playback boot path under UE5 [partially settled]**:
  `dll+0x214320` opens `<name>.film` with a **`0x1f9b8`-byte header**, `1.0 / tick_rate`
  duration scaling, and `Host[43]` notifications, while `dll+0x4d93e0` -> `dll+0x4d7570`
  opens live Saved Film recording **[traced]**. `TheaterBootConfig` models both boot
  paths, though an end-to-end live `.film` playback launch under UE5 remains untested
  in the running client **[inferred]**.
- **Observer / Free-Camera switching during Theater playback (settled)**:
  `0x214d50` (Category `4` subtype `2`) is keyframe tick-seeking, while
  Theater camera control is driven by **`c_saved_film_director`** (director
  mode `1`, vtable `0x882028`, inheriting from `c_observer_director`
  `0x882140`), which switches across `FirstPerson` (`3`), `Following` (`0`),
  `Orbiting` (`1`), `Flying` (`2`), `Static` (`5`), and `Authored` (`7`,
  reading `0x13d4430..0x13d4454`) through `c_director::set_camera_mode`
  (`0x219b90`). See [Camera, observer, and director system](engine_camera_director.md)
  **[traced]**.

## History

- **2026-12-12 (update 2)**: Built out end-to-end Theater replay tooling and
  size-tiered Hub attachment (`<= 4 MiB` auto-upload, `4..24 MiB` optional share,
  `> 24 MiB` local-only), bookmark pre-roll seeking (`ReplayBookmarkSet`),
  `mjolnir sim replay inspect/pack`, native `mjolnir_theater.dll` (`bcrypt.lib` +
  `winhttp.lib`), `mods/MJOLNIRTheater`, Hub `0031_match_replays.sql` /
  `/matches/replays`, and `mjolnir://replay/<id>` launcher link
  `[traced, inferred]`. See [Theater and match replays](theater_replays.md).
- **2026-12-12**: Traced `.film` header/scaling boot path (`dll+0x214320`, `0x1f9b8`-byte
  header, `1.0 / tick_rate` scaling) and recording trigger (`dll+0x4d93e0` ->
  `dll+0x4d7570`) **[traced]**; added `TheaterBootConfig` and `SAVED_FILM_HEADER_BYTES`
  to `crates/blam-sim/src/theater/film.rs`.
- **2026-12-05**: Settled Theater camera/observer switching (`c_saved_film_director`
  mode `1` `0x882028`, `c_authored_camera` mode `7` `0x882538`, and `0x219b90`),
  cross-linked to [Camera, observer, and director system](engine_camera_director.md) **[traced]**.
- **2026-12-05**: Full CU4 static trace of the Blam Saved Film / Theater stack
  (`0x213678..0x2161c0`, `0x385000..0x38c000`, `0x4d7570`) and UE5
  `/Script/BlamSavedFilm` (`Host[43]` `exe+0xc14c340`); corrected Category-4
  subtype `2` (`0x214d50`) from inferred camera mode to traced keyframe tick
  seek (`0x38a2e0`); added `crates/blam-sim/src/theater/` **[traced]**.
