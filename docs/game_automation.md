# Driving the Game From Outside

Use the [MCP server](../tools/mcp/game/server.mjs) or the [CLI](../tools/mcp/game/cli.mjs)
to drive a developer copy of the game. Both call [the same tools](../tools/mcp/game/game.mjs).
A default launch renders offscreen with sound, splash screens and desktop prompts disabled.
It needs a GPU. The MCP does not reposition a window or write display settings for this launch.

| Task | Tool | Implementation |
|---|---|---|
| Read menus, select a button or check standings | `game_ui` | [MJOLNIRBridge widgets](../mods/MJOLNIRBridge/Scripts/game_ui.lua) |
| Move the player, look or fire | `game_input` | [In-game test worker](../native/test_input/mjolnir_test_input.c) |
| Inspect the world or issue a console command | `game_lua`, `game_console` | [Developer Bridge](../mods/MJOLNIRBridge/Scripts/main.lua) |
| Read an explicitly windowed game image | `game_screenshot` | Background window capture only |

These controls are for developer tests. Keep the developer Bridge separate from ordinary
multiplayer installations. The launcher's online checks still apply. See [build versions](build_lock.md).

## Setup

```bash
node tools/mcp/game/cli.mjs status
```

If it says the bridge mod is not installed, install MJOLNIRBridge from the launcher's **My Mods**
page (*Available to install*), or from a clone:

```powershell
.\scripts\install-bridge.ps1
```

That copies the mod into the game's UE4SS `Mods` folder, enables it in `mods.txt` above the
`Keybinds` entry that has to stay last, and creates the directory the bridge talks through.
Nothing shipped is modified; deleting the mod folder and its `mods.txt` line undoes all of it.
Re-run it after editing the Lua — UE4SS reads mods from disk at startup, so copy and restart is
the whole edit loop.

Set `MJOLNIR_GAME_DIR` to the desired install root. Pass the same folder to the installer
with `-GameDir`. The MCP matches the full executable path and rejects an invalid explicit
folder or multiple processes from that folder. With no override it uses the Steam library
index. Xbox app installs use the `Content` folder and `WinGDK` binaries. The installer
script supports Steam (`Win64`) only.

`.mcp.json` registers the MCP server. Claude Code loads it at session start, so a session
already running will not see it until it restarts.

## Offscreen playtest

Use Bridge 0.4.0 or newer. The following examples show the CLI spelling of each step.
Read the current screen before selecting an action. The title can be skipped by the lobby mod.

```powershell
node tools/mcp/game/cli.mjs launch save_suffix=_qa noeac=true
node tools/mcp/game/cli.mjs ui title
node tools/mcp/game/cli.mjs ui title start
node tools/mcp/game/cli.mjs ui menu
node tools/mcp/game/cli.mjs ui menu press "Campaign"
node tools/mcp/game/cli.mjs ui menu back
```

Use `noeac=true` only for the game's supported offline mod testing setup. The default flags
are `-RenderOffScreen -unattended -nosplash -nosound`. Steam and window placement options
are explicit visible launch requests. They cannot be combined with `offscreen=true`.
Use `wait_for_bridge=false` for an isolated profile without the developer Bridge.
A process starting does not guarantee that the menu or simulation is ready.

For a private developer match, verify the displayed rows as well as the saved match report.
Allow the HUD to refresh after each action.

```powershell
node tools/mcp/game/cli.mjs ui scoreboard show
node tools/mcp/game/cli.mjs ui scoreboard
node tools/mcp/game/cli.mjs ui scoreboard hide
node tools/mcp/game/cli.mjs input '[{"key":"W","hold":500},{"release":true}]'
node tools/mcp/game/cli.mjs ui postgame
node tools/mcp/game/cli.mjs ui postgame scoreboard
node tools/mcp/game/cli.mjs ui postgame
node tools/mcp/game/cli.mjs quit
```

`game_ui` takes `screen`, an optional `action` (default `read`), and a `label` only for
`press`. Replies contain tab-separated text from the current controller's active widgets.
The UI reader never fills in missing rows from disk. For a lobby-only visitor, expect
the no-results message with no standings or result tabs. Wait for the new screen after
sending a press. A sent event is not proof of a transition.

| Screen | Available actions beyond `read` |
|---|---|
| `title` | `start` once interactive and signed out |
| `menu` | `press` with the exact visible button label, `back` on the campaign submenu |
| `dialog` | `press` with an exact label after inspecting the prompt |
| `lobby` | `start`, `back` |
| `chat` | `decline` when the rules prompt is visible |
| `scoreboard` | `show`, `hide` through the HUD console command |
| `postgame` | `overview`, `scoreboard`, `timeline`, `vote1` through `vote4`, `start`, `lobby` when available |

If `shaders` has a positive count, wait for compilation before pressing a main menu button.
Missing, locked and ambiguous controls fail without sending desktop input.

## The tools

| Tool | Does |
|---|---|
| `game_status` | Install, process, bridge heartbeat, current world and pawn |
| `game_launch` | Start offscreen by default and wait until the Bridge answers |
| `game_quit` | Stop the input worker and request a normal exit. Force requires `force=true` |
| `game_display` | Window mode, or restore the user's own settings |
| `game_console` | A UE console command through the local `PlayerController` |
| `game_lua` | Evaluate Lua on the game thread, return what it printed |
| `game_travel` | `open` a level — see the hazard below |
| `game_screenshot` | Capture a readable game window in the background |
| `game_ui` | Read live widgets and activate named controls |
| `game_input` | Send key, hold, mouse button, look, release and wait steps directly to the player |
| `game_log` | Tail `UE4SS.log` |
| `mcc_pose` | MCC Halo 3's camera, read from MCC's memory (`mjolnir live mcc`), in Halo and Unreal units |
| `mcc_screenshot` | Photograph MCC's window |
| `match_view` | Put our FlyCam at MCC's camera (position, angles, field of view) and return both frames, ours first |

The MCC tools compare a converted Halo 3 map with the original. They only read MCC, so run MCC
with anti-cheat off and walk its player to the spot to compare. The one write is
`mjolnir live mcc --goto X Y Z`, which moves the local player's biped so its camera stands at that
Halo point (the biped then falls from there). `--yaw DEGREES` turns the view to that heading,
level (Halo's, from +x towards +y): it writes the heading MCC keeps 0x32CC past the `players`
array's elements, after checking that slot holds the current view's heading. A point inside a
wall or over the edge kills the player; wait for the respawn before the next `--goto`.
`--hold` with `--goto`, `--yaw` and `--pitch` places a still camera there instead, with no
HUD or weapon, and `--release` hands the view back. `--hold --fly` then flies it as FlyCam
does in our game, until End: while MCC has the focus WASD move, Space or E rise, C or Q
sink, Shift is faster and Left Alt slower, `]` and `[` change the speed, and the mouse
(the player's own view, which keeps turning while the camera is held) or the arrow keys
look. F9 prints the pose as a judge view line, with Unreal's position and angles for
FlyCam. The biped is held where it stood, so the keys cannot walk it off a ledge. Stop
the flight before a scripted `--hold`, or it moves the camera back.
`crates/blam-live/examples/mcc_find_f32.rs` and `mcc_poke_f32.rs` are how that slot was found:
search MCC's game state for a value, then write each copy and watch the pose. `match_view`
needs our game in a match on the same map. Near objects line up only when both games run the
same map variant, because Forge variants move the blocks. Distant terrain, skies and fog line up
regardless. The field of view defaults to 83° horizontal, MCC's default. That was measured on
Guardian by scaling our frame against MCC's until their edge maps correlated best: a sharp peak
at 1.00 with 83°, where the earlier 70° (taken from Sandbox's distant tower, sun and planet, all
near the middle of the frame) needed our frame scaled by 0.79. MCC's window is a little wider
than ours (800×412 against 800×450 at the same width), so crop ours to MCC's height about its
centre before comparing pixels. From the shell, `node tools/mcp/game/cli.mjs match_view` writes
`shot.png` (ours) and `shot-2.png` (MCC).

`game_lua` is the one that matters. Tag values, ammo, pawn state and loaded assets are all
reachable by reflection but not through any fixed command, so the useful shape is an eval rather
than a menu of verbs. Helpers are pre-bound: `mj.pc()`, `mj.pawn()`, `mj.world()`,
`mj.find(class)`, `mj.props(obj)`, `mj.name(obj)`, `mj.console(cmd)`. UE4SS reflection —
`FindAllOf`, `StaticFindObject`, `FName` — is there too. The sandbox persists between calls, so
a helper defined once stays defined.

Long scripts come from stdin:

```bash
node tools/mcp/game/cli.mjs lua --timeout=60000 < scan.lua
```

## The wire

UE4SS's Lua has no sockets, so the bridge uses files both sides can open, in
`<install>/Meteorite/Binaries/Win64/ue4ss/mjolnir-bridge/`. Length-prefixed bodies, LF only, so
a body can contain anything including the header delimiter:

```
mjolnir-bridge 1
id 42
op lua
bytes 17
--
print("hello")
```

The message travels over a named pipe, `\\.\pipe\mjolnir-bridge-<pid>`, which
`native/bridge/mjolnir_bridge.c` serves on a thread of its own (local clients only, one served
at a time; a caller arriving meanwhile waits its turn). The client writes one message and reads
one back. A round trip from `game.mjs` takes about 28 ms. The bridge's async loop takes the
request from the DLL's memory every 25 ms, runs it on the game thread and hands the answer back.
`game.mjs` and the remote agent (agent 14) use the pipe when the heartbeat names one, and the
files only when nothing was sent. Once a request is written, a failure is reported, never
retried, since the request may already have run.

Without the DLL, or for an older client, the transport is files: `request.txt` in,
`response.txt` out, checked every 100 ms either way, so a file call takes 100-150 ms. That route
is one caller at a time: two callers writing `request.txt` at once overwrite each other.

`status.txt` is the heartbeat, written about once a second, and its `pipe` line names the pipe
(`none` without one). The heartbeat is what makes failures legible: `now` is stamped by the poll thread and
`refreshed` by the game thread, so the gap between them says whether the game is hung, loading,
or fine. A caller that times out can tell the difference between "the mod is not loaded" and
"the game thread is busy", which are very different problems.

## What is verified

On CU5 the MCP started an offscreen game, activated the title screen, opened Campaign
by label and returned to the main menu. A private two-PC Wizard test used the same
widget reader in its test profile. After a player with eight kills left, the replacement
showed zero on both live boards and both post-game screens. In another round, the
replacement earned one kill, and each client showed exactly one.

For automated multiplayer or Forge tests after a fresh launch, let sign-in
finish before issuing `mjolnir_auto host`. MJOLNIRLobby presses start at the
**PRESS ENTER TO START** screen itself, as soon as the screen takes input
(`Scripts/title.lua`; it logs `title screen: pressed start`). Wait for
`MULTIPLAYER is on the main menu` in the current `UE4SS.log`;
`tools/remote/jip-test.mjs` also checks `signed_in` before hosting.
Starting from the title screen can load the Unreal world and its pawn while
the native simulation remains inactive, producing a black scene. This was
reproduced with an unchanged Roadworks installation on 2026-11-02; signing
in first restored normal play. See the [startup investigation](multiplayer_investigation_notes.md).

For a visible game, `game_screenshot` uses background capture. `PrintWindow` can
return a readable HUD over a black D3D12 scene. A blank background capture does not
establish that the game failed to render. Offscreen runs have no game window to capture.
Use the widget reader for the UI and reflection for numeric game state.

### Silent local video capture (experimental)

For a moving-camera study, `tools/mcp/game/record_game.py` records the visible game
client rectangle to a local MP4. It uses FFmpeg's `gdigrab` desktop source because
this game's D3D12 world is not reliably present in window-DC capture. It selects
the game's `UnrealWindow` by class and process, as `capture.ps1` does, and checks
that the window remains in the foreground at the same position and size. It
does not change OBS, stream, capture audio, or draw the pointer. The existing
MJOLNIRFlyCam F8 control hides the HUD and first-person rig for clean footage;
F8 again restores them.

Install the optional FFmpeg executable only in the ignored working directory,
then create a new destination for each take:

```powershell
python -m pip install --target .dream-loop/video-deps imageio-ffmpeg==0.6.0
New-Item -ItemType Directory -Force .dream-loop/video-test | Out-Null
python tools/mcp/game/record_game.py .dream-loop/video-test/shot-001.mp4 `
  --duration 10 --fps 60 --encoder h264_nvenc --start-delay 5 `
  --ready-file .dream-loop/video-test/shot-001.ready.json
```

Switch to the game during the five-second delay and leave it visible and in
front until recording ends. Use `--encoder libx264` on a machine without a
working NVIDIA encoder. An explicit `--ffmpeg` path or a PATH installation may
be used instead of `video-deps`. The optional ready file is created only after
the first encoded frame; a camera driver can wait for that file before starting
its path. Use a fresh ready-file name per take and confirm the recorder is still
running: a ready file left by an interrupted take is not proof of success.

Output and ready files must not already exist. The recorder writes a uniquely
named partial MP4 first and publishes the requested name only after FFmpeg exits
successfully and a frame can be decoded. Losing focus, minimizing, moving or
resizing the game stops the recording and leaves the partial file for diagnosis.
The foreground check runs every 50 ms, so it is not a privacy boundary: system
overlays or notifications can appear in the recorded rectangle, and a brief focus
change may be captured before detection. Review a clip before sharing. Check the
actual image and frame cadence; requested FPS is not a guarantee, especially for
4K GDI capture under load. A private TST beta test recorded a HUD-free moving
camera at 1280×720 with NVENC and a 30 FPS request; framing was inspected at
several points. Higher resolutions, sustained frame cadence and other display
configurations still need verification.

## Hazards

**`open` from the frontend menu crashes the game — and solo-to-solo travel does too.**
Verified: `EXCEPTION_ACCESS_VIOLATION` reading `0x1c`, a couple of minutes into the load.
`open` skips the setup the campaign flow performs. `game_travel` refuses from the frontend
unless forced, but the 2026-08-02 resize experiment hit the identical crash travelling
`open a30` from *inside* mission A15, so treat solo-to-solo travel as unsafe too. Start
missions from the game's own menus. The Bridge can activate the title, open Campaign
and list its enabled entries. An unavailable action stops the test. Record the screen
and add a typed widget action for it before continuing.

**Long work on the game thread freezes the game.** Walking every property of all 37,000 loaded
objects ran past three minutes and the game was unresponsive throughout. It recovers, and the
heartbeat keeps ticking because the poll thread is separate, but scans should be narrowed to
candidate classes first.

**A hung game thread fails fast.** Widget, capture and input requests refuse a game
thread more than 15 seconds behind the Bridge heartbeat. A normal quit reports a timeout
if the process remains alive. Confirm the target and any unsaved work before requesting
a forced close.

**Gameplay input.** Build `native/test_input/build.ps1` and run
`scripts/install-bridge.ps1` with that game closed. The test DLL is loaded on demand
and stays out of releases. It sends player controls directly to the simulation.
The reply reports simulation reads and how many carried test input. A positive count
by itself cannot establish that a player moved. Menu actions go through `game_ui`.
The MCP rejects `method=sendinput`, coordinate clicks and foreground captures.

**Do not judge player movement by `mj.pawn()`.** That is the UE pawn, whose location stays constant,
so it cannot show whether the player moved. Read the `BP_SpartansBipedActor_C` actor or the camera
instead.

~~There is no reflection-driven substitute yet.~~ **Superseded 2026-08-02:** there is one.
`BlamCampaignFlowGameSubsystem:SetAndBeginCampaign(Campaign, ScenarioName, Options)` starts a
mission from pure reflection — verified launching A15 from the frontend and traveling A15→A30
mid-mission on CU3. It validates assets synchronously and returns `false` instead of crashing
when a world is missing, which also retires the frontend-`open` hazard for mission starts. The
game's own hidden debug menu (`WBP_MainMenu:OnToggleDebugMenu`) drives the same path. See
[`multiplayer_investigation_notes.md`](multiplayer_investigation_notes.md) for the full recipe;
`mjolnir_mission` in `MJOLNIRMultiplayer` wraps it.

**Update 2026-10-21:** on CU4 (found 2026-08-19), from the frontend, `mjolnir_mission` is
accepted and the world loads, but the Blam session never comes up and the mission never starts
([`multiplayer_investigation_notes.md`](multiplayer_investigation_notes.md)); `mjolnir level
bake` prints the same warning. So the frontend hazard stands for cold starts: start campaign
missions through the game's own menu with `game_ui`. Multiplayer maps start from
MJOLNIRLobby (see "Matches and a second PC" below).

**Ammo is not in UE reflection.** Neither the pawn, the first-person weapon actor, nor any HUD
object holds the round counts the HUD displays; a scan for the literal reserve value across
every loaded object found nothing. It lives in the Blam simulation, consistent with tag payloads
being opaque blobs parsed natively. Read it from a screenshot, or find the native path.

**`game_launch` edits `GameUserSettings.ini`** to force windowed mode, because that is the only
lever that works whatever route the game starts by — Steam's `rungameid` URL is not a reliable
way to pass `-windowed`. The original is copied to `GameUserSettings.ini.mjolnir-backup` on the
first change; `game_display` with `mode: restore` puts it back.

**The Steam app id is 2806050**, per `apps/launcher` and Steam's own `appmanifest_2806050.acf`.
The README carried 2993530 for a while, which is a different app and gets "game not found" on
launch; it has been corrected.

## Matches and a second PC

MJOLNIRLobby answers `mjolnir_auto <verb>` at the console and writes its answer to
`native\auto_state.txt` in the mod's folder, so a script can host and join without anyone at
the menus: `state`, `host <CODE> <mode> [private]`, `public on|off`, `join [host]`,
`download <CODE>` and `install <CODE>`. `host` lists the game publicly unless given `private`,
and a listed game is joinable by anyone on the hub, so solo tests use `private`.

After every fresh launch, wait for the stock main menu before hosting.
MJOLNIRLobby presses start at **PRESS ENTER TO START** by itself, once a run,
unless **Skip the title screen** is off in its launcher settings
(`ue4ss\mjolnir-settings\MJOLNIRLobby.json`, `"skip_title_screen": false`).
A responsive bridge or a signed-in hub identity is not sufficient before
then: skipping the stock login/profile initialization can load the
Unreal map while the Blam mission never starts. `mjolnir_auto state` must report
`signed_in=1`; `host` refuses earlier requests without changing the map or
starting a countdown. The readiness flag survives MJOLNIR menu overlays and
post-game voting, and resets when the title screen becomes active again.
`remote.mjs signin`, `pc1.mjs menu` and `instances.mjs menu` wait for
`MULTIPLAYER is on the main menu`, and say whether MJOLNIRLobby pressed start.
Only if the menu has not come after 45 s do they press start themselves, with
the title screen's own click event, and only while the title takes input and
no sign-in runs. The two-PC tests use the same title event.

[`tools/remote/remote.mjs`](../tools/remote/remote.mjs) drives a second PC's game through
[`tools/remote/mjolnir-agent.ps1`](../tools/remote/mjolnir-agent.ps1) running there: status,
Lua, console, input, `mjolnir_auto` and files, over the LAN with a token (`MJOLNIR_REMOTE` and
`MJOLNIR_REMOTE_TOKEN`, or `%USERPROFILE%\.mjolnir-remote.json`). It also drives the player from
inside that game (`game-input`), reads its objects (`objects`), moves a player (`teleport`),
signs in (`signin`) and installs or removes hub mods through the launcher
(`launcher install|uninstall`); the script's header lists every command.

Two more tools build on these. [`tools/remote/instances.mjs`](../tools/remote/instances.mjs)
runs two to four copies of the game on one PC, each with its own saves (`game_launch`'s
`save_suffix`; see [`multi_instance.md`](multi_instance.md) in the repository).
[`tools/bot/`](../tools/bot/README.md) plays a match as a player, driving the in-game input
route along the map's navigation mesh.

The agent also brings that PC up to date through its own MJOLNIR launcher (agent 8). Run
`remote.mjs launcher update` with the game closed. It starts the launcher with WebView2's
debugging port (bound to 127.0.0.1), opens Updates and presses **Update all**, using
[`tools/remote/launcher.ps1`](../tools/remote/launcher.ps1). The launcher's own order applies:
it updates itself, restarts, then installs the core, the code mods and the hub mods. Progress is
read from the launcher's `--check-updates`. A launcher older than 0.17.0 can't answer that, so
for one of those the Updates screen is read until it has updated itself. The script never
presses Launch, because a launch puts back the released files of any code mod whose files
were replaced by hand, undoing a test copy. (Folders whose names start with `MJOLNIR` are never
set aside.) Afterwards,
one-off test files go on with `put` and `sync-mods.mjs` as before, and stay until the next
update. `launcher check` lists what is out of date without changing anything; `launcher status`
shows the installed version and the last run.
[`tools/remote/jip-test.mjs`](../tools/remote/jip-test.mjs) runs the two-PC join-in-progress
test end to end with both.
