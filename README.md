<p align="center">
  <a href="https://mjolnircore.com">
    <img src="hub/public/logo-transparent.png" alt="MJOLNIR Core Logo" width="160" height="160">
  </a>
</p>

<h1 align="center">MJOLNIR Core</h1>

<p align="center">
  <strong>The Multiplayer Modding Framework for Halo Campaign Evolved</strong>
</p>

<p align="center">
  <a href="https://github.com/devnull9090/mjolnir-core/actions/workflows/ci.yml"><img src="https://github.com/devnull9090/mjolnir-core/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/devnull9090/mjolnir-core/actions/workflows/deploy-hub.yml"><img src="https://github.com/devnull9090/mjolnir-core/actions/workflows/deploy-hub.yml/badge.svg" alt="Deploy Hub"></a>
  <a href="https://github.com/devnull9090/mjolnir-core/blob/main/LICENSE"><img src="https://img.shields.io/badge/License-MIT-gold.svg" alt="License: MIT"></a>
  <a href="https://discord.gg/9gxYZsByW9"><img src="https://img.shields.io/badge/Discord-Join%20Community-5865F2?logo=discord&logoColor=white" alt="Discord"></a>
  <a href="https://store.steampowered.com/app/2806050/Halo_Campaign_Evolved/"><img src="https://img.shields.io/badge/Platform-Windows-0078D4?logo=windows&logoColor=white" alt="Platform"></a>
  <a href="https://www.unrealengine.com/"><img src="https://img.shields.io/badge/Engine-Unreal%205.5-313131?logo=unrealengine&logoColor=white" alt="UE5"></a>
  <a href="https://mjolnircore.com"><img src="https://img.shields.io/badge/Hosted%20on-Cloudflare-F38020?logo=cloudflare&logoColor=white" alt="Cloudflare"></a>
  <a href="https://tauri.app"><img src="https://img.shields.io/badge/Launcher-Tauri%202-24C8D8?logo=tauri&logoColor=white" alt="Tauri"></a>
</p>

<p align="center">
  🌐 <a href="https://mjolnircore.com"><strong>mjolnircore.com</strong></a> · 💬 <a href="https://discord.gg/9gxYZsByW9"><strong>Join Discord</strong></a> · 📦 <a href="https://mjolnircore.com/download"><strong>Download Launcher</strong></a>
</p>

---

MJOLNIR brings classic competitive multiplayer to Halo Campaign Evolved: all
**19 original Halo: Combat Evolved multiplayer maps**, **Slayer and Capture the
Flag**, and a framework for custom maps and content. The lobby also supports
Team Slayer, King of the Hill, and Oddball when the installed map and game variant
support them.

[Get multiplayer and read the FAQ](https://mjolnircore.com/multiplayer), download
the launcher, and join the community to play or create. The current alpha supports
up to 16 players, each on their own PC, and is tested on Windows with both the
Steam and the Xbox app (Game Pass) versions of the game. Steam and Xbox app
players can play together.

## Repository Structure

```
mjolnir-core/
├── mods/                        # UE4SS Lua mods
│   ├── MJOLNIRCore/             # Core runtime & UEHelpers library
│   ├── MJOLNIRLobby/            # MULTIPLAYER menu: host, find and join games, maps from the hub
│   ├── MJOLNIRLevelLoader/      # Runtime half of custom levels and converted CE maps
│   ├── MJOLNIRHud/              # Multiplayer HUD: kill feed, scoreboard, match chat
│   ├── MJOLNIRArmory/           # Armor, helmet and weapon skin editor, saved and shared looks
│   ├── MJOLNIRForge/            # Forge: the Monitor and its editor keys in a FORGE game
│   ├── MJOLNIRFlyCam/           # Free debug camera on the numpad, mouse look, HUD toggle
│   ├── MJOLNIRConsoleEnabler/   # Developer console enabler (~ only; Tab is the scoreboard)
│   ├── MJOLNIRMultiplayer/      # Mission launching, debug menu, travel probes & admin commands
│   ├── MJOLNIRDiscovery/        # UFunction dumper & travel logging
│   ├── MJOLNIRMapMenu/          # The shipped debug map menu, with custom worlds in it
│   ├── MJOLNIRWorldBuilder/     # Lighting and a floor for a custom world at runtime
│   ├── MJOLNIRCTF/              # Experience-framework game mode and CTF arena in a custom world
│   ├── MJOLNIRTagProbe/         # Read loaded Blam tag assets in game
│   ├── MJOLNIRBridge/           # Remote control: run Lua & console commands from outside
│   ├── MJOLNIRHudColor/         # Example code mod: recolor UE5 HUD & menu theme at runtime
│   └── MJOLNIRBlamConsole/      # The classic Blam console at the Unreal console, with help
├── signatures/                  # UE4SS AOB scan overrides for HCE
├── native/                      # C sources: the mods' native DLLs (built at release), FName trampoline, probes
├── config/                      # Reference UE4SS-settings.ini + CU4 build lock
├── runtime/                     # Pinned UE4SS runtime bundle inputs (ue4ss.lock.json)
├── keys/                        # Public release-signing keys
├── defs/                        # Exported tag definition corpus (schema only)
├── changelog/                   # Public release notes, one file per tagged release
├── blog/                        # Posts for mjolnircore.com/blog, one file per post
├── docs/                        # Format findings and guides
├── tools/ghidra/                # Ghidra reverse-engineering scripts
├── tools/iostore/               # UE5 IoStore + Blam tag readers (Python)
├── tools/pe/                    # PE/binary inspection, AOB signature checker
├── tools/mcp/game/              # Launch, drive and screenshot the game (MCP server + CLI)
├── tools/level/                 # Classic CE map conversion and remaster pipeline
├── tools/ue/                    # Cooking and Unreal-side helpers
├── tools/blender/               # Blender add-on for authoring custom levels
├── tools/remote/                # Drive a second PC's game for multiplayer tests
├── scripts/                     # Modpack, manifest-signing and install helper scripts
├── crates/                      # Rust workspace
│   ├── ue-iostore/              # UE5 .utoc/.ucas + .pak reader, TOC writer, container packer
│   ├── ue-texture/              # Read and rewrite cooked Texture2D payloads (texture swaps)
│   ├── ue-asset/                # Cooked Unreal packages: usmap, properties, meshes, Nanite, levels
│   ├── blam-defs/               # Tag definition model & JSON corpus loader
│   ├── blam-tag/                # Blam tag reader, writer and editor
│   ├── blam-hsc/                # Blam script: expression tree, decompiler, compiler, opcode table
│   ├── blam-pack/               # Bake edited tags into `_P` override containers
│   ├── blam-sbsp/               # Classic CE collision BSPs as scenario_structure_bsp overrides
│   ├── blam-megalo/             # Megalo game variants (.mglo) the simulation loads
│   ├── blam-live/               # Read and patch tag payloads in the running game
│   ├── blam-radiosity/          # Classic CE lightmaps, re-solved at any resolution
│   ├── mjolnir-sign/            # Ed25519 author signatures for .mjolnir archives
│   └── blam-cli/                # `mjolnir` command-line tool
├── packaging/                   # How the CLI is packaged for each install channel
├── bucket/                      # Scoop manifest for the CLI
├── HomebrewFormula/             # Homebrew formula for the CLI
├── apps/
│   ├── launcher/                # Tauri desktop mod manager
│   └── tag-editor/              # Guerilla-style tag, texture, audio and script browser and editor
├── unreal/                      # UE 5.5 projects: MJOLNIRMapKit, MJOLNIRMaterials
└── hub/                         # Cloudflare hub: mods, maps, public games, match history
```

---

## Mods

A map pack from the hub plays through four of these: MJOLNIRCore, MJOLNIRLevelLoader, MJOLNIRLobby
and MJOLNIRHud, which the launcher installs with it.

See the [keyboard, mouse and controller guide](docs/controller_support.md) for
the full HUD, menu and camera controls. In a match, hold **View** for standings
and D-pad shortcuts. **Pause → MJOLNIR Tools** lists the available local tools.

### MJOLNIRLobby
The [MJOLNIR panel](docs/mod_menu.md) at the bottom right of the main menu holds
mod actions and settings. Click it, press **Ctrl+M**, or press **Right** from
**Firefight** or **Multiplayer** on a controller. Choose [**Split Screen**](docs/split_screen.md),
pick your controls and layout, and select **Add Player 2**. With **2/2** showing,
choose **Multiplayer** for a classic match or **Firefight → Create Match → Settings →
Serverless** for [local Firefight](docs/split_screen.md#play-local-firefight).
The panel requires Lobby 0.49.0. See the guide for the Code Mods 0.75.0 and 0.76.0 steps.

Adds MULTIPLAYER to the main menu, on MJOLNIR's own cooked screens (the game's own widgets are the
fallback when the UI container is missing). HOST GAME picks a classic map, a game type and its
settings, and starts it for the fireteam the way the campaign
menu's Start Game does; MAX PLAYERS goes up to 16. A game the host makes public is listed on the
hub, and FIND GAMES (or a `mjolnir://` join link) joins one by its connection string. A map this PC
does not have is downloaded and mounted without a restart. The lobby also runs the post-game vote
on the next game, shows hub names in place of platform names, and uploads match records. Its
native half, built from `native/lobby`, binds the clicks of the Lua-made buttons, raises the
fireteam cap, and makes the hub calls and joins. See
[`docs/multiplayer_menu.md`](docs/multiplayer_menu.md) and
[`docs/multiplayer_servers.md`](docs/multiplayer_servers.md).

### MJOLNIRLevelLoader
The runtime half of custom levels and of the converted CE maps. It reads
`levels/<SCENARIO>.level.json` and spawns the level's Unreal decor, visual only: the simulation
collides with the baked scenario, never with Unreal geometry. On a converted map it also adds the
lighting, water, grass, weather and effects. On a multiplayer map it starts the game type the
lobby chose, a Megalo variant (`variants/*.mglo`, written by `mjolnir megalo write` at release).
Its native half, built from `native/map_registry`, lets a map run on a world of its own and
switches the simulation to its Megalo engine for multiplayer maps. See
[`docs/level_format.md`](docs/level_format.md) and
[`docs/ce_map_conversion.md`](docs/ce_map_conversion.md).

### MJOLNIRHud
In [split screen](docs/split_screen.md) each player has their own score, feed, objective markers,
medal callouts and respawn timer. Both players share the full-screen scoreboard.

The multiplayer HUD for the classic maps: an animated kill feed with the game's weapon icons,
the game's own medal display and "KILLED BY" panel, the map's name under the motion tracker, score bars, the respawn
countdown, name tags over teammates, and a scoreboard while Tab or View is held. A match ends with its best three
players on a podium, in their own armor. Use T or **View + Left** for all chat and Y or **View + Right** for team chat.
A line starting with `/` is a command, and `/help`
lists them (the host also has `/kick`, `/ban` and `/slay`). On the host of a public game it
records the match for the hub's match history. `mjolnir_hitches` logs frame hitches, and
`mjolnir_bench` times what the foliage or a console variable costs a frame; its native half,
built from `native/frame_times`, reads `stat unit`'s split for it. See
[`docs/multiplayer_hud.md`](docs/multiplayer_hud.md).

### MJOLNIRArmory
Choose your armor set, helmet, armor color and weapon skins on a live preview of your Spartan. Mix
one set's helmet with another's body, save looks on this PC, and share them on the hub with a
picture. Everything you equip is something the game says you own. Open **ARMORY** from the
[MJOLNIR panel](docs/mod_menu.md), your own player card in the lobby, or **Pause → MJOLNIR Tools**.
Mixed helmets show to players who have MJOLNIR. Team games dress everyone in the team armor, so
only weapon skins show there until the podium at the end. Needs MJOLNIRLobby, MJOLNIRLevelLoader and the CE runtime pack. See
[`docs/armory.md`](docs/armory.md).

### MJOLNIRForge
Halo Reach's Forge, still inside the simulation. In a FORGE game (MJOLNIRLobby's game type of
that name, host only for now) B turns you into the Monitor and back, V picks up and drops what the
cursor is on, Page Up and Page Down push a held object out or pull it in, and Delete removes it.
Insert places a new object from the map's palette, picked with the arrow keys in a palette panel.
Its native half, built from `native/forge`, turns each key into the engine's own editor request on
the simulation's thread. See [`docs/forge.md`](docs/forge.md) and
[`docs/re/forge_engine.md`](docs/re/forge_engine.md).

### MJOLNIRFlyCam
Free-flying detached camera on the numpad, with mouse look, speed boost, and automatic
first-person model hiding. Camera keys live on the numpad because the game's Blam
simulation reads WASD/mouse directly — the player keeps responding to those even while
the camera is detached.

| Hotkey | Action |
| :--- | :--- |
| `F8` | Toggle FlyCam ON/OFF (auto-hides HUD and the floating first-person arms/gun) |
| `F7` | Toggle HUD overlay |
| `F9` / `Numpad 0` | Toggle mouse look |
| `Numpad 8/2` | Move camera forward / backward |
| `Numpad 4/6` | Strafe camera left / right |
| `Numpad 9/3` | Ascend / Descend |
| `Numpad 5` | Snap camera back to the player |
| `Left Shift` | Boost speed (3x) |
| `Numpad +/-` or `[ / ]` | Increase / Decrease base speed |

### MJOLNIRConsoleEnabler
Enables the UE5 developer console in the shipping build, on `~`. The game also opens it on Tab;
the mod moves that binding to `~`, because Tab is the multiplayer scoreboard.

### MJOLNIRMultiplayer
Campaign-flow mission launching, the hidden debug menu, experimental travel probes for verified
campaign package paths and listen-server loading, and player administration. `mjolnir_mission`
starts a scenario the way the game's own Debug Level Select does, through `SetAndBeginCampaign`,
which rejects a scenario whose world is not cooked rather than crashing. Runtime travel and
session preservation still require in-game verification.

| Command | Purpose |
| :--- | :--- |
| `mjolnir_maps` | List verified CU3 root world package keys and paths |
| `mjolnir_mission <scenario>` | Start A15..D40, E10..E30, a `testing_*` scenario, or a three-character MJOLNIR map through the campaign flow |
| `mjolnir_debug_ui` | Toggle the main menu's hidden Test options panel (Debug Level Select) |
| `mjolnir_kick <name>` | Send a player the kick notice (see caveat below) |
| `mjolnir_travel a15` | Dispatch plain travel to the A15 campaign world |
| `mjolnir_listen a15` | Dispatch travel to A15 with `?listen` |

> **`mjolnir_kick` notifies, it does not disconnect.** `AGameSession::KickPlayer` is a plain
> C++ virtual with no `UFUNCTION` macro, so it is absent from Unreal's reflection tables and
> unreachable from UE4SS — the call raises "attempt to call a TrivialObject value". The only
> kick-shaped reflected function in the build is `PlayerController:ClientWasKicked`, so the
> command sends that and leaves the disconnect to the client. It is not enforcement.

### MJOLNIRDiscovery
Diagnostic UFunction dumper and travel logging for reverse engineering. Each dump is printed and
also written to a `ue4ss/MJOLNIR_*.txt` file.

| Command | Purpose |
| :--- | :--- |
| `mjolnir_scan_blam` | Dump live BlamEngine classes, functions, and candidate instances |
| `mjolnir_scan_worlds` | Dump loaded Halo world objects |
| `mjolnir_trace_network` | Hook co-op session, lobby, and travel lifecycle functions |
| `mjolnir_dump_state` | Snapshot live variant and Blam network component properties |

### MJOLNIRMapMenu
Adds **Map Select** to the [MJOLNIR panel](docs/mod_menu.md) for one local player.
It opens the game's debug map selector and adds custom worlds to its TEST MAPS page.
`mjolnir_menu_debug` shows the Test options panel, `mjolnir_menu_open` opens MAP
SELECT directly, `mjolnir_menu_add <scenario> [label]` adds an entry, and `mjolnir_menu_list`
lists both pages.

### MJOLNIRWorldBuilder
Furnishes a custom world after it loads with what a stock-UE cook cannot carry: lighting, since an
overridden campaign world arrives without its sun, sky and fog, and a floor under the pawn.
`mjolnir_world_build [size_m]` does both, `mjolnir_world_light` and `mjolnir_world_floor` one
each, `mjolnir_world_probe` reports what the world holds, and `mjolnir_world_auto` toggles
building on arrival.

### MJOLNIRCTF
Installs a game mode into the game's own Experience framework at runtime and lays out a two-base
Capture the Flag arena inside a custom world (`mjolnir_ctf_experience`, `mjolnir_ctf_arena`,
`mjolnir_ctf_status`, `mjolnir_ctf_reset`). The Capture the Flag played on the classic maps is not
this mod: it is the Megalo `ctf` variant MJOLNIRLevelLoader runs.

### MJOLNIRTagProbe
Reads loaded Blam tag assets from inside the running game, so an override container can be checked
against what the game actually loaded rather than against inference.

| Command | Purpose |
| :--- | :--- |
| `mjolnir_tag_classes` | List which `Blam*TagDataAsset` classes are loaded |
| `mjolnir_tag_probe [filter]` | Dump loaded tag assets and their properties |
| `mjolnir_paks` | Report what the mounted file tree can see |

### MJOLNIRBridge
Turns the running game into something a tool can drive: it watches a request file and runs console
commands or arbitrary Lua on the game thread, answering back. Paired with `tools/mcp/game`, that
gives launch, level load, live state reads, input and screenshots without a person at the keyboard.
Install with `scripts/install-bridge.ps1`; see
[`docs/game_automation.md`](docs/game_automation.md).

### MJOLNIRBlamConsole
The simulation DLL still carries the classic Blam console — the HS compiler and all 1,695 engine
functions — but nothing feeds it text, so every Blam command at the Unreal console is "Command not
recognized". This mod wires it: type `ai_enabled`, `player_teleport player0 ...` or
`blam (unit_get_health (player0))` and the result value, or the compiler's error, comes back on the
UE4SS console and in an on-screen panel (`blam_overlay off` hides it). `help <prefix>` lists names
with signatures, marking the 425 functions and 217 globals the release build compiled out. The
native half is built from `native/blam_console`; see [`docs/blam_console.md`](docs/blam_console.md).

### MJOLNIRHudColor
Reference opt-in UE4SS Lua mod that recolors Halo Campaign Evolved's Unreal Engine 5 menus and
in-game HUD at runtime without touching Blam `chud` tags or recooking assets. Configure presets,
custom `#RRGGBB` colors, menu recoloring, and hotkey behavior directly from **My Mods → Settings**
in the launcher, press `F5` to cycle presets, or run `mjolnir_hud_color <preset|#RRGGBB|reload>`
in the console. See [`docs/custom_hud_colors.md`](docs/custom_hud_colors.md) and
[`docs/mod_settings_api.md`](docs/mod_settings_api.md).

### MJOLNIRCore
Core framework initialization, `UEHelpers`, and the canonical `ModSettings.lua` settings loader
([`docs/mod_settings_api.md`](docs/mod_settings_api.md)).

> **A mod that calls a MJOLNIR-only helper must ship its own `Scripts/UEHelpers.lua`.**
> `require("UEHelpers")` searches the mod's own `Scripts/` first and UE4SS's `Mods/shared/`
> second. Without a local copy it silently binds to upstream's UEHelpers, which has no
> `SafeGetPlayerName`, `FindObjectSafe`, `GetAllPlayerControllers` or `GetGameSession` — and
> the failure surfaces as a nil call at the first use, not at load.

---

## Quick Start

To play, install the [launcher](https://mjolnircore.com/download). It installs UE4SS with the
signatures and settings this game needs, the signed MJOLNIR mods and the maps, and checks them for
updates. The steps below are the manual route, for working on the mods themselves.

### Language

The launcher follows the Windows display language. Change it immediately in
**Launcher settings → Launch → Launcher language**. In Spanish, use
**Ajustes del iniciador → Inicio → Idioma del iniciador**.

MJOLNIR's lobby, match HUD and results follow Halo's text language independently.
To override it after installing the mods, choose **My Mods → Mod settings → MJOLNIRCore →
In-game language**, save and restart Halo. English and **Español (Latinoamérica)** are
included. See [Translating MJOLNIR](tools/localization/README.md) to add a language or
improve an existing translation.

### Prerequisites
- [Halo Campaign Evolved](https://store.steampowered.com/app/2806050/Halo_Campaign_Evolved/) (Steam, or the Xbox app / Game Pass)
- RE-UE4SS 3.0.1 experimental, build `d0107f63` (`dwmapi.dll` proxy), the one pinned in
  [`runtime/ue4ss.lock.json`](runtime/ue4ss.lock.json). The launcher verifies the
  [signed manifest](https://releases.mjolnircore.com/runtime/latest/manifest.json)
  with [the project public key](keys/mod-signing.pub) and its
  [signature](https://releases.mjolnircore.com/runtime/latest/manifest.json.sig).
  The [current runtime bundle](https://releases.mjolnircore.com/runtime/latest/runtime.zip)
  includes the game signatures and settings for installation steps 1, 3 and 4.

### Installation
1. Install UE4SS into `Meteorite/Binaries/Win64/ue4ss/` (`Meteorite/Binaries/WinGDK/ue4ss/` on the Xbox app)
2. Copy the `mods/` folder contents into `ue4ss/Mods/`
3. Copy the `signatures/` folder contents into `ue4ss/UE4SS_Signatures/`
4. Copy `config/UE4SS-settings.ini` to `ue4ss/UE4SS-settings.ini`
5. Add mod entries to `ue4ss/Mods/mods.txt`:
   ```
   MJOLNIRCore : 1
   MJOLNIRConsoleEnabler : 1
   MJOLNIRFlyCam : 1
   ```
6. Launch the game via Steam or the Xbox app

A checkout has no native DLLs and no Megalo game types: neither is committed, and a release builds
both (`native/*/build.ps1`, `mjolnir megalo write`). MJOLNIRBlamConsole, MJOLNIRLevelLoader and
MJOLNIRLobby load their native halves for what Lua cannot do (evaluating Blam script, running a map
on its own world and under Megalo, button clicks and hub calls), so to test multiplayer from a
checkout, copy its Lua over a launcher install rather than installing from scratch.

### Reloading Mods
UE4SS reads `mods.txt` and loads Lua scripts during process startup. Restart HCE after adding,
enabling, or changing a mod. UE4SS's own `CTRL+R` hot reload is on in the reference
`config/UE4SS-settings.ini`; the launcher turns it off (`EnableHotReloadSystem = 0`) whenever it
starts the game, because a reload in the middle of a match crashed the host.

---

## The `mjolnir` Command Line

Reads and edits the Blam tags inside your installed game — list the groups, print a tag's
decoded fields, change one, and bake the result into an override container the game loads.
It also bakes custom levels, writes the Megalo game variants the multiplayer maps run, re-solves
classic CE lightmaps (on the GPU by default), swaps textures, and packages maps for the hub
(`mjolnir level`, `megalo`, `texture`, `map`). It needs nothing but the game, and writes into your
install only when told to: `--install-test`, `level register`, or an `--out-dir` in `Paks`.

**Runs on Windows, Linux and macOS.** The game itself is a Windows title — it runs on Linux
under Proton, and not at all on macOS — but its containers are just files, and reading and
editing them needs no Windows anywhere.

```powershell
scoop bucket add mjolnir https://github.com/devnull9090/mjolnir-core
scoop install mjolnir
```

```bash
brew tap devnull9090/core https://github.com/devnull9090/mjolnir-core
brew install mjolnir
```

Every [`cli-v` release](https://github.com/devnull9090/mjolnir-core/releases?q=cli-v) also
carries `.deb` and `.rpm` packages and a checksummed archive per platform — the Linux binary
is statically linked, so it runs on any distribution. Building it yourself is
`cargo build --release -p blam-cli`, and is only needed to change the tool.
[`packaging/README.md`](packaging/README.md) covers every install channel;
[`docs/getting_started.md`](docs/getting_started.md) is the walkthrough.

---

## Development

Before your first push or release, [check files for private information](scripts/PUBLISHING.md).
The guide covers local Git checks, build paths and preparing community uploads.

### After a Game Update

The game updates without asking, and two things break quietly when it does: the AOB signatures
UE4SS uses to find engine internals, and every offset recorded in `docs/`. Both checks are cheap,
and neither is visible in the UE4SS log.

```bash
python tools/pe/aob_scan.py "<Win64>/HaloCampaignEvolved.exe"
```

Reports `OK`, `NO MATCH`, or `AMBIGUOUS xN` per signature, and exits nonzero unless all four
resolve **uniquely**. Ambiguity is the dangerous case: UE4SS logs an address and starts fine, then
fails somewhere unrelated. See [`signatures/README.md`](signatures/README.md).

```bash
python tools/build_lock.py "<install root>" --verify config/hce-build.lock.json
```

Checks the install against the committed lock and names every file that moved. Regenerate with
`-o config/hce-build.lock.json`; `--binaries-only` skips the 74 GiB content pass. The current build
and what has been re-verified against it are in [`docs/build_lock.md`](docs/build_lock.md).

Two native halves fail loudly instead. `native/blam_console` and `native/map_registry` hard-code
addresses for one build and refuse to install their hooks on any other PE timestamp (the
simulation DLL's and the exe's), so after an update their offsets have to be re-derived and the
mods re-released; see [`docs/blam_console.md`](docs/blam_console.md).

### Experimental Builds from a Pull Request

To get a change in front of testers before it ships, a maintainer comments on the pull request:

```
/experimental
```

That packages the PR's mods and attaches them to a pre-release tagged
`experimental-pr<N>-<shortsha>`, then replies with the link. Every build gets its own tag, and a
PR's releases are removed when it closes. `workflow_dispatch` with a PR number does the same thing.

The tag carries the commit rather than moving, because this repository has **immutable releases**
enabled: once a tag has been used by a published release that name can never be reused, even after
the release and its tag are both deleted. A moving per-PR tag was tried first and fails on the
second build with `tag_name was used by an immutable release`.

**Only users with write access can trigger it.** The permission is checked against the repository
rather than inferred from the commenter's relationship to it, so a `/experimental` from anyone else
is refused with a reaction and no build.

Testers install by hand — unzip over `ue4ss/`, back up what it replaces, and add any new mod to
`mods.txt`. That is the deliberate shape of it:

- **Experimental builds are unsigned**, so the launcher will not install one. The launcher pins a
  single public key and installs nothing that fails verification. The release-signing key is never
  given to a build of unreviewed pull-request code, which is what makes this safe to run on pull
  requests from forks.
- **Nothing on the auto-update path changes.** The workflow never writes `mods/latest/` and never
  touches R2 at all. No existing install changes until someone copies the files in.
- **Nothing from the pull request executes.** Script mods are Lua text and packaging them is `zip`;
  no build script and none of this repository's own `scripts/` are run from the checked-out branch.
- **Lua only.** The native DLLs and the Megalo game types are built only for signed releases, so
  an experimental build carries none of them. Unzip it over a launcher install, whose DLLs it
  leaves in place; a change to `native/` cannot be tried this way.

See [`.github/workflows/experimental-build.yml`](.github/workflows/experimental-build.yml).

### Reverse Engineering
Ghidra Java scripts for the simulation factory and host loader path:
```powershell
analyzeHeadless.bat <project_dir> HaloSimulation `
  -import "HaloSimulation_tag_release.dll" `
  -scriptPath "tools/ghidra" `
  -postScript AnalyzeBlamShell.java <output_dir>

analyzeHeadless.bat <project_dir> HCE_Analysis `
  -process "HaloCampaignEvolved.exe" `
  -noanalysis `
  -scriptPath "tools/ghidra" `
  -postScript AnalyzeBlamLoader.java <output_dir>

analyzeHeadless.bat <project_dir> HCE_Analysis `
  -process "HaloCampaignEvolved.exe" `
  -noanalysis `
  -scriptPath "tools/ghidra" `
  -postScript AnalyzeMultiplayerRuntime.java <output_dir>
```

Ghidra 12.1 does not run Python scripts through `analyzeHeadless` unless it is launched through
PyGhidra. Use the Java probes above for standard headless runs.

### Game Data Analysis
Read-only IoStore readers for the shipped `.utoc`/`.ucas` containers live in `tools/iostore`. They
need an `oo2core_9_win64.dll` from a local Unreal Engine install, since UE 5.5 statically links
Oodle and the game ships no separate DLL.

```powershell
$paks  = "<install>\Meteorite\Content\Paks"
$oodle = "<UE install>\Engine\Binaries\DotNET\AutomationTool\oo2core_9_win64.dll"

python tools/iostore/dump_index.py   --paks $paks --ext-stats --out out/iostore_paths.tsv
python tools/iostore/inspect_tags.py --paks $paks --oodle $oodle --per-group 1
python tools/iostore/zen_class.py    --paks $paks --oodle $oodle --grep-scripts "TagDataAsset$"
python tools/iostore/extract_tags.py --paks $paks --oodle $oodle --group vehicle --out <dir> --verify
```

The Rust CLI does the extraction too, without Python or an Oodle DLL, and mod-aware — an
installed override wins its tag unless `--shipped-only` is given:

```powershell
cargo run --release -p blam-cli -- extract --group vehicle --out <dir> --verify
cargo run --release -p blam-cli -- values --group weapon --tag assault_rifle --json
cargo run --release -p blam-cli -- script --tag a30 --extract <dir>
```

Extracted tags and scripts are copyrighted game content. Keep them local and never commit them.
See [`docs/tag_data_pipeline.md`](docs/tag_data_pipeline.md) for the findings these tools produced.

### Tag Definitions

Halo Campaign Evolved tag files are **self-describing**: each one carries a `blay` layout section
holding its own field names, type names, and enum option names — the same strings Guerilla showed.
Definitions for all 101 shipped groups are recoverable from the game data alone, with no need to
recover them from the engine binary. See [`docs/tag_body_format.md`](docs/tag_body_format.md), and
[`docs/tag_editing_guide.md`](docs/tag_editing_guide.md) for a practical guide to reading and
editing tags with the CLI and the editor.

The Rust workspace in `crates/` reads containers and layouts natively:

| Crate | Purpose |
|---|---|
| `ue-iostore` | UE 5.5 IoStore `.utoc`/`.ucas` reader (TOC v2–8, built-in Oodle decoder, zlib, partitions), the `.pak` reader the audio lives behind, and the container packer |
| `ue-texture` | Cooked Texture2D payloads: decode, and re-encode a replacement at the shipped size |
| `ue-asset` | Cooked Unreal (zen) packages: usmap schemas, unversioned properties, mesh and Nanite data, level export |
| `blam-defs` | Shared tag definition model and JSON corpus format |
| `blam-tag` | Container header, `blay` layout, `bdat` values: read, decode, edit, write |
| `blam-hsc` | Blam script: decompile the expression tree a scenario carries, and compile HSC back into it |
| `blam-pack` | The one implementation of "patched tag bytes → a `_P` container the game loads", shared by the CLI and the tag editor |
| `blam-sbsp` | Classic CE collision BSPs transcoded into `scenario_structure_bsp` overrides |
| `blam-megalo` | Megalo game variants, written and read as the simulation's decoder reads them |
| `blam-live` | Reading and patching a tag payload inside the *running* game, no rebuild or restart |
| `blam-radiosity` | Classic CE lightmap radiosity, re-solved at any resolution (on the GPU by default in the CLI) |
| `mjolnir-sign` | Ed25519 author signatures for `.mjolnir` archives — the editor signs, the launcher and CLI verify, the hub mirrors it in TypeScript |
| `blam-cli` | The `mjolnir` command-line tool |

```powershell
$env:HCE_PAKS = "<install>\Meteorite\Content\Paks"
# Optional. A decoder is built in; a DLL is only about four times faster.
$env:OODLE    = "<UE install>\Engine\Binaries\DotNET\AutomationTool\oo2core_9_win64.dll"

cargo run --release -p blam-cli -- groups                            # every group + tables
cargo run --release -p blam-cli -- list --group weapon               # every tag in a group
cargo run --release -p blam-cli -- fields --group weapon             # resolved field list
cargo run --release -p blam-cli -- layout --group camera_track --tables
cargo run --release -p blam-cli -- types                             # field type vocabulary
cargo run --release -p blam-cli -- validate --all                    # invariants, all 12,292 tags
cargo run --release -p blam-cli -- sections                          # tgly tables + blay preamble
cargo run --release -p blam-cli -- data --group weapon --trace       # decode one tag's values
cargo run --release -p blam-cli -- values --group weapon             # fields with decoded values
cargo run --release -p blam-cli -- roundtrip --all                   # re-serialise, compare bytes
cargo run --release -p blam-cli -- recode --all                      # decode/encode identity
cargo run --release -p blam-cli -- toc-roundtrip                     # rewrite every .utoc, compare bytes
cargo run --release -p blam-cli -- chunk --path assault_rifle-weapon.uasset   # hexdump any chunk
cargo run --release -p blam-cli -- pack --group weapon --tag assault_rifle-weapon --set "magazines[0].rounds loaded maximum=200" --out-dir mod
cargo run --release -p blam-cli -- set --group camera_track --field "control points[0].position" --value "(1,2,3)"
cargo run --release -p blam-cli -- tag-file --file ar.tag --field "magazines[0].rounds reloaded" --value 99 --out ar2.tag
cargo run --release -p blam-cli -- poke --group biped --tag spartans --field "jump velocity" --value 25
cargo run --release -p blam-cli -- live tags --group weap             # every loaded tag, from the game's own table
cargo run --release -p blam-cli -- live string-ids --find warthog_d   # is this string id registered in the running game?
cargo run --release -p blam-cli -- new-tag --group collision_model --from marine-collision_model --to "objects\characters\marinf\marinf" --install-test
cargo run --release -p blam-cli -- defs                              # export the corpus
```

`tag-file` works on a tag payload already on disk, without the paks. `poke` changes a field in
the **running game** — no rebuild, no restart, nothing written to disk; see
[`docs/tag_editing_guide.md`](docs/tag_editing_guide.md). `live` reads the simulation's own
table of loaded tags and its string-id registry, which is also how `poke` finds a tag on a
known build (`docs/tag_table_and_string_ids.md`).

`mjolnir validate --all` passes every structural invariant across all **12,290 shipped tags** of
the CU2 build it was measured on, resolves a root struct size for **100%** of them, and decodes
the field values of **99.9%** into a byte-exact value tree. `mjolnir roundtrip --all` then writes every one of those trees back out
and confirms **12,281 / 12,281** reproduce the original bytes exactly, across 5.77 GB.
`mjolnir defs` writes
`defs/hce/tag-definitions.json` — 101 groups, 1,779 structs, 13,250 fields — which the hub renders
as a searchable reference at [`/docs/tags`](https://mjolnircore.com/docs/tags).

Only schema is exported: field names, types, offsets, and enum option names. Tag values are game
content and are never written. Nothing is written to disk by the inspection commands.

The launcher is excluded from the root Cargo workspace on purpose, so it keeps its own target
directory and release pipeline. Build it from `apps/launcher` as before.

### Tag Editor

`apps/tag-editor` is a Guerilla-style tag, texture, audio and script browser and editor built on
the same stack as the launcher: Tauri 2, React 19, Vite, and Tailwind 4. It reads assets from your own
installation — nothing is bundled, and nothing shipped is ever modified.

Most people should install it from the **launcher's Tools tab**, which keeps it updated. To build
it from source:

```powershell
cd apps/tag-editor
pnpm install
pnpm tauri dev
```

The Paks folder is auto-detected on first run, with a manual picker as a fallback. No Oodle DLL is
required — one is used if found, purely for speed.

It renders the tag tree and, for each tag, its fields with their **decoded values** — enum and
bitfield options resolved to names, tag references as group and path, colours as hex, vectors and
bounds as numbers — with blocks and arrays expanding to their elements.

Fields are editable: click a value, type a new one, press Enter. Every edit is applied to a copy,
re-parsed from scratch and re-walked before it is kept, so a value that does not fit is rejected
rather than written.

Beyond tags, it opens the things that used to need external tools:

- **Textures** — decoded and displayed, with zoom, and exported as PNG, TIFF, or DDS (the cooked
  format, every mip). Both cook paths are handled
  (virtual textures and classic mip chains); 4787 of 4844 decode, and the 57 that do not ship no
  pixel data at all. They can also be **swapped**: point a texture at a PNG from inside a mod
  project, or run `mjolnir texture swap` on the command line. Either way the image is re-encoded
  into a payload of exactly the shipped size, so the override replaces one chunk and moves no
  metadata. See [`docs/texture_swapping.md`](docs/texture_swapping.md) for the walkthrough and
  [`docs/ue_texture_format.md`](docs/ue_texture_format.md) for the format.
- **Audio** — the ~6 GB of Wwise sound in the `.pak` siblings, played in the editor, named by the
  event that plays it rather than by a bare numeric ID, and exportable as `.wem`. See
  [`docs/wwise_audio_format.md`](docs/wwise_audio_format.md).
- **Scripts** — every campaign mission is scripted in HSC, and the original source ships in the
  `scenario` tag. A mission gets a Script view beside Form and Tree: the source with highlighting
  and an outline that jumps to any script or global. It is editable, and compiles back into the
  tag — writing all thirteen missions back unmodified reproduces them byte for byte. See
  [`docs/blam_script.md`](docs/blam_script.md).
- **Models and worlds** — an object's Model view draws its geometry in 3D, and a scenario's World
  view draws its collision world with every placement on it, selectable and movable; a squad's
  spawn points can be moved and duplicated there too. Meshes export as glTF.

Edits belong to a **mod project** — a folder of small JSON recipe files naming tags and fields
rather than byte offsets, which autosaves on every edit and survives game updates. Script rewrites
and replacement textures are stored alongside those field edits and re-applied against whatever
the player has installed whenever the project is built. From the mod panel a project can be
**tested in game** (baked into an override container and installed beside the shipped ones,
removable in one click), **exported** as a `.mjolnir` archive, and **published** to
[the hub](https://mjolnircore.com) — signed with a per-device Ed25519 key, over an account link
established by device pairing rather than by pasting a key.

Editing a tag and shipping the result **works end to end**, resizes included — verified by editing
the assault rifle to a 99-round magazine with 900 rounds in reserve and reading both off the HUD,
and by rewiring it to fire needler shards. Start with
[`docs/making_your_first_mod.md`](docs/making_your_first_mod.md) to do it from the editor, or
[`docs/getting_started.md`](docs/getting_started.md) for the same path on the command line.

**Live mode** shortens the loop further: with it on, an accepted edit is written into the running
game as well as the project and takes effect immediately — no bake, no restart. Fixed-width fields
only, and nothing reaches disk.

Exported tags, textures and audio are copyrighted game content. Keep them local; `.gitignore`
blocks `*.ubulk`.

See [`docs/tag_editing_guide.md`](docs/tag_editing_guide.md) for a walkthrough of both the editor
and the `mjolnir` command line, and [`docs/iostore_packaging.md`](docs/iostore_packaging.md) for
how the container format was worked out and what is still open.

### The Hub, and its public API

`hub/` is the mod platform at [mjolnircore.com](https://mjolnircore.com) and the multiplayer back
end the game and launcher talk to: the public games FIND GAMES lists, match history, map packs,
hub identities and player reports, and crash reports. It is Next.js on Cloudflare Workers via
OpenNext, with D1, R2 and an API mounted as a Hono app under a catch-all route.

The API is **open**: reads need no authentication and CORS is `*`. It is spec-first, so the
OpenAPI 3.1 document is generated from the same Zod schemas that validate requests and can never
drift from the implementation — CI fails the build if the checked-in spec and the code disagree.

- [`/docs/api`](https://mjolnircore.com/docs/api) — the reference, rendered
- [`/api/v1/openapi.json`](https://mjolnircore.com/api/v1/openapi.json) — the spec itself, for
  third-party tools; also checked in at [`hub/public/openapi.json`](hub/public/openapi.json)

`POST /api/v1/conflicts/check` is the one worth knowing about: a content mod ships as an IoStore
`_P` container whose chunk IDs are *identical* to the tags it overrides, so "do these mods
conflict?" is an exact set intersection rather than an author's declaration. See
[`docs/hub_architecture.md`](docs/hub_architecture.md) for the design, and [`hub/README.md`](hub/README.md)
to run it locally.

### Coming Soon

Phase 4 in [`docs/hub_architecture.md`](docs/hub_architecture.md), which tracks what is live per
phase. Texture replacement used to head this list and shipped in
[tag editor 0.8.0](changelog/tag-editor/0.8.0.md).

- **Recipe distribution**: mods are *authored* as recipes today — a project names tags and fields
  rather than byte offsets — but what ships is still a baked container. Distributing the recipe
  itself, and letting each launcher bake it against its own install, is the remaining half
- **Delta content mods**: patch against the player's own install rather than replacing a whole
  chunk, and merge soft conflicts field by field
- **Collections**: shareable profiles — a list of mod references, not bytes. Local profiles are
  live in the launcher; publishing one to the hub is not built
- **Leaderboards**: public matches already report to the hub, which keeps a
  [match history](https://mjolnircore.com/matches) with per-player totals; ranking players against
  each other is not built

---

## Community

- 💬 **Discord**: [https://discord.gg/9gxYZsByW9](https://discord.gg/9gxYZsByW9)
- 🐛 **Issues**: [GitHub Issues](https://github.com/devnull9090/mjolnir-core/issues)

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org). Signing is being set up: releases so far have no
Windows code signature.

- Committers and reviewers: [devnull9090](https://github.com/devnull9090)
- Approvers: [devnull9090](https://github.com/devnull9090)

The full [code signing policy](https://mjolnircore.com/code-signing) says what is signed and how to
remove it, and the [privacy policy](https://mjolnircore.com/privacy) says what is sent and when.

## License

Open Source under MIT License.
