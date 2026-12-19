# Weekly update 7: multiplayer is back on CU5, Theater, and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** The CU5 Firefight Update broke joining a MJOLNIR lobby, and it works again. The score moved below the visor, the flag takes both hands, Theater gets its first test on CU5, and Saturday's playtest is the first full lobby since the update.
**Tags:** weekly-update, multiplayer, cu5, theater
**Image:** /blog-images/weekly-update-7/featured.jpg

Halo: Campaign Evolved's CU5 Firefight Update arrived on December 15 and took most of our week. It added Easy Anti-Cheat and changed enough of the game that solo custom maps, then joining a friend, stopped working. Solo maps came back within days and joining came back on Friday, and the way you start the game for a MJOLNIR lobby has changed, so read **Before you join** even if you've played with us before.

Before CU5 landed, Theater went out: a match records itself, and you can watch it back in game and share it on the hub. It has been updated for CU5, but we haven't yet watched a CU5 match back, so it's on Saturday's list.

Everything we've checked on CU5 was two of our own PCs and a lobby of bots. Saturday's playtest is the first time more than two people join.

## Saturday's playtest

- **When:** [Saturday, December 19, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-12-20T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

These steps are for the Steam version, which is what we tested. They're different from last week's: on CU5 you keep your mods installed for a MJOLNIR lobby, and set them aside only for Firefight and other protected modes.

1. **Open the [launcher](/download) early, with the game closed.** If you set your mods aside for Firefight, choose **Restore Mods** on Home first.
2. **Choose Updates → Update all.** The launcher updates itself to 0.29.3 and restarts, then brings your mods to 0.71.0 and the CE runtime to 1.34.0 (about 355 MB). Let it finish.
3. **In Settings, select Launch EXE directly.** Then choose **Launch Game** and open **Multiplayer**. Don't start the game from Steam while your mods are installed: on CU5 that runs it under anti-cheat.
4. **Give it time.** Some PCs spend several minutes loading shaders on each launch since CU5, so start the game well before 6 PM.

Afterwards, if you want to play Firefight, choose **Set Aside Mods for Protected Play** on Home and select Steam or Game Pass in Settings.

### What to test

We'll start on Blood Gulch, where our own two-PC tests ran, then Wizard, then maps we have no CU5 test notes for.

1. **Joining, with more than two of us.** Join from the lobby list or with the host's code under **Find Games → Join with Code**. You should load into the match and stay there. Before Friday's fix, a guest was back at the main menu after about four seconds. If that happens to you, tell us the map, the mode and how far you got.
2. **The score, below the visor.** The score bars should sit at the bottom of the screen between your grenades and your ammo, with Red on the left, Blue on the right and **YOU** on your side. They should hide while you hold Tab and come back in the same place.
3. **Carrying the flag.** In Capture the Flag, your Spartan should hold a full-size flagpole in both hands, with the cloth off to the left and your view ahead clear. When both flags are behind you, their two arrows should sit apart so you can read both distances.
4. **Oddball.** The skull should sit low in one hand, below your crosshair. While you hold it, your score should go up every second.
5. **One voice per medal.** A Double Kill, Triple Kill, Overkill, Killing Spree or Killing Frenzy should be called once, not by two voices over each other. The medals should all still be in your report at the end.
6. **One report at the end.** When a match ends you should go straight to the MJOLNIR report and map vote. The game's own carnage report shouldn't flash up first, and everyone's report should show the same scores.
7. **Leaving a match.** A guest who leaves from the pause menu should land at the main menu, and everyone else should keep playing.
8. **Long pauses.** Tell us if the game freezes for a quarter of a second or more, and what you were doing: swapping grenades and pausing were the causes we removed.
9. **Your match in Theater.** After a match, open **MJOLNIR THEATER** from the main menu. The match you just played should be in the list and play back. Theater was built the week before CU5, and we haven't confirmed a film records and plays back on the new version, so tell us if yours is missing or won't play.
10. **Maps we have no CU5 notes for.** Our CU5 tests ran on Blood Gulch, Wizard, Battle Creek, Derelict and Backwash. For Mystic, Guardian, Valhalla and the rest, tell us whether each one loads for you and looks as it did.

If you drop, crash or see something odd, open the launcher's account menu (your name, top right) and press **Send developer logs**, with a line about what happened. If you're hosting, your log matters most. Then tell us in our [Discord](https://discord.gg/9gxYZsByW9) which item it was.

## Multiplayer on CU5

CU5 added Easy Anti-Cheat to the game. Started through Steam or the Xbox app with mods in its folder, the game would have been running modified files under anti-cheat. The launcher was updated within a day of CU5 so that can't happen by accident:

- **It won't start a protected game with mods installed.** A launch through Steam or the Xbox app is blocked until the game folder is clear, and one button sets your mods aside and another restores them ([launcher 0.29.0](/changelog/launcher/0.29.0)).
- **Modded play starts the game directly.** **Launch Game** starts the game's own program with anti-cheat off, which is why Firefight and other protected modes need the other route. The launcher starts Steam if it isn't running and waits for it to sign in, which avoids the game's **Login Failed** message ([launcher 0.29.2](/changelog/launcher/0.29.2)).
- **The CU5 main menu is intact.** A leftover from our CU4 menu drew a white box over CU5's new one. It's gone, and hub installs finish cleanly on CU5 ([launcher 0.29.1](/changelog/launcher/0.29.1)).
- **It tells you which mode you're in.** Home and Settings now say when to keep mods installed and when to set them aside ([launcher 0.29.3](/changelog/launcher/0.29.3)).

The mods came back in three steps. Solo custom maps, Slayer and Forge worked again within a day of the update, and game modes made for the earlier version are converted as they load, so nothing needs exporting again ([mods 0.69.0](/changelog/mods/0.69.0)). A second Steam update on December 17 needed another round ([0.69.1](/changelog/mods/0.69.1)). Joining a friend's lobby took until December 18 ([0.70.0](/changelog/mods/0.70.0)).

The full story is in three posts: [what CU5 changed](/blog/cu5-firefight-under-the-hood), [the December 17 update and the join that failed](/blog/cu5-december-17-steam-update), and [multiplayer is back](/blog/cu5-multiplayer-is-back).

## A lower score, and a flag you can carry

Saturday morning's release also changed what you see in a match ([mods 0.71.0](/changelog/mods/0.71.0)):

- **The score moved down.** You told us it crowded the shield bar. It now sits between the grenade and ammo counters, below the visor line. In free-for-all, a clear leader gets their Discord portrait when one is available.
- **The flag is full size, in both hands.** The left hand sits higher, so the cloth streams off to the left.
- **The Oddball skull stays out of your sightline.** Your Spartan holds it low in one hand. Holding it scores again on CU5.
- **Sharper arrows** point to objectives that are off screen, and two flag markers close together spread apart.
- **One voice per medal, one report per match.** CU5 calls the multi-kills and sprees itself, so ours no longer talk over it. A match ends on the MJOLNIR report and map vote alone.
- **Fewer hitches.** The HUD was redoing its colours after every grenade swap and pause. It doesn't now.

![Red leads Blue 2–1 in a game to three captures. The two progress bars sit below the visor line.](/blog-images/cu5-multiplayer-is-back/score.webp)

*The score bars below the visor line, from our CU5 tests.*

![Both red gloves wrapped around the blue flagpole, with the banner at the upper left on Blood Gulch](/blog-images/cu5-multiplayer-is-back/flag.webp)

*The two-handed flag carry on Blood Gulch, from our CU5 tests.*

## Theater

Theater went out last weekend, just before CU5. This is what it does; whether all of it holds on CU5 is one of Saturday's questions.

- **Matches record automatically.** Each match is saved as a film, with bookmarks at kills, multi-kills, sprees and objective plays ([mods 0.68.0](/changelog/mods/0.68.0)).
- **Watch it back in game.** **MJOLNIR THEATER** in the main menu, and **THEATER** in the lobby, open a browser of your films, with search, filters, map previews and each film's players. F6 steps through four cameras: first person, following, orbiting and flying. `-` and `+` change the speed, P pauses, and `[` and `]` jump between bookmarks ([mods 0.68.1](/changelog/mods/0.68.1)).
- **Share it.** A small replay from a public match attaches itself to its match page on the hub. A larger one is yours to share from the post-game screen or with F7 in the browser. Shared films are listed on [Theater Replays](/replays).
- **Open someone else's.** **Open in Theater** on a hub match page hands the film to the launcher, which checks the download and saves it beside your own. **Tools → Saved Theater Replays** lists every film on your PC with its map, mode and players ([launcher 0.28.0](/changelog/launcher/0.28.0), [0.28.1](/changelog/launcher/0.28.1)).

Theater was updated for CU5 with the rest of the mods, and a crash on closing the game with it loaded is fixed ([0.69.1](/changelog/mods/0.69.1)). We haven't yet recorded a match on CU5 and watched it back, which is why it's on Saturday's list.

![The Theater browser listing saved films with map previews](/blog-images/theater-match-replays/theater-browser.webp)

*The Theater browser. (A picture from before CU5.)*

Read more in the [Theater post](/blog/theater-match-replays).

## For map makers and modders

- **The tag editor draws its own 3D.** Scenario, model and mesh views have a new renderer with sun shadows, sky, fog and animation playback. You can move, rotate and scale a scenario's objects in 3D, paint placements onto a surface, and snap them to the floor. There's a script editor with completion and errors that jump to their line, search and replace of a field across many tags, and a browser that opens map files from Halo 1, 2, 3, ODST, Reach, 4 and Halo 2 Anniversary ([tag editor 0.26.0](/changelog/tag-editor/0.26.0)).
- **The CLI reads more games.** `mjolnir cache info` and `mjolnir cache stage` read Master Chief Collection maps from Halo 1, Halo 3, Reach, Halo 4 and Halo 2 Anniversary beside Halo 2, and stage Halo 1 maps the way our released remasters were built ([CLI 0.14.0](/changelog/cli/0.14.0)).
- **Films from the command line.** `mjolnir sim replay` inspects a saved film, lists its players, packs it for the hub and replays it offline ([CLI 0.15.0](/changelog/cli/0.15.0)).

## Versions

| Product | Now at | Notes |
| --- | --- | --- |
| Code mods | [0.71.0](/changelog/mods/0.71.0) | From 0.67.0, through [0.68.0](/changelog/mods/0.68.0), [0.68.1](/changelog/mods/0.68.1), [0.69.0](/changelog/mods/0.69.0), [0.69.1](/changelog/mods/0.69.1) and [0.70.0](/changelog/mods/0.70.0) |
| CE runtime | [1.34.0](/mods/mjolnir-ce-runtime) | From 1.32.1. Theater's screens (1.32.2), CU5's main menu (1.33.0), the new score display and pointers (1.34.0). The launcher installs it |
| Launcher | [0.29.3](/changelog/launcher/0.29.3) | From 0.27.1, through [0.28.0](/changelog/launcher/0.28.0), [0.28.1](/changelog/launcher/0.28.1), [0.29.0](/changelog/launcher/0.29.0), [0.29.1](/changelog/launcher/0.29.1) and [0.29.2](/changelog/launcher/0.29.2) |
| Maps | | No new maps this week. Eight Halo 1 maps were rebuilt on December 12, as last week's post said |
| CLI | [0.15.0](/changelog/cli/0.15.0) | From 0.13.0, through [0.14.0](/changelog/cli/0.14.0) |
| Tag editor | [0.26.0](/changelog/tag-editor/0.26.0) | From 0.25.0 |

Every release is listed in the [changelog](/changelog).

## See you Saturday

Open the [launcher](/download) well before 6 PM, restore your mods if you set them aside, choose **Update all**, select **Launch EXE directly** and start the game from it. Then [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056) and come play Blood Gulch with us. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9). If something breaks, Send developer logs from the launcher and tell us there.
