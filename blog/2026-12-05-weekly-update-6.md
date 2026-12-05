# Weekly update 6: pick your team, fixes from last Saturday's drops, things to blow up on Halo 2 maps, and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** Last Saturday's playtest kept dropping players, so this week went to that: rejoin and crash fixes, logs that say why. Also: pick your team in the lobby, explosions that hurt again, breakable props on nine Halo 2 maps, and custom HUD colors.
**Tags:** weekly-update, multiplayer, maps
**Image:** /blog-images/weekly-update-6/featured.jpg

Last Saturday's playtest had five to seven players, with a host a long way from most of them, and it did not go smoothly. Players dropped out of matches, a player who came back could be locked out, and joiners died under open parachutes in Pelican Warfare. Thank you to everyone who stayed and sent logs.

Most of this week went to those problems. Some are fixed. The worst one, everyone dropping at once, is not fixed yet: what shipped for it is logging, so the next time it happens the logs say why. This Saturday's playtest is where we find out how much better it is.

There are new things too: you can pick your team in the lobby, nine Halo 2 maps have props you can destroy, grenades hurt again where they had quietly stopped, and an optional mod recolors the HUD.

## Saturday's playtest

- **When:** [Saturday, December 5, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-12-06T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Open the [launcher](/download) early and let it update, with the game closed.** It updates itself to 0.27.1 first, then brings your mods to 0.65.1 and the CE runtime to 1.30.1 (about 370 MB). 19 maps were updated this week; if you have them all, that's about 1.3 GB.
2. **Update Pelican Warfare to 0.1.5** (about 700 MB). The new warmup needs the new map and the new mods together.
3. **Start the game from the launcher, not from Steam.** A game with third-party mods in its folder can't join or host public multiplayer. The launcher moves those mods aside while you play; Steam doesn't.
4. **Everyone needs this week's mods.** Team choice, the reasons in the kill feed and several fixes only work when both you and the host are up to date.

### What to test

We'll start with Team Slayer on Lockout, then Blood Gulch CTF, Containment and Death Island, and play Pelican Warfare when the lobby is fullest.

1. **Staying connected.** This is the one that matters most. If you are sent back to the lobby, see a black screen, or everyone's names leave the scoreboard at once, note the time. Then, before you restart the game, open the launcher's account menu (your name, top right) and choose **Send developer logs**. The host's logs matter most. The mass drops from last week are not fixed yet, so we expect to need these.
2. **Why a player left.** When someone leaves a match, the kill feed should say **left the game** if they quit from the pause menu, **lost connection** if their game or network died, or **was kicked** if the host removed them. Tell us if the line doesn't match what happened to you.
3. **Coming back after a drop.** If you drop, join the same game again. You should spawn and keep playing, and you should still be alive and able to respawn after the next player joins behind you. Last week a returning player could be left without a body for the rest of the match.
4. **Pick your team.** In a team game's lobby, the list should show who is on red and who is on blue. Click your own name and choose **JOIN BLUE TEAM** (or red). The host can click anyone and choose **MOVE TO BLUE** (or red). The match should start with everyone on the team the lobby showed. If you join a match already under way, you go to the smaller team.
5. **Lockout's power modules, and grenades.** Shoot one of Lockout's power modules: it should burst and be left charred. A grenade or rocket landing near you should hurt you. On some maps explosions had stopped doing damage near spawn points.
6. **Flag captures for joiners.** On Blood Gulch CTF, if you are not the host: your capture should show once in the feed and add one point, not two. A death should show one line, not "died" and then the kill.
7. **The TAB board.** In a team game, each team's row should show its total kills and deaths, and the number after the team's name should read "2 PLAYERS", not a bare "2".
8. **Containment's gate ramps.** Walk and drive up the gate ramps. They should be smooth, with no steps to jump and no hole at the top. The same goes for the flaps of Zanzibar's house gate and Ascension's antennas.
9. **Death Island keeps its weapons.** At the start of a match, the weapons, vehicles and equipment should all be there. About a third used to vanish in the first moment. The shotgun on the hillside should be lying on the ground, not gone.
10. **Pelican Warfare with a far-away host.** In warmup, everyone should stand on a spot of their own on the court at the top base, not stacked on one point. Jump from the Pelican and open your parachute: it should slow you, and you should land alive. If your connection to the host is poor, the host may fly your descent for you; you can't steer while it does. Tell us if you die under an open canopy.
11. **Pelican Warfare from base.** After dying, move off your spot at base, or get into a vehicle. The next Pelican should leave without you. Stand still and it should take you. Killing Covenant should give no medals and no lines in the feed.
12. **Starting the game.** The game should go from launch to the main menu in about seven seconds with no key to press. The first match of the night should load without a one-second freeze as it starts.

Weekly update 5's list still stands for anything we didn't reach last week. It's in [weekly update 5](/blog/weekly-update-5).

If something breaks, note which item it was, and use **Send developer logs** before you restart the game. Then tell us what happened in our [Discord](https://discord.gg/9gxYZsByW9).

## What we did about the drops

Here is what went wrong last Saturday and where each problem stands.

- **Returning players knocked out.** A player who dropped and came back was put back in by the game, but the next join could remove them again: on our test PCs they died and could not respawn. Fixed ([0.62.4](/changelog/mods/0.62.4)).
- **The most common joiner crash.** Four crash reports from three players, three of them from that playtest, were the same crash a few seconds into a new map. To everyone else it looked like the player dropping. The Lobby now guards against it. We don't yet know for certain what sets it off, so the logs now record it if it comes up again. The guard is for the Steam build; the Game Pass build has not been tested ([0.63.3](/changelog/mods/0.63.3)).
- **Everyone dropping at once.** Not fixed. Last week's logs showed connections closing but not why. Now every player's log records each connection every ten seconds, how long a player had been quiet before a drop, each player's ping, and the game's own reason for letting a player go ([0.63.5](/changelog/mods/0.63.5), [0.64.1](/changelog/mods/0.64.1)).
- **Send developer logs.** The launcher's account menu can zip your game's logs and send them to us. It shows which files will go and what is in them first, and takes your Windows user name out of file paths. Only the hub's admins can read them, and they are kept for 90 days ([launcher 0.26.0](/changelog/launcher/0.26.0)).
- **The feed says why.** A player's leaving line now reads left the game, lost connection, or was kicked, banned or removed by the host. Both the host and the leaving player need this week's mods for it; otherwise it says "left the game" as before ([0.65.0](/changelog/mods/0.65.0)).
- **Captures and deaths counted twice.** A player who joined someone else's game could see their own flag capture twice and count two points for it, which is how a board showed Red at 4 with 3 to win. A death could show as "died" and then as a kill. Both show once now ([0.62.5](/changelog/mods/0.62.5)).

## Pick your team

In a team game, the lobby now shows who is on red and who is on blue before the match, and the match starts on those teams.

- **Join a team.** Click your name and choose JOIN BLUE TEAM or JOIN RED TEAM.
- **The host can move anyone.** Click a player and choose MOVE TO BLUE or MOVE TO RED.
- **Even teams.** Players who join the lobby go to the smaller team. When someone leaves, players the lobby placed may move to keep things even, but a team someone chose stays.
- **Everyone needs the update.** A player on older mods is put on a team by the game, as before.

Changing team during a match is not in yet. The TAB board also got team totals for kills and deaths, and long setting names on the lobby card no longer run under their values ([0.63.5](/changelog/mods/0.63.5)).

## Halo 2 maps: things to destroy, and explosions that hurt

Halo 2's maps had props players could destroy. Our conversions had turned them into plain scenery. Nine maps got them back on Wednesday:

- **Lockout:** power modules burst and are left charred.
- **Midship:** five batteries explode, hurt players close by and set off a battery beside them.
- **Foundation, Tombstone, Waterworks and Ivory Tower:** fusion coils explode, and on Foundation and Waterworks a blast sets off the coils beside it. Ivory Tower's wooden benches break apart.
- **Headlong:** fusion coils, a battery and a crush barrel.
- **District and Turf:** pallets break apart.

A few of Waterworks' coils still slide from their spots in the first seconds of a match.

Testing them turned up something worse. On maps with many spawn points, teleporters, flag stands and health pack spots close together, grenades, rockets and other explosions did nothing to players standing near them. CE runtime 1.30.1 fixes it on every map.

Some moving parts came back with these packs: Ivory Tower's lift, Foundation's two fans and Waterworks' crusher are drawn again. Foundation also no longer hitches every two seconds for its first minute. Headlong's harbour fog stays over the harbour instead of filling the dry rooms beside it.

![Lockout, converted from Halo 2](/blog-images/halo-2-maps/lockout.jpg)

*Lockout, where the power modules can now be shot. (A picture from November.)*

**Ramps you can walk up.** On Containment, the gate ramps collided as stacked 76 cm blocks: a stair you had to jump up, with a hole at the top. Their collision now lies flush with the ramp, so you can walk and drive up them. Zanzibar's house gate flaps and Ascension's antennas got the same fix.

## Death Island keeps its weapons

When a Death Island match started, the game ran out of physics memory in the first moment and deleted about a third of the map's weapons, vehicles and equipment. The map's collision is rebuilt in [Death Island](/mods/ce-death-island) 2.7.0 and everything stays.

The same work found pickups on slopes that started partly inside the ground, where they could fall through as the match began. Death Island's hillside shotgun was one. Battle Creek, Danger Canyon, Ice Fields, Infinity, Prisoner and Timberland were updated too: their sniper rifles, shotguns, rocket launchers and other pickups on sloping ground now start clear of it.

![Death Island's beach](/blog-images/ce-maps-remastered/death-island-beach.jpg)

*Death Island. (A picture from October.)*

## Pelican Warfare

- **Parachutes for players far from the host.** With an uneven connection, the host's copy of a joiner could fall like a dead weight once it left the Pelican and pull the joiner down with it: the canopy opened and slowed nothing. The host now hears when a joiner pulls the parachute and, if its copy drops too fast, flies that descent down under the canopy itself. The joiner can't steer while it does. This takes effect when the host has the update, and it has not yet been played with a far-away host ([0.63.1](/changelog/mods/0.63.1)).
- **Warmup on the top base.** Warmup used to stack every player on one point beside the red base. On map 0.1.5 each player gets a spot of their own on the court at the top of the map ([0.63.2](/changelog/mods/0.63.2)).
- **Walking off base means it.** A player who chose to play from base after dying was taken by the next Pelican anyway if they hadn't gone far. Moving away or getting into a vehicle now keeps you out of every later Pelican until you die again ([0.63.4](/changelog/mods/0.63.4)).
- **No medals for killing the Covenant.** A grenade into a squad gave Double Kills and sprees as if they were players, with a line in everyone's feed. Kill medals now count only against players and lobby bots ([0.63.5](/changelog/mods/0.63.5)).

![A base in Pelican Warfare, from the approach road](/blog-images/pelican-warfare/citadel.webp)

*A base in Pelican Warfare, from the launch post.*

## Straight to the menu, and no freeze on the first match

- **No more PRESS ENTER TO START.** The game goes from launch to the main menu in about seven seconds without a key press. Sign-in errors still wait for you. To keep the title screen, open MJOLNIRLobby's Settings in the launcher's My Mods and turn off **Skip the title screen** ([0.64.0](/changelog/mods/0.64.0)).
- **The first match doesn't freeze.** The first match after starting the game froze for about a second as it loaded: 1041 ms on a host's PC. The HUD now loads its parts in the main menu, where it takes a few milliseconds ([0.65.1](/changelog/mods/0.65.1)).
- **The launcher finds its own updates.** A launcher left open since before a release said everything was up to date until you restarted it. Check again now asks about the launcher too, and an open launcher checks by itself once an hour ([launcher 0.27.1](/changelog/launcher/0.27.1)).

## Your own HUD colors, and settings for any mod

**MJOLNIRHudColor** is a new optional mod that recolors the game's HUD and menus while you play. Install it from My Mods in the launcher; it also has a [hub page](/mods/mjolnir-hud-color). It has six presets, or pick any color. Press F5 in game to step through the presets. Warning colors and your accessibility settings are left alone ([0.63.0](/changelog/mods/0.63.0)).

It's also the first mod to use the launcher's new **Settings** panel. A script mod that declares settings gets a Settings button on its card in My Mods, with color pickers, dropdowns, toggles and sliders, and no launcher work from its author. Your choices are kept outside the mod's folder, so updating a mod doesn't reset them ([launcher 0.27.0](/changelog/launcher/0.27.0)).

![MJOLNIRHudColor's settings in the launcher's My Mods](/docs-images/mod-settings/my-mods-hud-color.png)

*MJOLNIRHudColor's settings in the launcher, from the new guide.*

Two new guides go with it: [Customizing HUD and menu colors](/docs/guides/custom-hud-colors) for players, and the [Mod Settings API](/docs/guides/mod-settings-api) for mod authors.

## Versions

| Product | Now at | Notes |
| --- | --- | --- |
| Code mods | [0.65.1](/changelog/mods/0.65.1) | From 0.62.3, through [0.62.4](/changelog/mods/0.62.4), [0.62.5](/changelog/mods/0.62.5), [0.63.0](/changelog/mods/0.63.0) to [0.63.5](/changelog/mods/0.63.5), [0.64.0](/changelog/mods/0.64.0), [0.64.1](/changelog/mods/0.64.1) and [0.65.0](/changelog/mods/0.65.0) |
| CE runtime | 1.30.1 | From 1.29.1. Explosions hurt players near spawn points and other markers again. The launcher installs it |
| Launcher | [0.27.1](/changelog/launcher/0.27.1) | From 0.25.3, through [0.26.0](/changelog/launcher/0.26.0) and [0.27.0](/changelog/launcher/0.27.0) |
| Pelican Warfare | 0.1.5 | From 0.1.4. Warmup spots on the top base |
| 9 Halo 2 maps | | Destructible props, 2 December: Lockout, Midship, Ivory Tower, Foundation, Headlong, Tombstone, Turf, District, Waterworks |
| 3 Halo 2 maps | | Smooth ramps and gates, 30 November: Containment, Zanzibar, Ascension |
| 7 Halo 1 maps | | Death Island's collision and pickups on slopes, 3 December: Death Island, Battle Creek, Danger Canyon, Ice Fields, Infinity, Prisoner, Timberland |
| CLI | [0.13.0](/changelog/cli/0.13.0) | No change this week |
| Tag editor | [0.25.0](/changelog/tag-editor/0.25.0) | No change this week |

Every release is listed in the [changelog](/changelog).

## See you Saturday

Update the [launcher](/download) before 6 PM MST on Saturday, December 5 and start the game from it, [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056), and come play with us. If a match drops you, send your logs from the launcher's account menu before you restart, and tell us in our [Discord](https://discord.gg/9gxYZsByW9). If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090).
