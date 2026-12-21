# Theater mode & match replays guide

Watch a saved match in 3D, jump to bookmarked highlights or share a replay
from MJOLNIR Theater. You can also open a replay from the Hub through the
MJOLNIR Launcher.

## What you need

- **MJOLNIR Core Modpack** with **MJOLNIRTheater 0.4.1** and **MJOLNIRLobby 0.50.1** for the in-game CU5 browser.
- **MJOLNIR Launcher 0.30.0** or newer to browse recordings across save profiles.
- **Hub account** paired in the Launcher (only required to upload replays — anyone can download public replays).

## Find a saved film

Open **Multiplayer → Theater** or use the **MJOLNIR** panel at the bottom
right of the main menu. Look for **Saved Films / MJOLNIR** above the title.
The **Theater** entry on the left side of Halo’s main menu opens Halo’s
own film browser.

Choose **All Films**, clear any search and select **Refresh**. This view
includes Firefight and campaign recordings. **Multiplayer** and **Forge**
filter the list to their respective modes.

![MJOLNIR Theater with the filters above the recordings and the selected film’s details and actions on the right.](images/controller-theater.jpg)

Use **LB/RB** or **Page Up/Down** to move between the list, actions and
filters. Press **Y** to search by map, filename or date. Choose a row with
**A**, **Enter** or a click, then choose **Play Film**. **View+X** or
**F7** moves focus to **Share to Hub**. Activating that button publishes
the selected film to the [Theater Replays](/replays) catalog.

The browser lists up to 64 recent recordings, newest first. When the
results span two pages, select **Older Films** at the bottom or **Newer
Films** at the top. Both work with **A**, **Enter** or a click. You can
search by a map’s display name, such as **Plague Ship**, or its scenario
code, such as `sur_plagueship`.

### If a recording is missing

Restart Halo after updating both mods. The in-game browser checks the
current save profile and the default profile. On Steam, look under
`%LOCALAPPDATA%\Meteorite\Saved`.

| Folder | What belongs there |
| --- | --- |
| `PersistentDownloadDir\SavedFilms` | Completed CU5 recordings ending in `.filmhce` |
| `BlamData\autosave` | Raw `.film` recordings, including replays installed from the Hub |

Leave the files in place. Theater reads the first block to build the list,
then unpacks and verifies the full recording when you play or share it.
Renaming an archive to `.film` will prevent it from opening. Temporary
files and `.film-unreal` companions do not appear as separate recordings.
For an earlier recording or one in a different profile, use
**Saved Theater Replays** in the launcher.

## How automatic recording & compression work

**Recordings stay on your PC by default.** The shared copy omits the recorder's computer
and login details. Anyone can download a published film and see gameplay, player names,
game identifiers and any included bookmarks. Review the recording and labels first.
The launcher lets you leave out bookmarks. In the in-game browser, select **Share** a
second time on the same recording within eight seconds to publish it.

To share eligible public games automatically, enable **Auto-attach small replays to the Hub**
in the Theater settings. After updating, choose this setting again if you want automatic sharing.

Halo Reach's simulation engine (`HaloSimulation_tag_release.dll`) records deterministic simulation tick streams (`.film`) into `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave` (or `%LOCALAPPDATA%\Meteorite\Saved__mj<N>\BlamData\autosave` for multi-instance profiles; `.temp`, `.film-unreal`, and `.bookmarks.json` sidecars are automatically ignored during scans) instead of video frames. Because `.film` files store player inputs and simulation deltas, compressing them with gzip shrinks multi-megabyte captures by **10×–26×** — for example, a 12-minute Blood Gulch match (`2.13 MiB` raw, `44,296` ticks) compresses `19.07×` to **`114.4 KiB`**, and a 24-minute Blood Gulch match (`8.12 MiB` raw, `86,859` ticks) compresses `26.64×` to **`312.2 KiB`**. When `auto_record_matches = true` (default), `mjolnir_theater.dll` reversibly hooks `g_game_systems` slots `dll+0x83a648` (`simulation_initialize_for_new_map` `0x4d7570`, guaranteeing `game_globals + 0x1db = 1` on Campaign, Firefight, Multiplayer, and Forge while `film_mode == 0`) and `dll+0x83a650` (`simulation_dispose_from_old_map` `0x4d9150`, finalizing `.temp` → `.film` cleanly across back-to-back matches).

When a match ends (`game_over`), `MJOLNIRTheater` compresses the finalized film in the background with RFC 1952 gzip inside `mjolnir_theater.dll` and picks one of three upload tiers:

| Compressed size (`.film.gz`) | Match conditions | What happens at match end |
|---|---|---|
| **`<= 4 MiB`** (`4,194,304` B) | Public match, at least **30 seconds** long, auto-upload enabled | Automatically compressed, SHA-256 hashed, and **attached to the Hub match page**. |
| **`4–24 MiB`** (or private / short / auto-upload off) | Valid match under the 24 MiB ceiling | Saved in `%LOCALAPPDATA%\Meteorite\Saved\BlamData\autosave`. Choose **Share Replay** in Post-Game to attach it manually. |
| **`> 24 MiB`** | Exceeds `25,165,824` B compressed | **Local-only** — kept on your PC for Theater playback; Hub uploads above 24 MiB are refused. |

Every public match with an attached replay displays a gold **Replay** badge in the match list (`/matches`) and a full **Theater Replay** card on its match detail page (`/matches/<id>`), showing file sizes, download count, and every highlight bookmark.

## In-game Theater HUD & controls

The saved film HUD shows your camera, upload status and a timeline with cyan kill markers and gold multi-kill and objective markers. Its prompts change with the active input device.

| Action | Controller | Keyboard |
| --- | --- | --- |
| Previous / next highlight with pre-roll | LB / RB | `[` / `]` |
| Slower / faster | D-pad Down / Up | − / + |
| Pause / resume | A | P or Space |
| Cycle first-person, following, orbiting and flying cameras | Y | F6 |
| Hide or show HUD | X | H |
| Share the playing film publicly | View+X twice | F7 twice |

Playback speeds are 0.25×, 0.5×, 1×, 1.5×, 2× and 3×. The left stick stays available to the camera. The pause menu suspends playback shortcuts.

To share, wait for the visible prompt, release the button, then repeat the shortcut within four seconds on the same device. The game checks that the same saved film is still playing. Let the prompt expire to cancel. An ordinary match, a paused menu or a FlyCam session cannot start a share with F7.

You can customize `auto_record_matches`, `share_public_replays`, `auto_upload_max_mb` (up to 24 MiB), `bookmark_kills`, and `bookmark_preroll_secs` in **Launcher → Mods → MJOLNIRTheater → Settings**.

## Sharing large or private replays from Post-Game

Post-Game shows the compressed size of an eligible local replay and a **Share Replay** button. **View+X** or **F7** focuses that button. Press **A** or **Enter**, or click **Share Replay**, to start the upload. This attaches the replay to the match.

## Opening saved films from the Hub

1. Open a replay on [Theater Replays](/replays) or a match page carrying the **Replay** pill.
2. Preview its **Highlight bookmarks** and click **Open in Theater** (`mjolnir://replay/<id>`).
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
