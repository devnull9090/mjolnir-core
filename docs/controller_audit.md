# MJOLNIR controls and HUD audit

**Hold View to see match standings and shortcuts.** With View held, press D-pad Left for chat, Right for team chat, Up for the Pelican Warfare map or Down for the sound mixer. On an open map, Down changes zoom. Release View before using a normal D-pad action.

These are Xbox button names. **View** is the small button to the left of the Xbox button, sometimes labeled **Back**. **LS** and **RS** mean stick clicks when used as buttons. For a different layout, use the equivalent positions. Windows must expose a controller through XInput for the custom UI-only controls. A controller presented as an Xbox pad through Steam Input can use that path. The camera and replay controls can also read a gamepad that Unreal recognizes directly.

Install matching versions of Core, Lobby (including its native DLL), HUD and Level Loader together. The launcher normally installs them with a map pack. Keep the MJOLNIR UI package installed. Optional tools appear only when their mods are available.

## Menus

| Task | Controller | Keyboard and mouse |
| --- | --- | --- |
| Open the [MJOLNIR panel](mod_menu.md) | Right from Firefight or Multiplayer | Ctrl+M or click a row |
| Move the highlight | D-pad or left stick | Arrow keys or point with the mouse |
| Select or go back | A or B | Enter or Esc, or click the button |
| Jump to another section | LB / RB | Page Up / Page Down |
| Open a lobby player card | Focus a player and press A or X | Enter, F1, click or right-click the player |
| Adjust a game setting | Up / Down changes row. Left / Right selects an arrow. A applies it. | Same with arrow keys and Enter, or click the value or an arrow |
| Edit map or film search, a join code or a report | Y, or A on the field | Focus the field and type or paste |
| Find the Share button in Theater or Post-Game | View+X | F7 |

The cyan highlight follows focus and scrolls into view. A report, player card or on-screen keyboard closes before its parent. **B always dismisses a player card**, even when the last button says Move. Choose the labeled button to change teams. A Share shortcut in a menu only moves focus. Selecting Share is a separate action.

### Typing on a controller

Use the D-pad or left stick to move around the keyboard. It wraps at the edges. A adds a character, X erases the previous character, Y adds a space and LS switches case. RB keeps the text. B restores the previous value. Use **Join**, **Select** or **Send Report** to act on the value. To switch to physical typing, click the text field or press Enter. Disconnecting the pad also returns the draft to the field.

In match chat, **LB** completes a command or name, **RB** sends and **B** cancels. The slash is at the right end of the third row. Use `/help` for commands. Physical typing and paste still work. The controller grid provides English letters, numbers and punctuation. Erase handles a UTF-8 character as a unit.

## During a match

| Task | Controller | Keyboard and mouse |
| --- | --- | --- |
| Show shared standings | Hold View | Hold Tab |
| All / team chat | View + Left / Right | T or Home / Y |
| Respond to chat rules | Move to I Agree or Not Now and press A. B declines. | Enter on the selected choice, Esc to decline or click a choice |
| Complete / send / cancel chat | LB / RB / B | Tab / Enter / Esc |
| Toggle the [Warfare map](pwr_tactical_map.md) | View + Up | M |
| Cycle overview, 2× and 4× | View + Down with map open | N |
| Exit the Pelican or deploy | Mapped Jump, normally A | Mapped Jump, normally Space |
| Steer / brake under canopy | Left stick / hold LS | Mapped movement / hold Shift |
| Open the [mixer](sound_mixer.md) | View + Down with map closed | `/sounds` or `/mixer` in chat |
| Move / adjust sound | Up or Down / Left or Right on D-pad or left stick | Arrow keys or drag a slider |
| Page / reset all / close | LB or RB / X twice / B | Page Up or Down / F1 twice / Esc, or click the labeled buttons |

**Pause → MJOLNIR Tools** offers local actions such as Sound Mixer, Next HUD Color, FlyCam and Toggle HUD. F5 cycles enabled color presets outside Forge. In Forge it saves the layout. Signal appears for a private solo Slayer host with the required mods. Use Play Signal or Play Signal in Amber, then Skip Scene or Stop Signal during a run. The [Signal guide](../mods/MJOLNIRSignal/README.md) covers its content requirements and keyboard shortcuts.

In [split screen](split_screen.md), either player can hold View for standings. Shared menus, messages, tool commands and account actions belong to Player 1. A keyboard host reserves the gamepad for Player 2. With two controllers the first XInput slot owns shared menu actions. Both players retain their own Warfare controls. FlyCam uses a shared input lock and is unavailable with a second local player.

## Optional modes

| Mode | Controls |
| --- | --- |
| [Forge](forge.md) | D-pad Up toggles Monitor. X opens the Inspector or Tools. In Hybrid, **Y deletes a held or targeted object** and opens Create only over empty space. In Reach Classic, B opens Create. In a menu use A to apply, B to close, LB/RB for tabs and LT/RT for pages. F1, M, arrow keys, Enter and End remain available. |
| [Theater](theater_guide.md) | LB/RB or brackets jump between bookmarks. D-pad Down/Up or −/+ changes speed. A or P/Space pauses, Y or F6 changes camera and X or H toggles the HUD. During playback, repeat View+X or F7 within four seconds to share the playing film publicly. A held button cannot confirm. |
| [FlyCam](../mods/MJOLNIRFlyCam/README.md) | Hold View and click and hold RS for half a second, or press F8. Fly with the sticks and triggers. View opens the shot list, B closes it, and B in flight exits. Select a slot with the D-pad and press X to save, A to jump or Y to fly there. Repeat X to replace an occupied slot. |

## Audit coverage

| Area | Finding and change |
| --- | --- |
| Main menu, mod entries, Map Menu and split setup | Existing CommonUI rows provide controller movement and selection. The corner now handles Back from a solo pad in a higher slot and respects the paired host. |
| Lobby, Map Select, Game Type, Game Settings, Find Games, Theater Browser, Post-Game and Map Download | Plain UMG buttons could have invisible focus or lose Accept. The navigation catalog includes roster cards, reports, filters, sorting, votes and text fields. Existing mouse events take priority over a fallback activation. |
| HUD, chat, objectives and Warfare | Added controller access to chat, rules, typing, map and zoom. Prompts follow the device and the mapped Jump action. Feed, markers, medals, timers and score strips display information without taking focus. |
| Sound, color and Signal | Sliders that could only be dragged now accept directions. Local tools use the multiplayer pause menu. A Signal scene owns its camera until it ends. |
| Forge | Fixed misleading Create and Delete hints, input through overlays, and overlapping menu requests and world commands. Both controller presets use the same release and focus guards. |
| Theater and FlyCam | Added controller actions and device hints. Playback owns its shortcuts only during a film. Sharing and overwriting a shot require a separate confirmation. |
| Other mods | CTF and Multiplayer gameplay, Discovery, World Builder, Tag Probe, Bridge, Blam Console and Console Enabler add no separate interactive HUD in this audit. Console diagnostics and authoring commands remain text commands. |

### Automated verification

`tools/tests/test_menu_catalog.py` runs the Unreal screen builders with a recording substitute. It checks all 419 menu controls, their events and scroll parents, the prompts on the scoreboard and in Forge and Theater, the chat controls and all 12 mixer sliders. `test_menu_navigation.lua` follows the focus links, exercises native and fallback activation, and checks hidden rows and dialogs. The **Test keyboard, mouse and gamepad input** step in CI also runs `native/lobby/test_split_pad.c` to verify assignment of buttons, sticks and triggers in split screen.

On Windows, `native/lobby/test-lua-channel.ps1` calls the production input exports with a stand-in UE4SS stack and simulated Windows devices. `native/forge/test-pack-bindings.ps1` runs the controller state machine. `native/theater/build.ps1` runs the replay core tests.

### In-game verification still required

- [ ] On a physical controller, navigate from launch through setup, join by code, search and post-game without touching the mouse. Test the empty and full lists. Confirm that one tap moves one row and a hold repeats smoothly.
- [ ] Switch between controller, keyboard and mouse on each screen. Check readable hints, focus outlines and the keyboard at 720p, 1080p, ultrawide and both split orientations.
- [ ] Try both chat rules choices. Type, complete, cancel and send a private test message. Check that typing does not move, fire or operate the editor. Cancel a report without sending it.
- [ ] Test both controller assignments in split screen. Disconnect and reconnect Player 1 with A held. Verify the guest cannot confirm a shared menu, and test both players’ jump and brake bindings.
- [ ] Test a remapped Jump in Warfare, map zoom, the last mixer page and a final mouse drag immediately before closing. Verify levels after reloading the map.
- [ ] Use a disposable Forge layout to test both presets, quick X then Y, View + Down, pause, focus loss and reconnection. Verify no unwanted edits.
- [ ] During a local replay test bookmarks, speed, pause, cameras and HUD. Let the share prompt expire without uploading. Test FlyCam stick drift, shot recall, undo, pause and exit, then run and skip a Signal scene.
- [ ] Check that quitting, map travel and Alt+Tab leave normal controls usable and no overlay owns input after it closes.
