# Multiplayer HUD: kill feed, respawn countdown, scoreboard

`mods/MJOLNIRHud` draws the HUD for the classic CE maps that
MJOLNIRLevelLoader runs under the simulation's Megalo engine. It uses
MJOLNIR's own cooked widgets ([custom_ui.md](custom_ui.md)):

- **`WBP_MJOLNIRKillFeed`** keeps [the kill feed](#the-kill-feed) at bottom
  left and the respawn countdown in the middle. The
  running score sits at bottom center above the build line. The digits
  share the ammo counter's type and color. The optional clock lines up
  with the scores and the goal sits between the two progress bars.
  Each mark represents a whole number of points. Teams show Red and
  Blue with `/ YOU` on the local side. Free-for-all shows YOU and LEADER,
  with the sole leader's cached Discord portrait when available. A bot in
  first place gets its roster name in the label. The strip waits for the
  loading screen to clear and hides while Tab/View is held. See the
  [CU5 review](cu5_multiplayer_ui.md) for the layout and portrait rules.
- **The game's own medal row** shows your medals above the kill feed, as
  in Firefight (see [Your medals](#your-medals) below).
- **The game's own "KILLED BY" panel** shows who killed you, as in Firefight
  (see [Killed by](#killed-by) below).
- **Place names** beside the motion tracker follow each local player. On
  converted Reach and Halo 2 Anniversary maps you see the original callouts.
  On Halo 2 maps you see the name of a Territories area while inside it.
  Code Mods 0.93.0 includes the 118 areas from the 25 existing Halo 2 maps.
  Update the mods in the launcher. You can keep those map downloads.
  The game's own location takes priority. In gaps and on older maps without
  [location data](level_format.md#blamnamed_locations), the line shows the
  map title, shortened to 28 characters if necessary.
- **Objective markers** use a rotating image beside the badge when a
  flag, hill or other objective leaves view. The lower margin leaves
  space for the full arrow and distance above the score. Two flags on
  the same screen edge move apart to keep their labels legible. Older
  UI packages render the fallback triangle at its final font size.
  Carried flags and the Oddball follow the carrier's live simulation
  position, even when the guest's copy of the model stays at the stand.
  The distance label stays above the player's helmet as they move away.
  On a drop or return the marker follows the loose objective again.
- **`WBP_MJOLNIRScoreboard`**: shown while **Tab** (or the gamepad's View
  button) is held. It has the game type and map, the score to win (or the
  team scores in CTF and Team Slayer), and up to 16 players with score, kills,
  assists and deaths. Team games have separate Red and Blue sections. Each team's row
  gives its player count ("RED TEAM / 2 PLAYERS"), its score, and its
  players' total kills, assists and deaths, still counting players who left (#495).
  Older UI packs show kills and assists together under **K / A**.
  An assist adds no Slayer points. The host relays each base `assist` as it
  arrives so the guest can count it once even when the medal queue promotes
  an **Assist** to an assist spree (#252).
  Players without a reported team appear under Awaiting assignment. Each
  section is sorted by score. A gold YOU marker identifies the local player
  in addition to the row highlight.

- **`WBP_MJOLNIRChat`**: match chat, above the kill feed (see
  [Chat](#chat) below).
- **`WBP_MJOLNIRPodium`**: what is written on
  [the podium](multiplayer_postgame.md#the-podium) at the end of a match.

The console opens on `~` only. `MJOLNIRConsoleEnabler` takes Tab out of
`InputSettings.ConsoleKeys`, as Halo CE on PC had it.

While the console is open the keyboard is its own: chat, menus, Forge, FlyCam
and the other mods ask MJOLNIRCore's `Controls.console()` when a key arrives
and leave it alone. A mod with its own key must ask too, but not inside a
console command: the console is still open while it runs one. The console
closes when the level changes. It does not open over a menu that has focus.

See [HUD frame costs](lua_native_audit.md#hud-frame-costs) for the timings,
the optional native camera and objective readers, and the Lua fallback.

## Match shortcuts

Hold **View** for scores, tap a direction, then release both buttons.
Use Left for all chat, Right for team chat, Up for the Warfare map and
Down for the mixer. When the map is open, Down zooms instead. In split
screen both players can check scores. Player 1 controls the shared tools.

![Hold View and tap the D-pad. The keyboard equivalents are Tab for scores, T or Home for all chat, Y for team chat, M for the Warfare map, N for zoom and /sounds in chat for the mixer.](images/controller-match.svg)

See [Controller support and keyboard shortcuts](controller_support.md)
for setup, text entry and a practice run in a private match.

## Voice chat

[Fireteam voice](fireteam_voice.md) shows active speakers beside the
motion tracker with their name, avatar and channel. Everyone shares the
lobby and waiting screens. In a match, teammates stay connected and
nearby opponents fade out at 25 metres.

To mute someone, hold **Tab** and use **Up/Down** then **V**, or
hold **View** and use **LB/RB** then **Y**. Repeat to unmute.

## Slash commands

`Scripts/commands.lua`. A chat line starting with `/` is a command: it is
never relayed or recorded. Typing `/` lists the commands you may use under
the box; **Tab** completes the highlighted one, then a player's name, and
again for the next match.

| Command | Who | What |
|---|---|---|
| `/help` | everyone | the list, here |
| `/players` | everyone | who is in the match |
| `/mute <player>` | everyone | [Block a linked player's voice](fireteam_voice.md#mute-someone) or mute an unlinked player for this match |
| `/unmute <player>` | everyone | Remove your voice block or match mute |
| `/pve` | everyone | [Personal AI summary](firefight_feed.md). Add `grouped`, `all` or `off` to change the feed. Use `check` to diagnose missing rows or `save` to [review a local snapshot](firefight_match_review.md). |
| `/bench` | everyone | time this map with and without its foliage (about a minute, camera held) and send it to the hub for the MJOLNIR team ([performance.md](performance.md)); needs the launcher signed in; runs on the player's own machine |
| `/sounds` (`/mixer`) | everyone | open the sound mixer over the match: a slider for each of the map's sounds, kept for that map on the player's own PC ([sound_mixer.md](sound_mixer.md)); runs on the player's own machine |
| `/suicide` (`/respawn`) | everyone | kill your player, to respawn when stuck |
| `/kick <player>` | host | MJOLNIRLobby's kick |
| `/ban <player>` | host | kick, and keep them out (`bans.json`) |
| `/unban <name>` | host | |
| `/slay <player>` | host | kill a player |
| `/bots <0-15> [kind] [level]` | host | this match's AI bots: the ones playing stay, more join or the last ones leave; a kind (`spartans`, `elites`, `grunts`, `jackals`, `mixed`) or a level (`normal`, `heroic`, `legendary`) brings new bots of it instead; alone, how many ([bots.md](bots.md)) |
| `/public` | host | list this match in FIND GAMES, so anyone can join it now; not in FORGE |
| `/private` | host | take this match out of FIND GAMES; everyone in it stays, nobody new can join |
| `/tp <player>` | host | teleport to a player (experimental) |
| `/bring <player>` | host | teleport a player to you (experimental) |

- **Local controls** including `/mute` and `/unmute` run on the player's PC.
  The host runs shared game commands. A client sends `MJOLNIR|cmd|<line>` over
  `ServerExecRPC`; the host takes the sender from the RPC's controller and
  answers them alone with a system line. Host commands run only from the
  host's own box: a client's `/kick` is refused whatever it says. A client's
  `/suicide` needs a seat that is really theirs (index not the host's, and
  the controller's `BlamAbsolutePlayerIndex` agreeing): a joiner reads the
  host's index 0 for a few seconds after joining.
- **A player** is named by hub name or in-game name: exact first, then the
  only one it starts, then the only one it is in.
- **Kick, ban, unban** call MJOLNIRLobby's `mjolnir_auto kick|ban|unban`
  through the console. The Lobby takes an exact name before a partial one.
- **Public, private** call MJOLNIRLobby's `mjolnir_auto public on|off`, the
  HOST MENU's MAKE PUBLIC / MAKE PRIVATE. They say nothing themselves: the
  Lobby writes each listing status to `MJOLNIRLobby\chat_notice.txt` while a
  match runs (`<unix time>\t<line>` a line), and the host's chat shows each
  line under 30 s old as a system line. The Lobby increments the shared
  `MJOLNIR.chatNotice` counter after an append. The HUD checks the file on
  entry and when that counter changes. With an older Lobby or no shared
  variables it continues to check the file on every poll.
- **Kill and teleport** are Blam script, sent through MJOLNIRBlamConsole's
  mailbox (`native\request.txt`, ids from 7000000, one line a poll):
  `(unit_kill (player_get <index>))`; a teleport is `objects_attach` then
  `objects_detach` a poll later, so the child is left where its parent
  stands. `/suicide` was verified on a host on 2026-10-17. That
  `player_get <n>` is the player with absolute index `n` is proven only for
  the host's own seat; the two-PC test must check it before `/slay` or a
  teleport is trusted.
- Six suggestions show at a time. Typing more narrows them.

## Chat

Hold **View** and press **D-pad Left** for all chat or **D-pad Right**
for team chat. Move around the on-screen keyboard with the left stick or
D-pad. **A** types, **X** erases, **Y** adds a space, **LS** switches
case, **LB** completes a command or name, **RB** sends and **B** cancels.
See the [controls guide](controller_support.md) for map and mixer shortcuts.

**T** or **Home** opens all chat. **Y** opens team chat. Free-for-all
matches always use all chat. **Tab** completes, **Enter** sends and **Esc**
cancels. The first time, the box shows the chat rules. Chat is recorded
and public matches post their chat. Choose **I Agree** or **Not Now**
with the mouse, **A** or **Enter**. **B** or **Esc** declines.
`Scripts/chat.lua` remembers agreement in `chat_rules.txt` beside the mod.
A new version of the rules asks again. Lines show for
nine seconds, then fade; while the box is open the last ten show on a dark
panel. A line is at most 160 bytes. Each line shows the sender's hub avatar,
round, as the feed and the scoreboard do; MJOLNIRLobby may cache the
picture after the line arrives, so a row asks for it again once a second
for its first 15 seconds.

- **Typing does not move the player.** The Blam simulation takes its keys
  from the game viewport, and a key the text box does not use (W, Space, G)
  bubbles up to it from the focused box. While the box is open the chat sets
  UI-only input (`WidgetBlueprintLibrary:SetInputMode_UIOnlyEx`, the box
  focused, held keys flushed), which makes the viewport ignore input as the
  Unreal console does while it is open; closing sets game-only input again.
  Two things that do not stop it (tried 2026-10-17 on a real keyboard):
  `BlamInputProcessorLocalPlayerSubsystem:SetUIActive`, which the pause menu
  sets (the pause menu freezes the player by pausing the game), and emptying
  GameInput's keyboard readings, which the game never asks for.
- **The game's text widget** (`WBP_HUD_Main.ChatWidget`, `IA_OpenChat` on Home)
  draws nothing in games joined by connection string. The fireteam's
  [Party voice call](fireteam_voice.md) operates independently.
- **The wire.** A client sends `MJOLNIR|say|<a|t>|<text>` over
  `ServerExecRPC`. The host names the sender from the controller the RPC came
  in on, never from the text, and sends
  `MJOLNIR|chat|<a|t>|<Red|Blue|->|<index>|<name>|<text>` to every player, or
  only to the sender's team for team chat. The host allows five lines in six
  seconds from one sender, and tells a flooder to slow down.
- **The record.** The host keeps every line it relays, with the sender's
  in-game name, the hub account MJOLNIRLobby resolved for it, team and
  channel. It writes `chat_<match id>.json` beside the mod every few seconds,
  and at the end of the match names it in `match_outbox.txt`. MJOLNIRLobby
  sends it to `POST /matches/chat`. Private matches are recorded too, because
  a player report cites the match id whether the game was listed or not.
  A public match's chat shows on its match page on the hub
  (`GET /matches/{id}`), as the chat rules tell players. Otherwise only
  moderators read it, beside each report on `/moderation`
  (`GET /moderation/match-chat/{host_match_id}`).

## The kill feed

The optional [personal AI feed](firefight_feed.md) uses these rows for unseated
encounter AI. Player kills, named bots and match scores keep their usual paths.
See [Firefight HUD events](firefight_hud.md) for the stock CU5 display rules.

Every line is a row: a coloured bar at its left edge, then the killer, the
weapon, what made the kill special, and the victim. Event lines have a glyph,
a name, and what happened.

```text
| Noble Six  [assault rifle]  Kat
| (o) devnull  [sniper rifle] (+)  Jorge       <- gold rim: names you; (o) avatar
| (>>) devnull  Double Kill
| (+) Emile  joined the game
```

- **Weapons** are the game's own silhouettes, the ones its weapon cradle
  shows (`/Game/UI/Hud/WeaponCradle/Textures/T_UI_*_WeaponIcon`, grenades in
  `GrenadeCradle`). They are channel-packed masks, so they are drawn through
  the game's own icon material: a dynamic instance of
  `MI_HUDCradleIcon_FragGrenade` with the mask as `InputTexture`, `Empty` 0
  and `Equipped` 1, which gives the HUD's cyan. They are mirrored (render
  scale -1) to face the victim. `Scripts/hudicons.lua` maps every
  `Blam.DamageReporting.Type.*` to one; a type with no silhouette shows one
  of our glyphs (melee, fall, splatter ...) or, failing that, its name.
- **Glyphs** are MJOLNIR's own: white silhouettes drawn by
  `tools/ue/draw_hud_icons.py` into `unreal/MJOLNIRMaterials/Art/HudIcons`,
  imported by `build_mjolnir_ui.py` as `/Game/MJOLNIR/UI/Icons/T_MJHud_*` and
  cooked into chunk 984 with the widget (a hidden `IconPalette` references
  them). Lua tints them per line: Headshot, Melee, Assassination, Splatter,
  Stuck, Explosion, Fall, Guardians, Telefrag, Skull, Joined, Left, Kicked,
  Flag, Medal, Spree, FirstBlood.
- **Modifiers** (`DamageReportingInfo.Modifier`): a headshot or a stuck
  grenade adds a glyph after the weapon; an assassination replaces the
  weapon with the knife; a splatter adds the splat after the vehicle.
- **Avatars:** a player with a hub account has their avatar beside their
  name, round with a faint rim (`FeedLeadAvatar<i>`, `FeedTailAvatar<i>`):
  the same picture the scoreboard shows, which MJOLNIRLobby caches
  ([player_identity.md](player_identity.md)). Without an account, or before
  the picture is cached, the slot closes up.
- **Colours:** in team games names take their team's colour; in free for all
  the local player is gold and everyone else near white. A line that names
  the local player has a gold rim and flashes warmer as it arrives. A team
  kill says BETRAYAL.
- **Medals** use the 100-entry multiplayer catalogue documented
  in [re/medals.md](re/medals.md). MJOLNIRLobby's DLL decides which
  incidents are medals, what each is called, which one hides another (a
  sniper headshot hides the plain headshot the game sends with it) and the
  order one kill's medals come in (`native/lobby/medals_core.h`);
  `Scripts/medals.lua` hands it each incident and takes the settled awards
  once a drain, after the kill lines that earned them. Multi-kills, sprees,
  weapon sprees, objective medals and `first_blood` are feed lines for
  everyone. For a rapid multikill the feed shows the highest
  tier per player. A higher tier in the first 350 ms upgrades both text
  and image in place, including when two network messages carry
  the awards for one shot. A separate spree stays visible, and every
  tier still reaches the report on both PCs. Headshots, melee kills,
  revenge and the other "how" medals come
  up only in the earner's own [medal row](#your-medals), so the feed is not
  one line per kill again. The
  host relays each settled medal after its drain's kill lines (see
  [On fireteam clients](#on-fireteam-clients)), and MJOLNIRLevelLoader's
  sound relay carries the ones that have a sound. Without the DLL's medal
  exports (an older MJOLNIRLobby) player medals are unavailable and the log says why.
- **Medal art** in the feed comes from CU5's installed textures. The text
  retains its
  category colour. The [lookup and fallback rules](firefight_hud.md#medals-on-mjolnir-overlays)
  cover 98 existing awards and 12 more incident names. A missing image
  falls back to the previous glyph, then to text alone.
- **Text** uses the game's own fonts, set from Lua over the cooked Roboto:
  Normative Pro for names, Oxanium (the menus' face) for numbers and
  captions.

See the [two-player medal and feed check](firefight_hud.md#two-player-medal-and-feed-check) for the expected placements on the host and guest screens, including simultaneous AI kills.

### Your medals

Your own medals come up in the game's medal row, with its art, names and
chime, as in Firefight. The row sits above the kill feed, and each name
types out above it. `Scripts/native_medals.lua` runs it.

- **The game awards them.** In a Megalo match
  `BlamIncidentSubsystem.bMedalIncidentsEnabled` is off, so the game raises
  no medal. The HUD hears each incident just before its medal and answers
  for that one: yes for your own kill of a player or a named lobby bot, no
  for any other AI and for everyone else's. The game sets the switch again
  every frame. The game's Rocket, Fuel Rod and Beam Rifle Sprees stay out
  against players, because our records do not count them.
- **The game's own rules decide what stands together.** A Double Kill that
  grows into a Triple Kill leaves both medals in the row, though the feed
  keeps one line. An Assist stands beside the Assist Spree it completes.
- **The HUD hands over the rest** through the game's `HandleMedal`: an award
  with no victim (a flag capture), one that only the host heard, a
  [personal AI award](firefight_feed.md) and a preview. Each award comes up
  once, whichever way arrives first.
- **The row is open only while it has a medal or a name in it.** Firefight's
  loadout prompt beside it stays shut. A line the game itself sends there
  meanwhile, such as "NAME Left", comes up among the names. The row hides
  with the HUD, and with the game's own setting for it.
- **The chat moves up** while medals and names are on screen, then returns.
- **The names are the game's.** Its "First Strike" is our First Blood. The
  feed, the scoreboard and the hub keep our names.
- **The callout in the middle** remains where that row cannot serve:
  - split screen, because the row serves one player;
  - `inf_last_man` and `infection_survive`, which CU5 has no picture for;
  - about the first six seconds of a match you host, until the HUD knows
    which player is yours;
  - a game build without the row, or a medal the row does not take.
    `UE4SS.log` names a medal it refused.

`UE4SS.log` says `medals: the game's own, in its row` the first time after a
start that the row is in use. At the end of each match it counts them:
`medals: 12 awarded by the game, 1 handed to its row`.

### Killed by

When someone kills you, Firefight's own panel opens at the lower left: who it
was, with what weapon, and how much of your body and shield they took. A second
part, "MOST DAMAGE", names whoever hurt you most when that was somebody else.
`Scripts/native_deaths.lua` runs it.

- **The host's game makes the report.** The simulation always knows who hurt
  you in the last five seconds, but it tells your HUD only in the campaign and
  Firefight. From MJOLNIRLobby 0.55.0 the host's simulation tells it in our
  matches too, for a kill from behind as well
  ([how the game does it](engine_death_report.md)). With an older version on
  the host nobody gets the panel; with an older HUD on your PC, you do not.
- **The names are the feed's.** The game takes a Spartan bot for a Marine,
  because it has a Marine's mind. The HUD writes the bot's name instead.
- **On a joined PC a bot's name comes a moment later.** The report does not
  say which bot it was, so the panel opens with the bot's kind ("Spartan",
  "Elite", "Grunt" or "Jackal") and gets the name with the kill's line in the
  feed, about a fifth of a second after. The kind stays when the feed names no
  killer, and a second bot under "MOST DAMAGE" always keeps it there.
- **It closes when you are back in the game,** after two seconds at the
  earliest and eight at the latest. Firefight always leaves it up for eight,
  but over a live HUD it would lie on the grenade counter.
- **The feed makes room.** Where the panel reaches up to it, as one with two
  parts does, it moves up while the panel is open and comes back down
  afterwards.
- **No attacker, no panel:** a fall, the edge of the map, `/slay`. Your own
  grenade names you.
- It hides with the HUD. In split screen each player has their own, and their
  own feed makes room for it.

`UE4SS.log` says `deaths: the game's own panel` when the HUD is ready for it,
and the host's `fireteam.log` says `deaths: a player's death is reported to
their HUD`.

### Animation

The widget has a pool of seven rows at one anchor. `Scripts/feed.lua` gives
each line a row and stacks them with render translations, newest at the
bottom: a line slides in from the left as it fades in (0.28 s), older lines
rise to make room (0.24 s), and each fades out after six seconds. Past six
on screen, the oldest leaves at once. `Scripts/anim.lua` eases the score bars
to a new score (the fill is a SizeBox width), pops a number that changes,
and brings a callout in with a small overshoot.

Every pose is a function of the time alone. The animation runs on a hook of
`BP_MeteoritePlayerController_C:ReceiveTick`, the game's per-frame player
controller tick (as MJOLNIRFlyCam does), and on the 100 ms poll as well. A
host's tick runs once per controller each frame; the hook ignores calls
within 4 ms of the last. The hook is never removed, and is registered again
after a level change collects the hooked function.

### Preview

`mjolnir_feed_demo` (console, in a match) plays a scripted sequence through
the HUD's own drawing with made-up names: kills with several weapons, a
headshot, a melee, a splatter, a stuck grenade, joins, a kick, medals in
the game's row, the score bars moving, and a respawn countdown. Nothing it
shows is counted, and the real scores come back after 14 seconds
(`Scripts/demo.lua`).

`mjolnir_podium` shows the [podium](multiplayer_postgame.md#the-podium) that
ends a match, with the players and scores of the moment, and goes back to the
match. Nobody else sees it.

For one award, run **`mjolnir_medal_demo`** in the game console during
a MJOLNIR match. The default is Overkill. Add an incident name such as
`sniper_headshot_kill`, `hero` or `survival_100_in_a_row` to preview
that award with its usual visibility. The [Firefight browser](/docs/firefight#incidents?q=multikill_x2)
provides commands for each Firefight medal. This preview uses only the
display code. It never creates an incident, tally or relay message.

## Where the data comes from

The simulation's incidents reach the game state's
`BPC_MeteoriteIncidentHandlerComponent.OnIncident_Event` as a `BlamIncident`:

| Field | Use |
|---|---|
| `Name` | the incident (see below) |
| `CausePlayerAbsoluteIndex`, `EffectPlayerAbsoluteIndex` | killer and victim; -1 for none |
| `CauseObjectActor`, `EffectObjectActor` | the bipeds |
| `DamageReportingInfo.Modifier` | `EBlamDamageReportingModifier`: Headshot, SilentMelee, CollisionDamage, AttachedDamage, FancyAssassination, ArmorAmplified, ArmorMitigated |
| `DamageReportingInfo.Type` | a gameplay tag naming the weapon: `Blam.DamageReporting.Type.AssaultRifle`, `.FragGrenade`, … (`.Invalid` without damage) |
| `CustomValue` | per incident; `flag_scored` carries the captured flag's team |

A player index becomes a name through the game state's `PlayerArray`. Each
`BlamPlayerState` has a `BlamPlayerStateComponent.BlamAbsolutePlayerIndex`
and `GetPlayerName()`. Use `GameplayStatics.GetPlayerController(…, 0)` for
the local controller: `FindAllOf("PlayerController")` lists the frontend's
leftover controllers first.

## What arrives (Blood Gulch Slayer, 2026-10-01)

Measured with a split-screen second player (`CreatePlayer` at the main menu),
killed by the first.

A kill by player 0 of player 1, one tick, in this order:

```text
first_blood  technician_comm  headshot_kill  headshot_comm
Kill  auto_kill  auto_comm  death
lost_lead (1)  gained_lead (0)
```

Notes on that sequence:

- `Kill` is capitalised, unlike every other incident name.
- Every incident in it carries both players, the modifier and the damage
  type. A named medal can come up in your row. A commendation such as
  `headshot_comm` is a separate incident and adds no second medal.
- A grenade that killed both players raised `suicide` + `death` for the
  thrower and `Kill` + `grenade_kill` + `grenades_comm` + `death` for the
  other player.

After a death: `respawn_tick` three times, a second apart, then
`respawn_final_tick` and `player_spawn`. The cause is the respawning
player. The HUD counts the ticks down from 3.

Not seen yet:

- `player_joined`, `player_quit` and `player_booted_player`. They are for
  networked players; the host quitting raised nothing. The HUD has feed lines
  ready for them.
- The `*_comm` incidents carry a `CustomString` not read yet.

## On fireteam clients

The host's incident handler gets every player's incidents; a fireteam
client's gets few of them (two-PC notes disagree on which: one run saw only
the joiner's own spawn, another its respawn ticks). So the host relays what
the feed and the tallies need (`Scripts/relay.lua`): after each drain, one
`ClientMessage` of type `MJOLNIR` to every remote player's controller,

```text
MJOLNIR|feed|kill,2,0,0,1,SniperRifle;death,2,0,0,0,SniperRifle
             name,cause,effect,value,modifier,damage type
```

carrying kills, deaths, scores, spawns, roster changes and settled medals.
CU5 announces its own multikills and sprees. The HUD still sends earned
medals to other players. The host resolves the bot seats for a whole batch
before processing a death, so a medal following its kill can still identify
the bot. A kill against an unseated AI stays ineligible for player
medal credit. The optional [personal AI awards](firefight_feed.md#see-medals-with-the-text)
use the same display without sending another message.
An AI respawn clears the guest's DEAD marker through the same spawn event.
The host also sends the end of the round, including when a bot reaches the
score limit and the simulation never signals an end. A message carries 16 at most;
a longer drain sends more than one. A client feeds them
through the same handlers. It drops a copy from another source with the
same name, cause and effect within 2.5 s. Sources include the local
handler, the feed and the level loader's separate sound relay. Two
from the same source are never merged, so a quick respawn
killed twice by the same player counts twice. Only the feed says which bot
a medal was earned over. For a medal that counts without a victim, such as
an EMP Assist, the copies that name nobody are the same award. A Wheelman or
an Assist Spree hides its Assist only within half a second. So the host's
copy goes by the time of the client's own, and the host's Assist waits 0.3 s
for the medal that hides it. The host never takes a
relay. It only sends them: a `ClientMessage` it calls on a client's
controller runs on that client, so the host's own hook never sees it
(checked on a live host, 2026-12-02).

Three seconds into a match the host gets the current world's player
controllers with `GetAllActorsOfClass`. It falls back to `FindAllOf` if that
query is unavailable or misses the host. `NotifyOnNewObject` adds new
controllers as they appear. The round clock's share uses the same list.
The first send of a match logs
`relay: the feed to N player(s)`.

A client running an older HUD ignores `MJOLNIR|feed|` messages; a client
whose host runs an older HUD still gets the loader's medals.

### Joining a match under way

Each machine adds up its own tallies, so a player who dropped out and came
back used to start from zero on their own board and in their own results,
while everyone else kept the right numbers (playtest, 2026-12-23). A client
now asks its host for the match so far when its match starts
(`Scripts/standings.lua`):

```text
client -> host   MJOLNIR|standings?|<seat or ->
host -> client   MJOLNIR|standings|begin|...  then p and h per seat, optional t per team, then end
```

The answer holds every seat's kills, assists, deaths, captures, objective
score and medals, the team scores, the time played and the score history for
the post-game charts. It goes to the asking player alone. The client applies
it in order with the relayed incidents: what the host sent before it is in it,
what comes after adds to it. A client asks at most 12 times, 3 s apart, so an
older host costs it a few unanswered messages. The hub's match history always
came from the host and was never affected.

The ask names the seat the client's own simulation has its player in.
`BlamAbsolutePlayerIndex` can be wrong after a drop: two players came back
into each other's seats, one player state kept naming the old seat, and both
showed as "Player 5" and "Player 9" to the end. The host believes the client's
seat when its own simulation has a remote player there who has not left and no
other player is known to be in it. It then uses that seat for the name, the
match log and leave notices, and tells the clients where the two differ:

```text
MJOLNIR|seats|<PlayerId>=<seat>;...
```

It goes to everyone when it changes, and with every answer to an ask: a
client whose map is still loading misses the first.

A player who takes another player's seat starts at zero. If someone leaves
with eight kills, the new player gets none of those kills or medals. Their
post-game charts show only what they earned. The team keeps its points.
A player who returns to their own seat keeps their earlier results.

The simulation can raise `player_rejoined` for a different person using the
same player record. The Lobby DLL follows the player identifier in the game
options. The roster gives the HUD a local counter that changes when the
owner does, keeping the identifier out of the standings messages. The HUD
also checks the player state on each roster refresh, including when the
quit notice was missed.

While the old player state is still visible, the HUD counts new points
separately. A confirmed return adds them to that player's earlier results.
If an old standings reply disagrees with the current roster, the client
asks again. The final board freezes with the round, so a later lobby join
cannot rename a player in the results.

## Why a player left

The game's `player_quit` says only that a player went. The feed's line says
why when the HUD can tell:

```text
| (-) Emile  left the game             SAVE AND EXIT, or MJOLNIRLobby leaving for them
| (-) Emile  lost connection           the game closed or crashed, or the network went
| (x) Emile  was kicked                the host kicked them
| (x) Emile  was banned
| (x) Emile  was removed by the host   any other send-back, such as a missing map
```

`Scripts/leave.lua` decides, from what the host hears over the same
controller RPCs MJOLNIRLobby's messages use:

- **Hello.** A client whose HUD sends notices tells the host so
  (`ServerExecRPC "MJOLNIR|leaves"`) with each match-id ask and once more
  when its seat is settled. The host keeps it under the player's name, so a
  join that never reached the game does not speak for the next player in
  that seat.
- **Notice.** When that client leaves on purpose, it says so first:
  `MJOLNIR|leaving` from a hook on `BlamCampaignFlowGameSubsystem`'s
  `EndCampaign` (SAVE AND EXIT) and `LeaveGame` (MJOLNIRLobby's own
  leaves). If the host had just sent it back (`MJOLNIR|kick|<why>|<code>`,
  within 30 s), the notice names that: `MJOLNIR|leaving|kicked`, `banned` or
  `removed`. The host cannot tell from its side, as its own hook never sees
  the kick it sends (see [On fireteam clients](#on-fireteam-clients)).
- **The host's call,** when the game says the player quit: a notice from the
  last 30 s gives its reason. No notice from a player who said hello means
  the connection was lost. No hello (an older HUD) gives the plain "left the
  game", as before. Bots get the plain line at once.
- **The host's word** goes to every client:
  `ClientMessage "MJOLNIR|left|<seat>|<why>"`.

A notice crosses on Unreal's connection and the quit in the Blam simulation,
so either can come first. The host holds a quit's line up to 3 s for a
notice, so "lost connection" shows 3 s after the game's quit. A client holds
its line up to 6 s for the host's word and shows the plain line without it.
The line's name and colour are taken when the quit arrives.

The host and the leaving player both need MJOLNIRHud 0.27.0 for a reason;
any other mix gives the plain line. The other clients need it to show the
host's reason, and show the plain line otherwise.

The log says what happened:

| Who | Line |
| --- | --- |
| host | `leave: seat 1's HUD says when it leaves` (its first hello) |
| host | `leave: seat 1 says it is leaving (kicked)` |
| host | `leave: seat 1 lost`, or `left (its HUD does not say why)` |
| leaver | `leave: told the host this player is leaving (EndCampaign, MJOLNIR\|leaving)` |
| client | `leave: seat 1 lost, the host says`, or `left (no word from the host)` |

Tested on 2026-12-02, with PC 1 hosting public Blood Gulch Slayer and PC 3
joining:

- **SAVE AND EXIT**, six times: each notice reached the host 60-140 ms
  before the quit, and the feed said "left the game".
- **Closing the game** and **killing its process**: the game's quit came
  about 15 s later, when the host gave up on the connection, and the feed
  said "lost connection".
- **A kick** (`mjolnir_auto kick`): "was kicked".
- **A client's view:** the host sent PC 3 test quits with and without its
  word. PC 3 showed the reason at once, took a word sent 2 s late, and
  showed the plain line after 6 s without one. Seeing a real third player
  leave from a client needs a third account.

## Scores

Scores live only in the simulation, so the HUD keeps its own tallies from
the incidents, by the rules of the variants MJOLNIR writes
(`crates/blam-megalo`):

- **Slayer** awards a point for killing another player. Human players lose
  a point for a suicide. Bots have no suicide penalty.
- **CTF:** a point to the team per `flag_scored`. The captured flag's team
  arrives as the incident's value, so the point goes to the other team.
- **Team Slayer presentation:** shows kills in the score column and totals
  the observed kill incidents by the killer's reported team. Points stay
  with the team that earned them when a player switches or leaves. The
  Team Slayer variant still needs to be installed to offer this mode.

The team reader accepts only Red and Blue from the simulation's
`BlamGameTeam`. It retries a spawn's biped each second because team
assignment can arrive after the spawn incident, and reads a stored biped
only while that player still controls it (actors are pooled, and a dead
player's old one can carry an enemy). Kill/death actors also refresh known
teams. No player index or roster order implies a team.

A fireteam client could not trust that component before MJOLNIRLobby 0.23.2.
It showed the team in the client's own player record (`P+0xad`), which past
the second player was the slot number: a red player in seat 2 read Green on
both joining copies (test copies, 2026-11-07), so client boards put such
players under AWAITING ASSIGNMENT, or a seat-1 player the balancer put on red
under Blue (#347, #349). Since 0.23.2 the lobby DLL writes the host's team
into each player record on a client every tick, so the component agrees with
the host; the game's own motion tracker compares these components too
([game_modes.md](game_modes.md) 2.1, #350).
The pawn's `BlamGameTeam` has no `GetGameTeamString` at all. So in a
team game the host, whose reads are right, sends each human seat's team
once a second when it changes, and to each player as they arrive
(`Relay.TEAMS`):

```text
MJOLNIR|teams|0R;1B;2R
```

A client takes the host's team for every seat it names over its own reads,
until its match ends. Bot sides already come with the bot roster
(`MJOLNIR|bots|`), and a client drops the roster it heard when its match
ends: kept, the last match's bots came back in the next match's seats with
no side.

The HUD still tallies incidents observed during this session; it cannot
recover earlier scores for a late join. This presentation does not add a
replicated authoritative score reader.

## Carrying an objective in first person

In Oddball and Team Oddball, the game's skull animations put the skull
in the right hand below the reticle and leave the left hand free.
Switching weapons or dying releases the grip. The simulation still
handles the pickup, possession and scoring.

Team Oddball, CTF and Assault use detailed red or blue gloves in the
carrier's first-person view. The colour follows the player even when
carrying the opposing flag. Free-for-all Oddball keeps the equipped
gloves and moves their armour plates with the hands. Soft lighting
keeps the gloves and skull visible in shade. Other players still see
the same armour, weapons and objectives as before.

See [Oddball on CU5](cu5_multiplayer_ui.md#oddball-on-cu5) for the socket,
animation lifetime, incident conversion and two-client test procedure.

In CTF and Assault the same first-person actor carries the flag. Both
gloves close around the full-size pole. The banner rises to the left,
clear of the radar, and settles after a strafe. The weapon icon beside
ammo shows a flag. Dropping the flag or scoring releases both hands and
returns the icon to the equipped weapon. The carrier's view is independent of the
world mesh that other players see. See [the flag pose](cu5_multiplayer_ui.md#first-person-flag).

## Building and checking

Install the rebuilt UI chunk and the updated Lobby/Hud Lua scripts together;
the scoreboard now has 19 visual rows (16 players and three possible team
headings). `Scripts/scoreboard.lua` must accompany the HUD's `main.lua`.
Include `markers.lua`, `flagmark.lua`, `oddball_grip.lua` and `flag_pose.lua`
together with the loader's `teams.lua`.
Rebuild and install `mjolnir_map_registry.dll` from
`native/map_registry/build.ps1` on each CU5 client for the incident fix.
See [custom_ui.md](custom_ui.md) for the build and cook commands.

The HUD's glyphs are PNGs in `unreal/MJOLNIRMaterials/Art/HudIcons`; change
one in `tools/ue/draw_hud_icons.py` (`--sheet preview.png` draws them all
over grey and sky blue), re-run it, then build and cook the UI. All the
Lua files in `mods/MJOLNIRHud/Scripts` belong together: without most of them
`main.lua` does not load. The HUD also adds the console commands `mjolnir_hitches` (the
hitch log) and `mjolnir_bench` ([performance.md](performance.md)).

`tools/tests/test_multiplayer_ui.lua` exercises grouping, a full and uneven
roster, sorting, CTF captures, Team Slayer kills, delayed assignment,
switching teams, leaving, the live score strip (including tied/leaving
leaders), holding/releasing the board, and the kill feed: which silhouette
or glyph each kill shows, the rim, medals after their kill, the game's own
medal row (`fake_game_medals.lua` stands in for it) and the callout,
the stacking, the oldest line leaving, the bars, the feed's model on its
own, and the relay to fireteam clients (the wire format, taking an incident
once, a client's feed and tallies from the host's message alone). Run from the root
with Lua 5.4 or Python with lupa:

```powershell
python -c "from lupa import LuaRuntime; LuaRuntime().execute(open('tools/tests/test_multiplayer_ui.lua').read())"
lua tools/tests/test_flag_marker.lua
lua tools/tests/test_oddball_grip.lua
```

## Two local players

[Split screen](split_screen.md) has one match tally. Each controller owns
a separate feed widget anchored to its half of the viewport. Each player
gets their own scores, feed highlights, medal callouts in the middle of
their own view, objective directions and respawn timer. Tab and the controller View button open a shared scoreboard.
Either player can check it. Player 1 owns the chat, map and mixer shortcuts.

`Scripts/split_hud.lua` matches the second local controller to the simulation
roster when CU5 leaves its player index at -1. It also checks the native HUD
transform in side-by-side play so the reticle stays centered in each view.
In [local Firefight](split_screen.md#play-local-firefight), HUD 0.34.1 applies
the same correction to both views while keeping the game's own score, wave
counter and shared lives. Top-and-bottom play uses the original transform.
`tools/tests/test_multiplayer_ui.lua` covers both layouts, including a guest
whose simulation seat differs from their controller ID.
`tools/tests/test_splitscreen.lua` also checks Firefight and HUD replacement.

## Not done yet

- The scoreboard's own fonts (only the feed, callouts, score bars and chat
  use the game's).
- The game's medal row in split screen. It serves one player, so both keep
  the callout in the middle of their own view ([Your medals](#your-medals)).
- Objective medals for killing a carrier (`flagcarrier_kill` and the like)
  need MJOLNIR's variants to raise them (re/medals.md, "Gaps").

## The end of a match

The first `round_over` ends the match (MJOLNIR's variants have 31 rounds).
[The podium](multiplayer_postgame.md#the-podium) shows the best three, the
results go to `last_match.txt`, and the host takes the fireteam back to the
lobby. Where there is no podium, the scoreboard comes up as the final
standings. When a player wins, their Discord picture stands left of their name
in the title, if they have one. A team, a bot and a draw have none.
