# Controller support and keyboard shortcuts

Hold **View** for the scoreboard. Keep holding it and tap the D-pad to
chat, open the sound mixer or check the Pelican Warfare map. On a keyboard,
hold **Tab** for scores and press **T** to chat.

## Set up a controller

Use a matched set of MJOLNIR mods. This guide covers **Core 1.2.0**,
**Lobby 0.50.1**, **HUD 0.35.0**, **Theater 0.4.1** and **Level Loader 0.28.0**.
Keep the matching Lobby and Theater DLLs and the MJOLNIR UI package
installed. Older sets, including
Code Mods 0.77.0, lack some of these shortcuts.

1. Connect your controller. Custom menus and the on-screen keyboard use
   **XInput** on Windows. If your pad works in gameplay but misses menu
   actions, check whether Steam Input presents it as an Xbox controller.
2. Wait for the main menu to finish loading. Highlight **Multiplayer** or
   **Firefight**, then press **D-pad Right** to reach the
   [MJOLNIR panel](mod_menu.md). Press **Left** to return to the mode list.
3. Open **Multiplayer** and try moving the cyan highlight. Use **LB** and
   **RB** to jump between sections. **A** selects and **B** goes back.

This guide uses Xbox button names. **View** is the small button left of
the center button, sometimes called **Back**. **LS** and **RS** mean
clicking a stick. **LB/RB** are the bumpers above the **LT/RT** triggers.
Use the matching positions on other layouts.

## Match shortcuts

Start with **View** held, tap one direction, then release the buttons.
Release View before using the D-pad for a normal game action.
The [match reference card](multiplayer_hud.md#match-shortcuts) shows
where each shortcut sits on the D-pad.

| Action | Controller | Keyboard and mouse |
| --- | --- | --- |
| Standings | Hold View | Hold Tab |
| All chat | View + Left | T or Home |
| Team chat in a team game | View + Right | Y |
| Select a player for [voice chat](fireteam_voice.md#mute-someone) | Hold View and tap LB/RB | Hold Tab and press Up/Down |
| Mute or unmute the selected player | Keep holding View and press Y | Keep holding Tab and press V |
| Toggle the Warfare map | View + Up | M |
| Change zoom with the map open | View + Down | N |
| Sound mixer with the map closed | View + Down | `/sounds` or `/mixer` in chat |
| Go on from [the podium](multiplayer_postgame.md#the-podium) | A | Enter or Space |

**Pause → MJOLNIR Tools** lists available local actions in custom matches,
the [Armory](armory.md) included. There, hold **LT** or **RT** to turn your
Spartan and click the right stick to zoom.
Use it to open the mixer, change HUD color or start FlyCam. With Signal
installed, a private solo Slayer host can also start a scene, skip it or
stop the run. See [Signal setup](../mods/MJOLNIRSignal/README.md).

### Practice in a private match

1. Open chat with **View + Left**. On first use, focus **I Agree** or
   **Not Now** and press **A**. **B** declines. The keyboard equivalents
   are **Enter** and **Esc**.
2. To see the available commands, type `/help` and press **RB**. The slash
   is at the right end of the third row. Use **LB** to complete a partial
   command or player name. Press **B** to discard a draft.
3. With the map closed, open the [sound mixer](sound_mixer.md) with
   **View + Down**. Choose a sound with Up/Down and change it by 1 dB
   with Left/Right. The left end mutes it. Use **LB/RB** to change page
   and **B** to save and close. Arrow keys, Page Up/Down, mouse dragging
   and **Esc** work too. Reset all levels with **X** twice or **F1** twice
   within two seconds.

![The mixer on Zanzibar in an earlier build. The dot marks an audible sound. Current controls also let you adjust a selected row with the D-pad.](images/sound_mixer_zan.png)

### Pelican Warfare

Use **View + Up** to open or close the [tactical map](pwr_tactical_map.md).
While it is open, **View + Down** cycles overview, 2× and 4×. Close the map
before using that shortcut for the mixer.

Press your mapped **Jump** button to leave the Pelican and press it again
to deploy. The default is **A** or **Space**. Steer with the left stick or
movement keys and hold **LS** or **Shift** to brake under the canopy.

## Menus and text fields

| Action | Controller | Keyboard and mouse |
| --- | --- | --- |
| Open the MJOLNIR panel | Right from Multiplayer or Firefight | Ctrl+M or click a row |
| Move the highlight | D-pad or left stick | Arrow keys or point with the mouse |
| Select or go back | A or B | Enter or Esc, or click |
| Jump between sections | LB or RB | Page Up or Page Down |
| Open a lobby player card | Focus a player and press A or X | Enter, F1, click or right-click the player |
| Mute or unmute on another player's card | Y or select the voice button | V or click the voice button |
| Edit a search, join code or report | Y, or A on the field | Focus the field and type or paste |

### Set up a custom game

As host, start on **Start Game** and use the D-pad or arrow keys.
Press **Right** for **Map**, **Right** again for **Game Type**, then
**Down** for **Game Settings**. Press **A** or **Enter** to open the cyan
card, or click it. **Left** from Map or Game Settings returns to the
action list. Guests can read the host’s choices.

![Multiplayer with Game Settings highlighted in cyan below the Map and Game Type cards. Theater and Back are on the left.](images/controller-lobby.jpg)

In **Game Settings**, move up or down a row, choose the left or right
arrow, then press **A** or **Enter** to change the value. Press **B** or
**Esc** to return to the lobby.

![Game Settings with a category list on the left, adjustable rules in the center and help on the right.](images/controller-settings.jpg)

On a player card, **B** closes the card even when the selected button
says **Move**. Use the labeled button to change teams.

### Follow a map download

If the host picks a map you need, choose **Download Map** or **Update Map**.
Once the transfer starts, select **Hide** with **A**, **Enter** or a click
to return to the lobby. The download continues in the background.

Your player row fills from left to right as the map downloads. The label
shows the map code, percentage and estimated time left. If the file size
is unknown, you'll see **Downloading** without a percentage. The estimate
appears once the game can measure your speed. **Waiting** means progress
has stopped updating. At 100%, give the game time to finish installing.
You can still select the row to open the player card.

![A player row filled almost two thirds of the way across, showing BGL downloading at 64% with 38 seconds left.](images/controller-download.jpg)

*In-game example using simulated download progress.*

### Browse recordings

Open [Multiplayer → Theater](theater_guide.md) and use **LB/RB** or
**Page Up/Down** to move between films, actions and filters. Select a
row before choosing **Play Film**. **Y** opens search. If a film is
missing, clear the search, choose **All Films**, then **Refresh**.
Use **Older Films** and **Newer Films** when the list spans two pages.

### Typing on a controller

Use the D-pad or left stick to move through the on-screen keyboard. It
wraps at the edges. **A** adds a character, **X** erases one, **Y** adds
a space and **LS** switches case. The grid has English letters, numbers
and punctuation. You can also type or paste with a physical keyboard.

- **In a menu**, **RB** keeps the text and **B** restores the old value.
  Choose **Join**, **Select** or **Send Report** separately. Clicking
  the field, pressing Enter or unplugging the controller returns the
  draft to the text box.
- **In chat**, **RB sends** the message. **B** cancels. On a keyboard,
  use **Tab** to complete, **Enter** to send and **Esc** to cancel.

## Two players on one PC

In [Split Screen](split_screen.md), either player can hold View for
standings and press A to go on from the podium. Player 1 controls shared
menus, chat and account actions.
**Keyboard + Pad** assigns the controller to Player 2. Choose **Two
Controllers** for a controller host and a controller guest. Each player
keeps their own Warfare bindings. FlyCam requires a single local player.

## Forge, Theater and FlyCam

- **[Forge](forge.md#xbox-controller-controls)** — D-pad Up switches
  Monitor and Spartan. As the Monitor, press **X** for the Inspector
  and then **Y** for Create. In Hybrid, **Y in the world deletes a held
  or targeted object**. Use it for Create only when aiming at empty space
  with nothing held. In Reach Classic, **B** opens Create. In a menu,
  **A** applies, **B** closes, **LB/RB** change tabs and **LT/RT** change
  pages. **F5** saves the layout. Change colors through the pause menu.
- **[Theater](theater_guide.md)** — **LB/RB** or brackets jump between
  bookmarks. D-pad Down/Up or −/+ changes speed. **A** or **P/Space**
  pauses, **Y** or **F6** changes camera and **X** or **H** toggles the HUD.
  **View + X** or **F7** in the browser or post-game menu only highlights
  Share. During playback, repeating the shortcut within four seconds
  **shares the playing film publicly**. Let the prompt expire to cancel.
- **[FlyCam](../mods/MJOLNIRFlyCam/README.md)** — Hold **View** and
  click and hold **RS** for half a second, or press **F8**. Release
  both buttons. Fly with the sticks and triggers. **View** opens the
  shot list. Pick a slot with the D-pad, then **X** saves, **A** jumps
  and **Y** flies there. Press **X** twice within three seconds to
  replace a shot. **B** closes the list and **B** in flight exits.

## If a shortcut does nothing

- **Gameplay works but menus do not** — Check XInput, the mod versions
  above and the Lobby DLL. In split screen, use Player 1 for shared actions.
- **The first press after reconnecting is ignored** — Return to the game
  window, release buttons and triggers, center the sticks and press again.
  Controls held during a switch are ignored to prevent accidental actions.
- **Back closes only one panel** — A keyboard, report or player card
  closes first. Release **B** before pressing it again to leave the parent.
- **Down changes zoom instead of sound** — Close the map with **View + Up**,
  then use **View + Down**. If a tool is missing from the pause menu,
  check that its mod is installed and available in the current mode.
