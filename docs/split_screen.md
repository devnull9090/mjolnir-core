# Two-player split screen in Multiplayer and Firefight

Two people can play **Multiplayer** or **Firefight** in split screen on one PC.
Play against each other in a [private classic match](#play-classic-multiplayer)
or fight together in [Serverless Firefight](#play-local-firefight) on CU5.
Both players share one game installation and account.

**Xbox app on PC (CU5).** Player 2 can appear in the lobby and still
get a black screen when classic Multiplayer starts. We reproduced this
in private Slayer and CTF matches on Blood Gulch. If it happens, return
to the main menu, open **Split Screen** and choose **Remove Player 2**
to play with one local player. Both seats spawned in the same tests on
Steam. We’re tracking the Xbox app problem in
[#687](https://github.com/devnull9090/mjolnir-core/issues/687).

**Check your version first.** These steps use [Code Mods 0.77.0](https://mjolnircore.com/changelog/mods/0.77.0)
with **MJOLNIRLobby 0.49.0** and **MJOLNIRHud 0.34.1**. If you have Code Mods
**0.75.0 or 0.76.0**, use the [older setup](#playing-on-code-mods-0750-and-0760)
for two controllers and the extra step needed to start Firefight.

## Start a match

For classic Multiplayer, install a supported map in the MJOLNIR launcher
before starting the game. Firefight uses the game's own maps.

### Set up split screen

1. Connect the controllers, sign in and wait for shaders to load. Start
   with an empty fireteam.
2. Highlight **Multiplayer** or **Firefight** on the main menu. Press
   **D-pad Right** and then **A** to open **Split Screen** in the bottom-right
   [MJOLNIR panel](mod_menu.md). You can also click **Split Screen** or
   press **Ctrl+M** and then **Enter**.
3. Choose **Controls**, then set **Layout** to **Top and Bottom** or
   **Side by Side**. The same choices work in both modes.

   | Controls | Player 1, top or left | Player 2, bottom or right |
   | --- | --- | --- |
   | Two Controllers | Controller 1 | Controller 2 |
   | Keyboard + Pad | Keyboard and mouse | Controller 1 |

4. Choose **Add Player 2**. The panel shows **2/2** and returns focus to the
   mode you highlighted. Choose that mode to continue.

We verified both input setups on Steam CU5 using virtual Xbox controllers
in Capture the Flag on Blood Gulch and Gruntpocalypse on Zero Four. Each
player could move, aim and fire independently.

### Play classic Multiplayer

1. After [adding Player 2](#set-up-split-screen), open **Multiplayer**
   and check that the lobby lists both players.
   If you opened the lobby alone, choose **Invite / Split Screen** to add
   Player 2 there.
2. Choose the map, game type and rules, then **Start Game**. Try Slayer for
   a duel or Capture the Flag for opposing teams.
3. After the match, **Start Now** replays the same game. Select another map
   first to change it, or choose **Lobby** to edit the game settings.
   The results stay up until you decide.

### Play local Firefight

1. With Lobby 0.49.0, [add Player 2](#set-up-split-screen) and choose
   **Firefight → Create Match**. If you added Player 2 in the classic lobby,
   use **Back** to return to the main menu first. On Code Mods 0.75.0 or
   0.76.0, [start with Slayer](#playing-on-code-mods-0750-and-0760).
2. Pick a mode and map, then choose **Settings → Serverless**. Try
   **Gruntpocalypse** on **Zero Four**. Serverless games do not award
   challenge progress.
3. Choose **Play**. After the opening sequence, both players spawn as
   teammates with their own views and a shared pool of lives.

## Playing on Code Mods 0.75.0 and 0.76.0

Both releases include Lobby 0.48.0 and HUD 0.34.0. Install a classic map
such as **Blood Gulch** for either mode. Use **two controllers** and
**Top and Bottom**. A single controller in the first Windows slot can
move Player 1 alongside the keyboard, and the side-by-side Firefight HUD
can be misaligned.

1. Choose **Split Screen** in the left column of the main menu, then
   **Add Player 2**. The classic **Multiplayer** lobby opens automatically.
2. For **Multiplayer**, choose your map and game type, then **Start Game**.
   Use the mouse if the lobby ignores the controller.
3. For **Firefight**, a direct start can leave Player 2 with a black screen.
   Start a private **Slayer** match set to **Free for All** first. Once both
   players spawn, pause and choose **End Game**. Keep Player 2 connected,
   return to the main menu without restarting and choose **Firefight →
   Create Match**. Select **Settings → Serverless**, then **Play**. We
   verified this sequence on 0.75.0 with Blood Gulch followed by
   Gruntpocalypse on Zero Four.

## Return to one player

From the main menu or lobby, choose **Split Screen → Remove Player 2**.
The game restores your previous controller and screen settings. The lobby
stays private until you choose to share it.

**Ctrl+Y** adds Player 2 and **Ctrl+U** removes them from the main menu or
lobby. Use the menu if another mod has claimed a shortcut. Players cannot
join or leave in the middle of a match.

## Settings and compatibility

In the launcher's **MJOLNIRLobby** settings, **Local controls** sets the
default input setup. **Off** hides the setup menu and disables the shortcuts.
**Default layout** chooses the split direction. The defaults are two
controllers and top and bottom. Changes made in game last for that session.

### Do I need the UE4SS splitscreen mod?

No. MJOLNIR has its own local player controls. If you enabled the
[stock UE4SS SplitScreenMod](https://github.com/UE4SS-RE/RE-UE4SS/blob/main/assets/Mods/SplitScreenMod/Scripts/main.lua),
close the game, change `SplitScreenMod : 1` to `SplitScreenMod : 0` in
`ue4ss/Mods/mods.txt` and remove `ue4ss/Mods/SplitScreenMod/enabled.txt`
if present. Leave `Keybinds` alone. Restart the game. MJOLNIR detects the
stock mod and leaves its shortcuts and players alone while it is enabled.

### Why do both devices control Player 1?

Check your Lobby version and the controls row.
With a keyboard and one controller, choose **Keyboard + Pad** in the panel
or **Keyboard + Gamepad** in the lobby. With two controllers, check that
the game sees two separate devices before starting.
If a guest came from another mod, remove them using that mod or restart.

## What changes in local play

- The lobby is private and limited to two local players.
  Remove Player 2 before listing a game, inviting friends, following
  a join link or joining another host. Your saved maximum player count stays
  intact. [Fireteam tests](fireteam_join_and_cap.md) document the problems
  with third players and network joins.
- [The podium](multiplayer_postgame.md#the-podium) at the end of a match is one
  picture over the whole screen. Either player can ask to go on.
- Each classic match view has its own [HUD](multiplayer_hud.md#two-local-players). Hold
  **Tab** or **View** for the shared scoreboard. The [post-game screen](multiplayer_postgame.md)
  identifies each seat as P1 or P2. The guest has no separate hub profile.
  Player 1 controls shared dialogs, chat and [HUD shortcuts](controller_support.md).
  With Keyboard + Pad, Player 2 keeps the controller. With two pads, losing
  the first pad does not transfer shared actions to the second.
- Split screen does not support Campaign co-op, Forge, Theater, three or
  four local players, or a mix of local and online players. FlyCam stays
  off because its camera lock would also stop the guest.
