# MJOLNIR Launcher

Tauri 2 + React + TypeScript. Installs and manages mods for Halo Campaign Evolved.

```bash
pnpm install
pnpm tauri dev
```

## Language

**Launcher settings → Launch → Launcher language** changes the interface immediately.
Choose **Use system language** to follow the Windows display language again. The web
preview falls back to the browser's language. Press **Ctrl+K** and search for
**language**, **idioma**, **English** or **español** in either interface.

Halo's text language controls the in-game menus, HUD and results by default. Once
MJOLNIRCore is installed, change this separately in **My Mods → Mod settings →
MJOLNIRCore → In-game language**, save and restart Halo. Neither switch changes Halo's
own language. The [translation guide](../../tools/localization/README.md) covers both
catalogs, adding a language and checking longer text.

## Finding things

The launcher has one Launch Game button. It lives on the Home artwork and
moves to the sidebar everywhere else. The sidebar switches to icons in
narrow windows. Press **Ctrl+K** to jump to a page, installed content,
a map or a recent Hub release. Use the arrow keys and Enter to select a
result or Escape to return.

| Area | Views | What to do here |
| --- | --- | --- |
| Play | Home, Multiplayer, Theater | Launch, choose play options, see community releases, join a lobby or manage recordings |
| Modding | My Mods, Browse Hub, Tools | Change the active profile, load order or script settings, discover community content and install companion apps |
| Manage | Game settings, Updates, Launcher settings | Edit display and audio, update installed software, choose the launch method and game folder or review crash reports |

The bell opens pending crash, sign-in and update notices. Opening a notice
does not send a report. **Launcher settings → Support** keeps the crash
history, and **About** shows the launcher version, installation details
and font and icon licenses.

**My Mods → Content mods** shows load positions in the active profile.
Lower entries take priority. Search by name, slug, category, map code or
author, or filter for updates, conflicts and enabled state. Clear filters
before reordering so you can see all affected neighbors. **Script mods**
controls UE4SS scripts. **Mod settings** appears when an installed mod
declares a settings schema in `mod.json`.

**Multiplayer → Install multiplayer** sets up UE4SS, Core, Level Loader,
Lobby, HUD, the shared CE runtime and the official CE maps in the selected
game folder. The separate **Install Halo 2 maps** button also sets up
the prerequisites. Community maps install individually from **Browse Hub →
Maps** or in game when a lobby requires them.

If the maps remain after uninstalling the mods, **Updates → Update all**
restores the missing requirements and registers the maps again. When
mods are set aside for protected play, choose **Restore Mods** first.
If scripts are paused, choose **Enable UE4SS** to use multiplayer again.

A `mjolnir://join/<lobby>` link opens Multiplayer. So does
`mjolnir://look/<code>`, which hands a shared look to the game's Armory
([docs/armory.md](../../docs/armory.md)) and starts the game if needed; the
look is previewed there, not equipped.

## Game settings

Start Halo once so it creates `GameUserSettings.ini`. The editor reads
`%LOCALAPPDATA%\Meteorite\Saved\Config\Windows` on Steam and
`...\Config\WinGDK` on Game Pass, including the Xbox package's
`LocalCache\Local` location. The edition picker appears when more than
one location is available. The folder icon reveals the selected file.

- **Display** controls window mode, preset or custom dimensions, frame cap,
  VSync and dynamic resolution. Borderless mode may use the desktop size.
- **Graphics** sets an overall quality level or individual scalability groups.
- **Audio** controls master volume, menu music, menu effects and the screen
  reader settings available in the file.

Drafts survive navigation in the current launcher session. Close Halo and
choose **Save changes** to apply them on the next launch. The editor
updates only supported values already present in the relevant INI sections.
It preserves unrelated lines, comments, key spelling and line endings.
It checks the file revision before writing. If the game changed it, reload
and review the new values before saving.

Each save keeps the preceding file as
`GameUserSettings.ini.mjolnir-launcher.bak` in the same directory.
**Restore previous** swaps the entire file with that backup, including
any unrelated settings saved by the game. Restoring again undoes the swap.

## Theater

**My recordings** shows films from the default and alternate `Saved_*`
profiles on Steam and Xbox. It reads both `BlamData\autosave\*.film`
and CU5's `PersistentDownloadDir\SavedFilms\*.filmhce` under each profile,
plus the legacy `HaloCampaignEvolved\Saved\SavedFilms` folder. Use **Save
folder** to narrow the list. Select a title to see the path and bookmarks.
The folder name stays local. Identically named recordings from different
profiles remain separate.
Use **For this build** to hide older incompatible recordings. A CU4 film
cannot be opened by this launcher on CU5. It remains available to inspect.

Choose **Play** to open a compatible recording in Halo. The first time,
close Halo and choose **Enable & play** to install the bundled MJOLNIRReplay
script. You can disable it in **My Mods → Script mods**. Use modded play
with the Lobby, Level Loader and Theater mods and the matching map installed.
The launcher runs its normal update checks. If Halo is already open, return
to the main menu alone. Finish sign-in and wait for shaders to compile.
You can cancel the request until the game starts loading the map.

Playback keeps the active save folder. The helper opens raw films in place.
For CU5 archives it plays a temporary copy of the inner film and removes
that copy on return to the menu. The CU5 playback setting applies to the
replay only. Nothing is published by Play.

**Community** lists public Hub films. Select one to review highlights,
then choose **Install in Theater** to save it or **Install & play** to
start playback after installation. Downloads are checked against the Hub's
SHA-256 and size metadata. A name collision leaves your recording intact
and uses a separate filename.

To share a recording, sign in and choose **Upload to Hub**. The launcher
checks and compresses the film locally. Review the public filename, size
and account. Bookmarks are optional and start unchecked. **Publish
recording** sends the reviewed film and selected metadata to the Hub.
Recordings can include player names, account IDs and private match activity.
Anyone can download a shared film during its retention period of up to 90
days. The Hub accepts up to six hours, 256 MiB raw and 24 MiB compressed.

**Recording settings** appears when the installed MJOLNIR Theater mod
provides its schema. Automatic recording, public match auto-attachment and
bookmark preferences belong to that mod. Changing them is separate from
manually publishing a film. See [Theater replays](../../docs/theater_replays.md).

## Launch and updates

**Launch Game** checks multiplayer locally on every new modded launch with
UE4SS active. Choose **Repair and launch** to install missing Core, Level
Loader, Lobby and HUD scripts from the signed set and restore the shared CE
runtime in your current profile. Disabled requirements are switched on.
You can cancel before anything changes. The launcher rechecks the result
before starting Halo. Individual maps, Forge, Theater and diagnostic tools
are separate choices. This repair skips protected play and running games.

The update manager (`src/updates/useUpdates.ts`) normalises all five sources
into one list of items, each carrying how to apply itself. It applies them
sequentially — they write to the same game directory — with the launcher's own
update last, because that one restarts the process.

**Launch** checks first (`src/launch/PreflightProvider.tsx`, Rust side in
`src-tauri/src/preflight.rs` and `unsupported.rs`): updates to the installed
code mods, runtime and hub mods, the installed files against the hashes
recorded at install, and active mods outside the multiplayer set. Enabled
maps, their dependencies, saved layout requirements and approved runtime
mods can stay. The launcher offers to set the others aside until the game
exits. Uncheck that option for single-player. Lobby requests a background
file check through `--check-updates` before it lets you host or join. The
first check reads the active map files and, on recognized builds, the
game's containers. This can take several minutes. Repeat checks reuse
verified files until they change. The in-game prompt can open
`mjolnir://update` to update and restart
([docs/update_check.md](../../docs/update_check.md)).

**Launcher settings → Launch** picks which copy of the game to start, Steam
or Game Pass, and shows where each was found. The mods in that copy's folder
decide how it starts on **CU5**:

- **Mods in the folder:** the game starts with Easy Anti-Cheat off
  (`-noeac`), from either store, ready for MJOLNIR lobbies. On Steam the
  launcher starts the client if needed and waits for sign-in. If that times
  out, finish signing in to Steam and try again.
- **No mods, or mods set aside:** the game starts through its store with
  Easy Anti-Cheat on.

For Firefight and other protected modes, open the play mode below the Home
artwork and select **Set Aside Mods for Protected Play**. Review the file list
there if needed. To return to MJOLNIR, choose **Restore Mods**.

If the launcher cannot find the game, set its folder under **Launcher settings
→ Installation**. **Use a specific EXE** on the Launch page is for any other
copy, and always starts with Easy Anti-Cheat off.

## How the hub side is put together

| Layer | Where | What it does |
| --- | --- | --- |
| Community UI | `hub/src/kit` | Cards, galleries, ratings, reviews, comments, release lists, profile summaries — the same components mjolnircore.com renders |
| API client | `hub/src/kit/client.ts` | Typed calls; the launcher supplies a Tauri transport (`src/hub/client.ts`) |
| Local library | `src-tauri/src/hub.rs` | Installs, profiles, load order, updates, integrity, pairing |

Two rules explain most of the structure:

- **The webview never holds a credential.** The `hub_api` command handles
  ordinary JSON requests. The replay uploader keeps binary data in Rust,
  checks the current account against the reviewed one and restricts the
  upload destination to the configured Hub.
- **Nothing installs unverified.** Content archives are hashed against the hub's record before
  they land anywhere permanent, every unpacked container's hash is recorded so a later verify can
  detect a cache that changed underneath, and any release signature that is present must verify
  against the key compiled into the binary. Code mods go further: they only ever install from the
  Ed25519-signed set (`keys/mod-signing.pub`).

Point the launcher at a local hub with `MJOLNIR_HUB_URL=http://localhost:3000/api/v1`.

### Forge packs and dependencies

Forge packs are content archives with a validated `forge_pack` catalog. Maps
use their ordinary `deps` list to request them. Dependency resolution chooses
a published release that satisfies the full range; bare versions such as
`1.0.0` are exact pins, and `^`, `~`, comparisons and comma-separated bounds
are supported. Unknown ranges fail instead of silently accepting any version.
Requirements persist in the local library, so disabling, uninstalling or
updating a pack cannot leave an enabled map with incompatible models.

The launcher writes the enabled catalogs to
`<ue4ss>/MJOLNIRForgePacks/installed.json` and native bindings to `installed.txt`
(`slug`, version, archive SHA-256 and tag, tab-separated, one row per block).
Only those generated files are replaced; adjacent authoring files stay intact.
Before launch it reads `Mods/MJOLNIRForge/layouts/*.mvar.packs`. A layout
accepts its saved release or a later one in the same caret line; when none is
installed the launcher downloads the newest of that line and enables it.
Layouts needing different lines of one pack are logged and the other mods
are still restored; move one conflicting layout aside.
Layout history is excluded.

While the game runs, map downloads may add previously absent Forge packs and
return their containers before the map's in the mount list. An installed pack
that needs a different version, repair or re-enabling requires a restart through
the launcher: mounting files cannot replace tags already in the simulation.
Neither path downloads executable code from a community pack.

## The rest of the Rust side

| Where | What it does |
| --- | --- |
| `src-tauri/src/game_settings.rs` | Edition selection, INI validation, staged writes and restore |
| `src-tauri/src/replays.rs`, `replays/upload.rs` | Local and public film libraries, manual uploads and `mjolnir://replay/<id>` installs |
| `src-tauri/src/maps.rs` | Installed map packs, and the one registration container in `Paks` rebuilt from all of them (`blam_pack::maps::rebuild`, the same code as `mjolnir level register`) |
| `src-tauri/src/forge_packs.rs` | Namespaced Forge catalogs, dependency ranges, and saved-layout fingerprint validation |
| `src-tauri/src/links.rs` | `mjolnir://mod/<slug>`, `mjolnir://map/<CODE>`, `mjolnir://join/<lobby>` and `mjolnir://look/<code>` links from the website, and `mjolnir://update` from the game (the scheme is registered in `tauri.conf.json`) |
| `src-tauri/src/preflight.rs` | What a launch checks first, and `--check-updates` for the game ([docs/update_check.md](../../docs/update_check.md)) |
| `src-tauri/src/hub/online.rs` | Multiplayer content and runtime checks for the active profile |
| `src-tauri/src/unsupported.rs` | Temporary moves and restoration of single-player mods, recorded in a ledger |
| `src-tauri/src/crash.rs`, `minidump.rs` | Crash reports: watches the folders UE's crash handler writes into, keeps the log, and sends a small bundle to the hub when the player says so; a slimmed dump follows only if the hub wants it and the player agrees again ([docs/crash_reports.md](../../docs/crash_reports.md)) |
| `src-tauri/src/transfer.rs` | Byte counts for the Updates screen's progress bars and speed graph |
| `src-tauri/src/tools.rs` | Companion tools such as the tag editor, installed on demand from their own manifests |
| `src-tauri/src/changelog.rs` | Release notes for the What's new dialog, from the hub's `/api/changelog` |

The game is found and started on Steam (`Meteorite/Binaries/Win64`) and on the
Xbox app (`Meteorite/Binaries/WinGDK`, started through `shell:AppsFolder`).

## Tests

```bash
pnpm install --frozen-lockfile
pnpm test:locales
pnpm build
pnpm test:ui
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

The UI tests use Edge on Windows. On other systems install Chromium with
`pnpm exec playwright install chromium`. Playwright serves the isolated
`tests/fixture.html` entry on loopback with mocked Tauri calls and sample
data. This entry stays out of the packaged application. The settings and
replay tests use temporary files and a local test server. They never run
Halo, edit a player's files or publish a recording.

The regular suite includes an isolated local HTTP fixture for Forge dependency
downloads; it verifies exact-release selection and refusal to replace a pack
under a running game without contacting the public hub or the installed game.

The end-to-end hub test is `#[ignore]`d because it needs the game installed, a reachable hub, and
a published mod:

```bash
MJOLNIR_HUB_URL=http://localhost:3000/api/v1 cargo test hub_install_round_trip -- --ignored --nocapture
```
