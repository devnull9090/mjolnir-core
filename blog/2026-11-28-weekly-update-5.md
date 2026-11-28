# Weekly update 5: maps hand out their own starting weapons, share links and new menus, the Covenant join Pelican Warfare, and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** 45 maps now spawn you with the weapons their original did. Share a link to your game or a join code for a private one, in redrawn menus. Pelican Warfare gains waves, moving zones and Covenant drops. Join Saturday's playtest.
**Tags:** weekly-update, multiplayer, maps, performance
**Image:** /blog-images/weekly-update-5/featured.jpg

The converted maps now play the way their originals did from the first spawn. Blood Gulch Slayer starts you with a plasma pistol, Lockout with an SMG, and Tombstone with a battle rifle and an SMG. That went out this morning across 45 maps.

Pelican Warfare got its second round: reinforcement waves, zones that move each match, and Covenant Spirits that drop squads into the fight. We also spent the week on a slower test PC with a GTX 1080 Ti, and fixed a run of problems that only show on cards without hardware ray tracing.

Then, this afternoon, the menus changed: the lobby and its screens are redrawn in the game's own style, a public game has a link you can paste into Discord, and a private game can have a join code.

Most of it has only run on our two test PCs, and none of it has had a full lobby of real players yet. Saturday's playtest is where we find out.

## Saturday's playtest

- **When:** [Saturday, November 28, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-11-29T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Open the [launcher](/download) early and let it update, with the game closed.** It updates itself to 0.25.3 first, then brings your mods to 0.62.3 and the CE runtime to 1.29.1 (about 370 MB). 45 maps were updated this morning; if you have them all, that's about 2 GB.
2. **Update Pelican Warfare to 0.1.4** (about 690 MB). The new waves and Covenant need the new map and the new mods together.
3. **Start the game from the launcher, not from Steam.** Since mods 0.55.0, a game with third-party mods in its folder can't join or host public multiplayer. The launcher moves those mods aside while you play; Steam doesn't.

### What to test

We'll start with Pelican Warfare, then play Blood Gulch, Lockout and Tombstone.

1. **Pelican Warfare's waves and the Covenant.** When you die, you should respawn at base and board your team's Pelican while it waits behind your base, then fly toward the middle on the minute. While you wait, the view should follow a teammate. 45 seconds into the match, a Covenant Spirit should fly in, drop squads at a zone and leave. A zone with a living Covenant soldier in it should not be capturable by anyone.
2. **Zones that move.** A, B and C should be in different places from one match to the next, the same places on every screen, and A and C should always mirror each other. The bars for A, B and C now sit in the top left corner.
3. **Pelican Warfare again from the vote.** At the end of a match, vote for Pelican Warfare again. It should load for everyone. Tell us if anyone's game stops responding on the way in.
4. **Starting weapons on Blood Gulch.** In Slayer, everyone should spawn with a plasma pistol and no grenades. In CTF, everyone should spawn with an assault rifle and a pistol. Joiners matter most here: you should spawn with the same weapons as the host. If the host picks GENERIC under STARTING EQUIPMENT, everyone should get an assault rifle, a pistol and grenades instead.
5. **Halo 2 maps' own kits.** On Lockout you should spawn with an SMG, and battle rifles should be lying where Halo 2 put them, not assault rifles. Take a battle rifle and keep it: a new one should appear in its spot within about a minute. On Tombstone you should spawn with a battle rifle and an SMG.
6. **CTF layouts.** On Wizard, Derelict, Infinity, Prisoner and Longest, CTF places its own weapons, separate from Slayer's. On Wizard, CTF should start you with a shotgun and Slayer with a plasma pistol, and the weapons lying around should differ between the two.
7. **No ray tracing? We want you.** If your graphics card has no hardware ray tracing (a GTX 10-series, for example), or you play at Low or Medium: maps like Battle Creek and Gemini should be lit, not black. Your weapon should be lit, the flashlight should light the dark without whiting out the screen, and Death Island's beach should look like sand, not white.
8. **Finding the game.** The host's game should be listed in FIND GAMES and on the launcher's new Home screen under public games. Join from either. We'll also post the game's share link in Discord: click it, press Join game on the page, and the launcher should take you in.
9. **Your current name.** If you changed your Discord name, use Refresh from Discord in the launcher's account menu (your name, top right). Your new name should show in the match within five minutes, without restarting the game.
10. **The new menus.** The lobby, map and game type pickers, FIND GAMES, game settings, the scoreboard and the post-game screen have a new look, with the game's own fonts and menu sounds. Tell us about text that doesn't fit its box, a button that looks off, or a sound that's too loud. Click or right-click a player in the lobby: their card should show their hub picture and record.
11. **Share links and join codes.** Host a private game, press JOIN CODE in the lobby, and send the copied link to a friend: they should get in, and your game should not appear in FIND GAMES. The code should show as dots until you press the eye. In FIND GAMES, typing a code into JOIN WITH CODE should join too.
12. **Choose the starting weapons.** In GAME SETTINGS on the ITEMS page, set PRIMARY WEAPON to battle rifle on any map. Everyone, joiners included, should spawn with one.
13. **Downloading a map in the lobby.** If the host picks a map you don't have, DOWNLOAD MAP should install it without leaving the game, and the lobby should stop saying the map is missing once it's in.

Weekly update 4's list still stands for anything we didn't reach last week, above all the four Halo 2 remasters with a full lobby. It's in [weekly update 4](/blog/weekly-update-4).

If something breaks, note which item it was. Before you close the game, copy `Meteorite\Binaries\Win64\ue4ss\UE4SS.log` and `Meteorite\Binaries\Win64\ue4ss\Mods\MJOLNIRLevelLoader\breadcrumbs.txt` from your game folder and post them in our [Discord](https://discord.gg/9gxYZsByW9).

## Every map's own starting weapons

Until this week, every converted map spawned you with an assault rifle and four grenades, whatever the original did. Halo 1 and Halo 2 maps both say what a player spawns holding, and Halo 1's say it per game type. Now the maps read it:

- **Most Halo 2 maps** start you with an SMG. Midship and Waterworks give a plasma rifle, and Tombstone a battle rifle and an SMG.
- **Halo 1 maps** give each game type its own kit. Blood Gulch gives an assault rifle and a pistol in CTF, and a plasma pistol and no grenades in everything else. That's what Halo 1's standard Slayer did; the assault rifle and pistol everywhere came from its "Pro" game types.
- **STARTING EQUIPMENT**, Halo 1's own host option, is back in GAME SETTINGS on the ITEMS page. CUSTOM, the default, is each map's own kit. GENERIC gives an assault rifle, a pistol and grenades on every Halo 1 map. Halo 2 maps keep their own kit either way.
- **PRIMARY WEAPON and SECONDARY WEAPON**, Halo 2's host options, are on the same page. MAP DEFAULT leaves a weapon to the map, NONE takes it away, or pick one of 16 weapons and everyone spawns with it on any map: battle rifle starts on Lockout, shotguns only on Blood Gulch ([0.61.0](/changelog/mods/0.61.0)).

Three more things came along with it, all from the original maps' own data:

- **Halo 2's battle rifles are battle rifles.** The conversion turned them into assault rifles, along with their ammo. The Brute plasma rifle and sentinel beam were plain plasma rifles, and shotgun and needler ammo was missing.
- **Weapons by game type.** Some weapons are placed only in some game types: 229 of the 975 on Halo 1's maps. We used to place all of them in every game. Wizard and Derelict, for example, now have a CTF layout and a layout for everything else.
- **Battle rifles come back.** A battle rifle you picked up didn't respawn until it was destroyed. Now it comes back like every other weapon. Halo 2 vehicles also respawn on their own timers instead of a flat 30 seconds.

![Blood Gulch, remastered](/blog-images/ce-maps-remastered/blood-gulch-base.jpg)

*Blood Gulch, where Slayer now starts you with a plasma pistol. (A picture from October.)*

The update covers 45 maps: 25 Halo 2 maps, the 19 Halo 1 maps and Coldsnap. Night Lockout and Yoyorast Island still start you with the assault rifle for now. A host's own game settings still apply on top of a map's kit. The [mods 0.60.0 changelog](/changelog/mods/0.60.0) has the details.

## Share links, join codes and new menus

This went out on Saturday afternoon, a few hours before the playtest.

- **SHARE LINK.** A public game's lobby has a new row under PUBLIC GAME. Press it and a link to your game is on your clipboard. Paste it into Discord: it opens a page that shows the game, with one Join button that starts MJOLNIR and takes the player in, downloading the map first if they lack it. Guests have the row too, and in a match it's COPY SHARE LINK in the HOST MENU.
- **JOIN CODE.** A private game stays private: it's in no list, and nothing about it leaves your PC until you ask for a code. Press the row to get one. The code shows as dots until you press the eye, so it's safe on screen while you stream, and pressing the row copies the link without showing it. To end a code that got out, switch the game to PUBLIC and back.
- **JOIN WITH CODE.** FIND GAMES has a box for a code or a pasted link. What you type is hidden until you press the eye.
- **New menus.** The lobby and the screens around it are redrawn in the game's own glass style, with its fonts and menu sounds.
- **A player card.** Click or right-click a player in the lobby for their hub picture, career record, profile and a report button. The host also gets KICK and BAN.

![The lobby's join code row, with the code hidden](/blog-images/weekly-update-5/join-code.jpg)

*A private game's join code in the lobby, hidden until you press the eye.*

The [mods 0.62.0 changelog](/changelog/mods/0.62.0) has the rest. Private links need launcher 0.25.2, which the launcher installs by itself.

## Pelican Warfare: waves, moving zones and the Covenant

[Pelican Warfare](/blog/pelican-warfare) came out last Saturday. This week it became a longer fight:

- **Reinforcement waves.** When you die you respawn at base. Your team's Pelican waits at the map's edge behind your base for half of each minute. Respawn then and you're put aboard; otherwise you wait at base, shielded and unarmed, until it's back. On the minute it flies toward the middle with everyone aboard. Jump when you like. While you wait, the view follows a teammate on the ground. Press jump at base to leave at once and take a vehicle or go on foot.
- **Zones that move.** Each match picks where A, B and C are from several spots per zone, all on open ground. A and C always mirror each other, so neither team gets the nearer zones.
- **The Covenant.** 45 seconds in and every 90 seconds after, a Covenant Spirit flies in to the zone with the fewest Covenant and drops up to four squads. They fight both teams. While a Covenant soldier is alive in a zone, nobody can capture it. Leave them alone and they take it, and if they hold all three for a minute, both teams lose.
- **A warmup countdown and match clock.** The line under the score counts down to deployment, then to when the zones open, then shows the match time. The last ten seconds count down large in the middle of the screen.
- **Your parachute is yours.** It no longer opens by itself. Hit the ground too fast and you die.
- **Voices.** An AI companion talks you through the warmup, the drop and Covenant contacts, and an announcer calls the zones. Both are original synthetic voices.
- **Slower captures.** A neutral zone takes 15 seconds instead of 8, and an enemy's zone 30.

- **Everyone sees your parachute.** Other players' packs and canopies were invisible, and joiners could lose their own after respawning. Both are fixed ([0.61.1](/changelog/mods/0.61.1)).
- **Only its own game type.** Switching to the map from another one could start it as King of the Hill, which left everyone at a black screen. The map now offers Pelican Warfare and nothing else ([0.62.2](/changelog/mods/0.62.2)), and its long name no longer runs into the description on the map select ([0.62.3](/changelog/mods/0.62.3)).

Map 0.1.4 carries new companion and announcer lines. Map 0.1.3 also draws the distant mountains in pieces the game can skip when you're not looking at them, which saves up to about 2.5 ms a frame on a GTX 1080 Ti looking out from the centre.

![Pelican Warfare's valley from the air](/blog-images/pelican-warfare/valley.webp)

*Pelican Warfare's valley, from last week's launch post.*

The [mods 0.57.0 changelog](/changelog/mods/0.57.0) lists every change.

## Playable without ray tracing

We ran the game on an older PC with a GTX 1080 Ti, a card without hardware ray tracing, at Medium settings. A lot was wrong there that never shows on a newer card:

- **Converted maps drew black.** Gemini, Battle Creek and others came out black or nearly so. They're lit again ([0.59.0](/changelog/mods/0.59.0)).
- **Your weapon drew black.** At Low and Medium settings, your first-person weapon had no light on it. It's lit again ([0.59.1](/changelog/mods/0.59.1)).
- **The flashlight whited out the screen.** It's now bright enough to see by in the dark without blowing out, on every converted map ([0.59.2](/changelog/mods/0.59.2)).
- **Death Island drew white** at Low and Medium for most of Friday, after the weapon fix. Its sand, grass and rocks are lit normally again ([0.59.3](/changelog/mods/0.59.3)).
- **Grass follows your Video settings.** Medium players were getting the densest grass. Now your Geometry setting decides. On the 1080 Ti, Blood Gulch went from 16.0 to 13.6 ms a frame from the same spot ([0.58.0](/changelog/mods/0.58.0)).
- **Shared scenery materials.** Pelican Warfare's thousand rocks drew with 1,010 materials; they now share 8, and dressing the map at load went from 4.9 to 1.3 seconds.

Cards with ray tracing look as before. The same PC also found our mods stuttering on PCs with Windows Defender, fixed in mods 0.57.0; that story has [its own post](/blog/performance-pass).

## Fair multiplayer, and games you can find

- **Multiplayer needs an unmodified game.** At last week's playtest, a player with a modded magnum fired faster than everyone else. A game with third-party mods in its folder now can't join or host public games, and a host sends a modded player back to the menu. Start from the launcher and you're fine: it moves such mods aside while you play ([0.55.0](/changelog/mods/0.55.0)). The launcher also catches mods renamed to look like MJOLNIR's own files ([launcher 0.24.4](/changelog/launcher/0.24.4)).
- **Your lobby opens public.** MULTIPLAYER lists your game in FIND GAMES by default, so players can join without an invite. PRIVATE GAME takes it off the list, and that choice now holds until you quit ([0.56.0](/changelog/mods/0.56.0)).
- **Announcer lines take turns.** A grenade into a squad used to start five or six multi-kill and spree lines at once. Now the best one plays and the rest wait or drop.
- **King, Oddball and Race in the menu.** The eleven Halo 1 maps that gained them on 21 November only showed Slayer and CTF in the game's map list. They show all their game types now ([launcher 0.24.3](/changelog/launcher/0.24.3)).
- **Pelican Warfare installs from inside the game.** Joining a match without the map downloads it and loads it with no restart, like every other map ([launcher 0.24.2](/changelog/launcher/0.24.2)).
- **The parachute's hands** stay on the handles when you open it looking down ([0.54.1](/changelog/mods/0.54.1)).

## A new launcher Home, and your current name

- **Home.** The launcher now opens on a Home screen: whether your install is ready, a Play button, the public games running right now with a Join button, recent match reports and the newest mods from the hub. The sidebar shows how many games are live and how many updates are waiting, and the rest of the launcher has a refreshed look ([launcher 0.25.0](/changelog/launcher/0.25.0), [0.25.1](/changelog/launcher/0.25.1)).
- **Refresh from Discord.** Your name in multiplayer is your hub name, which came from Discord the first time you signed in and never changed. Signing in again now updates it, and so does Refresh from Discord in the launcher's account menu or on your hub account page. A running game picks up the new name within five minutes ([launcher 0.24.5](/changelog/launcher/0.24.5), [mods 0.57.1](/changelog/mods/0.57.1)).
- **The hub got a facelift too:** the home and [multiplayer](/multiplayer) pages show live games and recent matches, and the header groups everything under Play and Create.

## Docs

The [docs](/docs) now have search, sections and 43 more pages, and an audit fixed claims that had gone stale. New this week: notes on [Pelican Warfare](/docs/notes/pelican-warfare) and [its waves](/docs/notes/pelican-warfare-waves), and how the [engine reference](/docs/notes/engine-reference) is written.

## Versions

| Product | Now at | Notes |
| --- | --- | --- |
| Code mods | [0.62.3](/changelog/mods/0.62.3) | From 0.54.0, through [0.54.1](/changelog/mods/0.54.1), [0.55.0](/changelog/mods/0.55.0), [0.56.0](/changelog/mods/0.56.0), [0.57.0](/changelog/mods/0.57.0), [0.57.1](/changelog/mods/0.57.1), [0.58.0](/changelog/mods/0.58.0), [0.59.0](/changelog/mods/0.59.0) to [0.59.3](/changelog/mods/0.59.3), [0.60.0](/changelog/mods/0.60.0), [0.61.0](/changelog/mods/0.61.0), [0.61.1](/changelog/mods/0.61.1), [0.62.0](/changelog/mods/0.62.0), [0.62.1](/changelog/mods/0.62.1) and [0.62.2](/changelog/mods/0.62.2) |
| CE runtime | 1.29.1 | From 1.24.0. The new menus and the player card. The launcher installs it |
| Launcher | [0.25.3](/changelog/launcher/0.25.3) | From 0.24.1. A new Home screen, and join links to private games ([0.25.2](/changelog/launcher/0.25.2)) |
| Pelican Warfare | 0.1.4 | From 0.1.1. Waves, moving zones, the Covenant, new voice lines |
| 45 maps | | Starting weapons and game-type pickups, 28 November |
| CLI | [0.13.0](/changelog/cli/0.13.0) | No change this week |
| Tag editor | [0.25.0](/changelog/tag-editor/0.25.0) | No change this week |

Every release is listed in the [changelog](/changelog).

## See you Saturday

Update the [launcher](/download) before 6 PM and start the game from it, [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056), and come play with us. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9).
