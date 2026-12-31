# Director · Make your first film

Shoot a ten-second reveal in Blood Gulch with your own Spartan and a parked Warthog. You can do it solo with FlyCam, a game recorder and a video editor. The Unreal Editor is optional.

![Grass Detail, frame 55. The camera looks over two helmets toward the far base. You can frame the same view with your Spartan alone.](images/director/valley.webp)

## Set up the shot

1. On Windows, set up Campaign Evolved in the [MJOLNIR Launcher](https://mjolnircore.com/download). With the game closed, enable UE4SS, **MJOLNIRLobby** and [MJOLNIRFlyCam](https://mjolnircore.com/mods/mjolnir-flycam) in **My Mods → Script mods**. Install Blood Gulch from **Multiplayer**.
2. Pick armor under **Profile → Customization → Armor**. Launch modded play and host a private, free-for-all Slayer match on Blood Gulch. Start alone with the default vehicles. Stand on foot near a parked Warthog, facing away from it. Leave a clear path in front of your helmet.
3. Press **F8**. You should see the world without the HUD or first-person weapon. Hold **Tab** to check the map, player lock and saved shots. If the panel says **PLAYER NOT LOCKED**, move the camera with the numpad so the Spartan stays put.
4. Fly with **WASD** and the mouse. **E** rises, **Q** descends, **Left Alt** slows you down. Hold **Z** to zoom in or **X** to widen. **R** resets the lens and roll. Release Tab before recording.

Use a game or window capture at **30 fps**. Record a few seconds, play it back and make sure the picture moves, the game is audible and desktop notifications stay out of the shot. FlyCam moves the camera. Your recorder makes the video.

## Shoot three takes

Pick three consecutive **empty** slots. These examples use 1, 2 and 3. Saving to an occupied slot replaces the old view. **Ctrl+Z** undoes a shot save during this session.

| Final frames | Set the camera | Record |
| --- | --- | --- |
| 0–59 | Back up to show the base and Spartan. Leave the Warthog outside the frame. Save with **Ctrl+1**. | Hold for two seconds. Let the wind establish the location. |
| 60–179 | Fly around to the front. Keep the vehicle behind the helmet. Save the close-up with **Ctrl+2**. Strafe until the vehicle clears the shoulder and save with **Ctrl+3**. | Start tight and slide sideways to reveal the parking job. |
| 180–299 | Move low beside the tire and point back up at the Spartan. | Hold for four seconds. Give the viewer time to notice the gap, then add your line or caption. |

Press a number to jump to its view. Press **2**, then **Page Down** to rehearse the move to 3. This shortcut chooses the duration automatically. If the camera passes through the Spartan or a wall, move the endpoints and rehearse again.

### Time the move precisely

In the Unreal console (**~**), enter the following line with your own slot numbers. This repeats each endpoint so you have time to close the console and trim the recording.

```text
mjolnir_camera play 4 smooth 2 2 3 3
```

The number **4** means seconds per segment. The first four seconds hold at 2, the next four slide to 3 and the last four hold at 3. Start recording before the command, close the console, then keep the middle four seconds. If you use the keyboard shortcut instead, trim the surrounding holds to fit the same four-second space.

Use `mjolnir_camera stop` to stop a move. **F8** returns control to the player. Check that your HUD, weapon and movement are back before leaving.

## Borrow a camera from Grass Detail

On the [Director page](/director), choose a frame and open **Try frame … in FlyCam**. Select **16:9 wide** or **9:16 portrait**. Enter each line separately on the same map. For example, these are the wide camera settings from the conversation at frame 105.

```text
mjolnir_camera pos 12885.84 25308.97 667.75
mjolnir_camera rot 2.46 -114.61 0
mjolnir_camera fov 43.34
```

Position is X, Y, Z in Unreal centimetres. Rotation is pitch, yaw, roll in degrees. The last line sets the horizontal field of view (FOV). A smaller angle gives a tighter shot. Use `mjolnir_camera where` to check the result. These commands only set the view. The cast, special props, lighting, focus pulls and action in the films were staged separately.

Each film has a **shot list** you can download as a CSV. Each row gives the first and last frame **inclusive**, the action and the sound cue. The seven numbers after `sample_frame` describe the wide camera at that instant. The next seven describe portrait. Read them in the same 3 / 3 / 1 groups as the commands above. Blank camera columns mark a closing card or black frames. Duplicate a sheet and replace the actions and cues with your own.

Check the map in the FlyCam panel before you start. The holiday films use the Blue Base and Red Base locations at different times of day. [Snow Gulch](/mods/ce-snow-gulch) gives you the winter landscape. For the galley in [Yes, Chef!](director_chef.md), you can move every camera to a set of your own.

## Film a second character solo

For a conversation, you can record the two sides separately. Keep one speaker looking screen right and the other looking screen left. Leave space in front of each visor. Record a silent reaction as well as the line so you can cut to the listener a few frames early.

Want to try another costume? Exit FlyCam, follow [Signal Workshop](signal_workshop.md#play-in-a-saved-look) and run `mjolnir_signal looks` with the Armory installed. Pick a saved name and substitute it in `mjolnir_signal play amber b look="Night Watch"`. Signal puts one stand-in in its drone scene. The three independently animated performers in Grass Detail used custom staging.

## Cut, mix and check

- **Edit at 30 fps.** Align the three clips with the table. Frame 299 is the last image. Playback ends at 10 seconds. A sound cue on frame 180 starts at 6 seconds.
- **Make a second composition.** Start with 1920 × 1080 and 1080 × 1920 timelines. For a native portrait take, match the capture viewport to 9:16 and refilm the move. A field-of-view change alone leaves the window shape unchanged. On a wide-only setup, leave room for a vertical crop and check both endpoints before recording.
- **Use sound to connect the cuts.** Carry one bed of outdoor ambience across all three shots. Record dialogue separately. Place a nearby voice slightly toward the speaker and bring it back toward center as the face crosses the frame. Listen on headphones, then check the words on a phone.
- **Export and watch the file.** Try H.264 video in MP4 with 48 kHz stereo AAC. Check the first and last frames, caption timing and any clipped audio. Review the whole picture for names, chat and overlays. Share the finished export and only material you have permission to distribute. Leave raw sessions, configuration, credentials and game files out of the package.

## Choose your next shot

- [Follow the Magnum in slow motion](director_grass_detail.md) and try a camera move from the flight.
- [Stage the Warthog jump](director_warthog.md) and rehearse the camera after landing.
- [Open a can in Overlook](director_overlook.md) and try the slow push across Blood Gulch.
- [Pass the ham at Christmas dinner](director_christmas.md) and cut from a flying slice to a guest on the radio.
- [Land a Pelican in Snow Gulch](director_landing.md) and use the snow to sell its weight.
- [Cook with the Grunts in Yes, Chef!](director_chef.md) and follow the butter through the galley.
- [Get everybody in the New Year’s photo](director_everybody_in.md) and frame fireworks for two screens.
- [Use Theater for moving gameplay](theater_guide.md#in-game-theater-hud--controls). Play a saved film, press **F6** for camera modes, **H** for the HUD and **− / +** for speed. Record the playback to make a video.
- [Open Signal Workshop](signal_workshop.md) to change a lens in a UE 5.5 project and play the result with your own armor. End FlyCam before starting Signal. The [FlyCam reference](../mods/MJOLNIRFlyCam/README.md) covers controllers, more shots and named paths.
