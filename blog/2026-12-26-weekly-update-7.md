# Weekly update 7: a victory podium, Halo 3's jump, Snow Gulch, and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** Matches end with the best three on a podium, you jump as high as in Halo 3, two rifles no longer kill so fast, and Blood Gulch is dressed for Christmas. Multiplayer works on CU5, Steam and Xbox app alike. Join Saturday's playtest and help us test it.
**Tags:** weekly-update, multiplayer, maps, cu5
**Image:** /blog-images/weekly-update-7/featured.jpg

There was no weekly post last Saturday, so this one covers two weeks. The game's CU5 update landed on December 15 and stopped players from joining MJOLNIR lobbies. Joining works again, on Steam and on the Xbox app, and players on the two can join each other.

Most of what's below came out in the last few days. Matches end on a podium, the game's own HUD tells you who killed you, and jumps and two rifles have been tuned towards earlier Halo games. Much of it went out after tests on our own PCs only, so we want to see it in a full lobby on Saturday.

## Saturday's playtest

- **When:** [Saturday, December 26, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-12-27T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Open the [launcher](/download) early, with the game closed.** If you set your mods aside for Firefight, choose **Restore Mods** on Home first.
2. **Choose Updates → Update all.** You want launcher 0.32.1, mods 0.86.0 and CE runtime 1.39.0. The runtime is about 374 MB. This matters more than usual: with different runtimes, two players' rifles do different damage.
3. **Pick your copy of the game.** **Launcher settings → Launch** asks whether you play on Steam or Game Pass. Then press **Launch Game** in the launcher. Don't start the game from Steam or the Xbox app while mods are installed, because that runs it with Easy Anti-Cheat.
4. **Get the maps.** [Snow Gulch](/mods/ce-snow-gulch) (about 92 MB) also needs [Blood Gulch](/mods/ce-blood-gulch) (about 65 MB). Then [Battle Creek](/mods/ce-battle-creek) (about 20 MB) and [Coagulation](/mods/h2-coagulation) (about 164 MB).
5. **Start the game once before 6 PM.** The first start after an update can spend several minutes on shaders. The next one should be much quicker.

### What to test

We’d like to try Snow Gulch, Battle Creek and Coagulation. The order may change.

**Hosting Battle Creek?** Give the river a few seconds to load before returning to the lobby. Leaving while the water is still loading can crash the game.

1. **The podium.** When a match ends, the best three players should stand on a deck in space for about five seconds, on everyone's screen, in their own armor. Check that the names, pictures and order are right. Press Enter, Space or A to go on: once everyone has, the vote should come at once.
2. **Higher jumps.** You should clear about 3.6 m, where it used to be 2.1 m. Try to reach roofs and ledges you couldn't before. If you get somewhere you shouldn't, or get stuck, tell us the map and the spot.
3. **Killed by.** When a player kills you, a panel should show their name, the weapon, and how much of your health and shield they took. If somebody else hurt you more, it should name them too. Tell us if a name is wrong or missing.
4. **Leaving and coming back.** When one player leaves, everyone else should stay in the match. If you drop out, join again: your name, the scoreboard and the results should all come back. If you land in a place that belonged to someone else, your own score starts from zero, and we know about that.
5. **The battle rifle and needle rifle.** From full health, a battle rifle kill should take four bursts to the head, and a needle rifle kill seven head shots. Tell us how they feel against the other guns.
6. **Your Armory look, on someone else's screen.** Install **MJOLNIRArmory** from **My Mods → Script mods** in the launcher and set a look up beforehand. In a free-for-all, ask another player what they see. Team games put everyone in team armor, so only your weapon skins show there.
7. **Playing from the Xbox app.** Maps should install and update, and **Launch Game** should start the game with your mods. If the launcher shows an error, send us the exact words.
8. **Coagulation's powerups.** Each of the two powerup spots should hold either an overshield or active camouflage, picked again on every respawn. You and the host should see the same one.
9. **Your film of the match.** Afterwards, open **Multiplayer → Theater** and play the match back. (The **Theater** on the left of the main menu is the game's own.) It should run with the match's own rules, the higher jump included.

If you drop, crash or see something odd, open the launcher's account menu (your name, top right) and press **Send developer logs**, with a line about what happened. If you're hosting, your log matters most. Then tell us in our [Discord](https://discord.gg/9gxYZsByW9) which item it was.

## How a match ends, and who killed you

For five seconds after a match, its best three players stand on a deck in space under who won. Each has a nameplate with their picture, name and what they did, and they wear their own armor even after a team game. The final standings are on Tab, or View on a controller, while it's up. It needs CE runtime 1.39.0 ([mods 0.86.0](/changelog/mods/0.86.0)).

![The podium after a test match between bots: three Spartans on a deck in space under the word DRAW: a red one in the middle and a blue one on each side, each over a nameplate](/docs-images/podium.jpg)

During the match, more of the HUD is now the game's own, as in Firefight ([mods 0.85.0](/changelog/mods/0.85.0)):

- **Killed by.** The panel names your killer, their weapon and the damage they did. The host needs this update too.
- **Medals** come up in the game's medal row, with its art, names and sounds. The big text in the middle of the screen is gone, except in split screen.
- **The map's name** sits under the motion tracker.
- **Assists** are counted on both scoreboards, and leave your Slayer score alone ([0.80.0](/changelog/mods/0.80.0)).

## Two rifles and a jump, closer to Halo 3

On December 24 we [compared our multiplayer with Halo 3](/blog/multiplayer-balance) and said nothing had changed yet. Three things now have ([mods 0.84.0](/changelog/mods/0.84.0)):

| | Before | Now |
| --- | --- | --- |
| Battle rifle, bursts to the head | 3 | 4, as in Halo 3 |
| Needle rifle, head shots | 2 | 7, as in Reach |
| Jump height | 2.1 m | 3.6 m, as in Halo 3 |

**The jump is a host setting.** JUMP HEIGHT is on the PLAYERS page of GAME SETTINGS, and ORIGINAL puts the old one back. Campaign keeps its own jump.

**The rifles changed everywhere**, campaign and Firefight included, because the change comes with the CE runtime.

Hosts can also turn **SPRINT** off for a match ([mods 0.73.0](/changelog/mods/0.73.0)). Slow weapon swaps are still to do. The [tracking issue](https://github.com/devnull9090/mjolnir-core/issues/659) lists what's left.

## Snow Gulch, and updates to 24 more maps

[Snow Gulch](/mods/ce-snow-gulch) is Blood Gulch at Christmas, with falling snow, an aurora and lights strung round both bases. The paths, spawns, weapons and vehicles are the ones you know, and it plays Slayer, Capture the Flag, King of the Hill, Oddball and Race.

![A base in Snow Gulch at night, strung with lights and a wreath, under a blue and pink aurora](/blog-images/weekly-update-7/snow-gulch.jpg)

- **[Coagulation](/mods/h2-coagulation) 1.8.1.** Its two powerup spots choose between overshield and camouflage by Halo 2's own odds, and three pines that floated above the hillside now stand on it.
- **[Mystic](/mods/ce-mystic) 1.0.2.** The mist covers grass, boulders, vehicles and players, not just the ground. The caves are no longer too dark.
- **[Infinity](/mods/ce-infinity) 2.8.0.** Race has its own starting points, the other game types use the original ones, and both bases' beams move and sound again.
- **Player starts on 21 more maps**, among them Battle Creek, Chill Out, Wizard, Death Island, Relic and Coldsnap. They now follow the game type you picked, and starts that were missing are back.

![Mystic: a misty valley with a waterfall, a stone bridge and a blue teleporter beam between dark pines](/blog-images/weekly-update-7/mystic.jpg)

## Multiplayer on CU5, and staying in the match

We've told the CU5 story in [three](/blog/cu5-firefight-under-the-hood) [earlier](/blog/cu5-december-17-steam-update) [posts](/blog/cu5-multiplayer-is-back). Since the last of them:

- **The Xbox app version works too.** It can host or join Steam players ([mods 0.72.0](/changelog/mods/0.72.0)). As of Christmas Day, maps install on it again and the launcher asks which copy you play ([launcher 0.32.1](/changelog/launcher/0.32.1)).
- **One player leaving no longer drops another.** Someone else could be sent to the main menu with them. Every player needs the update for their own game to stay in ([0.79.3](/changelog/mods/0.79.3)).
- **Come back and keep your score.** After a rejoin, the scoreboard and results used to start from zero, and players could turn into "Player 9" ([0.82.0](/changelog/mods/0.82.0)).
- **Two causes of trouble between matches are fixed:** a crash a few seconds into a second match for players who joined someone else's game ([0.72.2](/changelog/mods/0.72.2)), and a roster error that could disconnect players when the next map loaded ([0.72.3](/changelog/mods/0.72.3)).
- **Shorter shader loads.** CU5 could rebuild every shader at each start. On our test PC that took over five minutes, and now takes about 25 seconds from the second start ([launcher 0.30.2](/changelog/launcher/0.30.2)).
- **Lighter updates.** Updating one map no longer copies every other mod again ([launcher 0.31.1](/changelog/launcher/0.31.1)).

## Split screen and controllers

- **Two players on one PC.** Play classic multiplayer or Firefight in split screen, top and bottom or side by side, with two controllers or a keyboard, mouse and one controller ([0.75.0](/changelog/mods/0.75.0), [0.77.0](/changelog/mods/0.77.0)). The [split-screen guide](/docs/guides/split-screen) has the steps.
- **Not on the Xbox app yet.** There, Player 2 can get a black screen in classic multiplayer. We're [tracking it](https://github.com/devnull9090/mjolnir-core/issues/687).
- **A controller from lobby to Theater.** Set up matches, chat with an on-screen keyboard and browse films without touching the mouse ([0.78.0](/changelog/mods/0.78.0)). The shortcuts are in the [controller guide](/docs/guides/controller-support).

We tested split screen with virtual controllers. If you try it with real ones, tell us how it goes.

## The Armory and Theater

- **[The Armory](/blog/the-armory)** lets you pick your armor, helmet, colors and weapon skins on a live preview, and share the look on [the hub](/looks).
- **[Theater](/blog/theater-match-replays)** records your matches, and you can watch them back in the game. A new film keeps its match's rules, so it plays back the way you played it ([0.83.0](/changelog/mods/0.83.0)). Films stay on your PC unless you share them, or turn on automatic sharing in Theater's settings ([0.78.1](/changelog/mods/0.78.1)).

## On the website

- **Live game pages.** Open a public match on the [games page](/games) to see its players, teams and score while it runs ([0.81.0](/changelog/mods/0.81.0)).
- **Your profile.** Add a short bio and links to your channels, on the site or in the launcher ([launcher 0.32.0](/changelog/launcher/0.32.0)).
- **Fairer leaderboards.** Kills on bots no longer count on the [leaderboards](/leaderboards) or towards K/D, and a match needs at least three hub accounts to count. Your numbers may have dropped because of it.
- **[Director](/director).** Watch our two Grass Detail films, compare their shots and copy the camera commands. Then [make your first film](/docs/guides/director-first-film).

## For map makers and modders

- **The tag editor** draws its own 3D views, edits scenarios in them and has a script editor ([0.26.0](/changelog/tag-editor/0.26.0)). It can also export every texture that matches a search ([0.27.0](/changelog/tag-editor/0.27.0)).
- **The CLI** reads maps from Halo 1, Halo 3, Reach, Halo 4 and Halo 2 Anniversary as well as Halo 2 ([0.14.0](/changelog/cli/0.14.0)), keeps Halo 1's machines moving in a conversion ([0.16.0](/changelog/cli/0.16.0)), and packages standalone maps and weighted pickups ([0.18.0](/changelog/cli/0.18.0)).
- **Your mod in the menu.** Mods can add their own actions to the new MJOLNIR panel on the main menu. [The guide](/docs/guides/mod-menu).
- **Signal** is a short cutscene you play as your own Spartan, with a sample Unreal project behind it ([0.76.0](/changelog/mods/0.76.0)). [The workshop](/docs/guides/signal-workshop).

## Versions

| Product | Now at | Two weeks ago |
| --- | --- | --- |
| Code mods | [0.86.0](/changelog/mods/0.86.0) | 0.67.0 |
| CE runtime | [1.39.0](/mods/mjolnir-ce-runtime) | 1.32.1 |
| Launcher | [0.32.1](/changelog/launcher/0.32.1) | 0.27.1 |
| CLI | [0.18.0](/changelog/cli/0.18.0) | 0.13.0 |
| Tag editor | [0.27.0](/changelog/tag-editor/0.27.0) | 0.25.0 |

Every release in between is in the [changelog](/changelog).

## See you Saturday

Open the [launcher](/download) well before 6 PM, choose **Update all** and start the game from it. Then [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056) and come play Snow Gulch with us. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9). If something breaks, Send developer logs from the launcher and tell us there.
