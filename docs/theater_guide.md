# Theater mode & match replays guide

Watch any multiplayer match back in full 3D Theater, jump straight to kills and multi-kills using automatic highlight bookmarks, share compressed `.film.gz` replays on match pages, or install another player's match film in one click through the MJOLNIR Launcher.

## What you need

- **MJOLNIR Launcher** (`v0.28.0+`) with **MJOLNIR Core Modpack** enabled (`MJOLNIRTheater` + `MJOLNIRLobby`).
- **Hub account** paired in the Launcher (only required to upload replays — anyone can download public replays).

## How automatic recording & compression work

Halo Reach's simulation engine (`HaloSimulation_tag_release.dll`) records deterministic simulation tick streams (`.film`) into `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (or `%LOCALAPPDATA%\Meteorite\Saved__mj<N>\BlamData\autosave` for multi-instance profiles; `.temp`, `.film-unreal`, and `.bookmarks.json` sidecars are automatically ignored during scans) instead of video frames. Because `.film` files store player inputs and simulation deltas, compressing them with gzip shrinks multi-megabyte captures by **10×–26×** — for example, a 12-minute Blood Gulch match (`2.13 MiB` raw, `44,296` ticks) compresses `19.07×` to **`114.4 KiB`**, and a 24-minute Blood Gulch match (`8.12 MiB` raw, `86,859` ticks) compresses `26.64×` to **`312.2 KiB`**. When `auto_record_matches = true` (default), `mjolnir_theater.dll` reversibly hooks `g_game_systems` slots `dll+0x83a648` (`simulation_initialize_for_new_map` `0x4d7570`, guaranteeing `game_globals + 0x1db = 1` on Campaign, Firefight, Multiplayer, and Forge while `film_mode == 0`) and `dll+0x83a650` (`simulation_dispose_from_old_map` `0x4d9150`, finalizing `.temp` → `.film` cleanly across back-to-back matches).

When a match ends (`game_over`), `MJOLNIRTheater` compresses the finalized film in the background with RFC 1952 gzip inside `mjolnir_theater.dll` and picks one of three upload tiers:

| Compressed size (`.film.gz`) | Match conditions | What happens at match end |
|---|---|---|
| **`<= 4 MiB`** (`4,194,304` B) | Public match, at least **30 seconds** long, auto-upload enabled | Automatically compressed, SHA-256 hashed, and **attached to the Hub match page**. |
| **`4–24 MiB`** (or private / short / auto-upload off) | Valid match under the 24 MiB ceiling | Kept locally in `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave`; offered as an **optional manual share** via **SHARE REPLAY** in Post-Game or **`F7`**. |
| **`> 24 MiB`** | Exceeds `25,165,824` B compressed | **Local-only** — kept on your PC for Theater playback; Hub uploads above 24 MiB are refused. |

Every public match with an attached replay displays a gold **Replay** badge in the match list (`/matches`) and a full **Theater Replay** card on its match detail page (`/matches/<id>`), showing file sizes, download count, and every highlight bookmark.

## In-game Theater HUD & controls

While watching a Saved Film, the `WBP_MJOLNIRTheater` HUD displays your active camera class, compression/upload tier status, a bottom timeline scrubber with color-coded highlight ticks (cyan for kills, gold for multi-kills and objectives), and key hints:

| Key | Action | What it does |
|---|---|---|
| **`[`** | Previous bookmark | Jumps backward to the previous highlight with a **3-second pre-roll** (`3 * tick_rate` ticks) `[traced]`. |
| **`]`** | Next bookmark | Jumps forward to the next recorded kill, multi-kill, or objective highlight `[traced]`. |
| **`-` / `+`** | Playback speed | Steps between `0.25x`, `0.5x`, `1.0x`, `1.5x`, `2.0x`, and `3.0x` (CU4 engine clamp `[0.0, 3.0]`) `[traced]`. |
| **`P`** | Pause / Resume | Toggles deterministic simulation playback pause (`Category 4` subtype `1`) `[traced]`. |
| **`F6`** | Cycle camera | Steps through `FirstPerson` (`3`), `Following` (`0`), `Orbiting` (`1`), and `Flying` (`2`) via `c_saved_film_director` (`0x219b90`) `[traced]`. |
| **`F7`** | Share replay | Manually announces and uploads the current/last replay (even in the `4–24 MiB` tier). |
| **`H`** | Hide / Show HUD | Toggles the `WBP_MJOLNIRTheater` overlay cleanly for screenshots and machinima. |

You can customize `auto_record_matches`, `auto_upload_replays`, `auto_upload_max_mb` (up to 24 MiB), `bookmark_kills`, and `bookmark_preroll_secs` in **Launcher → Mods → MJOLNIRTheater → Settings**.

## Sharing large or private replays from Post-Game

If a replay lands between **4 MiB and 24 MiB** (or came from a private lobby), the Post-Game screen (`WBP_MJOLNIRPostGame`) shows its compressed size in the **Theater Replay** bar along with a **SHARE REPLAY** button. Clicking **SHARE REPLAY** (or pressing **`F7`**) triggers the background upload without freezing the menu.

## Opening saved films in-game or from the Hub

1. Open **THEATER** directly from the Main Menu or Lobby (`WBP_MJOLNIRTheaterBrowser`) to browse local films, filter by category or bookmark state, play films immediately, or share any `.film` directly to the [Theater Replays](/replays) catalog (`F7`).
2. Or open any replay on [Theater Replays](/replays) or a match page carrying the **Replay** pill, preview its **Highlight bookmarks**, and click **Open in Theater** (`mjolnir://replay/<id>`).
3. The MJOLNIR Launcher opens the **Theater Replay** modal, verifies the SHA-256 digest and gzip stream cleanly (with a `256 MiB` decompression safety cap), writes the `.film` + `.bookmarks.json` into `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (also scanning legacy `%LOCALAPPDATA%\HaloCampaignEvolved\Saved\SavedFilms` for existing installs), and lets you click **Install & Launch Game**. Installed and locally recorded films also appear under **Launcher → Tools → Saved Theater Replays**.

## Inspecting, packing, and replaying `.film` files offline

For offline inspection, player-roster decoding, deterministic `SimulationWorld` playback, or manual archiving of `.film` files (`0x1f9b8`-byte BLF header + bitstream), `blam-cli` includes four `sim replay` subcommands:

```powershell
# Inspect BLF header, gzip compression ratio, decoded player roster, and Hub tier
cargo run -p blam-cli -- sim replay inspect path\to\match.film

# Deterministically replay every recorded tick inside blam-sim::SimulationWorld
# Supports --staging <dir>, --max-ticks <n>, --speed <0..3>, --seed <u32>, and --json
cargo run -p blam-cli -- sim replay play path\to\match.film --verify-determinism

# Gzip to .film.gz, verify SHA-256, cap bookmarks at 256, and emit Hub metadata JSON
cargo run -p blam-cli -- sim replay pack path\to\match.film --match-id a1b2c3d4e5f60708 --map-code BGL --game-type slayer

# Generate a CU4-spec synthetic demo .film for offline testing
cargo run -p blam-cli -- sim replay synth demo.film --ticks 180
```

For lower-level CU4 reverse-engineering details (`Host[43]`, `Embedded[5]` Category-4 commands, and Saved Film RVAs), see [Theater and match replays](/docs/notes/theater-replays) and [Theater & Saved Film engine reference](/docs/notes/engine-theater).
