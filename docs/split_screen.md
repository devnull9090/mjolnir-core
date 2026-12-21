# Two-player split screen

Play a private classic multiplayer match or [local Firefight](#play-local-firefight)
on one PC. Choose two controllers or a keyboard, mouse and one controller.
The two views can be stacked or side by side.

Both players use the same game installation and account. For classic
multiplayer, install a supported map in the MJOLNIR launcher. Firefight
uses the game's own maps.

**Version check.** These steps use **MJOLNIRLobby 0.49.0** for the
[bottom-right panel](mod_menu.md), separate controller routing and
Firefight teams on CU5. Use **MJOLNIRHud 0.34.1** for the side-by-side
Firefight HUD. These changes are not in Code Mods 0.75.0.

On **Code Mods 0.75.0** (Lobby 0.48.0, HUD 0.34.0), choose **Split Screen**
in the left column. Adding Player 2 opens the classic multiplayer lobby.
Use two controllers. A single controller in the first Windows slot still
controls Player 1 alongside the keyboard. For Firefight, use the
[0.75.0 workaround](#play-local-firefight) below.

## Start a classic match

1. Connect the controllers. Finish signing in and wait for shaders to load.
2. On the main menu, choose **MJOLNIR → Split Screen** in the bottom right.
   Click it, press **Ctrl+M**, or highlight **Multiplayer** and press
   **D-pad Right** then **A**. In a solo multiplayer lobby, choose
   **Invite / Split Screen** instead.
3. Select the controls row to switch input setups. Select the layout row to
   switch between **TOP AND BOTTOM** and **SIDE BY SIDE**.

   | Controls | Player 1, top or left | Player 2, bottom or right |
   | --- | --- | --- |
   | Two controllers | Controller 1 | Controller 2 |
   | Keyboard + gamepad | Keyboard and mouse | Controller 1 |

4. Choose **Add Player 2**. From the main menu, check for **2/2** and open
   **Multiplayer**. Check the two seats in the lobby. Choose a map,
   game type and rules, then **START GAME**. Try Slayer for a duel or
   Capture the Flag for opposing teams. On 0.75.0 use the mouse to click
   **START GAME** if the lobby ignores the controller.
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

## Play local Firefight

1. On CU5, highlight **Firefight** and open **MJOLNIR → Split Screen**.
   Choose the controls and layout, then **Add Player 2**. The panel
   shows **2/2** and returns focus to **Firefight**. If you added a player
   in the classic lobby, use **Back** to return to the main menu.
2. Choose **Firefight → Create Match**. Pick a mode and map, then open
   **Settings** and select **Serverless**. The game does not award
   challenge progress in this mode.
3. Choose **Play**. After the opening sequence, both players should spawn
   as teammates with their own views. Check each player's movement and aim
   separately. The team shares its remaining lives.

**Workaround for Code Mods 0.75.0.** Starting Firefight directly can leave
Player 2 with a black screen. Use **two controllers** and **Top and Bottom**.
Start a private **Slayer** match set to **Free for All** on a classic map.
When both players spawn, pause and choose **End Game**. Keep both players
connected, return to the main menu and follow step 2 above without restarting
the game. This worked on Blood Gulch followed by Gruntpocalypse on Zero Four.
It does not fix keyboard and controller sharing or the side-by-side HUD.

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

If both devices move Player 1, check your Lobby version and the controls row.
With a keyboard and one controller, choose **Keyboard + Pad** in the panel
or **Keyboard + Gamepad** in the lobby. With two
controllers, check that the game sees two separate devices before starting.
If a guest came from another mod, remove them using that mod or restart.

## What changes in local play

- The lobby is private and limited to two local players. Start with an empty
  fireteam. Remove Player 2 before listing a game, inviting friends, following
  a join link or joining another host. Your saved maximum player count stays
  intact. [Fireteam tests](fireteam_join_and_cap.md) document the problems
  with third players and network joins.
- Each classic match view has its own [HUD](multiplayer_hud.md#two-local-players). Hold
  **Tab** or **View** for the shared scoreboard. The [post-game screen](multiplayer_postgame.md)
  identifies each seat as P1 or P2. The guest has no separate hub profile.
- This feature covers classic multiplayer and local serverless Firefight.
  Campaign co-op, Forge, Theater, three or four local players and a mix of
  local and online players are outside its scope.
