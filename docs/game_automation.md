# Driving the Game From Outside

**Status:** Working on CU4 (`2026.08.11.1121610.2-Rel-i343-Meteorite-2607-CU4`, Steam), which the tools have driven since 2026-08-18. First verified end to end on 2026-07-27 on CU2; the Hazards below say what changed. See [`build_lock.md`](build_lock.md).

Every experiment in this repository used to end at the same place: build the thing, then sit in
front of the game and type at it. Load a level, alt-tab, run a command, read a number off the
screen, write it down. That is slow, it is easy to get wrong, and it means no experiment can be
repeated cheaply enough to be worth repeating.

This is the fix. The game becomes something a tool can drive: launch it, start a mission, run
console commands, evaluate Lua inside the process, send keys and mouse, and take screenshots.

## The shape of it

Three transports, because no single one reaches everything.

| | Reaches | Where |
|---|---|---|
| **Bridge mod** | Lua and console commands inside the process | [`mods/MJOLNIRBridge`](../mods/MJOLNIRBridge/Scripts/main.lua) |
| **capture.ps1** | What is on screen | [`tools/mcp/game/capture.ps1`](../tools/mcp/game/capture.ps1) |
| **input.ps1** | Menus, anything needing real input (player movement unverified on CU4, see Hazards) | [`tools/mcp/game/input.ps1`](../tools/mcp/game/input.ps1) |

[`tools/mcp/game/game.mjs`](../tools/mcp/game/game.mjs) is the tools themselves.
[`server.mjs`](../tools/mcp/game/server.mjs) serves them over MCP and
[`cli.mjs`](../tools/mcp/game/cli.mjs) runs them from a shell. Both are thin, so anything one
can do the other can too — which matters when something breaks and you need to run a single
step by hand.

**Prefer the bridge over screenshots.** A value read by reflection is exact. A value read off
pixels is a guess about pixels, and the guess is usually right, which is what makes it
dangerous.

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

The tools find a Steam install from Steam's own library index. Set `MJOLNIR_GAME_DIR` for any
other; for the Xbox app (Game Pass) it is the install's `Content` folder, whose binaries are
`WinGDK`. `install-bridge.ps1` handles Steam (`Win64`) installs only.

`.mcp.json` registers the MCP server. Claude Code loads it at session start, so a session
already running will not see it until it restarts.

## The tools

| Tool | Does |
|---|---|
| `game_status` | Install, process, bridge heartbeat, current world and pawn |
| `game_launch` | Start it and wait until the bridge answers |
| `game_quit` | Close it |
| `game_display` | Window mode, or restore the user's own settings |
| `game_console` | A UE console command through the local `PlayerController` |
| `game_lua` | Evaluate Lua on the game thread, return what it printed |
| `game_travel` | `open` a level — see the hazard below |
| `game_screenshot` | Photograph the window |
| `game_input` | Drive the player from inside the game: key, hold, mouse button, `move` look, `release`, `wait` steps. `method: "sendinput"` goes through the desktop instead, for menus, and adds absolute `click` |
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

Run on 2026-07-27, in this order, all of it without touching the keyboard:

1. `game_launch` → Steam → title screen, bridge answering in about 90 seconds.
2. `game_screenshot` → the title screen, captured by `PrintWindow` **without stealing focus**.
3. `game_input` (`sendinput`) Enter, Enter → through login and into mission A30 from the resume slot.
4. `game_lua` → 37,409 loaded objects enumerated, pawn and world named.
5. `game_console` → `stat fps`, dispatched via the Kismet fallback, visible in the next capture.
6. `game_input` → fire and reload, and the HUD reflected it.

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

The capture path is worth calling out, and the 2026-07-27 reading of it was too generous.

**`PrintWindow` captures the UI layer only — the 3D scene comes back black.** Verified
2026-08-03 in a live A30 mission: the default capture returned a correct HUD (objective text,
reticle, radar, ammo) over a completely black frame, while `game_screenshot` with
`foreground: true` — the `CopyFromScreen` path — showed the actual forest, cliffs and weapon
model in the same instant. The D3D12 swapchain is not in what `PrintWindow` composites; Slate is.

This matters more than it sounds, because a black frame with a working HUD reads exactly like a
rendering failure in the game. It cost the custom-world investigation a documented "runtime-
spawned geometry does not render" dead end that was never real. **When a capture is meant to
show the world rather than the interface, pass `foreground: true`** and accept the focus steal.
`CopyFromScreen` needs the window genuinely frontmost; if the frame comes back showing desktop
or another window, send any `game_input` step with `method: "sendinput"` first to raise it, then capture.

Screenshots are for looking at the world. For anything countable, `game_lua` is exact.

Screenshots default to **800 px wide**, from a game launched at 1280x720. Cost scales with area,
so the difference between 800 and 1600 is four times the tokens for the same frame; 800 is still
comfortably enough to read HUD counters. Raise `max_width` for genuinely small text.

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
missions through the menus with `game_input` (`sendinput`): the resume slot is two Enters from launch, and
mission select is Campaign → New Game → difficulty → mission → two Enters through the skulls
screen (Enter is "start" there — Space toggles the hovered skull, so keep the cursor off
Bandana). That was CU2. **On CU4 the frontend menu's items ignore Enter and take only the
mouse** (2026-08-18): use `{"click":[x,y]}` steps, which place the cursor absolutely in
window-client pixels, so scale up from the 800 px screenshot. Relative `move` steps go through
pointer acceleration and miss. The two-PC harness signs in with Enter, a click at the window
centre, then Space (`SIGN_IN` in [`tools/remote/jip-test.mjs`](../tools/remote/jip-test.mjs)).

The multiplayer notes had already flagged `mjolnir_travel` as unverified and recommended
reusing the official campaign flow. This is that prediction coming true.

**Long work on the game thread freezes the game.** Walking every property of all 37,000 loaded
objects ran past three minutes and the game was unresponsive throughout. It recovers, and the
heartbeat keeps ticking because the poll thread is separate, but scans should be narrowed to
candidate classes first.

**A hung game thread fails fast.** The game window belongs to the game thread, so
`game_screenshot` and `game_input` refuse when the heartbeat shows that thread 15 s behind,
rather than block on it. A capture script still running after 20 s is killed, and an input
script 20 s past its own waits and holds. A bridge call returns as soon as the game process is
gone, rather than waiting out its timeout.

**`game_input` drives the player from inside the game by default.** The simulation reads each
frame's keys, mouse look and buttons through one virtual method in the exe, and that method empties
them unless the local player's viewport has focus. `native/test_input` hooks its vtable slot and adds
test input after that check: no OS input, no focus change, and the game can sit in the background.
It is for tests only. Nothing loads the DLL until `game_input` runs, and neither CI nor a release
builds it. Run `native/test_input/build.ps1`, then `scripts/install-bridge.ps1` with the game closed.
If the DLL is missing the tool fails; it never falls back to SendInput by itself. The reply counts
the simulation's reads during the call: zero means no simulation is running, or the hook is not on
the object it reads. This route reaches the player only: menus are Unreal widgets and never see it.
It was built from reading the exe, with an offline test against the exe on disk. It has driven
the player in real matches since the two-PC run of 2026-11-07, and `tools/bot` plays whole matches
through it.

**`method: "sendinput"` steals focus, and needs an unlocked machine.** It is for menus and other
screens that need the real cursor. Posted messages do not work and the window has to be in front.
Windows also refuses `SetForegroundWindow` to a process that does not already own the foreground, so
the tool taps Alt and attaches to the foreground window's input queue to get around it, retrying as
the window settles.

None of that helps if the workstation is **locked, on a screensaver, or a disconnected Remote
Desktop session**: the interactive desktop is switched away, `GetForegroundWindow` returns 0, and
no synthetic input can reach the game. RDP is the one that bites in practice — the session locks
on idle timeout, and since the automation is doing the work nobody is touching the machine to keep
it alive. Expect to hit this on any run longer than the timeout.
`game_input` reports this as a focus warning rather than pretending it worked. Screenshots keep
working throughout, because `PrintWindow` does not need focus — so a locked machine looks like
"I can see the game but cannot touch it".

**Whether SendInput moves the player is disputed.** A CU4 session on 2026-09-11 recorded it as
driving menus only. On 2026-11-04 real presses reached a player in a match
(`docs/re/ce_map_scripts.md`). What feeds the game's keyboard handler is still open, so a player who
does not move under `sendinput` says nothing about the map.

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
missions through the game's own menu with `game_input` (`sendinput`) clicks. Multiplayer maps start from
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
no sign-in runs. The two-PC tests' `signIn()` steps wait the same way before
they send keys.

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
