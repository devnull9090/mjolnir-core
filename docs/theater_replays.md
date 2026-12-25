# Theater and match replays

**Status**: Implemented across `blam-sim` (`crates/blam-sim/src/theater/` including `film.rs`, `stream.rs`, and `runner.rs`), `blam-cli` (`sim replay synth/inspect/pack/play`), `native/theater/mjolnir_theater.dll` (RFC 1952 gzip, reversible `g_game_systems` auto-record/finalization hooks `0x83a648` -> `0x4d7570` & `0x83a650` -> `0x4d9150`, and simulation-thread `c_saved_film_director` vtable hook `0x882028` -> `0x38ded0` calling `0x219b90`), `mods/MJOLNIRTheater` (with `class_lifetime.lua` pinning & live-recording HUD suppression), `mods/MJOLNIRLobby`, UE 5.5 Widget Blueprints (`WBP_MJOLNIRTheater` + Post-Game `ReplayBar` compiled via `build_mjolnir_ui.py`), `hub` (`migrations/0031_match_replays.sql` + `/matches/replays` API + match badges/card), `apps/launcher` (`mjolnir://replay/<id>`, `ReplayModal`, `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` scanner, and the [Theater library and manual sharing flow](../apps/launcher/README.md#theater)), and CI / signed release workflows. Verified live in Halo Campaign Evolved CU4 on Blood Gulch: `g_game_systems` hooks armed, live match `.temp` finalized cleanly into `.film` on `LeaveGame`, native C11 gzip compressed `377,824` B to `21,813` B, `WBP_MJOLNIRTheater` & `WBP_MJOLNIRPostGame` `ReplayBar` rendered cleanly at 4K with `/Engine/Transient` class pinning, and offline `blam-sim` `--verify-determinism` replayed both the live capture (`5,273` ticks, `10` weapon shots) and 7 multi-player CU4 captures up to `86,859` ticks `[traced, data, live]`; multi-client live Hub WinHTTP upload still awaits multi-PC playtest verification `[inferred]`.

## In-game saved films

MJOLNIRLobby 0.50.1 and MJOLNIRTheater 0.4.1 list both raw films and
CU5 archives. Theater checks `PersistentDownloadDir\SavedFilms` and
`BlamData\autosave` under the active and default save folders, including
the packaged Xbox location. The selected profile takes precedence for
matching filenames. Other profiles remain available in the launcher.

The launcher and the native DLL share the `mjolnir-film` crate. Refresh
reads the archive directory and one block per film. Play and Share require
a complete inner BLF with a valid end marker. The simulation opens a
temporary raw film. The browser, bookmark reader and upload receipt use
the original path. Automatic match attachment still selects raw autosaves.

For a CU5 archive, **Play Film** checks the engine’s saved-film player
before starting travel. If it needs enabling, the browser changes the
in-memory setting for that replay and restores it when the launch fails
or you return to the menu. Browsing and sharing leave the setting alone.

Build the DLL with `native/theater/build.ps1` using x64 MSVC and stable
Rust. Run `python native/theater/test_archives.py` on Windows to exercise
the DLL with isolated save folders, incomplete films and cancellation.

## Match stamp

A film runs the match's inputs again. It does not record the game type's
exact variant, the host's settings (starting weapon, sprint, vehicles) or the
runtime pack, which holds the weapon tuning. MJOLNIRTheater 0.5.0 and
MJOLNIRLevelLoader 0.31.0 save them with each multiplayer film, except Forge:

1. As a match starts, on the host and every client, the loader notes the map,
   the game type and the settings line it staged (`match_stamp.txt`). A client
   that came in during the countdown or the match may have staged an earlier
   line, so the host tells each client what the match runs
   (`match_stamp_host.txt`), and that is what the client's film carries.
2. `mjolnir_theater.dll` takes the note as recording starts. After the match
   it adds the CE runtime version the launcher installed and writes
   `<film>.match.json` beside the film, once the film is on disk. CU5
   first writes a raw film to `BlamData/autosave`, packs it and deletes it,
   so that one is passed over.
3. When the film plays, the loader stages the same variant and settings.
   The lobby's current settings are never used for a film.

```json
{"v":1,"map":"BGL","game_type":"slayer","settings":"sprint=0;trait.primary_weapon=11","runtime":"1.37.0"}
```

A shared or unpacked film carries the same JSON as one last line after its
`_eof` marker, `#MJOLNIR-MATCH {...}`. The game ignores it. The Hub accepts
exactly this line there and no other text (`hub/src/lib/api/replay-privacy.ts`),
so the Hub must be deployed before a mod or launcher that shares it. The launcher adds it when it shares a film or unpacks a CU5
archive to play. A stamp can come from another player, so only the characters
the loader itself writes are accepted (`crates/mjolnir-film/src/stamp.rs`,
`match_stamp.lua`).

Films without a stamp play as before, under the map's own rules. So does a
film whose game type is not installed here; the log says so. When the
film's runtime version differs from the installed one, Theater says so under
its date and still plays it: the old pack's tuning is not brought back.

Checked on Steam CU5 with two copies of the game in one match (needle rifle
start, sprint off), with another weapon set in the lobby before playback.
The client's film, and the host's as a raw copy with the stamp at its end,
showed the match's six needles and kill, with both players where they had
been. The host's film without a stamp showed plasma pistols and the shooter
elsewhere. Six matches in a row, slayer and oddball in turn, each kept their
own stamp on both copies.

## Playback from the launcher

Launcher 0.30.0 indexes raw `.film` files and CU5 `.filmhce` archives
across the default and alternate save folders. **Play** keeps the selected
folder and file revision through launch checks. The opt-in MJOLNIRReplay
helper waits for a solo main menu, sign-in and shader compilation. It
temporarily enables CU5 playback for the film and restores the setting on
return to the menu. The launcher waits for an open film, active playback,
the expected tick count and an advancing clock. A map load alone does
not establish playback.

On Steam CU5, a 6 minute 29 second Blood Gulch film from another save
folder rendered and advanced through the last frame. A repeat run with
the bundled helper confirmed playback and restoration of the setting on
return to the menu. Use **For this build** to filter out incompatible
recordings. [Launcher instructions](../apps/launcher/README.md#theater)
cover setup, temporary archive extraction and optional sharing.

## Overview

Halo Reach's simulation DLL (`HaloSimulation_tag_release.dll`) ships a built-in Blam Saved Film subsystem paired with Unreal Engine (`Host[43]` `/Script/BlamSavedFilm` and `Host[25]` `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` in `HaloCampaignEvolved.exe`) `[traced]`. Rather than recording pixel video at runtime, **MJOLNIR Theater** hooks `g_game_systems` to record live Campaign, Firefight, Multiplayer, and Forge matches automatically into deterministic `.film` streams (`10×–26×` smaller with gzip — e.g., `2.13 MiB -> 114.4 KiB` on a 12-minute Blood Gulch match), layers kill/medal highlight bookmarking on top, attaches compressed replays to the Hub by size tier, and decodes & replays full `.film` bitstreams deterministically offline inside Rust (`blam-sim`).

## Size-tiered Hub attachment policy

When a match ends, `blam-sim` (`crates/blam-sim/src/theater/film.rs`: `evaluate_replay_upload_policy`) and `native/theater/mjolnir_theater.dll` (`mjolnir_replay_evaluate_upload`) classify the compressed `.film.gz` archive into one of three tiers:

| Tier | Compressed size (`gzip`) | Match requirements | Behavior |
|---|---|---|---|
| **Auto-attach** | `<= 4 MiB` (`4,194,304` B) | Public match, duration `>= 30s` (`30,000` ms), user upload opt-in enabled | Automatically announced (`POST /api/v1/matches/replays`, `auto_uploaded: true`) and uploaded in the background (`PUT /api/v1/matches/replays/{id}/file`). |
| **Optional manual share** | `> 4 MiB` up to `24 MiB` (`25,165,824` B) — or `<= 4 MiB` when private / `< 30s` / opt-out | Valid match replay within Hub cap | Saved locally; offered as a manual "Share Replay" upload (`auto_uploaded: false`, enforced by `413` if submitted as `auto_uploaded: true`). |
| **Local-only** | `> 24 MiB` | Exceeds `MAX_HUB_REPLAY_BYTES` | Kept purely on disk for local Theater playback; Hub refuses uploads above `24 MiB` with `413`. |

Replays stored in Hub R2 (`replays/<id>.film.gz`) carry a 90-day retention sweep (`REPLAY_RETENTION_DAYS = 90` in `hub/src/lib/api/replays.ts`) and keep up to `256` highlight bookmarks sorted by simulation tick.

## Highlight bookmarking & pre-roll seeking

During live gameplay, `mods/MJOLNIRTheater/Scripts/main.lua` listens to simulation incidents (`OnIncident_Event`) for kill, multi-kill, spree, and medal events and forwards them into `mjolnir_theater.dll` (up to `MAX_REPLAY_BOOKMARKS = 256`).

- **LB/RB** or `[` / `]` seeks to the previous or next bookmark with a three-second pre-roll by default.
- **D-pad Down/Up** or **−/+** steps through playback speeds. **A** or **P/Space** pauses or resumes.
- **Y** or **F6** cycles first-person, following, orbiting and flying cameras. **X** or **H** toggles the HUD.
- **View+X** or **F7** focuses Share in the browser or Post-Game. During playback, a second press on the same device within four seconds confirms the visible share prompt. The `share_playing` command checks the playing path again before starting a standalone upload. The [Theater guide](theater_guide.md) covers both sharing flows.

Live auto-recording uses reversible `.rdata` `g_game_systems` hooks in `mjolnir_theater.dll`: slot `0x83a648` (`simulation_initialize_for_new_map` `0x4d7570`) sets `game_globals + 0x1db = 1` when `auto_record_matches = true`, `game_mode` is playable (`1..=3`), and `film_mode == 0`, while slot `0x83a650` (`simulation_dispose_from_old_map` `0x4d9150`) increments atomic `finalized_matches` after `.temp` renames to `.film` in `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (and `Saved__mj<N>\BlamData\autosave` for multi-instance runs, filtering out `.temp`, `.film-unreal`, and `.bookmarks.json` sidecars). Live UE5 playback boot (`dll+0x214320`, `0x1f9b8`-byte `.film` header, `1.0 / tick_rate` scaling) is modeled from static CU4 analysis `[traced]`, while background WinHTTP upload uses `%APPDATA%\com.devnull9090.mjolnir-launcher\hub_auth.json` bearer credentials with `bcrypt.lib` SHA-256 verification `[inferred]`.

## CLI tooling & offline simulation replay (`mjolnir sim replay`)

You can inspect `.film` headers, extract full player rosters (`SavedFilmPlayerInfo` decoded from BLF header slot 0 and in-stream `c_simulation_queue` `kind = 9` `PlayerConfiguration` records), pack/evaluate uploads, synthesize CU4 demo films, or replay every recorded tick deterministically inside `blam-sim::SimulationWorld`:

```powershell
# Inspect header, gzip ratio, decoded player roster (gamertag, service tag, XUID, team), and tier
cargo run -p blam-cli -- sim replay inspect path\to\match.film

# Replay decoded SimulationUpdate, PlayerAction, and c_simulation_queue records inside SimulationWorld
cargo run -p blam-cli -- sim replay play path\to\match.film --verify-determinism

# Gzip-compress to .film.gz, compute SHA-256, evaluate size tier, and emit Hub announcement JSON
cargo run -p blam-cli -- sim replay pack path\to\match.film --match-id a1b2c3d4e5f60708 --map-code BGL --game-type slayer

# Generate a CU4-spec synthetic demo .film for offline testing
cargo run -p blam-cli -- sim replay synth demo.film --ticks 180
```

All commands share the single clean-room codecs and constants in `crates/blam-sim/src/theater/` (`SAVED_FILM_HEADER_BYTES = 0x1f9b8`, `DEFAULT_AUTO_UPLOAD_MAX_BYTES`, `MAX_HUB_REPLAY_BYTES`, `SavedFilmDocument`, `extract_players`, and `replay_film`).

## Hub API, match page, and launcher deep links

- **Migration**: `hub/migrations/0031_match_replays.sql` creates `match_replays` linked by `host_match_id` with `auto_uploaded`, `bookmarks_json`, `r2_key`, and `downloads`.
- **Routes** (`hub/src/lib/api/replays.ts`):
  - `POST /api/v1/matches/replays` — announces `host_match_id`, metadata, SHA-256, bookmarks, and tier (`lobbies:write` scope).
  - `PUT /api/v1/matches/replays/{id}/file` — verifies gzip magic bytes (`1f 8b`), exact byte count, and SHA-256 before writing R2 (`replays/<id>.film.gz`).
  - `GET /api/v1/matches/replays/{id}` — returns stored replay metadata and highlight bookmarks.
  - `GET /api/v1/matches/replays/{id}/download` — streams the `.film.gz` archive and increments `downloads`.
- **Match page**: `GET /api/v1/matches/{id}` (`hub/src/lib/api/matches.ts`) attaches `replay`, and `hub/src/app/matches/[id]/page.tsx` renders a **Theater Replay** card with file size, tick rate, bookmark count, **Auto-attached** / **Shared replay** badge, **Download .film**, and **`Open in Theater`** (`mjolnir://replay/<id>`).
- **Launcher**: `apps/launcher/src-tauri/src/links.rs` parses `mjolnir://replay/<id>` into `Link::Replay { id }` for direct Theater handoff. The Theater view lists local films and public Hub recordings. Its manual sharing dialog prepares the selected film locally, then publishes the reviewed recording on confirmation. Bookmark sharing is opt-in.

## History

- **2026-12-12 (live game test & HUD hardening)**: Added `class_lifetime.lua` pinning + live-recording suppression in `MJOLNIRTheater` and moved `Report.drawReplayBar` onto `Report` in `MJOLNIRLobby` to clear LuaJIT's 200-local limit; verified live in CU4 Blood Gulch (auto-record `.temp` → `.film`, `finalized_matches` increment, `377,824` → `21,813` B C11 gzip, `WBP_MJOLNIRTheater` + `WBP_MJOLNIRPostGame` `ReplayBar`, and `blam-sim` `--verify-determinism` replay with 10 live weapon shots) `[live, data]`.
- **2026-12-12 (auto-record & offline `.film` runner)**: Added reversible `g_game_systems` auto-record & map-dispose hooks (`0x4d7570` / `0x4d9150`), updated primary `.film` storage paths across native/Launcher/docs to `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (preserving `HaloCampaignEvolved\Saved\SavedFilms` only as legacy scan fallback), measured `10×–26×` gzip compression on real CU4 captures (`2.13 MiB -> 114.4 KiB`), and verified full `.film` bitstream + player-roster decoding and `--verify-determinism` replay across 7 multi-player CU4 captures up to 86,859 ticks `[traced, data]`.
- **2026-12-12 (release polish)**: Added simulation-thread `c_saved_film_director` vtable hook (`0x882028` -> `0x219b90`), verified `WBP_MJOLNIRTheater` & `WBP_MJOLNIRPostGame` `ReplayBar` asset compilation in UE 5.5, added Launcher Tools **Saved Theater Replays**, and wired `mjolnir_theater.dll` into CI and signed `release-mods.yml` `[traced, inferred]`.
- **2026-12-12**: Implemented end-to-end Theater match replays and size-tiered Hub attachment (`blam-sim`, `blam-cli sim replay`, `native/theater/mjolnir_theater.dll`, `mods/MJOLNIRTheater`, Hub `0031_match_replays.sql` + `/matches/replays` + match page UI, and `mjolnir://replay/<id>` deep link) `[traced, inferred]`.
