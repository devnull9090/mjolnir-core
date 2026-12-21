# Signal Studio | Camera and player rehearsal

Open `SignalStudio.uproject` in **Unreal Engine 5.5**. This is an editor project for planning the shots. [Watch the two in-game recordings and follow the Signal Workshop](https://mjolnircore.com/docs/guides/signal-workshop). This editor sample includes two rehearsal stages. The game runtime, player character and mod installer are separate and are not included.

## Rehearse a shot

1. Let the editor finish compiling the shaders. Press **Play** in the Preview level. The camera starts behind the scale guide and cuts to the drone at frame 105. Stop the simulation to reset.
2. In the Content Browser, open `MJOLNIR/Director/Preview_Departure` and press **Play** to check the orbit and launch.
3. Under `MJOLNIR/Director/Signal`, double-click a sequence. Enable the camera icon on Camera Cuts and scrub the timeline. Hover over the viewport and press **G** to switch to Game View if editor icons block the shot. The matching take B assets end in `_B`. Each level's automatic preview uses take A.

The two stages are independent. In the recordings, gameplay connects them. In each preview level, select **Play to preview Arrival** or **Play to preview Departure**. Its **Binding Overrides** supplies the actor labelled **Player | Scale guide** for that level's `Player` role. In the sequence asset by itself, that role can appear unbound. Its actor comes from the level at playback. The guide is visible on the stage independently of opening the sequence.

| Sequence | Frames at 30 fps | Performance |
|---|---|---|
| LS_Arrival | 0–179 | The drone approaches. The two cameras cut at 105. S_Arrival starts at 0. |
| LS_Standby | 0–59 | A clean 2-second loop starting 6 seconds into the baked take. The player owns the view. |
| LS_Departure | 0–149 | The drone leaves. The orbit follows it upward. S_Departure starts at 0. |

## Block a player

The drone's hover point is the origin. Units are centimetres. The player approaches along positive X. The cyan bar marks the shoulder line. The amber ring marks the eye line. The guide starts at X = −670 for arrival and X = −177 for departure. The final distance in play varies with player momentum. Keep the upper body in frame across a range of positions. Check both cameras at full speed.

Use a copy of the maps to try your own performer. You can hide the guide and place an owned character on the mark for framing. For a baked performance, use a separate skeletal actor with a compatible rig. Keep body animation, hand pose and root motion on that performer during the experiment. Check the costume, weapon grip and restored controls separately in the game.

## What the playable build does

The game provides the actual Spartan. The director finds the controlled third-person actor and binds it to `Player` for both scenes. There are deliberately no tracks on that role. The game continues to animate and equip it. The `Relay` role drives one original survey drone, including its skeletal performance and material choices. A/B selects a drone take and cameras. It does not choose a body type or drive player mocap.

This kit includes the two original 13-second drone takes as FBX, two synthesized WAV cues, a Blueprint, materials, the six sequences and two staging levels. The game supplies all character assets. These uncooked editor files cannot be installed as a mod.

## First camera edit

Open `LS_Arrival_B`, move to frame 54 and select **Approach**. In Details under Camera Settings, change Field Of View from 64 to 54 with Auto Key off. Right-click the camera in Sequencer and select **Save Default State**. Save and reopen the sequence. Check the tips of the drone's fins at your intended aspect ratio. The narrower lens can crop them.

## Keep the original ZIP clean

Keep an untouched copy of the downloaded ZIP and edit a separate extraction. To pass the original sample to another creator, send the [workshop link](https://mjolnircore.com/docs/guides/signal-workshop). You can also share the untouched ZIP with its license.

Opening Unreal can add local settings and logs. Creating or duplicating a sequence can record the current account name in the asset. If you share an edit, review sequence metadata, notes, import paths, filenames, images and audio. Start from a clean extraction, copy only the intended changes and keep the editor's generated folders out of the archive. Inspect all files again before sharing.

## Play or export

Install [MJOLNIRSignal](https://mjolnircore.com/mods/mjolnir-signal) and [Signal Scenes](https://mjolnircore.com/mods/signal-scenes) in the current MJOLNIR Launcher. Enable FlyCam 1.4 or newer and Lobby. Host private free-for-all Slayer alone on Blood Gulch. On open ground in first person, press **Ctrl+F10** or **Shift+F10**. Walk within 2.85 metres of the drone to start the closing shot.

To try your edits in the game, save your sequence and close the editor. Get the [Studio tools](https://github.com/devnull9090/mjolnir-core/tree/main/examples/director) and follow [Export a shot and play it](https://mjolnircore.com/docs/guides/signal-workshop). Check validates a copy, Share exports a clean editor ZIP and Build cooks compatible scenes. Add `-Install` with the game closed to test them locally. Remove the SignalStudio local build after testing. The original game assets and player saves stay on the player's computer.
