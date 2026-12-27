# Launch checks and multiplayer mods

Three pieces keep a player's game in step with what the hub ships, so a
fireteam is never split by versions or by somebody else's mods:

1. **The launch check.** Launch in the launcher checks for updates, checks
   the installed files, identifies active single-player mods, and only
   then starts the game.
2. **The in-game prompt.** At the main menu, the game asks the launcher what
   is out of date. If anything is, it offers UPDATE AND RESTART.
3. **Single-player mods.** The launcher offers to set these aside for a
   multiplayer session and restores them after Halo exits.

## What counts as out of date

`preflight::check` (apps/launcher/src-tauri/src/preflight.rs) asks four
sources side by side and reports each one it could not reach:

| Source | Compared | Out of date when |
| --- | --- | --- |
| The launcher (`check_launcher`) | this launcher's own version | `/api/releases/latest` (what the Tauri updater reads) names a newer one. A newer build on disk is not out of date. `MJOLNIR_LAUNCHER_LATEST_URL` points it elsewhere, for testing. |
| Code mods (`hub::code_mods_outdated`) | each MJOLNIR mod in `ue4ss/Mods` that is in the signed set: its own `mod.json` version | the signed set's version is newer. A newer version on disk (a development build) is not out of date. |
| Runtime bundle (`modpack_update`) | the cached runtime manifest | the bucket publishes another version |
| Hub mods (`hub::check_updates`) | each installed hub mod: the CE runtime pack and every map | the hub has a newer release, or a map's install is missing files (the same release again) |

The Updates screen asks the same sources. It judges code mods by this
launcher's install record, not by `mod.json`, so it can offer a few more.

## The launcher updates first

Any run that includes the launcher installs the launcher alone, first. The
updater plugin's NSIS installer (update mode) closes the launcher and starts
the new one, which checks again and installs the rest with its own code. So
a fix to how updates are installed reaches players before it is needed.

The run is handed over through `resume_after_update.json` in the launcher's
config folder, written just before the launcher installs and read (and
deleted) by the next launcher at startup (App.tsx):

- `{ "launch": true }` from a launch or the game's update link: the launch
  check runs again in update mode (as for `mjolnir://update`): it installs
  what is still out of date and starts the game.
- `{ "launch": false, "keys": [...] }` from the Updates screen: it opens
  Updates and applies the rest of what was selected, if still offered.
  If the player kept maps but lost UE4SS, the `modpack` key now restores
  the loader, multiplayer scripts and map list as a single repair. This
  includes requests passed along by older launchers.

It is never a replay: what is out of date is checked afresh. A failed
launcher install deletes the note, and a note older than an hour is ignored.

## A mods release waits for the launcher

Because the launcher updates first, a mods release only has to suit the launcher
players are offered, but it does have to suit that one. A launcher compiles in
its variant validator: `check_mglo` (apps/launcher/src-tauri/src/hub.rs) runs
`Variant::validate` from the `crates/blam-megalo` it was built with, and refuses
a mod holding a `.mglo` that validator cannot read. A mods tag built from newer
Megalo code can therefore ship game types that launcher refuses, and the launch
check has no way to launch out of date.

`mods-v0.44.0` did this on 2026-11-05. Launcher 0.21.0 refused 8 of its 13 game
types (`not modelled: number operand kind 1/6`), so players could start the game
from Steam but not through the launcher.

So `release-mods.yml` tries it first. Once `build-game-types` has written the
game types, it checks out the released launcher's tag and runs that tag's own
validator over every `variants/*.mglo`, through the `validate_mglo` example in
`crates/blam-megalo`. A refusal fails the job, naming each file and the error,
and the `release` job that signs and publishes never starts.

- **Released means offered to players.** The check asks `/api/releases/latest`,
  the endpoint the updater and `check_launcher` read, rather than taking the
  newest `launcher-v*` tag. A tag exists from the moment it is pushed, and its
  GitHub release goes public before the R2 upload that reaches players, so if
  that upload failed GitHub would show a fix players cannot get. A stale answer
  names the older launcher, so it can only hold a release back, and no answer
  stops the release as well.
- **When it fails, the launcher goes first.** Nothing was signed or published, so
  the mods tag can stay. Tag the launcher, wait for `/api/releases/latest` to name
  it (a minute or two after its release workflow finishes), then re-run the
  mods workflow, which checks against whatever is released by then:

  ```bash
  gh run rerun <run id> --failed
  ```

## The launch check

Every Launch goes through `launch/PreflightProvider.tsx`. So does a
`mjolnir://join` link that has to start the game. A join the running game
picks up skips it, since nothing can change under a running game.

1. If the game is already running, it launches at once. Steam only brings
   the game forward.
2. It runs `preflight_check` (above) and `preflight_verify` together.
   `preflight_verify` needs no network:
   - **runtime bundle:** each file against the cached manifest
     (`verify_install`). The player's own config files are skipped.
   - **hub mods (maps, the CE runtime pack):** a quick pass,
     `hub::verify_quick`. Hashing every map's containers on every launch
     read gigabytes, and it took minutes on a slow disk. The launcher keeps
     each cache file's size and modification time from when its hash was
     last known good (`verify_stamps.json`, written by every install and by
     the Library's full Re-check). A launch only looks those up, and reads a
     file only when either changed: it is re-hashed against
     `container_hashes`, and a mismatch is reported.
     - A file never stamped (installed before launcher 0.17.0) is stamped
       as it stands on first sight. Its download was hash-checked; from
       then on it is watched.
     - Missing files are always caught.
     - On this PC (25 hub mods, 248 cache files): 0.4 s, against 29 s for
       the full hash.

     The Library's **Re-check** still reads every byte
     (`hub::verify_installed`).
   - **code mods:** each file the release shipped against the hash recorded
     when this launcher installed it (`hub::code_mods_verify`, the
     record's `shipped` list). Files a mod writes into its own folder while
     the game runs (MJOLNIRBlamConsole's `native\status.txt`) are not looked
     at, so a mod that has been used does not read as damaged. Mods
     installed by a launcher before 0.17.0 have no list and are skipped, as
     is a mod whose `mod.json` names another version than the record.
   - **Multiplayer requirements.** For a new modded launch with UE4SS on,
     `hub::multiplayer` checks the map code mods even if a folder was
     deleted or never installed. It checks the script entry points, Lobby and
     Level Loader libraries, UE4SS registration and CE runtime cache and
     profile. It checks that the menu lists the maps enabled in that profile
     and that their level and registration files exist. **Update all** can
     restore missing components and rebuild the menu before the next launch.
   - **Paused scripts and protected play.** A paused proxy is verified under
     its `.disabled` name. Updates preserve the pause. The player chooses
     whether to enable UE4SS or launch without scripts. When files are set
     aside for protected play, Multiplayer and Updates offer **Restore Mods**
     and leave the game folder alone until the player accepts.
3. When nothing is found, it launches. Otherwise a dialog lists:
   - the updates;
   - the damaged installs (a repair reinstalls the same release);
   - single-player mods, with *Set these mods aside for this session* checked;
   - any source it could not check.

   **Repair and launch** restores missing multiplayer requirements after
   the regular updates, using the signed set and the Hub. Enabling existing
   files works offline. No optional maps or developer tools are added. The
   native launch path checks the requirements again just before starting.

   Otherwise the buttons are **Update and launch** (**Update the launcher** when the
   launcher is behind: see above) and **Cancel**. There is no launching
   out of date: one player on old versions splits the fireteam. When only
   single-player mods or unreachable sources were found, choose **Launch**.
   Uncheck the box for **Play single-player**. A join request requires the
   temporary move. Cancelling before launch keeps the files where they are.
4. The steps run one at a time, since they write to the same game folder,
   each with its download's bytes as they arrive. A failure stops the launch
   and offers **Try again**, which runs the whole check again.
5. When anything was installed, the installed files are checked again, item
   by item, before the game starts. A file that still differs offers
   **Try again** too.

After any repairs and Hub reconciliation, the native launch moves the
selected files, scans again and starts Halo. A failed move, recheck or
launch restores the files if Halo is closed. Local replay playback uses
its own helper and does not ask for a multiplayer join. A game started
directly from Steam still needs in-game approval for network play.

While it checks, the dialog shows every item it looks at as a live
checklist under one progress bar (`launch/Checklist.tsx`): the core, each
code mod, each hub mod's update, each hub mod's files, and the unsupported
mods scan. The backend reports each item as it is queued, started and
finished (`preflight-progress` events, `preflight::Step`). Hub mods are asked
about four at a time, and the active row stays scrolled into view. With the
quick file pass, the slowest part is waiting on the hub's answers.

Being offline never blocks a launch. A source that can't be reached is
listed, and Launch still works.

Paks gaps (a hub container deleted by hand) are not reported. `launch_game`
puts them back from the cache anyway (`hub::prepare_launch`).

## The in-game prompt

`mods/MJOLNIRLobby/Scripts/outdated.lua` runs from the main menu's poll in
`main.lua` and the identity loop. The menu polls every 1.5 seconds in the
frontend. The identity loop also checks for file changes during play.

- **When it checks.** A poll after a gap of more than 10 s starts a new
  visit: the first main menu after start, or the return from a match. A visit
  asks for a check unless the last answer is under 10 minutes old.
- **How it asks.** It writes `check` to `native\launcher_request.txt` and
  calls the native export `mjolnir_launcher`. The native half starts the
  launcher with no window: `--check-updates --out
  native\update_check.json`. The launcher writes the `preflight::check`
  answer there, whole (a temporary file renamed over it). The game polls for
  it and allows 15 minutes for a first scan on a slow disk. A network match
  waits for positive approval.
- **What it shows.** When there are updates or unsupported mods, it pushes
  a screen with the campaign-menu kit (`UI.push`, no cooked widget needed),
  once per visit when the menu is on top. A blocked multiplayer action can
  reopen the warning. It lists up to six updates and three single-player
  mods. Choose **UPDATE AND RESTART** or **OPEN LAUNCHER AND RESTART** to
  return to the launcher. **KEEP PLAYING SOLO** dismisses a mod warning
  without approving multiplayer. Update-only prompts offer **NOT NOW**.
  If a host tries to make a solo match public, the pause menu explains
  the refusal and the match stays private. Restart from the main menu.
- **UPDATE AND RESTART.** It writes `update` and calls `mjolnir_launcher`,
  which starts the launcher with the link `mjolnir://update`. That reaches a
  launcher that is already open too (the single-instance hand-over). The
  game quits 2.5 s later, from the frontend only: quitting from a match
  hangs.
- **In the launcher**, the link goes to Updates and runs the launch check in
  update mode:
  1. It waits for the game to close.
  2. It applies every update and repair without asking. It asks only when
     there are unsupported mods to move.
  3. It starts the game again.

The game reaches the network only through the launcher, which already holds
the signed sets' keys. The game process gains no network client.

### Launcher features

An older launcher would ignore both requests and open its window. So
`hub::record_exe_path` now also writes `launcher_features.txt` beside
`launcher_exe.txt`, one word a line: `check-updates`, `update-link`. The
native half starts the launcher for a request only when its word is listed;
otherwise the request fails with "the MJOLNIR launcher is too old". It is a
separate file because an older MJOLNIR Lobby reads `launcher_exe.txt` whole
as the path.

### The check's file

```json
{
  "checked_at": 1792825712,
  "items": [
    { "kind": "code", "id": "MJOLNIRLobby", "name": "MJOLNIRLobby",
      "installed": "0.14.0", "latest": "0.15.0", "release_id": null, "repair": false }
  ],
  "unreachable": ["the hub: ..."],
  "multiplayer_policy": 1,
  "multiplayer_allowed": false,
  "unsupported": [
    { "kind": "pak", "name": "z_Mod_P", "files": ["Meteorite/Content/Paks/z_Mod_P.pak"], "bytes": 123 }
  ]
}
```

`kind` is `launcher`, `core`, `code` or `content`. `release_id` is the hub
release to install, for `content`. MJOLNIR Lobby shows a kind it does not
know by its name alone.

The launcher includes `multiplayer_error` if a local check fails. Missing
results, an old policy and failed scans cannot approve multiplayer. An
unreachable update service is independent of the local file check.

## Which mods can stay in multiplayer

The scanner in `apps/launcher/src-tauri/src/unsupported.rs` uses the active
profile and the mount plan in `hub/online.rs`. Installing a gameplay mod
through the Hub confirms the download but gives it no multiplayer exemption.

- **Maps and required content.** The roots are enabled packs with a map
  code from the validated archive, the shared CE runtime and compatible
  Forge kits required by saved layouts. The launcher follows their transitive
  dependencies and checks that each is enabled and version compatible.
  Standalone content and unused kits are grouped by pack for the dialog.
- **Mounted files.** The check covers `.pak`, `.utoc`, `.ucas` and `.sig`
  files in Paks and its subfolders. Hub files must match the planned chunk
  number, pack, position and sidecars. The online check verifies the mounted
  data, cached table of contents, sound banks and installed map data against
  the SHA-256 hashes recorded at installation. It recreates the renumbered
  sidecars and compares their bytes. A live patch must match the release.
  The legacy registration container is eligible only on builds that use it.
- **Game files.** Steam build 27436018 and Xbox app build 1.117.4353.0 have
  separate lists of stock containers under `config/`. Steam also checks the
  game executable and simulation DLL. An unexpected stock container on
  these builds requires investigation in the game store. The launcher
  leaves stock files in place. Other builds retain the stock naming
  checks until their file lists are available.
- **Scripts.** Enabled UE4SS folders are checked against the installed
  records for Core, Level Loader, Lobby, HUD, Armory, Forge, HUD Color and
  Theater. Runtime helpers come from the cached UE4SS bundle. The check
  verifies shipped files while preserving user settings. Disabled folders
  stay in place. Developer tools and extra scripts require solo play.
- **Install selection.** The native Lobby writes its request alongside
  its DLL. The launcher checks that the destination for the response
  belongs to the same game install it scanned.

The separate protected-play scan keeps its own rules.

### How Lobby rechecks files

The first online check can take several minutes. The launcher reads files
outside the game process. After a successful scan it saves the expected
digest, volume, file ID, length, modification time and Windows change time
in `multiplayer_hashes.json`. A missing cache or changed record requires a
new read. Scripts and generated sidecars are checked on each scan.

The Lobby DLL watches the game's Meteorite folder with an asynchronous
Windows directory read. Lobby polls it during play and immediately before
online actions, including a network match start. Relevant changes or a
lost batch invalidate approval. A fresh launcher check must finish before
multiplayer can proceed. A clean result that raced a change is discarded.
This lets an approved live map install finish without reading the whole
game at every match. If monitoring fails, restart Halo. If the check finds
single-player mods, removing the files alone cannot clear that session.

**Moving aside** is a rename into
`<install>/MJOLNIR-set-aside/<unix time>/<same relative path>`:

- It stays on the game's own volume, so it is instant and cannot half-copy a
  large container. Nothing in the game reads that folder.
- Before each rename the launcher writes the move to `set_aside.json` in
  `%APPDATA%\com.devnull9090.mjolnir-launcher`. The outcome is
  logged to `set_aside.log` there.
- A file the game holds open is left in place and reported.
- Nothing is ever deleted.

**Moving back** happens three ways:

- **When the game exits.** `launch_game` starts a watcher whenever the
  ledger has entries. It waits up to 5 minutes for the game to appear, then
  for it to go.
- **On the next launcher start**, if the game is not running. This covers a
  launcher that was closed or crashed while the game ran.
- **Before every launch check**, with the `unsupported_restore` command, so
  the check sees the mods and no late watcher moves them back under the
  next game. Moves aside and back hold one lock, so two never overlap.

A move back that would land on a file of the same name (the player put the
mod back by hand) keeps the set-aside copy and its ledger entry, and says
so. Folders the moves emptied are removed with `remove_dir`, which only ever
removes an empty folder.

## Multiplayer approval

The November 21 playtest showed a guest firing faster with a weapon mod.
Players have also seen a guest jump higher on the host's screen. The
launcher and Lobby apply the same check to hosts and guests.

- **Joining and hosting.** You can browse FIND GAMES before verification.
  `Outdated.mpBlock` checks joins, public hosting and requests for private
  join codes. Launches from a website link and Discord
  use the native scanner. A local session with no remote players can keep
  single-player mods. A running game that reported extra mods needs a restart
  even if those files subsequently disappear.
- **Private fireteams and invites.** A network start waits for the host and
  every guest. Reports belong to a controller so two players with the same
  name are checked separately. Each side sends its verdict on change and at
  least every 20 seconds. `clean:1` is the current approval. Earlier versions
  that only report `clean` must update. A peer that reports extra mods or a
  failed check is sent back. Silence expires after 90 seconds. A pending
  launcher check has up to 240 seconds to finish.
- **Scope.** This checks ordinary installs using each player's own launcher
  and Lobby. Local installation records, the cache and peer reports are
  trusted. This does not inspect process memory. The host cannot independently
  verify remote files, movement or weapon timing. The Lobby relies on the
  other game to honor a removal.

## Testing

- On Windows, run `native/lobby/test-content-watch.ps1` to verify file
  notifications, overflow handling, ignored log writes and idle polling.

- `cargo test` in `apps/launcher/src-tauri`. The `unsupported` tests cover
  container scans, temporary moves, failed starts and non-overwriting
  restoration. The online tests cover dependency and runtime selection.
  `links` covers `mjolnir://update`.
- `lua5.4 tools/tests/test_outdated.lua`. It checks when the prompt asks,
  what it shows, that it shows once a visit and not over another screen,
  the update request and the approval rules. `test_lobby_startup.lua`
  and `test_lobby_net.lua` exercise network starts and report ownership.
- By hand: run `mjolnir-launcher.exe --check-updates --out check.json` and
  read the file.
