# Signal Studio

[Play the demo and follow the illustrated workshop](https://mjolnircore.com/docs/guides/signal-workshop) · [Download the UE 5.5 project](https://releases.mjolnircore.com/workshops/signal/1.1.0/SignalStudio-UE55.zip) · [Read the full guide in this checkout](../../docs/signal_workshop.md)

**Playing only?** Install [MJOLNIRSignal](https://mjolnircore.com/mods/mjolnir-signal) and [Signal Scenes](https://mjolnircore.com/mods/signal-scenes) with the current launcher. Enable UE4SS, MJOLNIRLobby and MJOLNIRFlyCam 1.4 or later. Host private free-for-all Slayer alone on Blood Gulch, stand on foot in first person and press **Ctrl+F10** or **Shift+F10**. Walk up to the drone to trigger the ending. No command line is needed.

## Rebuild from the editor sample

Use Windows x64, PowerShell 7, Git, Python 3.10+ as `python` and Epic's UE 5.5. For Build use the standard Epic Games install location, VS 2022 with the C++ desktop workload, MSVC and Windows SDK, and stable Rust with Cargo for MSVC. Use a short, writable checkout path. The helper reads the tracked cook kit at HEAD. Download a Git checkout with `git clone` so the history and kit are available.

Extract the editor ZIP next to the repository, save your changes in Unreal, then close the editor and game. From the repository root, run the steps you need in PowerShell 7.

```powershell
$studio = (Resolve-Path '..\SignalStudio').Path
pwsh -NoProfile -File .\examples\director\studio.ps1 Check $studio
pwsh -NoProfile -File .\examples\director\studio.ps1 Share $studio
pwsh -NoProfile -File .\examples\director\studio.ps1 Build $studio
```

- **Check** stages the 20 template assets, both maps and four source files. It cleans metadata on the copy, verifies cuts, audio, animation and both preview bindings in Unreal and checks all 30 project members for common private data.
- **Share** also writes and reopens `SignalStudio.zip`. The ZIP contains editor files only. Review the assets, audio and imports before sharing.
- **Build** compiles the CLI and Unreal targets. It cooks the content, converts it for the game and checks 19 assets plus the shader library. The output folder `SignalScenes` contains the matching `.utoc` and `.ucas`. Leave both together. Neither the editor ZIP nor a raw UE package is a launcher upload.

Each action creates a new directory below `out\director`. Use `-OutputRoot` to choose another location. The staging project, logs, intermediate files and cook kit may contain local paths. Never publish that directory. To check for extra private terms, set `SIGNAL_PRIVATE_TERMS` locally with a vertical bar between terms.

## Try your edit and restore the original

Keep the launcher installs enabled. Use the actual game directory that contains `Meteorite` when prompted. With the game closed, paste the full path ending in `.utoc` from the successful Build output. Omit surrounding quotes in both answers.

```powershell
$game = Read-Host 'Game installation folder'
$env:HCE_PAKS = Join-Path $game 'Meteorite\Content\Paks'
$toc = Read-Host 'Scene container path'
.\target\release\mjolnir.exe dev install --name SignalStudio $toc
.\target\release\mjolnir.exe dev list
```

Once `HCE_PAKS` is set, a single command handles subsequent cooks and replaces the local build named **SignalStudio**.

```powershell
pwsh -NoProfile -File .\examples\director\studio.ps1 Build $studio -Install
```

Test the first camera on `LS_Arrival_B` by changing **Approach** to **54°** with Auto Key off. Save Default State and save the asset before exporting. Use **Shift+F10**. Check for a tighter first shot, the original second camera, both audio cues, the hovering objective and control after launch. Compare with **Ctrl+F10**. After quitting the game, remove only the local build.

```powershell
.\target\release\mjolnir.exe dev remove SignalStudio
.\target\release\mjolnir.exe dev list
```

## Scope and tests

The template assumes one live `Player`, one `Relay` and two takes with fixed names, rates, durations and cuts. No actor or skeletal data is extracted from a player. The [director](../../mods/MJOLNIRSignal) supplies the player at runtime. A separate performer, body-specific mocap selection or a firefight condition needs additional runtime work.

Run `python examples/director/test/test_studio.py` for the staging, archive and privacy tests. Run `lua tools/tests/test_signal.lua` from the repository root for director tests. The two preview maps and the private-match procedure in the workshop cover behavior that requires Unreal or the game.
