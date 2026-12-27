# Weekly update 7 · All 25 Halo 2 maps, two rifle changes and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** Zanzibar’s bridge drops all the way. Turf’s two walkways come down separately. All 25 Halo 2 maps have updates, two rifles take more shots to kill, and Blood Gulch has snow for Christmas. Join Saturday’s playtest at 6 PM MST.
**Tags:** weekly-update, multiplayer, maps, cu5
**Image:** /blog-images/weekly-update-7/featured.jpg

Shoot the pin on Zanzibar and you can cross the bridge right into the wheel. On Turf, a melee hit on either support drops its own walkway. We’ve updated all 25 Halo 2 maps since our [last weekly post](/blog/weekly-update-6) on December 12, and we’d like to see how they play with a full lobby.

There was no weekly post last Saturday. In those two weeks we also got Steam and Xbox app players back into the same matches after CU5, changed two rifles and the jump, put the best three players on a podium and dressed Blood Gulch for Christmas.

## Saturday's playtest

- **When:** [Saturday, December 26, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-12-27T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Close the game and open the [launcher](/download) early.** If you set your mods aside for Firefight, choose **Restore Mods** on Home.
2. **Choose Updates → Update all.** If the launcher restarts, let it check again. Look for launcher **0.32.1**, mods **0.87.2** and CE runtime **1.39.0**. The runtime is about 374 MB. Everyone needs the same rifle damage, including the host.
3. **Open Multiplayer.** On a fresh install, run **Install multiplayer**. Then choose **Install Halo 2 maps** or **Update Halo 2 maps** in the separate Halo 2 section. The full Halo 2 download is about **1.28 GB**. Check for [Zanzibar 1.8.0](/mods/h2-zanzibar), [Turf 1.7.0](/mods/h2-turf) and [Coagulation 1.9.0](/mods/h2-coagulation).
4. **Get [Snow Gulch](/mods/ce-snow-gulch)** (about 92 MB) and its required map, [Blood Gulch](/mods/ce-blood-gulch) (about 66 MB). Check for [Battle Creek](/mods/ce-battle-creek) too (about 20 MB).
5. **Pick Steam or Game Pass under Launcher settings → Launch.** Start with **Launch Game** in the launcher so the game uses the modded launch path. Give the game time to build shaders on the first launch.

### What to test

We’d like to try Snow Gulch, Battle Creek and Coagulation. The order may change. If we get to Zanzibar or Turf, try the bridges with a friend.

1. **Stay together across maps.** When one person leaves, everyone else should stay in the match. Rejoin and check your name, score and results. Taking a slot that belonged to someone else still starts your score at zero.
2. **Cross the bridges.** Have a guest shoot Zanzibar’s pin from a clear angle while the host watches. Can both players get into the wheel? On Turf, hit one support. The other walkway should stay up until someone hits it.
3. **Check the rifles and jump.** From full shields and health, a battle rifle should take four complete bursts to the head and a needle rifle seven headshots. Try the higher jump on familiar ledges. Tell us where you can get stuck or leave the map.
4. **Compare Coagulation’s powerups.** Each of the two spots can give you an overshield or active camouflage. Ask the host what they see when it comes back. You should agree at each spot.
5. **Check the HUD after a kill.** The panel should show who killed you, the weapon, and the health and shields they took. Look for a second attacker if someone else did more damage.
6. **Watch the podium.** The same three players should appear in the same order for everyone, with their own armor and nameplates. Check Tab or View for standings. Enter, Space or A should bring up the vote early once everyone has pressed it.
7. **Try your Armory look.** Install **MJOLNIRArmory** under **My Mods → Script mods** and set up a look. Ask a friend what they see in a free-for-all. Team games use team armor and keep your weapon skins.
8. **Try the Xbox app with one local player.** Check that maps install and that you can join a Steam host. If Player 2 gets a black screen in local multiplayer, return to the menu and remove Player 2. We still need reports from Steam players using two physical controllers.
9. **Play back your film.** Open **Multiplayer → Theater** after the match. Check that the jump matches the one you played with. The Theater button on the left of the main menu opens the game’s own Theater.

If something goes wrong, use **Send developer logs** under your name in the launcher. Include the map, mode, time, whether you hosted and what happened just before the problem. The host’s log is especially useful. Tell us which check failed in [Discord](https://discord.gg/9gxYZsByW9).

## Two rifles and a higher jump

When we [compared multiplayer with Halo 3](/blog/multiplayer-balance) on December 24, we hadn’t changed the numbers yet. Here’s what’s live now. We checked the rifles and measured jumps with a host and guest on Steam.

| Measurement | Before | Now |
| --- | --- | --- |
| Battle rifle damage per bullet | 11 | 6 |
| Battle rifle headshot bursts to kill | 3 | 4 |
| Needle rifle damage per hit | 18 | 6 |
| Needle rifle headshots to kill | 2 | 7 |
| Jump height | 2.05 m | 3.63 m |
| Time in the air | 1.1 seconds | 1.5 seconds |

In our test, the eleventh battle rifle bullet left 6% shields. The twelfth killed. The needle rifle now strips shields in six hits without carrying the excess damage into health. The seventh hit to the head kills. The rifle changes come with the CE runtime and apply in campaign and Firefight too.

Under **Game Settings → Players**, **Jump Height** defaults to **Halo 3** at 134% of the old launch speed. Choose **Original** to put the old jump back. Campaign keeps its original jump. **Sprint** starts on and hosts can [switch it off](/changelog/mods/0.73.0).

Weapon swap times, shield recharge, aim assist, strafe speed and the other guns haven’t changed in this pass. See the [balance checklist](https://github.com/devnull9090/mjolnir-core/issues/659) and [jump settings](/changelog/mods/0.84.0).

## All 25 Halo 2 maps

Zanzibar’s bridge used to catch about 36 degrees above level. In two games, first the host and then a guest shot the pin. Both PCs showed the deck settle within one degree of level. Both players crossed into the wheel. We also crossed both of Turf’s walkways, then repeated the test from the regular spawn on the public download.

![Zanzibar from above, with the wheel beside the sea wall.](/blog-images/halo-2-maps/zanzibar.jpg)

### Spawns, scoring and teleporters

- **Capture the Flag.** Each team starts in its own base zone. Once you die, the game can use ordinary respawn points, including ones both teams share. We checked all 2,538 spawn positions across the 25 packs. The spawn system still assumes both flags are at home.
- **Oddball.** Each map starts with one skull at its first ball marker. Drop it away from home and it returns after 40 seconds. Pick it up and the clock starts fresh on the next drop. A skull sitting at home stays put.
- **Off the edge.** On 24 maps a loose flag or skull should return as soon as it falls below the map’s reset height. District has no such limit. We checked the rules offline. If you knock one over a ledge, tell us whether it returns for both players.
- **King of the Hill.** The wall on your HUD follows the scoring area. We fitted 89 boxes and 42 cylinders to the outlines of all 131 hills. Try standing just inside the wall and then stepping outside. Your score should stop climbing.
- **Teleporters.** Step onto a pad a little off center and it should still work. The radius grew from about 1.07 m to 1.52 m at 40 teleporter ends on nine maps.

### What you’ll see and hear

The [level loader update](/changelog/mods/0.87.1) lets rain and snow stop under cover and broken glass leave a hole you can walk through. Sun glare now follows the sky on 22 maps and fades behind cover. Look for the red antenna lights on District and the seven buoys on Uplift. The fog on Backwash no longer turns your weapon and gloves bright yellow.

Room sounds fade as you move indoors. Doors, switches and explosions have their own audible ranges. On Backwash, the hum moves with the monitor. On Elongation, the belt hum dropped an octave. Listen for the crusher, elevator and teleporter sounds lining up with the moving parts. Tell us where the volume or timing sounds off.

### Map versions

Both test PCs now have the same 25 public versions. [Containment’s gate lights](/changelog/mods/0.87.2) need the new map and code mods together.

| Map | Version | What changed |
| --- | --- | --- |
| [Ascension](/mods/h2-ascension) | 2.2.0 | The antenna moves with its sound. Team starts and the terrain around the cliffs have been updated. |
| [Backwash](/mods/h2-backwash) | 1.6.0 | All four original lifts work. Light rain and its background sound return to the swamp. |
| [Beaver Creek](/mods/h2-beaver-creek) | 1.5.0 | Team starts and multiplayer objectives follow the map’s placements. |
| [Burial Mounds](/mods/h2-burial-mounds) | 1.5.0 | Team starts, objectives, ambient sounds and lighting have been updated. |
| [Coagulation](/mods/h2-coagulation) | 1.9.0 | CTF starts and cliff collision have been rebuilt. Three floating pines are back on the hillside. Each of the two powerup spots rolls independently every 95 seconds, with nine chances in 16 for overshield and seven for active camouflage. |
| [Colossus](/mods/h2-colossus) | 1.6.0 | Team openings and ambient sounds have changed. All 62 original starts remain. |
| [Containment](/mods/h2-containment) | 2.2.0 | Each gate has its own switch and lights. They stay dark while closed, flash during travel and stay lit when open. |
| [Desolation](/mods/h2-desolation) | 1.6.0 | The 20 team emblems now draw at full size. Team spawns and local sounds have changed. Each mode keeps its weapon and equipment filters. |
| [District](/mods/h2-district) | 1.6.0 | Shots, melee and grenades break individual panes. Two players can drop through the same broken skylight. |
| [Elongation](/mods/h2-elongation) | 1.5.0 | CTF openings, respawns and ambient sounds have changed. The belts still don’t carry players or crates. |
| [Foundation](/mods/h2-foundation) | 1.7.0 | Team spawns, room sounds, fusion coils and machine placement have been updated. |
| [Gemini](/mods/h2-gemini) | 1.6.0 | The lift, doors and teleporters work again. The sword floats at its original angle. |
| [Headlong](/mods/h2-headlong) | 1.7.0 | Shoot out adjacent panes and walk through the opening. The sky, sun and battery lights have changed too. |
| [Ivory Tower](/mods/h2-ivory-tower) | 1.7.0 | All three lifts work and the water splashes near the energy sword. |
| [Lockout](/mods/h2-lockout) | 1.7.1 | Snow stops under cover. The blue lights on all 14 power modules pulse every 1.25 seconds. |
| [Midship](/mods/h2-midship) | 1.7.0 | Batteries glow purple and teal. Some graphics setups still show dark casings. |
| [Relic](/mods/h2-relic) | 1.6.0 | Both teleporter covers block entry until you press the switch. A new match locks them again. |
| [Sanctuary](/mods/h2-sanctuary) | 1.5.0 | CTF starts and sound zones have been updated, with all 56 spawn positions preserved. |
| [Terminal](/mods/h2-terminal) | 1.5.0 | The Wraith spawns under standard vehicle settings. Automatic trains are still missing. |
| [Tombstone](/mods/h2-tombstone) | 1.7.0 | Chips in the walls now show one mark apiece. The outdoor lighting, team spawns, fusion coils and ambient sounds have changed. |
| [Turf](/mods/h2-turf) | 1.7.0 | A melee strike or grenade drops each metal walkway independently. Rifle fire alone won’t do it. |
| [Uplift](/mods/h2-uplift) | 1.5.0 | CTF starts, lighting and sound placement have changed. All 61 starts remain. |
| [Warlock](/mods/h2-warlock) | 1.6.0 | All four portals lead to their intended exits. Team starts, light rain and water effects have changed. The 28 team emblems are still too small. |
| [Waterworks](/mods/h2-waterworks) | 1.6.0 | Both Wraiths appear with standard vehicle settings. CTF openings and sound zones have changed. |
| [Zanzibar](/mods/h2-zanzibar) | 1.8.0 | Shoot the pin to lower the bridge. Both awnings drop separately and the terminal opens the base gate. |

**Vehicle limits.** Containment, Headlong, Terminal and Zanzibar still use a [chaingun Warthog in the Gauss slots](https://github.com/devnull9090/mjolnir-core/issues/468). The old [flight-limit issue](https://github.com/devnull9090/mjolnir-core/issues/675) is still open. On Coagulation you can fly high enough to see bare terrain beyond the cliffs. Ascension is affected too.

## Snow Gulch and the Halo 1 maps

[Snow Gulch](/mods/ce-snow-gulch) is Blood Gulch at Christmas, with falling snow, an aurora and lights strung round both bases. The paths, spawns, weapons and vehicles are the ones you know, and it plays Slayer, Capture the Flag, King of the Hill, Oddball and Race.

![A base in Snow Gulch at night, strung with lights and a wreath, under a blue and pink aurora](/blog-images/weekly-update-7/snow-gulch.jpg)

- **[Mystic](/mods/ce-mystic) 1.0.2.** The mist now covers the ground, grass, boulders, vehicles and players. The caves are no longer too dark.
- **[Infinity](/mods/ce-infinity) 2.8.0.** Race has its own starting points, the other game types use the original ones, and both bases' beams move and sound again.
- **[Prisoner](/mods/ce-prisoner) 1.10.0 and [Coldsnap](/mods/ce-coldsnap) 1.5.0.** All four Prisoner window sections break independently, including the two overlapping panes on the sill. Coldsnap’s 24 illuminated panels break too. The metal wall behind them stays solid.
- **Starting positions.** This round also restored missing starts and sorted them by game type on maps including Battle Creek, Boarding Action, Chill Out, Chiron TL-34, Damnation, Death Island, Derelict, Hang ’Em High, Longest, Night Lockout, Wizard and Yoyorast Island V2.

![A misty valley with a waterfall, a stone bridge and a blue teleporter beam between dark pines](/blog-images/weekly-update-7/mystic.jpg)

## How a match ends, and who killed you

For about five seconds after a match, the three leaders stand on a deck in space beneath the result. Each has a nameplate with their picture, name and what they did, and they wear their own armor even after a team game. The final standings are on Tab, or View on a controller, while it's up. The [podium](/changelog/mods/0.86.0) needs CE runtime 1.39.0.

![The podium after a test match between bots. Three Spartans stand on a deck in space under the word DRAW, a red one in the middle and a blue one on each side, each over a nameplate](/docs-images/podium.jpg)

During the match you’ll see more of [Firefight’s HUD](/changelog/mods/0.85.0).

- **Killed by.** The panel names your killer, their weapon and the damage they did. The host needs this update too.
- **Medals** come up in the game's medal row, with its art, names and sounds. The big text in the middle of the screen is gone, except in split screen.
- **The map’s name** sits under the motion tracker. The score bars sit below the visor between the grenade and ammo counters.
- **Assists** are counted on both scoreboards, and leave your Slayer score alone ([0.80.0](/changelog/mods/0.80.0)).

Oddball scores again for every second you hold the skull. It sits lower in your view, and both hands grip the rebuilt flagpole. Your gloves match your team and stay visible in shadow. The objective arrows are clearer and the pickup prompt follows a dropped flag. We also fixed repeated medal announcements, long names overrunning the results and some styled names appearing as question marks.

![A Red player holding the Blue flag with both hands on Blood Gulch.](/blog-images/cu5-multiplayer-is-back/flag.webp)

For AI kills, try `/pve grouped` or `/pve all` to choose how much appears in your own [kill feed](/changelog/mods/0.74.0).

## Multiplayer on CU5, and staying in the match

The [Firefight update](/blog/cu5-firefight-under-the-hood) changed how the game starts. We got solo custom maps and Forge running again, restored solo play after the [December 17 Steam patch](/blog/cu5-december-17-steam-update) and [brought multiplayer back](/blog/cu5-multiplayer-is-back) two days later.

- **Starting the game.** The launcher [waits for Steam sign-in](/changelog/launcher/0.29.2) and explains when to set mods aside for protected play. We fixed the white box that hid the CU5 menu and shader progress bar.
- **Launcher controls.** Press **Ctrl+K** to search. With Halo closed you can [change the resolution, frame limit, graphics and audio](/changelog/launcher/0.30.0) or restore your previous settings.

- **The Xbox app version works too.** It can host or join Steam players ([mods 0.72.0](/changelog/mods/0.72.0)). As of Christmas Day, maps install on it again and the launcher asks which copy you play ([launcher 0.32.1](/changelog/launcher/0.32.1)).
- **One player leaving no longer drops another.** Someone else could be sent to the main menu with them. Every player needs the update for their own game to stay in ([0.79.3](/changelog/mods/0.79.3)).
- **Come back and keep your score.** After a rejoin, the scoreboard and results used to start from zero, and players could turn into "Player 9" ([0.82.0](/changelog/mods/0.82.0)).
- **Between matches.** We fixed a crash a few seconds into a second match for players who joined someone else's game ([0.72.2](/changelog/mods/0.72.2)), and a roster error that could disconnect players when the next map loaded ([0.72.3](/changelog/mods/0.72.3)).
- **Shorter shader loads.** CU5 could rebuild every shader at each start. On our test PC that took over five minutes, and now takes about 25 seconds from the second start ([launcher 0.30.2](/changelog/launcher/0.30.2)).
- **Lighter updates.** Updating one map no longer copies every other mod again ([launcher 0.31.1](/changelog/launcher/0.31.1)).
- **Leaving Battle Creek.** Returning to the lobby while the river was loading could crash the game. The loader [cancels the delayed water work](/changelog/mods/0.87.1) when you leave.
- **Back in the lobby.** Hide a download to follow it from the lobby. New map pictures appear without restarting, and the menu remembers the last map and mode you finished. Reloading the same map, typing in the console and opening tools from the pause menu have all had fixes.
- **Hosting.** Setting a custom vehicle mix and a starting weapon together no longer stops you listing the match. The launcher can restore missing multiplayer mods.

## Split screen and controllers

- **Two players on one PC.** Play classic multiplayer or Firefight in split screen, top and bottom or side by side, with two controllers or a keyboard, mouse and one controller ([0.75.0](/changelog/mods/0.75.0), [0.77.0](/changelog/mods/0.77.0)). The [split-screen guide](/docs/guides/split-screen) has the steps.
- **Xbox app warning.** Player 2 can get a black screen in classic multiplayer. We're [tracking it](https://github.com/devnull9090/mjolnir-core/issues/687).
- **A controller from lobby to Theater.** Set up matches, chat with an on-screen keyboard and browse films without touching the mouse ([0.78.0](/changelog/mods/0.78.0)). The shortcuts are in the [controller guide](/docs/guides/controller-support).

For local Firefight, use Serverless. You share lives, and challenge progress is disabled. We tested split screen with virtual controllers. If you try it with real ones, tell us how it goes.

## The Armory and Theater

- **[The Armory](/blog/the-armory)** lets you pick your armor, helmet, colors and weapon skins on a live preview, and share the look on [the hub](/looks).
- **[Theater](/blog/theater-match-replays)** records your matches, and you can watch them back in the game. A new film keeps its match's rules, so it plays back the way you played it ([0.83.0](/changelog/mods/0.83.0)). Films stay on your PC unless you share them, or turn on automatic sharing in Theater's settings ([0.78.1](/changelog/mods/0.78.1)).

Preview a shared look before you equip it. FlyCam works with the different armor sets again.

![Mark V in a custom green with another set’s helmet, beside the Armory color controls.](/blog-images/the-armory/custom-color.webp)

In [Theater](/docs/guides/theater-guide), bookmark highlights, change cameras and install shared films from the hub. The launcher finds films across your save folders and shows the map, mode and roster. We also fixed a crash when closing the game. Late joiners now record the host’s settings too. Older films keep the original jump. Playback uses the installed runtime’s weapon tuning. Review films before you share them. The launcher removes recorder details, but player names and bookmarks travel with the film.

## On the website

- **Live game pages.** Open a public match on the [games page](/games) to see its human players, teams and score, refreshed about every 30 seconds ([0.81.0](/changelog/mods/0.81.0)).
- **Your profile.** Add a short bio and links to your channels, on the site or in the launcher ([launcher 0.32.0](/changelog/launcher/0.32.0)).
- **Fairer leaderboards.** Kills on bots no longer count on the [leaderboards](/leaderboards) or towards K/D, and a match needs at least three hub accounts to count. Your numbers may have dropped because of it.
- **[Director](/director).** Compare the wide and portrait shots in Grass Detail and [Blood Gulch Lager](/docs/guides/director-overlook). Copy the camera commands, download the shot list or [make your first film](/docs/guides/director-first-film).
- **[Firefight](/docs/firefight).** Look up waves, reinforcements and AI tasks, then [review the events from a match](/docs/guides/firefight-match-review).

## For map makers and modders

- **The tag editor** draws its own 3D views, edits scenarios in them and has a script editor ([0.26.0](/changelog/tag-editor/0.26.0)). It can also export every texture that matches a search ([0.27.0](/changelog/tag-editor/0.27.0)).
- **The CLI** reads maps from Halo 1, Halo 3, Reach, Halo 4 and Halo 2 Anniversary as well as Halo 2 ([0.14.0](/changelog/cli/0.14.0)), keeps Halo 1's machines moving in a conversion ([0.16.0](/changelog/cli/0.16.0)), and packages standalone maps and weighted pickups ([0.18.0](/changelog/cli/0.18.0)).
- **Your mod in the menu.** Mods can add their own actions to the new MJOLNIR panel on the main menu. [The guide](/docs/guides/mod-menu).
- **Signal** is a short cutscene you play as your own Spartan, with a sample Unreal project behind it ([0.76.0](/changelog/mods/0.76.0)). [The workshop](/docs/guides/signal-workshop).
- **More creator tools.** Browse maps, preview lightmaps, edit fields in batches and clone dependencies in the tag editor. The CLI can [inspect films and replay them offline](/changelog/cli/0.15.0), compare assets, check encounters and [export textures in batches](/changelog/cli/0.17.0). Both tools check packages for private metadata before sharing.
- **Building maps.** We updated the [Halo 2 conversion notes](/docs/notes/h2-map-conversion) to explain how the tools place scenery, fit hills and draw decals. We fixed missing materials on Backwash’s monitor and Gemini’s machinery. Our map builds now stop if a shader fails and Unreal substitutes the default material.

## Versions

| Product | Now at | Two weeks ago |
| --- | --- | --- |
| Code mods | [0.87.2](/changelog/mods/0.87.2) | 0.67.0 |
| CE runtime | [1.39.0](/mods/mjolnir-ce-runtime) | 1.32.1 |
| Launcher | [0.32.1](/changelog/launcher/0.32.1) | 0.27.1 |
| CLI | [0.18.0](/changelog/cli/0.18.0) | 0.13.0 |
| Tag editor | [0.27.0](/changelog/tag-editor/0.27.0) | 0.25.0 |

The code mods include HUD 0.42.0, Level Loader 0.32.12 and Lobby 0.55.2. They update together. You can read the full [changelog](/changelog).

## See you Saturday

Open the [launcher](/download), choose **Update all**, then check **Multiplayer → Halo 2 maps** and start the game from the launcher. Then [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056) and come play Snow Gulch with us. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9). If something breaks, choose **Send developer logs** in the launcher and tell us there.
