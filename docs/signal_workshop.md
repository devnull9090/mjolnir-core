# Signal Workshop · Playable cutscenes

Play a short scene as the Spartan you equipped, then change a shot in Unreal Engine 5.5 and play it again. The drone arrives, waits for you to walk up to it and flies away. The game supplies the character and keeps control of the armor and animation.

## Play it first

**Windows PC · Campaign Evolved · one player.** Use the [current MJOLNIR Launcher](https://mjolnircore.com/download). No Unreal install, Tag Editor, developer bridge or terminal is needed to play. We tested on Steam CU5 with launcher 0.30.0. Launchers through 0.23 cannot mount this scene pack.

With the game closed, finish launcher setup and enable UE4SS. There are **two Signal installs**. The launcher handles both.

| What to install | Where to find it | What it does |
| --- | --- | --- |
| [MJOLNIRSignal](https://mjolnircore.com/mods/mjolnir-signal) 1.0.0 | **My Mods → Script mods → Available to install** | The signed director starts the shots, binds your Spartan and checks the objective. It is optional in the 0.76.0 script set. |
| [Signal Scenes](https://mjolnircore.com/mods/signal-scenes) 1.0.0 | **Browse Hub → Content mods** | Both cooked takes, the drone, materials, animation and audio. Select **Install** and check **My Mods → Content mods** in the active profile. |

1. In **My Mods → Script mods**, enable **MJOLNIRSignal**, [MJOLNIRFlyCam](https://mjolnircore.com/mods/mjolnir-flycam) **1.4 or later** and **MJOLNIRLobby**. Install any missing scripts from the available list. Leave the FlyCam mod enabled, with its free camera off.
2. Install **Blood Gulch** from **Multiplayer**. Start **Modded play** with **Launch Game**. Wait for shader loading to finish at the main menu. Choose an outfit under **Profile → Customization → Armor**.
3. In **Multiplayer**, host **private Slayer** on Blood Gulch. Choose free-for-all and start alone. Team games can supply a uniform. Stay on foot in first person, with the HUD visible. Face an open stretch of level ground. Leave about five metres clear behind you and on either side.
4. Press **Ctrl+F10** for the white drone and take A, or **Shift+F10** for amber and take B. The opening lasts six seconds. When **Approach the drone** appears, stop halfway. The drone should hover indefinitely. Walk within **2.85 metres** on the same level to start the five-second closing shot.
5. After **Relay launched**, walk backwards and check the HUD. Start again for another take. To compare outfits, equip another one before the next match.

### Console controls

The shortcuts are enough to play. With the in-game console available, press **~**, enter one line, press Enter and close the console. Appearance and take are independent. For example, use `mjolnir_signal play standard b` to compare cameras while keeping the white finish.

| Command | Effect |
| --- | --- |
| `mjolnir_signal play standard a` | Start the white drone with take A. |
| `mjolnir_signal play amber b` | Start the amber drone with take B. |
| `mjolnir_signal looks` | List the looks saved in the Armory, each ready to paste after `play`. |
| `mjolnir_signal play look="Night Watch"` | Play in a saved look without equipping it. Needs MJOLNIRSignal 1.1.0 and the Armory. |
| `mjolnir_signal status` | Inspect the phase, frame and distance or the last setup message. |
| `mjolnir_signal skip` | Skip the current shot. During gameplay, approach the drone to end the interaction. |
| `mjolnir_signal stop` | Cancel and return to normal play. |

Keep FlyCam shortcuts idle during playback. If the camera is still detached after stopping, press **F8** once. Signal leaves FlyCam's body preference on **show**.

### Play in a saved look

With **MJOLNIRArmory** installed, a scene can be tried or filmed in any look you saved there, without changing what you wear. `look=` goes anywhere after `play`, for example `mjolnir_signal play amber b look="Night Watch"`. Put a name with spaces in quotes. Capitals do not matter.

- A stand-in plays the **Player** role in both films. It is the game's cinematic Spartan, dressed by the Armory. Between the films it is hidden and you walk as yourself, in your own armor.
- The Armory asks the game what you own, every time. Rewards you have not earned are worn all the same; a piece from an edition you do not have is left out, and the reply to `play` says which. If you can wear neither the armor nor the helmet in the look, the scene does not start. If you can wear only the helmet, the stand-in wears it on the armor you have equipped, where the two can be mixed.
- Two soft lights stand across from the sun and light the stand-in only, each a tenth as strong as the sun. Without them dark armor is a black shape from the shaded side. A map without a sun light gets none.
- The stand-in holds one still pose and always carries the assault rifle, in the look's skin for it when you can wear that. It copies your position and direction at the start of each film, not your crouch, your weapon or your movement.
- The scene waits up to twelve seconds for the armor to load before the camera moves. If you open a menu or another tool meanwhile, it waits for that to close. When the time is up, the scene ends with a message and nothing is filmed.
- The stand-in is taken away when the scene finishes, is stopped or fails. Skipping hides it for the walk. A map change takes it with the old map. If the mods are reloaded in the middle of a scene, the next load removes what the scene had placed, returns the camera to first person and frees the FlyCam shortcuts. Parts of the HUD or your weapon can stay hidden after that. If they do, host the match again.

Without `look=`, your own Spartan plays the role as before and the Armory is not needed.

## Open the project

The [Signal Studio project](https://releases.mjolnircore.com/workshops/signal/1.1.0/SignalStudio-UE55.zip) opens directly in **Unreal Engine 5.5**. The [offline workshop](https://releases.mjolnircore.com/workshops/signal/1.1.0/Signal-Workshop-UE55.zip) includes the same project, both recordings, full-resolution screenshots and a local folder check. Open `Start.html` to use the offline guide.

You can rehearse both scenes without a game installation. The two recordings show the matching in-game setup. The editor substitutes a scale guide for the live character.

1. Extract the entire ZIP into a short, writable folder. Keep the ZIP and work on a copy. Open `SignalStudio/SignalStudio.uproject` and let the shaders finish compiling.
2. Press **Play** in the **Preview** map. A cyan bar marks the player's shoulders and an amber ring marks eye height. The camera starts behind the marker, then cuts to the drone. Stop playback.
3. Open the Content Drawer with **Ctrl+Space**. Under `Content/MJOLNIR/Director`, open **Preview_Departure**. Press **Play** to watch the orbit and launch. Each preview map plays one scene from take A.

![The opening shot in UE 5.5. The scale guide marks the player's position and the drone hovers over the ring.](https://releases.mjolnircore.com/workshops/signal/1.0.0/overview.png)

## Find the cut

In **Preview**, open `Signal/LS_Arrival` in Sequencer. Click the camera icon on **Camera Cuts**. Hover over the viewport and press **G** to hide editor icons. Scrub across frame **105** to see the cut from the approach to the close-up.

![The Arrival timeline shows Camera Cuts, a sound cue, the Approach camera and the Player and Relay bindings.](https://releases.mjolnircore.com/workshops/signal/1.0.0/timeline.png)

Both takes use a 13-second source performance at **30 fps**. Standby repeats the middle two seconds for as long as the player needs. The local frame count starts again at zero for each sequence.

| Sequence | Frames | Source | In the match |
| --- | --- | --- | --- |
| `LS_Arrival` | 0–179 | 0–6 s | Hold input for two camera shots, then return the view. |
| `LS_Standby` | 0–59 | 6–8 s | Loop the hover with first-person movement and the HUD active. |
| `LS_Departure` | 0–149 | 8–13 s | Orbit the player, launch the drone and restore control. |

The matching take B assets end in `_B`. Each take has its own motion and camera work. The `SourceArt` folder includes the original FBX files and two WAV cues.

## Make one camera edit

Keep take A as your reference. Try a tighter lens on the other take.

1. In `LS_Arrival_B`, go to frame **54** and select **Approach**.
2. Turn **Auto Key** off. Under **Details → Camera Settings**, change **Field Of View** from **64°** to **54°**.
3. Right-click the camera row in Sequencer, choose **Save Default State**, save the sequence and reopen it. Check that the setting reads **54°**.

![The Approach camera's Field Of View set to 54 degrees.](https://releases.mjolnircore.com/workshops/signal/1.0.0/setting54.png)

Drag the divider or use the arrow keys to compare frame 54. Watch the upper fins. The tighter shot crops their tips in this wide viewport. Check the intended screen shape before keeping the edit.

![The same frame at 64° and 54°. The drone stays on its mark while the lens changes.](https://releases.mjolnircore.com/workshops/signal/1.0.0/lens54.png?before=https://releases.mjolnircore.com/workshops/signal/1.0.0/lens64.png&labels=64%C2%B0,54%C2%B0)

The recordings use the original **64°** lens. In a separate test, we measured the 54° lens on the live opening camera after a Share export, a new cook and a local install.

## Put the equipped player in both shots

Open a preview map and select its **Play to preview** Level Sequence actor. Under **Binding Overrides**, find the **Player** role. Each map supplies the scale guide at playback, so the row can appear unbound when you open the sequence by itself.

- **Player** has no animation, visibility or transform tracks. In the match, the director finds the third-person body controlled by the local player and binds that same actor to both sequences. The game continues to animate the body and equip the armor, cloth, material finishes and weapon.
- With `look=`, the director binds its stand-in to **Player** instead. Because the role has no tracks, any actor can fill it, and the sequence does not place, pose or show the performer: the director does. An animation track on **Player** would drive the live body and the stand-in differently, so leave it empty.
- **Relay** is the animated drone. One `BP_Relay` actor carries its pose through the three sequences. Its hover mark is the origin. The player starts at X = −670 cm. The departure map uses X = −177 cm as an example endpoint. Allow room for momentum, slopes and different approach angles.

![The editor's departure stage places the scale guide near the drone for the closing camera.](https://releases.mjolnircore.com/workshops/signal/1.0.0/exit.png)

Watch [the editor and the game side by side](https://releases.mjolnircore.com/workshops/signal/1.0.0/studio-to-game.mp4). At the first handoff the pistol and HUD return. The drone waits while the player walks partway, then the orbit begins **within 2.85 metres**. After launch, look for the player backing away under their own control.

![First-person gameplay with the objective active. The drone is still 6.7 metres away.](https://releases.mjolnircore.com/workshops/signal/1.0.0/objective.jpg)

[Compare the two armor runs](https://releases.mjolnircore.com/workshops/signal/1.0.0/armor-comparison.mp4). Timberwolf is on the left and Splintered Warden on the right. Check the backs, sleeves and helmets through both cuts. In five complete runs, those two outfits and Hidden Blade stayed on the controlled actor. Team modes can substitute a uniform. The camera shows whatever the match equipped.

## Connect a scene to gameplay

The two preview maps rehearse framing independently. [MJOLNIRSignal](https://github.com/devnull9090/mjolnir-core/tree/main/mods/MJOLNIRSignal) connects the two shots in the match. Its Lua scripts follow these steps.

1. Cook the sequences, drone, materials and sounds with their bindings intact. Keep the preview levels and source art in the editor project.
2. At the start, check the local player and controller. Bind the active third-person body to **Player** and the drone to **Relay**. Use the sequence cameras for arrival.
3. At the end of arrival, restore first-person input and the HUD. Run the standby loop on the drone alone. Test by waiting, walking partway and approaching from the side.
4. When the player enters the radius, frame the actual approach and play departure. On completion, cancellation or a change of controlled character, release the cameras and temporary actors. Keep the player's own body intact.

Keep the six sequence names, frame ranges, 30 fps timing, bindings, camera cuts and full-length audio cues intact. The exporter accepts the existing 20 assets in `Content/MJOLNIR/Director/Signal`. The asset label selects the game content. Work on experimental actors in a separate copy.

## Export a shot and play it

The [Studio tools](https://github.com/devnull9090/mjolnir-core/tree/main/examples/director) work with the supplied template. Save your changes in Unreal and close the editor. The export reads saved assets. You do not need to render a movie, export a new FBX for the camera or import the project into Tag Editor.

### 1. Get the tools

Use **Windows x64**, **PowerShell 7** (`pwsh`), **Git**, **Python 3.10 or newer** available as `python`, and **Unreal Engine 5.5**. Build also needs **Visual Studio 2022** with **Desktop development with C++**, the MSVC x64 tools and Windows SDK, plus the stable **Rust MSVC** toolchain with Cargo. Install UE 5.5 in its standard Epic Games location under Program Files for the cook. Keep paths short. Allow space for the compiler, the cook and a new output folder per run.

Open PowerShell 7 in a writable folder beside your extracted `SignalStudio` folder. If the project is elsewhere, change just the first line. Clone once, then run the remaining commands from the repository root. Keep the same PowerShell window open.

```powershell
$studio = (Resolve-Path '.\SignalStudio').Path
git clone --depth 1 https://github.com/devnull9090/mjolnir-core.git
Set-Location .\mjolnir-core
python --version
cargo --version
pwsh -NoProfile -File .\examples\director\studio.ps1 Check $studio
```

Check works on a copy. Look for **all six sequences and both stages passed** and the **LS_Arrival_B / Approach / 54.0 deg** line after the lens edit. If it still says 64.0, save the camera's default state and the sequence again. For Check and Share, `-Engine` accepts a different UE 5.5 Engine folder.

### 2. Cook and install locally

Close the game. Set `HCE_PAKS` to the game installation's **Meteorite → Content → Paks** directory. For a different Steam library, replace the first line with the folder you get from **Browse local files**. Check that `global.utoc` exists here.

```powershell
$game = Join-Path ${env:ProgramFiles(x86)} 'Steam\steamapps\common\Halo Campaign Evolved'
$env:HCE_PAKS = Join-Path $game 'Meteorite\Content\Paks'
Get-Item -LiteralPath (Join-Path $env:HCE_PAKS 'global.utoc')
pwsh -NoProfile -File .\examples\director\studio.ps1 Build $studio -Install
.\target\release\mjolnir.exe dev list
```

Build compiles MJOLNIR's CLI and both Unreal targets, cooks the content, converts it for the game and checks **19 assets and the Signal shader library**. The first build can take several minutes. With `-Install`, it installs **SignalStudio** as a local override. A repeat replaces that same local build. Leave the two published Signal entries enabled.

To build without touching the game, omit `-Install`. Each run creates a fresh folder under `out\director`. The successful build prints an install command with the actual file path. To run the steps separately, take the full **Scene container** path it prints and use the following commands with the game closed.

```powershell
$toc = Read-Host 'Paste the full .utoc path without quotes'
.\target\release\mjolnir.exe dev install --name SignalStudio $toc
.\target\release\mjolnir.exe dev list
```

Keep the matching `.utoc` and `.ucas` together in **SignalScenes**. The installer assigns a local chunk number and supplies the `.pak` stub. The editor's maps, source files and project descriptor stay out of the game. Keep the rest of the build folder private.

### 3. Compare and restore

Launch the same private match. Use **Shift+F10**. With the 54° edit, the first camera frames the drone more tightly. The second shot at frame 105 and the departure still use 64°. Use **Ctrl+F10** for the unchanged take. Pause halfway to the drone, approach from the side and check movement after the ending.

After testing, close the game. Run these commands from the same repository and PowerShell window to restore the published scenes.

```powershell
.\target\release\mjolnir.exe dev remove SignalStudio
.\target\release\mjolnir.exe dev list
```

Confirm **SignalStudio** is gone. Relaunch and check the original take B. To remove the demo entirely, disable both Signal entries in **My Mods** with the game closed. Keep shared dependencies other mods use.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Signal is missing from the launcher | Update the launcher, refresh the signed set and search **Script mods** for **MJOLNIRSignal**. Search **Content mods** for **Signal Scenes**. The two entries have different jobs. |
| Nothing happens on the shortcut | Try the console command. Check UE4SS, the director, Lobby and FlyCam. Return to first person, leave any vehicle, and host a private match with one local player and no guests. |
| The camera starts but a scene is missing | Confirm Signal Scenes is enabled in this profile. Remove any old SignalStudio override, then restart. |
| My character looks different | Check the armor actually equipped in free-for-all. The director uses the live body. A team uniform can replace the profile selection. |
| A look does not start | Read the console line after `not started`. Check the name with `mjolnir_signal looks`, and that the Armory shows the armor as yours. |
| Build stops | Read the first error in the terminal. Check the tool versions, the standard UE 5.5 location and the saved template names. Use a short output path with `-OutputRoot`. Keep logs local. |
| Check reports a private field or unexpected file | Reopen a fresh copy. Keep only the template's assets in the Signal folder and use relative source paths. Review the flagged asset before sharing. |
| My edit does not appear | Confirm take B was saved, check the reported lens, run `dev list` against the same game folder and restart the game. A Share ZIP alone leaves the game unchanged. |

## Try a captured performance

Duplicate a preview map and put a separate skeletal performer you have permission to use on the mark. Bake a short body and hand performance on its target rig. Check a wrist turn, finger contact and weapon grip across one camera cut. Add one sound cue and run the shot at full speed.

Keep that performance on the separate actor. Playing it in a match needs a compatible rig, a new binding and a test of the return to player control. Signal demonstrates equipped armor on the live body. It leaves player mocap, automatic body-type selection, firefight triggers and synchronized multiplayer scenes for future experiments.

## Share an edit safely

Share the original workshop link for the unchanged sample. For an edited **editor project**, run this from the repository root with the same `$studio` variable.

```powershell
pwsh -NoProfile -File .\examples\director\studio.ps1 Share $studio
```

Share writes a fresh **SignalStudio.zip** from a copy. It removes sequence author metadata and notes, regenerates project settings and checks the 30 expected files. The tool checks for common private paths, email addresses, import references and local identifiers. To check additional names, set `SIGNAL_PRIVATE_TERMS` in your local environment with a vertical bar between values. Keep those values and any logs out of screenshots.

Open a separate extraction and check both maps. Review source filenames, art, voices, audio, metadata and screenshots yourself. The offline **Check** screen offers a quick local inspection. Neither check can detect every private detail. Share only the reviewed ZIP, never the whole working folder, generated caches or logs.

A recipient can extract the ZIP and repeat **Check** and **Build** on the edited folder. For a playable release, the cooked scene pair needs a signed content package and a compatible director. The sample uses the same fixed asset paths as Signal Scenes, so your edit replaces the sample locally. The current tool does not publish a new episode, package arbitrary Blueprints or add new runtime triggers. Changes to in-game scripts follow the [code mod process](contributing_code_mods.md).
