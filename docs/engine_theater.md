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
| Our code | `crates/blam-sim/src/theater/` (`rvas.rs`, `film.rs`), `crates/blam-sim/src/bridge/` (`commands.rs`, `host.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of both sides of the Theater ABI: `game_options+0x1da` playback modes (`0..=3`), playback speed clamping (`0.0..=3.0x`), keyframe tick seek (`0x214d50` → `0x38a2e0`), pause/step (`0x215050` → `0x215af0`), `.film` / `sf_snippet.film` / `sf_history.blob` I/O, live vs stubbed console commands (`2` live / `9` stubbed), and all 4 live UE5 `Host[43]` `/Script/BlamSavedFilm` vtable methods; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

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
  - `%s\\%s_%s.temp` (`0x4d7570`): active temporary recording file written
    during a live match before finalization.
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
| `dll+0x4d7570` | Live match film recorder / session capture (7,131 B): writes `%s\\%s_%s.temp` and notifies `Host[43]` slot `2` (`+0x10`). | traced |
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

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/theater/`:

- `rvas.rs`: verified CU4 RVAs for both `HaloSimulation_tag_release.dll` and
  `HaloCampaignEvolved.exe` (`Host[43]` `/Script/BlamSavedFilm`).
- `film.rs`: `SavedFilmMode` (`0..=3`), `SavedFilmControlState`,
  `clamp_playback_speed(speed)` matching `0x2149f0` (`0.0..=3.0`),
  `is_playback_controllable` matching `0x215de0`, `HOST43_SAVED_FILM_SLOTS`
  (4 slots), and `SAVED_FILM_CONSOLE_COMMANDS` (2 live / 9 stubbed).

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Live recording trigger & playback boot path under UE5**: we proved both
  `0x4d7570` (recording) and `0x214320` (playback open) plus UE5's
  `/Script/BlamSavedFilm` (`Host[43]`) are compiled and wired, but we have not
  yet launched a `.film` playback session end-to-end in the live game. *Why it
  matters:* enables a complete MJOLNIR Theater / Replay mod with free-camera
  support. *How to settle:* inspect callers of `0x4d7570` and `0x214320` to
  confirm which `game_options` flag enables automatic match recording and how
  to populate `game_options` for `LocalPlayback` (`mode = 1`) from a `.film`
  file.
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

- **2026-12-05**: Settled Theater camera/observer switching (`c_saved_film_director`
  mode `1` `0x882028`, `c_authored_camera` mode `7` `0x882538`, and `0x219b90`),
  cross-linked to [Camera, observer, and director system](engine_camera_director.md).
- **2026-12-05**: Full CU4 static trace of the Blam Saved Film / Theater stack
  (`0x213678..0x2161c0`, `0x385000..0x38c000`, `0x4d7570`) and UE5
  `/Script/BlamSavedFilm` (`Host[43]` `exe+0xc14c340`); corrected Category-4
  subtype `2` (`0x214d50`) from inferred camera mode to traced keyframe tick
  seek (`0x38a2e0`); added `crates/blam-sim/src/theater/`.
