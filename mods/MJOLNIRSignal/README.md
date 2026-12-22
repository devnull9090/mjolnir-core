# MJOLNIRSignal

A local Sequencer director. Your actual equipped player appears in the intro, the game gives you control, and the outro starts when you reach a hovering survey drone.

## Install

With the game closed, use the current MJOLNIR Launcher. In **My Mods**, install and enable **MJOLNIRSignal**, **MJOLNIRFlyCam** 1.4 or later and **MJOLNIRLobby**. Install and enable [Signal Scenes](https://mjolnircore.com/mods/signal-scenes) in your active profile. Install Blood Gulch from Multiplayer. The [workshop](https://mjolnircore.com/docs/guides/signal-workshop) covers the two downloads, creator tools and recovery.

## Play

1. In modded mode, equip an outfit under **Profile → Customization → Armor**. Host **private free-for-all Slayer** on Blood Gulch alone, on foot. Team modes can supply their own uniform.
2. Use the standard first-person camera with HUD on and FlyCam off. Leave five metres behind and to each side, and clear ground and sky ahead.
3. In **Pause → MJOLNIR Tools**, choose **Play Signal** for the white drone and take A, or **Play Signal in Amber** for take B. The keyboard shortcuts are **Ctrl+F10** and **Shift+F10**. After six seconds, look for **Approach the drone**. Stop halfway or approach from the side. Get within **2.85 m** on the same level to trigger the five-second closing shot.
4. Check that the HUD and movement return after **Relay launched**. To change the character, equip another outfit before starting a new match.

Use **Pause → MJOLNIR Tools → Skip Scene** during a shot or **Stop Signal** to cancel the run. Signal keeps manual camera controls off while it directs a scene.

The console accepts `mjolnir_signal play standard a`, `mjolnir_signal play standard b`, `mjolnir_signal play amber a` or `mjolnir_signal play amber b`. Close the console after starting. Use `mjolnir_signal status`, `mjolnir_signal skip` during a shot, or `mjolnir_signal stop` to cancel. If a camera remains active after stopping, press **F8** once. Signal leaves the FlyCam body preference on **show**.

## Play in a saved look

With **MJOLNIRArmory** installed, `mjolnir_signal looks` lists your saved looks and `mjolnir_signal play look="Night Watch"` films one without equipping it. A stand-in wears it in both films; you walk as yourself in between. It holds a still pose with the assault rifle. The reply names any piece that is left out because you do not own it. If you own neither the armor nor the helmet in the look, the scene does not start. If you own only the helmet, the stand-in wears it on the armor you have equipped, where the two can be mixed.

## Runtime

Signal reads the local Lobby and FlyCam status files. It uses a controller frame event while active, plays fixed paths under `/Game/MJOLNIR/Director/Signal`, and binds the player's controlled third-person body without animation or transform tracks. The game continues to drive the character. It stops when the player or world changes. The role check rejects ambiguous occupants. No developer bridge, video, compiler, editor, public match, separate animation service or network connection to a director is required.

Close the game to disable or remove both Signal entries. Leave any components used by other mods in place.
