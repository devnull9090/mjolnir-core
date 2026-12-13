# Weekly update 6: Mystic, the first Halo 3 maps, pick your team, and Saturday's playtest

**Author:** MJOLNIR Core
**Summary:** Mystic, the first community map from the halomaps.org archive, and Guardian and Valhalla, the first Halo 3 maps, are on the hub. Pick your team in the lobby, blow up Halo 2's coils, and join Saturday's playtest.
**Tags:** weekly-update, multiplayer, maps
**Image:** /blog-images/weekly-update-6/featured.jpg

There was no post last week, so this one covers two weeks. In that time the hub got three maps from places we hadn't converted from before: Mystic, a community-made Custom Edition map, and Guardian and Valhalla, the first Halo 3 maps.

Most of the rest came out of the last playtest on 28 November. Players dropped, couldn't get back in, saw captures twice and fell to their deaths under open parachutes. We fixed what we could find, and added logging and a one-click way to send us logs for what we couldn't.

Mystic went out this morning and has only been played on our own test PCs. Saturday's playtest is its first real lobby.

## Saturday's playtest

- **When:** [Saturday, December 12, 6 PM MST](https://discord.gg/AQnRCHbmXq?event=1556902193548886056 "2026-12-13T01:00:00Z")
- **Join us:** the [Discord event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056). Click Interested and Discord will tell you when it starts.
- **Watch:** [twitch.tv/devnull9090](https://www.twitch.tv/devnull9090)

We play every Saturday at this time, so if you can't make this one, come to the next.

### Before you join

1. **Open the [launcher](/download) early and let it update, with the game closed.** It updates itself to 0.27.1 first, then brings your mods to 0.67.0 and the CE runtime to 1.32.1 (about 354 MB).
2. **Get the new maps** from the hub or the launcher: [Mystic](/maps/ce-mystic) (about 83 MB), [Guardian](/maps/h3-guardian) (about 138 MB) and [Valhalla](/maps/h3-valhalla) (about 173 MB). Zanzibar, Death Island and nine Halo 2 maps were also updated, and eight Halo 1 maps went out again this afternoon (Blood Gulch, Sidewinder, Timberland, Ice Fields, Danger Canyon, Rat Race, Gephyrophobia and Infinity); if you have them, let the launcher update them too. A map you lack can also download in the lobby, but it's quicker beforehand.
3. **Start the game from the launcher, not from Steam.** A game with third-party mods in its folder can't join or host public multiplayer. The launcher moves those mods aside while you play; Steam doesn't.

### What to test

We'll start on Mystic, then play Guardian and Valhalla, then a team game on a Halo 2 map.

1. **Mystic.** You should spawn with an assault rifle, a magnum and two frag grenades. The teleporters should have their beams and the waterfall its spray; if they're missing, check your CE runtime is 1.32.1. The bikes are Warthogs for now. Tell us about anything else that looks wrong, and where.
2. **Guardian and Valhalla.** You should start with an assault rifle and two frag grenades, and joiners should see the same map as the host. Valhalla's sea is grey and a rifle can look too bright in direct sun; we know. Tell us what else is rough.
3. **Pick your team.** In a team game's lobby, click your name and choose JOIN BLUE TEAM (or red). The match should start with you on that team, on every screen. Everyone needs mods 0.63.5 or later for a choice to count. Changing team during a match isn't in yet.
4. **Floating pickups, seen by joiners.** On Battle Creek the camouflage, and on Zanzibar the SMG, should hang in the air where the map puts them, on the host's screen and on yours. You pick one up as usual, and a dropped one falls. This has only been checked on a host.
5. **Explosions on Halo 2 maps.** On Lockout, shoot a power module: it should burst and be left charred. On Tombstone and Foundation, the fusion coils should explode and set off their neighbours. A grenade near a spawn point should hurt the players beside it. Everyone in the game needs CE runtime 1.30.1 or later for this.
6. **Why a player left.** When someone leaves, the kill feed should say "left the game" if they quit, "lost connection" if their game closed or their network dropped, or "was kicked" if the host removed them.
7. **Dropping and coming back.** If you drop out of a match, join again. You should be back in, and stay in when someone else joins after you. On a joiner's screen, a flag capture should show once and count one point.
8. **Death Island keeps its weapons.** Every weapon and vehicle should still be there a minute into the match, and the shotgun on the hillside shouldn't fall through the ground.
9. **Pelican Warfare.** Warmup should put each player on their own spot on the court at the top base. A parachute should slow you down even with the host far away. After dying, walk off from base: the next Pelican shouldn't take you.

If you drop, crash or see something odd, open the launcher's account menu (your name, top right) and press **Send developer logs**, with a line about what happened. If you're hosting, your log matters most. Then tell us in our [Discord](https://discord.gg/9gxYZsByW9) which item it was.

Anything we didn't reach from [weekly update 5](/blog/weekly-update-5)'s list still stands.

## Mystic: the first map from the community archive

[Mystic](/maps/ce-mystic) is Jahrain's Custom Edition map of two forest shrines in a misty valley. It's the first map we've converted from the halomaps.org archive of community-made maps. It comes with its own lighting, spawns, vehicles and weapons, and you start with an assault rifle, a magnum and two frag grenades ([mods 0.67.0](/changelog/mods/0.67.0)).

- **Its effects.** The teleporter beams, waterfall spray and sparks come with CE runtime 1.32.1, which adds the effects converted maps use.
- **Rough in places.** Its custom bikes are Warthogs here.
- **More to come.** The Level Loader now reads more of a converted map's own data: its scripts, trigger volumes, starting kits and, on maps with more than one part, which one to show. That's the groundwork for more maps like it.

We don't have a picture of Mystic on the site yet; we'll add one after the playtest.

## The first Halo 3 maps: Guardian and Valhalla

[Guardian](/maps/h3-guardian) and [Valhalla](/maps/h3-valhalla) are on the hub, converted from the Master Chief Collection. They need mods 0.66.0 and CE runtime 1.31.1 or later. Weapons, players and vehicles are lit from each map's own lightmap, and you start with what the map's data says: an assault rifle and two frag grenades ([mods 0.66.0](/changelog/mods/0.66.0)).

They're new and rough in places. Valhalla's sea is grey, and a rifle can look too bright in direct sun.

## Halo 2 maps you can blow up

Halo 2's maps have props you can destroy: fusion coils, batteries, power modules, pallets. Our conversions didn't make them breakable. Nine maps were updated on 2 December, and they break again:

- **Lockout:** the power modules burst and are left charred.
- **Tombstone, Foundation, Waterworks, Ivory Tower, Headlong:** fusion coils explode, and on Foundation and Waterworks a coil's blast sets off the ones beside it. Ivory Tower's wooden benches break apart.
- **Midship:** five batteries explode and set off their neighbours.
- **District and Turf:** pallets break apart after a few bursts.
- **Back in place.** Ivory Tower's lift parts, Foundation's two turning fans and Waterworks' crusher were missing from earlier packs and are drawn again. Foundation no longer hitches every two seconds for its first minute.

Explosions also hurt players again. On maps with many spawn points, teleporters and flag stands near each other, grenades and rockets could do nothing to a player standing right beside the blast. The markers crowded the players out of the blast's reach. They don't any more. That fixes Lockout, Ivory Tower, Tombstone, Foundation and many other maps, with no map update needed; it's in CE runtime 1.30.1, which everyone in a game should have.

![Lockout, remastered](/blog-images/halo-2-maps/lockout.jpg)

*Lockout, where the power modules now break. (A picture from November.)*

## Death Island keeps its weapons

On Death Island, about a third of the weapons, vehicles and equipment vanished in the first moment of a match: the game ran out of memory for their physics and deleted them. [Death Island 2.7.0](/maps/ce-death-island) rebuilds the map's collision so that no longer happens, and the hillside shotgun no longer falls through the ground.

On six more maps, weapons placed on slopes started partly inside the ground, where they could fall through as the match began. Battle Creek, Danger Canyon, Ice Fields, Infinity, Prisoner and Timberland now start them clear of it.

![Death Island's beach, remastered](/blog-images/ce-maps-remastered/death-island-beach.jpg)

*Death Island's beach. (A picture from October.)*

## The lobby: pick your team, and why players left

- **Choose your team.** In a team game the lobby shows who's on red and who's on blue, and the match starts on those teams. Click your name and choose JOIN BLUE TEAM (or red). The host can click anyone and MOVE them. New players go to the smaller team, and a team someone chose stays put when others leave ([0.63.5](/changelog/mods/0.63.5)).
- **Why a player left.** The kill feed says whether a player left, lost their connection, or was kicked, banned or removed by the host ([0.65.0](/changelog/mods/0.65.0)).
- **Team totals on the TAB board.** A team's row shows its kills and deaths, counting players who left. "2 PLAYERS" after a team's name replaces a bare "2" that looked like a score ([0.63.5](/changelog/mods/0.63.5)).
- **Settings fit the lobby card.** Long labels such as SECONDARY WEAPON no longer run under their values ([0.63.5](/changelog/mods/0.63.5)).
- **Straight to the main menu.** The game goes from launch to the main menu with no key to press at the title screen. Sign-in errors still wait for you. To keep the title screen, turn off **Skip the title screen** in MJOLNIRLobby's Settings in the launcher ([0.64.0](/changelog/mods/0.64.0)).
- **No freeze as the first match starts.** The first match after starting the game froze for about a second while the HUD loaded. It now loads in the main menu ([0.65.1](/changelog/mods/0.65.1)).

## Steadier matches

These came from the 28 November playtest:

- **Dropping and coming back.** A player who dropped and rejoined a match could be knocked out, unable to respawn, the next time anyone else joined. They now stay in ([0.62.4](/changelog/mods/0.62.4)).
- **Captures count once.** A joiner could see a flag capture twice and count it as two points, so their board read Red 4 when 3 wins. A death could also show two lines in the feed. Both show once now ([0.62.5](/changelog/mods/0.62.5)).
- **The most common joiner crash.** Players who joined someone else's game crashed a few seconds into a new map more than anything else in the reports you sent. The mods now guard against it ([0.63.3](/changelog/mods/0.63.3)).
- **No medals for killing AI.** In Pelican Warfare, a grenade into a Covenant squad gave Double Kills and sprees as if they were players. Kill medals now count only players and lobby bots ([0.63.5](/changelog/mods/0.63.5)).
- **Logs that say why.** Some drops we still can't explain. `fireteam.log` now records each player's connection and ping through a match, and why the game let a player go ([0.63.5](/changelog/mods/0.63.5), [0.64.1](/changelog/mods/0.64.1)).
- **Send developer logs.** The launcher's account menu can zip those logs and send them to us. It shows exactly which files will go, takes a note, and removes your Windows user name from file paths. Only the hub's admins can read them, and they're kept for 90 days ([launcher 0.26.0](/changelog/launcher/0.26.0)). [How log reports work](/docs/notes/log-reports).

## Floating pickups and Forge

- **Pickups float again.** Halo hangs some weapons and powerups in the air, such as Battle Creek's camouflage and Zanzibar's SMG. In our maps every one of them fell when the match began, and Zanzibar's SMG fell out of the world. They now float where the map puts them, and so does each respawn ([0.66.0](/changelog/mods/0.66.0)).
- **Forge's object browser and inspector.** Pick what to create from a browser, edit the selected object in an inspector, see a boundary's shape before you place it, and do it all from a controller. A layout you saved keeps the physics it was saved with ([0.66.0](/changelog/mods/0.66.0)). The [Forge guide](/docs/guides/forge-guide) is updated.

## Pelican Warfare

- **Parachutes hold for players far from the host.** On an uneven connection, a joiner could open their canopy and keep falling to their death. The host now flies that descent down under the canopy ([0.63.1](/changelog/mods/0.63.1)).
- **Warmup on your own spot.** Players used to stack on one point beside the red base. On map 0.1.5, each player waits on their own spot on the court at the top base ([0.63.2](/changelog/mods/0.63.2)).
- **Walking off base means it.** A player who chose to play from base after dying was still pulled into the next Pelican. Walking off or taking a vehicle now keeps you out until you die again ([0.63.4](/changelog/mods/0.63.4)).

## Map updates

- **[Zanzibar 1.7.0](/maps/h2-zanzibar):** lighting retuned, with a warmer sun, calmer sky light and richer ground and wall tones, and a gentler swell.
- **Containment and Ascension 2.1.1, Zanzibar 1.6.1:** the moving gates, ramps and antennas collided as stacks of 76 cm blocks. Their collision now lies flush, so you walk and drive over them smoothly.

![Zanzibar, remastered](/blog-images/halo-2-maps/zanzibar.jpg)

*Zanzibar, before this week's lighting retune. (A picture from November.)*

## Make it yours: HUD colours and mod settings

- **MJOLNIRHudColor.** An opt-in mod in **My Mods** that recolours the HUD and menus: pick a preset or any colour, or press F5 in game to cycle presets. Warning colours and your Accessibility settings stay as they are ([0.63.0](/changelog/mods/0.63.0)). [The guide](/docs/guides/custom-hud-colors).
- **Settings in My Mods.** A mod that declares settings now has a Settings button on its card, with colour pickers, dropdowns, toggles and sliders. Your choices survive updates and keep the mod's signed badge ([launcher 0.27.0](/changelog/launcher/0.27.0)). Modders: the [Mod Settings guide](/docs/guides/mod-settings-api) shows how to declare them.
- **The launcher finds its own updates.** Check again now finds a launcher update released while the launcher was open, and a launcher left open checks by itself ([launcher 0.27.1](/changelog/launcher/0.27.1)).

![The launcher's My Mods with MJOLNIRHudColor's settings](/docs-images/mod-settings/my-mods-hud-color.png)

*MJOLNIRHudColor's settings in the launcher's My Mods.*

## Versions

| Product | Now at | Notes |
| --- | --- | --- |
| Code mods | [0.67.0](/changelog/mods/0.67.0) | From 0.62.3, through [0.62.4](/changelog/mods/0.62.4), [0.62.5](/changelog/mods/0.62.5), [0.63.0](/changelog/mods/0.63.0) to [0.63.5](/changelog/mods/0.63.5), [0.64.0](/changelog/mods/0.64.0), [0.64.1](/changelog/mods/0.64.1), [0.65.0](/changelog/mods/0.65.0), [0.65.1](/changelog/mods/0.65.1) and [0.66.0](/changelog/mods/0.66.0) |
| CE runtime | 1.32.1 | From 1.29.1. Explosions near markers (1.30.1), Halo 3 materials (1.31.1), effects for converted maps (1.32.1). The launcher installs it |
| Launcher | [0.27.1](/changelog/launcher/0.27.1) | From 0.25.3. Send developer logs ([0.26.0](/changelog/launcher/0.26.0)), mod settings ([0.27.0](/changelog/launcher/0.27.0)) |
| New maps | | [Mystic](/maps/ce-mystic) 1.0.0, [Guardian](/maps/h3-guardian) 0.1.0, [Valhalla](/maps/h3-valhalla) 0.1.0 |
| Updated maps | | Zanzibar 1.7.0; Death Island, Battle Creek, Danger Canyon, Ice Fields, Infinity, Timberland 2.7.0; Prisoner 1.9.0; Lockout, Midship, Ivory Tower, Foundation, Headlong, Tombstone, Turf 1.6.0; District, Waterworks 1.5.0; Containment, Ascension 2.1.1; Pelican Warfare 0.1.5 |
| CLI | [0.13.0](/changelog/cli/0.13.0) | No change this fortnight |
| Tag editor | [0.25.0](/changelog/tag-editor/0.25.0) | No change this fortnight |

Every release is listed in the [changelog](/changelog).

## See you Saturday

Update the [launcher](/download) before 6 PM and start the game from it, [join the event](https://discord.gg/AQnRCHbmXq?event=1556902193548886056), and come play Mystic with us. If you can't play, [watch on Twitch](https://www.twitch.tv/devnull9090) and tell us what you spot in our [Discord](https://discord.gg/9gxYZsByW9). If something breaks, Send developer logs from the launcher and tell us there.
