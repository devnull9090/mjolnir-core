# Two-player split screen

Play a private classic multiplayer match on one PC with two controllers
or a keyboard, mouse and one controller. Choose a top-and-bottom or
side-by-side layout for the two views.

Use the MJOLNIR launcher to install a supported multiplayer map and update
to **MJOLNIRLobby 0.48.0** and **MJOLNIRHud 0.34.0** or later. Both players
use the same game installation and account. The controls are built in.

## Start a match

1. Connect the controllers. Finish signing in and wait for shaders to load.
2. Choose **SPLIT SCREEN** on the main menu. If you already have a solo
   multiplayer lobby, choose **INVITE / SPLIT SCREEN** instead.
3. Select the controls row to switch input setups. Select the layout row to
   switch between **TOP AND BOTTOM** and **SIDE BY SIDE**.

   | Controls | Player 1, top or left | Player 2, bottom or right |
   | --- | --- | --- |
   | Two controllers | Controller 1 | Controller 2 |
   | Keyboard + gamepad | Keyboard and mouse | Controller 1 |

4. Choose **ADD PLAYER 2**. Check the two seats in the lobby. Choose a map,
   game type and rules, then **START GAME**. Try Slayer for a duel or
   Capture the Flag for opposing teams.
5. After the match, **START NOW** replays the same game. Select another
   map first to change it, or choose **LOBBY** to edit the game settings.
   The results stay up until you decide.
6. To return to one player, open **SPLIT SCREEN** in the lobby or main menu
   and choose **REMOVE PLAYER 2**. The game restores your previous controller
   and screen settings. The lobby stays private until you choose to share it.

**Ctrl+Y** adds Player 2 and **Ctrl+U** removes them from the main menu or
lobby. The setup screen shows the shortcut when it is available. Use the
menu if another mod has claimed a key. Players cannot join or leave in the
middle of a match.

## Settings and compatibility

In the launcher's **MJOLNIRLobby** settings, **Local controls** sets the
default input setup. **Off** hides the setup menu and disables the shortcuts.
**Default layout** chooses the split direction. The defaults are two
controllers and top and bottom. Changes made in game last for that session.

If you used the [stock UE4SS SplitScreenMod](https://github.com/UE4SS-RE/RE-UE4SS/blob/main/assets/Mods/SplitScreenMod/Scripts/main.lua),
close the game, change `SplitScreenMod : 1` to `SplitScreenMod : 0` in
`ue4ss/Mods/mods.txt` and remove `ue4ss/Mods/SplitScreenMod/enabled.txt`
if present. Leave `Keybinds` alone. Restart the game. MJOLNIR detects the
stock mod and leaves its shortcuts and players alone while it is enabled.

If both devices move Player 1, check the controls row against the table.
With a keyboard and one controller, choose **KEYBOARD + GAMEPAD**. With two
controllers, check that the game sees two separate devices before starting.
If a guest came from another mod, remove them using that mod or restart.

## What changes in local play

- The lobby is private and limited to two local players. Start with an empty
  fireteam. Remove Player 2 before listing a game, inviting friends, following
  a join link or joining another host. Your saved maximum player count stays
  intact. [Fireteam tests](fireteam_join_and_cap.md) document the problems
  with third players and network joins.
- Each view has its own [HUD](multiplayer_hud.md#two-local-players). Hold
  **Tab** or **View** for the shared scoreboard. The [post-game screen](multiplayer_postgame.md)
  identifies each seat as P1 or P2. The guest has no separate hub profile.
- This feature covers classic multiplayer. Campaign co-op, Forge, Theater,
  three or four local players and a mix of local and online players are
  outside its scope.
