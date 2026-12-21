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

### In-game verification still required

- [ ] On a physical controller, navigate from launch through setup, join by code, search and post-game without touching the mouse. Test the empty and full lists. Confirm that one tap moves one row and a hold repeats smoothly.
- [ ] Switch between controller, keyboard and mouse on each screen. Check readable hints, focus outlines and the keyboard at 720p, 1080p, ultrawide and both split orientations.
- [ ] Try both chat rules choices. Type, complete, cancel and send a private test message. Check that typing does not move, fire or operate the editor. Cancel a report without sending it.
- [ ] Test both controller assignments in split screen. Disconnect and reconnect Player 1 with A held. Verify the guest cannot confirm a shared menu, and test both players’ jump and brake bindings.
- [ ] Test a remapped Jump in Warfare, map zoom, the last mixer page and a final mouse drag immediately before closing. Verify levels after reloading the map.
- [ ] Use a disposable Forge layout to test both presets, quick X then Y, View + Down, pause, focus loss and reconnection. Verify no unwanted edits.
- [ ] During a local replay test bookmarks, speed, pause, cameras and HUD. Let the share prompt expire without uploading. Test FlyCam stick drift, shot recall, undo, pause and exit, then run and skip a Signal scene.
- [ ] Check that quitting, map travel and Alt+Tab leave normal controls usable and no overlay owns input after it closes.
