# MJOLNIR HUD and controller audit

The [player guide](controller_support.md) covers setup, keyboard and mouse
equivalents, controller shortcuts and troubleshooting. This checklist is
for reviewing the input changes before release.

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

`test_map_progress.lua` exercises the launcher progress file, size and
speed changes, the roster fill and the fallback for older widgets.
`test_lobby_postgame.lua` sends a guest's progress through the host to a
second guest and checks that 100% still waits for installation.

### In-game checks on Steam CU5

With a keyboard and mouse at 3840 × 2160, the lobby showed eight actions
with space above the status line. **Right → Right → Down** moved from
Start Game to Map, Game Type and Game Settings. One Enter tap opened
settings. Escape returned focus to the card. Opening the card with a
mouse and using Escape also returned to the lobby.

Both the MJOLNIR panel and the lobby opened Theater with 20 local CU5
archives. The Multiplayer filter showed 14. Moving focus to All Films and
pressing Enter brought back all 20, as did clicking All Films. The
Firefight rows showed map names including Zero Four and Plague Ship.
Both screens kept the version information clear of the input hints. The
Theater controls fit between the heading and film list with space on both
sides. Escape from Theater returned to the lobby.

Simulated progress on the live player button produced fills of 0, 606
and 948 pixels at 0%, 64% and 100% in the 4K captures. At 64%, the player
name and time estimate remained visible over the fill. Ending the test
restored the host badge and removed the fill.

These checks covered browsing and navigation. No film was played or
shared in the game. The controller tests used simulated input.

Run `python native/theater/test_archives.py` after the Windows build to
check archive discovery, profile precedence, the 64-film limit, invalid
archives and cleanup. The Lua browser tests cover paging, failed launches
and returning the film player to its previous setting.

### In-game verification still required

- [ ] With a second PC, hide a live map download and compare the two roster rows. Open a player card during the transfer. Check that a stall clears the estimate and installation restores the usual badge.
- [ ] On a physical controller, navigate from launch through setup, join by code, search and post-game without touching the mouse. Test the empty and full lists. Confirm that one tap moves one row and a hold repeats smoothly.
- [ ] Switch between controller, keyboard and mouse on each screen. Check readable hints, focus outlines and the keyboard at 720p, 1080p, ultrawide and both split orientations.
- [ ] Try both chat rules choices. Type, complete, cancel and send a private test message. Check that typing does not move, fire or operate the editor. Cancel a report without sending it.
- [ ] Test both controller assignments in split screen. Disconnect and reconnect Player 1 with A held. Verify the guest cannot confirm a shared menu, and test both players’ jump and brake bindings.
- [ ] Test a remapped Jump in Warfare, map zoom, the last mixer page and a final mouse drag immediately before closing. Verify levels after reloading the map.
- [ ] Use a disposable Forge layout to test both presets, quick X then Y, View + Down, pause, focus loss and reconnection. Verify no unwanted edits.
- [ ] During a local replay test bookmarks, speed, pause, cameras and HUD. Let the share prompt expire without uploading. Test FlyCam stick drift, shot recall, undo, pause and exit, then run and skip a Signal scene.
- [ ] Check that quitting, map travel and Alt+Tab leave normal controls usable and no overlay owns input after it closes.
