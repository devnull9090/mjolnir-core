# Signal Workshop · Playable cutscenes

Rehearse an intro and outro in Unreal Engine 5.5 Sequencer. See how a private match keeps the player's armor in both shots and lets them decide when to trigger the ending.

## Open the project

The [Signal Studio project](https://releases.mjolnircore.com/workshops/signal/1.0.0/SignalStudio-UE55.zip) opens directly in **Unreal Engine 5.5**. The [offline workshop](https://releases.mjolnircore.com/workshops/signal/1.0.0/Signal-Workshop-UE55.zip) includes the same project, both recordings, full-resolution screenshots and a local folder check. Open `Start.html` to use the offline guide.

You can rehearse both scenes without a game installation. The recordings show a separate MJOLNIR prototype in a solo, private free-for-all Slayer match on Blood Gulch, Steam CU5. The game supplies all character assets.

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

The recordings use the original **64°** lens. The tighter setting was verified in the saved editor project and cooked sequence.

## Put the equipped player in both shots

Open a preview map and select its **Play to preview** Level Sequence actor. Under **Binding Overrides**, find the **Player** role. Each map supplies the scale guide at playback, so the row can appear unbound when you open the sequence by itself.

- **Player** has no animation, visibility or transform tracks. In the match, the director finds the third-person body controlled by the local player and binds that same actor to both sequences. The game continues to animate the body and equip the armor, cloth, material finishes and weapon.
- **Relay** is the animated drone. One `BP_Relay` actor carries its pose through the three sequences. Its hover mark is the origin. The player starts at X = −670 cm. The departure map uses X = −177 cm as an example endpoint. Allow room for momentum, slopes and different approach angles.

![The editor's departure stage places the scale guide near the drone for the closing camera.](https://releases.mjolnircore.com/workshops/signal/1.0.0/exit.png)

Watch [the editor and the game side by side](https://releases.mjolnircore.com/workshops/signal/1.0.0/studio-to-game.mp4). At the first handoff the pistol and HUD return. The drone waits while the player walks partway, then the orbit begins **within 2.85 metres**. After launch, look for the player backing away under their own control.

![First-person gameplay with the objective active. The drone is still 6.7 metres away.](https://releases.mjolnircore.com/workshops/signal/1.0.0/objective.jpg)

[Compare the two armor runs](https://releases.mjolnircore.com/workshops/signal/1.0.0/armor-comparison.mp4). Timberwolf is on the left and Splintered Warden on the right. Check the backs, sleeves and helmets through both cuts. In five complete runs, those two outfits and Hidden Blade stayed on the controlled actor. Team modes can substitute a uniform. The camera shows whatever the match equipped.

## Connect a scene to gameplay

The prototype uses a small game-side director. The two editor maps let you rehearse framing and timing independently. Moving a scene into a match also takes a game cook and runtime integration.

1. Cook the sequences, drone, materials and sounds with their bindings intact. Keep the preview levels and source art in the editor project.
2. At the start, check the local player and controller. Bind the active third-person body to **Player** and the drone to **Relay**. Use the sequence cameras for arrival.
3. At the end of arrival, restore first-person input and the HUD. Run the standby loop on the drone alone. Test by waiting, walking partway and approaching from the side.
4. When the player enters the radius, frame the actual approach and play departure. On completion, cancellation or a change of controlled character, release the cameras and temporary actors. Keep the player's own body intact.

The [code mod process](contributing_code_mods.md) covers review and distribution of in-game scripts. The project ZIP is for Sequencer. Copying its uncooked assets into the game cannot start a match or trigger the handoff.

## Try a captured performance

Duplicate a preview map and put a separate skeletal performer you have permission to use on the mark. Bake a short body and hand performance on its target rig. Check a wrist turn, finger contact and weapon grip across one camera cut. Add one sound cue and run the shot at full speed.

Keep that performance on the separate actor. Playing it in a match needs a compatible rig, a new binding and a test of the return to player control. Signal demonstrates equipped armor on the live body. It leaves player mocap, automatic body-type selection, firefight triggers and synchronized multiplayer scenes for future experiments.

## Share an edit safely

For the unchanged sample, send this guide or the original download. Unreal can write account details into sequence metadata when you create or duplicate an asset. Opening a project also creates local settings and logs.

For an edit, start with a fresh extraction. Include only intended changes. Inspect author fields, notes, source file paths, filenames, screenshots and audio. Exclude `Saved`, `Intermediate`, `Binaries`, `DerivedDataCache` and local configuration. Open a separate extraction of the finished archive and check both maps.

The offline guide's **Check** section looks for missing template files and sequence author tags on your device. It sends no project files anywhere. Review the final archive and media yourself, even if the file check passes.
