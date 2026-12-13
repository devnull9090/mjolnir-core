# Theater mode & size-tiered match replays

**Author:** MJOLNIR Core
**Summary:** Every match auto-records a compressed Saved Film in BlamData\autosave: watch matches back in Theater with highlight bookmarks, auto-attach tiny .film.gz archives to the Hub, install in one click, and inspect rosters or replay matches offline in Rust.
**Tags:** multiplayer, theater, replays
**Image:** /blog-images/theater-match-replays/featured.webp

Every great Halo match has a moment you wish you could rewind from another angle — a triple kill across Blood Gulch, a last-second flag cap, or the shot that decided overtime.

Halo Reach's simulation engine (`HaloSimulation_tag_release.dll`) already carries a built-in **Saved Film** system paired with Unreal Engine (`Host[43]` `/Script/BlamSavedFilm`). With **MJOLNIRTheater**, **MJOLNIRLobby**, the **Hub**, the **MJOLNIR Launcher**, and our clean-room **`blam-sim`** Rust engine, automatic match recording, highlight bookmarks, gzipped Hub replay sharing, one-click installs, and offline deterministic `.film` playback all connect in one loop.

Read the player walkthrough in the [Theater & match replays guide](/docs/guides/theater-guide), browse community uploads on [Theater Replays](/replays), or check the [match history](/matches) for games marked with the **Replay** pill.

## In-game Theater browser (`WBP_MJOLNIRTheaterBrowser`)

Select **THEATER** from the Main Menu or Lobby to inspect every `.film` in `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` without leaving the game. Filter across **ALL FILMS**, **MULTIPLAYER**, **FORGE**, **ON HUB**, or **BOOKMARKS**, search by map, filename, or date, review map previews, player rosters, durations, and compression/Hub status, then launch playback (`Enter` / **PLAY FILM**) or share any film directly to [mjolnircore.com/replays](/replays) (`F7` / **SHARE TO HUB**).

![In-game WBP_MJOLNIRTheaterBrowser showing 20 saved playtest films, Blood Gulch preview and telemetry stats, filter chips, PLAY FILM, and SHARE TO HUB controls.](/blog-images/theater-match-replays/theater-browser.webp)

*Live capture of `WBP_MJOLNIRTheaterBrowser` scanning 20 local `.film` files with Blood Gulch selected (`1:27`, `5273` ticks, `ON HUB`) and one-click `PLAY FILM` / `SHARE TO HUB` actions.*

## How to use Theater mode

1. **Just play a match (automatic recording):** With `MJOLNIRTheater` enabled (`auto_record_matches = true` by default), every live Campaign, Firefight, Multiplayer, and Forge match records automatically with minimal CPU and disk overhead. Inside `mjolnir_theater.dll`, two reversible `g_game_systems` hooks arm recording (`simulation_initialize_for_new_map` at `dll+0x83a648` -> `0x4d7570`, forcing `game_globals + 0x1db = 1` whenever `film_mode == 0`) and finalize `.temp` captures cleanly across back-to-back games (`simulation_dispose_from_old_map` at `dll+0x83a650` -> `0x4d9150`). Films land in **`%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave`** (or `%LOCALAPPDATA%\Meteorite\Saved__mj<N>\BlamData\autosave` when running multi-instance profiles); `.temp`, `.film-unreal`, and `.bookmarks.json` sidecars are automatically ignored during scans.
2. **Automatic Hub attachment or optional Post-Game share:** Once the match ends (`game_over`) and the engine finishes renaming `.temp` -> `.film`, `mjolnir_theater.dll` compresses the recording in the background with RFC 1952 gzip and verifies SHA-256. Replays at or under **4 MiB** auto-attach to `/matches/<id>`; larger valid replays up to **24 MiB** (or private/short matches) stay on disk for optional sharing via **SHARE REPLAY** in Post-Game or **`F7`**.
3. **Browse local films or install from the Hub:** Manage all locally recorded captures under **Launcher → Tools → Saved Theater Replays**, or click **Open in Theater** (`mjolnir://replay/<id>`) on any Hub match page carrying the gold **Replay** badge. The Launcher verifies the download's SHA-256 digest and bounded gzip stream (`<= 256 MiB` limit) and extracts `<film_name>.film` + `.bookmarks.json` directly into `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (still scanning legacy `%LOCALAPPDATA%\HaloCampaignEvolved\Saved\SavedFilms` as a read-only fallback).
4. **Configure behavior anytime:** Adjust all five Theater options under **Launcher → Mods → MJOLNIRTheater → Settings**:
   - `auto_record_matches` (`true`): automatically record live matches.
   - `auto_upload_replays` (`true`): auto-attach small public replays after matches.
   - `auto_upload_max_mb` (`4`): auto-upload compressed limit in MiB (optional share still works up to `24 MiB`).
   - `bookmark_kills` (`true`): record kill, multi-kill, and objective bookmark ticks.
   - `bookmark_preroll_secs` (`3`): pre-roll seconds applied when jumping between bookmarks.

## Real measured film sizes & size-tiered Hub attachment

Because Blam `.film` files store deterministic player inputs and simulation deltas rather than video frames, real Halo: Campaign Evolved matches start small and compress **10×–26×** with gzip. Across **25 recorded matches** in a default `BlamData\autosave` folder, raw `.film` files totaled only **15.65 MiB** combined before compression.

Real CU4 captures measured with `mjolnir sim replay inspect`:

| Recorded match | Length | Raw `.film` | Gzip `.film.gz` | Ratio | Hub tier |
|---|---|---|---|---|---|
| 4-player Blood Gulch (`dist-client`) | `2m 40s` (`9,581` ticks) | `1.30 MiB` (`1,363,632` B) | **`93.8 KiB`** (`96,062` B) | **`14.20×`** | **Auto-attach** |
| 12-minute Blood Gulch (`dist-server`) | `12m 18s` (`44,296` ticks) | `2.13 MiB` (`2,233,696` B) | **`114.4 KiB`** (`117,141` B) | **`19.07×`** | **Auto-attach** |
| 3-player Chill Out (`dist-client`) | `11m 59s` (`43,111` ticks) | `4.54 MiB` (`4,762,208` B) | **`451.3 KiB`** (`462,081` B) | **`10.31×`** | **Auto-attach** |
| 24-minute Blood Gulch (`dist-server`) | `24m 08s` (`86,859` ticks) | `8.12 MiB` (`8,516,880` B) | **`312.2 KiB`** (`319,704` B) | **`26.64×`** | **Auto-attach** |

In practice, virtually every multiplayer match falls well below the **4 MiB** auto-attach threshold, while massive long-running Forge or marathon sessions are safely bounded by the three tiers implemented in `mjolnir_theater.dll` (RFC 1952 Fixed-Huffman LZ77 gzip):

| Tier | Compressed size (`.film.gz`) | Match conditions | What happens when the match ends |
|---|---|---|---|
| **Auto-attach** | **`<= 4 MiB`** (`4,194,304` B) | Public match, duration `>= 30s`, auto-upload enabled | Compressed and SHA-256 verified in the background, then **automatically attached** to `/matches/<id>`. |
| **Optional share** | **`4–24 MiB`** (or private / `< 30s` / opt-out) | Valid match under the 24 MiB cap | Saved locally in `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave`; upload anytime with **`SHARE REPLAY`** in Post-Game or **`F7`**. |
| **Local-only** | **`> 24 MiB`** | Exceeds `25,165,824` B Hub cap | Stays on your PC for local Theater playback (`HTTP 413` enforced server-side). |

![Architecture diagram of the size-tiered Theater replay pipeline from local .film capture and C11 gzip compression to Hub R2 storage and Launcher installation.](/blog-images/theater-match-replays/size-tiers-flow.webp)

*Architecture overview: automatic `.film` capture (`0x4d7570` / `0x4d9150`), RFC 1952 compression inside `mjolnir_theater.dll`, size-tier evaluation, and `mjolnir://replay/<id>` playback handoff.*

## Inside the in-game Theater HUD (`WBP_MJOLNIRTheater`)

We built a dedicated stock-UMG overlay (`WBP_MJOLNIRTheater` in `pakchunk984-MJOLNIRUI`) driven by `mods/MJOLNIRTheater/Scripts/hud.lua` so you can track camera state, playback status, scrub position, speed, and highlight ticks at a glance:

![Live in-game Blood Gulch Theater capture showing WBP_MJOLNIRTheater in Following camera mode with top-left camera badge, top-right Playback Active card, bottom scrub bar at tick 1419 of 5273, CAMERA: FOLLOWING toast, and keycap strip.](/blog-images/theater-match-replays/theater-hud.webp)

*Live in-game capture of `WBP_MJOLNIRTheater` during Blood Gulch playback (`Following` camera mode, `1.00x`, `TICK 1419 / 5273`), with toggleable HUD visibility (`H`) and automatic hiding on the Pause Menu (`LEAVE THEATER`).*

As a match plays out, `MJOLNIRTheater` listens to `BPC_MeteoriteIncidentHandlerComponent` gameplay incidents (`Kill`, multi-kills, sprees, flag scores, round/game over) and records up to **256 highlight bookmarks**. When jumping backward (`[`) or forward (`]`), MJOLNIR automatically applies a **3-second pre-roll** (`3 * tick_rate`) so you land right before the action starts rather than after the kill feed flashes.

| Key | Action | Behavior |
|---|---|---|
| **`[`** / **`]`** | Prev / Next Bookmark | Jumps between recorded kill, multi-kill, and objective highlights with 3s pre-roll (`Embedded[5]` Category-4 keyframe seek). |
| **`-`** / **`+`** | Playback Speed | Steps playback across `0.25x`, `0.5x`, `1.0x`, `1.5x`, `2.0x`, and `3.0x` (clamped `[0.0, 3.0]` per CU4 engine rules). |
| **`P`** | Pause / Step | Toggles deterministic Saved Film playback pause. |
| **`F6`** | Cycle Camera | Steps between `FirstPerson`, `Following`, `Orbiting`, and `Flying` via `mjolnir_theater.dll`'s simulation-thread `c_saved_film_director` hook (`0x882028` → `0x219b90`). |
| **`F7`** | Share Replay | Triggers optional Hub attachment manually for `4–24 MiB` or private films. |
| **`H`** | Toggle HUD | Hides or restores the `WBP_MJOLNIRTheater` overlay cleanly for screenshots and machinima. |

![Live in-game Sidewinder Theater capture with HUD hidden showing first-person Magnum view at tick 2155 of a historical playtest Saved Film.](/blog-images/theater-match-replays/theater-sidewinder.webp)

*Multi-map Saved Film playback on Sidewinder (`asq_megalo--1_sdw_48a79fc8_dist-server_6B1DE7D6.film`, `5051` ticks) with the Theater overlay hidden cleanly via **`H`**.*

## Post-Game sharing, Hub match pages & Launcher handoff

Every stage after the final kill connects cleanly without blocking your lobby:

![Combined UI preview showing the Hub match detail Theater Replay card with highlight bookmarks, the in-game Post-Game ReplayBar share button, and the MJOLNIR Launcher replay install modal.](/blog-images/theater-match-replays/hub-and-launcher.webp)

*UI preview of the three connected surfaces: Hub `TheaterReplayCard` (`/matches/[id]`), in-game `WBP_MJOLNIRPostGame` optional share bar, and the Launcher `ReplayModal` (`mjolnir://replay/<id>`).*

1. **In-Game Post-Game (`WBP_MJOLNIRPostGame`)**: If your match compressed under `4 MiB`, the **ReplayBar** confirms **Auto-attached to match page**. If it landed between `4` and `24 MiB` (or came from a private session), the **SHARE REPLAY** button uploads it in the background while your fireteam votes on the next map.
2. **Match Pages (`/matches` & `/matches/[id]`)**: Public matches with an attached replay show a gold **Replay** badge in match history. Inside `/matches/[id]`, **TheaterReplayCard** displays exact raw→gzip size savings, cyan highlight ticks synced onto the 2D match map scrubber, and an expandable **Highlight bookmarks** index where you can copy seek ticks or launch directly.
3. **One-Click Launcher Install (`mjolnir://replay/<id>`)**: Clicking **Open in Theater** opens the MJOLNIR Launcher's **Theater Replay** modal, verifies the downloaded archive's SHA-256 digest and bounded gzip stream (`<= 256 MiB` decompressed safety limit), writes `<film_name>.film` + `.bookmarks.json` into `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (while still scanning legacy `%LOCALAPPDATA%\HaloCampaignEvolved\Saved\SavedFilms` for older saves), and lets you boot straight into the game — with all local films also browsable anytime under **Tools → Saved Theater Replays**.

## Inside a `.film` file & deterministic offline replay in Rust (`blam-sim`)

Because our clean-room Rust engine (`crates/blam-sim`) mirrors CU4's binary `.film` format and simulation tick loop, you can also decode, inspect players inside, and deterministically execute recorded matches offline without booting Unreal Engine:

- **BLF container (`0x1f9b8`-byte header + self-delimited stream):** Starts with `_blf`, `chdr`, `athr`, `flmh` (carrying match length, markers, and the full `0x1ebb0`-byte `game_options` block at `0x08e8`), `ssig`, and `flmd`, followed by 2-bit-typed stream records (`SimulationUpdate`, Jenkins `lookup3`-hashed `GamestateHeader` keyframes, footers, aux buffers) ending at `_eof`.
- **Full player roster & event decoding:** `SavedFilmDocument::extract_players` decodes each player's slot, UTF-16 gamertag, 4-character service tag, XUID, team index, and armor colors from BLF header slot 0 and in-stream `c_simulation_queue` `kind = 9` (`PlayerConfiguration`) records, alongside per-tick `PlayerAction` inputs (including CU4 `aim_assist` tails and per-player prediction skipping), `SimulationEvent`, `EntityCreation`, `EntityUpdate`, and Forge `EditorRequest` edits.

```powershell
# Inspect header, gzip compression ratio, Hub tier, and decoded player roster
cargo run -p blam-cli -- sim replay inspect path\to\match.film

# Deterministically replay tick-by-tick inside blam-sim::SimulationWorld
cargo run -p blam-cli -- sim replay play path\to\match.film --verify-determinism

# Compress to .film.gz, cap bookmarks at 256, and generate Hub announcement JSON
cargo run -p blam-cli -- sim replay pack path\to\match.film --match-id a1b2c3d4e5f60708 --map-code BGL --game-type slayer

# Generate a CU4-spec synthetic demo .film for offline testing
cargo run -p blam-cli -- sim replay synth demo.film --ticks 180
```

Running `sim replay play --verify-determinism` on an actual 4-player Blood Gulch `dist-client` capture executes all **9,581 ticks** end-to-end cleanly with identical multi-pass SHA-256 world state digests:

```text
mjolnir sim replay play: match_bgl_4p.film
  scenario=levels\halo1\solo\bgl\bgl  rate=60 Hz  ticks=9581  keyframes=0/0 valid  eof=true
  triggered: shots=0  incidents=0  sounds=0  effects=0  forge=0  queue_events=0  entities=+129/~4918
  world: tick=9581  objects=4  players=4  digest=4f1946e13530246163184594aeade220296fbe76ff33070d3783d6399aa4d15b
  players (4):
    slot  0  /dev/null [H867]  team=0   xuid=0x11b8...56b4  seen_t=0  actions=8970  shots=0  jumps=0
    slot  1  Kat [L913]        team=-1  xuid=0x11b8...56b4  seen_t=0  actions=8970  shots=0  jumps=0
    slot  2  Pudding [B416]    team=-1  xuid=0x11b8...56b4  seen_t=0  actions=8970  shots=0  jumps=0
    slot  3  Surly [L488]      team=-1  xuid=0x11b8...56b4  seen_t=0  actions=9577  shots=0  jumps=0
```

We have verified **7 of 7** previously captured November and December multi-player CU4 `.film` files (spanning `dist-client` and `dist-server` sessions up to **86,859 ticks / 24.1 minutes**) plus fresh live-recorded captures passing `--verify-determinism` to `eof=true` in `blam-sim`. In the live Steam CU4 game client, we verified end-to-end Theater flow: browsing 20 Saturday playtest films in `WBP_MJOLNIRTheaterBrowser`, uploading a `.film.gz` replay to [mjolnircore.com/replays](/replays), live 3D Saved Film playback across both Blood Gulch (`5,273` ticks) and Sidewinder (`5,051` ticks) with Megalo variant staging and `pool[1]` allocation redirect, interactive playback controls (`P` pause/resume, `-`/`=` speed scaling, `F6` `FirstPerson`/`Following`/`Orbiting`/`Flying` camera cycling, `H` HUD toggle), Pause Menu integration (`LEAVE THEATER` with hidden Theater HUD), and clean return to the Main Menu. Note that multi-client simultaneous background WinHTTP upload during a public playtest remains to be exercised live.

For full controls and setup details see the [Theater & match replays guide](/docs/guides/theater-guide); for the clean-room Rust simulation model and CU4 engineering notes see [Theater and match replays](/docs/notes/theater-replays) and the [Theater engine reference](/docs/notes/engine-theater).
