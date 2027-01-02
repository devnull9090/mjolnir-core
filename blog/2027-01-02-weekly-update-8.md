# Weekly update 8 · Proximity voice, Neutral Flag and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** Nearby opponents can hear you now. All 25 Halo 2 maps play Neutral Flag and Neutral Bomb and show place names by the motion tracker, and players stop respawning inside teleporters. Join Saturday's playtest at 6 PM MST.
**Tags:** weekly-update, multiplayer, maps, cu5
**Image:** /blog-images/weekly-update-8/featured.jpg

Get within 25 metres of an opponent and they can hear you. Voice now works by distance across teams, and the HUD shows who's talking. Since our [last weekly post](/blog/weekly-update-7), all 25 Halo 2 maps have also gained two objective modes and place names beside the motion tracker.

We've tested much of this on only one PC at a time. Saturday is our first playtest with it, so bring a microphone if you have one.

## Saturday's playtest

- **When:** [Saturday, January 2, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2027-01-03T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Close the game and open the [launcher](/download) early.** Choose **Updates → Update all**. If the launcher restarts, let it check again.
2. **Check the versions.** Look for launcher **0.34.0**, mods **0.94.3** and CE runtime **1.40.0**.
3. **Leave time for the download.** The runtime is about 392 MB. All 25 Halo 2 maps have new versions too, about 1.3 GB if you have every one.
4. **Start the game from the launcher.** It lists any mods that don't belong in multiplayer and sets them aside until you close Halo. The first file check can take several minutes, and the host can't start until every player's check has passed.
5. **Check your microphone.** Everyone in the fireteam hears you in the lobby and on the results screen. In a match, opponents near you do too. Set your mic in the game's own voice settings.

### What to test

We'll start on [Wizard](/mods/ce-wizard) while the Halo 2 downloads finish, then move to [Ivory Tower](/mods/h2-ivory-tower) for Neutral Flag. We haven't tried the first five checks with a remote player yet.

1. **Talk to the other team.** You should hear a living opponent at full volume within 5 metres, at half volume around 15 metres and not at all past 25. Teammates should be clear anywhere on the map. Opponents shouldn't hear you while you're dead. The speaker's name should appear below the motion tracker.
2. **Mute someone, then unmute them.** Hold **Tab**, pick a player with **Up** or **Down** and press **V**. On a controller, hold **View**, pick with **LB** or **RB** and press **Y**. If you block a linked player, they should still be muted in the next match.
3. **Die a lot on Wizard.** You should always come back at a player start. Tell us if you land in a teleporter, on a health pack or on a flag stand.
4. **Carry the neutral flag.** Everyone should see one silver flag. Take it to your own team's post for a point. Then try Neutral Bomb, where you take it to an enemy plant site. Both teams should see the same score, and the marker should point to the right place for each side.
5. **Read the place names.** On [Lockout](/mods/h2-lockout), walk from the lift to the roof and the center room. The name beside the motion tracker should change as you enter each area and go back to the map's name in between.
6. **Take over someone's spot.** Join a match after another player has left. You should start with no score, kills or medals. If you drop out and come back to your own spot, your earlier results should still be there.
7. **Ride the lifts.** Go up Ivory Tower's elevator and both steam lifts on [Headlong](/mods/h2-headlong). You should reach the top alive, without getting stuck. We've tested them with two players, but not with a full lobby.
8. **Look at the shields.** Teammates and enemies should have a thin red or blue glow over their own armor. Hits should flash gold, and brighter as the shield runs down. An overshield should flash turquoise. Free-for-all has no team glow.
9. **Fly a Banshee too far.** On [Ascension](/mods/h2-ascension) or [Coagulation](/mods/h2-coagulation), it should push you gently back toward the map. Anyone watching should see it in the same place you do.

If something goes wrong, use **Send developer logs** under your name in the launcher. Include the map, mode, time and whether you hosted, then tell us in [Discord](https://discord.gg/9gxYZsByW9). We're also still looking for the cause of a [crash on the way back to the menu](/changelog/mods/0.91.0) after many quick map changes. If you hit it, those logs will help.

## Voice you can hear across the room

Teammates still hear each other across the whole map. What's new is that opponents hear you when they're close, and free-for-all uses the same distances. Walls don't muffle anyone. In the lobby, during warmup and on the results screen, the whole fireteam can talk.

Look below the motion tracker for the speaker's picture, name and channel. The list moves beside the scoreboard when you open it.

You can also mute from a player's card in the lobby. If their account is linked, the block follows them into later games until you remove it under **Account → Voice blocks** on this site. Otherwise it lasts for that match or lobby. Blocking someone doesn't report them, so use **Report player** as well if a moderator should know.

MJOLNIR sends no voice audio or transcripts to our site. The [voice guide](/docs/notes/fireteam-voice) explains who hears whom, and the [release notes](/changelog/mods/0.94.1) list the controls.

## All 25 Halo 2 maps

![Ivory Tower's courtyard from above, with wooden walkways, glass canopies and palms](/blog-images/weekly-update-8/ivory-tower.jpg)

- **Neutral Flag and Neutral Bomb.** Find both under **Capture the Flag** on an updated map. One objective sits out for both teams, and the first team to three wins by default. Drop it and either team has 30 seconds to pick it up. The bomb is still a silver flag for now, and it scores as soon as you reach the site. There's no arming or defusing yet. ([Release notes](/changelog/mods/0.90.0))
- **One-sided Assault.** It now uses each map's own attacking pickup and defending plant site, and the markers point to the right one. ([Release notes](/changelog/mods/0.88.0))
- **Place names.** The 25 maps have 118 named areas between them, taken from their Territories layouts. They show even in Slayer, and split-screen players each see their own. ([Release notes](/changelog/mods/0.93.0))
- **Safer lifts.** Ivory Tower's elevator could drop and kill you at the middle landing. Headlong's steam lifts could throw you into the ceiling or leave you stuck in the shaft. [Relic](/mods/h2-relic)'s watchtower lift now helps you out onto the deck.
- **Sound that follows the room.** Background sounds come from around you and change as you move between rooms. Sounds with a position fade with distance. ([Release notes](/changelog/mods/0.91.0))
- **Steam, glass and crates.** Steam vents keep firing instead of stopping after the first burst. Glass no longer draws its tint and reflections twice. Crates on maps such as [District](/mods/h2-district) and [Turf](/mods/h2-turf) carry different markings.
- **[Zanzibar](/mods/h2-zanzibar).** The rocks are gone from the base hallways and seawall stairs. Press the base terminal again to close the gate.

Leaving Ivory Tower for the menu could crash the game, and we could repeat it. That crash is fixed in 0.91.0. The menu crash we mentioned above is a different one.

## Spawns, scores and shields

- **No more spawning inside a teleporter.** On Wizard and other converted maps, the game could put you in a teleporter, on a health pack or on a flag stand after a death. You now come back at the map's original starts for your game type and team. Only the host needs the fix, and your maps stay as they are. ([0.94.2](/changelog/mods/0.94.2))
- **Your score is your own.** Joining a match in progress used to hand you the kills and medals of whoever had the spot before you. Now you start at zero, and the team keeps its points. ([0.94.3](/changelog/mods/0.94.3))
- **Your armor stays on in team games.** You keep your chosen armor, helmet and weapon skins, with a red or blue glow to show your team. Mark V and Mark V Classic take the team's color for the match. ([0.92.0](/changelog/mods/0.92.0))
- **A lighter HUD.** Flag markers and the kill feed take less time to update. In one Capture the Flag test with 11 bots, the typical HUD update took 34% less time while turning. ([0.92.1](/changelog/mods/0.92.1))

## Installing, joining and playing in Spanish

- **One button for multiplayer.** **Multiplayer → Install multiplayer** sets up everything the official CE maps need. If you have maps but lost the multiplayer mods, **Update all** puts them back. ([Launcher 0.32.2](/changelog/launcher/0.32.2))
- **Keep your single-player mods.** Uncheck the option to set mods aside and choose **Play single-player** to launch with your whole collection. For multiplayer, the launcher puts the extras away and restores them when Halo closes. ([Launcher 0.33.0](/changelog/launcher/0.33.0))
- **Everyone's mods are checked.** Hosts and guests both confirm their multiplayer mods, in private fireteams and Steam invites too. The check depends on each player's own launcher and lobby, and it doesn't judge how someone moves or shoots. ([0.88.0](/changelog/mods/0.88.0))
- **If a check fails, you get a reason.** A rejected join could crash Halo or leave you stuck in the host's fireteam. You now return to the main menu and see what to fix. ([0.89.1](/changelog/mods/0.89.1))
- **English and Latin American Spanish.** The [launcher](/changelog/launcher/0.34.0) follows Windows, and the [lobby, HUD and results](/changelog/mods/0.89.0) follow Halo's text language. Friends can play together with different settings. To add another language, start with the [translation guide](https://github.com/devnull9090/mjolnir-core/blob/main/tools/localization/README.md).

**En español:** en el launcher, presiona **Ctrl+K**, busca **idioma** y elige **Español (Latinoamérica)**.

## Four holiday films in Director

![A frame from Everybody In. A Spartan in a scarf holds up a small Cortana hologram for an Elite in a Santa hat, under fireworks](/docs-images/director/everybody-in-1574.webp)

[Director](/director) now has the camera work behind [A Blood Gulch Christmas](/docs/guides/director-christmas), [Cleared for Landing](/docs/guides/director-landing), [Yes, Chef!](/docs/guides/director-chef) and [Everybody In](/docs/guides/director-everybody-in). Compare the wide and portrait shots, download the shot lists and try the moves yourself in FlyCam. The party props, crowd and fireworks were added for the films, so you won't find them on the map.

## For map makers

- **Bring the callouts with you.** `mjolnir cache locations <map>` shows the named areas in a Reach, Halo 2 Anniversary or Halo 2 map. New conversions carry them to the motion tracker. ([CLI 0.20.0](/changelog/cli/0.20.0))
- **More of Halo 2 in a conversion.** The CLI can carry over room audio, aircraft limits and separate collision for players and shots. Maps you've already built need a rebuild to pick these up. ([CLI 0.19.0](/changelog/cli/0.19.0))

We've also published our [privacy policy](/privacy) and [code signing policy](/code-signing). They cover what the launcher changes on your PC and how to remove it.

## Versions

| Product | Now at | Last week |
| --- | --- | --- |
| Code mods | [0.94.3](/changelog/mods/0.94.3) | 0.87.2 |
| CE runtime | [1.40.0](/mods/mjolnir-ce-runtime) | 1.39.0 |
| Launcher | [0.34.0](/changelog/launcher/0.34.0) | 0.32.1 |
| CLI | [0.20.0](/changelog/cli/0.20.0) | 0.18.0 |

The code mods include HUD 0.45.2, Level Loader 0.36.1 and Lobby 0.60.2. They update together. You can read the full [changelog](/changelog).

## See you Saturday

Open the [launcher](/download), choose **Update all** and start the game from there. Then [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056) and say hello to the other team. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9). If something breaks, choose **Send developer logs** in the launcher and tell us there.
