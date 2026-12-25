# Host game settings

Plan for a host-only GAME SETTINGS screen in the multiplayer lobby: what
classic Halo CE let a host change, what our runtime can change, and how a
choice gets from the lobby to every machine's simulation. Researched
2026-10-04; nothing here was built then. **Update 2026-10-21:** GAME
SETTINGS shipped in mods-v0.16.0 (PR #146), the hub listing carries it
since PR #147 (migration 0015), and per-team vehicle sets since mods-v0.19.0
(be16ef4a). What each setting does today is in the table under "What our
runtime can change". **Update 2026-10-25:** BOTS (PLAYERS page, 0-15), BOT
TYPE (SPARTANS, ELITES, GRUNTS, JACKALS, MIXED) and BOT DIFFICULTY (NORMAL,
HEROIC, LEGENDARY) are not variant fields: they ride the settings line as
`bots=N;bot_type=K;bot_level=L` for the host's MJOLNIRHud, and
the loader's `VariantSettings.forMode` drops them as it drops the vehicle keys
([bots.md](bots.md)).

Sources, marked on each fact:
- **V**: read from CE's own tags. Custom Edition `ui.map` (814 widgets, 168
  string lists) and `bloodgulch.map` (globals weapon list).
- **D**: behaviour read in the Halo CEA (Xbox 360) and Xbox Halo 1 decomps,
  under the facts-only rule (see the h1 decomp note: never copied, never
  built; every fact restated in our words).
- **OS**: OpenSauce's game variant header.
- **Ours**: our code (`crates/blam-megalo`, `mods/`), with file references.

## What classic CE offered

### Menus (V)

MULTIPLAYER → CREATE GAME → map → game type (a STANDARD / CLASSIC / CUSTOM
bank above a list, with a side panel showing the description and current
rules) → server settings (name, password, connection type, MAX PLAYERS 2-16)
→ START GAME.

EDIT GAMETYPES → a variant → CHANGE NAME (24 characters), GAME OPTIONS (pick
the mode, then its own page), PLAYER OPTIONS, ITEM OPTIONS, VEHICLE OPTIONS,
INDICATOR OPTIONS, TEAMPLAY OPTIONS, OK. Every page is the same shape: a
column of label + spinner rows, OK, and a help box that describes the
highlighted value.

### Universal settings (V labels and values; D effects)

| Page | Setting | Values | Classic Slayer |
|---|---|---|---|
| Player | Number of lives | infinite, 1, 3, 5 | infinite |
| Player | Maximum health | 50, 100, 150, 200, 300, 400 % | 100 % |
| Player | Shields | yes, no (no also removes overshields) | yes |
| Player | Respawn time | instant, 5, 10, 15 s | instant |
| Player | Respawn time growth | none, 5, 10, 15 s per death; enemy kills refund a step | none |
| Player | Odd man out | the last player killed waits for the next death | no |
| Player | Invisible players | permanent camo; camo pickups removed | no |
| Player | Suicide penalty | none, 5, 10, 15 s added on a death that is not an enemy kill | 10 s |
| Item | Infinite grenades | spawn with the maximum; grenade pickups removed | no |
| Item | Weapon set | 13 sets, below | Classic |
| Item | Starting equipment | custom (the map's per-mode profile) or generic | custom |
| Vehicle | Vehicle respawn time | never, 30 s, 1, 1.5, 2, 3, 5 min | never |
| Vehicle | Vehicle set, per team | default, none, warthogs, ghosts, scorpions, rocket warthogs, banshees, turrets, custom (0-4 of each) | warthogs |
| Indicator | Objectives indicator | motion tracker, nav points, none | motion tracker |
| Indicator | Other players on radar | all, friends, none | all |
| Indicator | Friend indicators on screen | yes, no | yes |
| Teamplay | Friendly fire | off, on, shields only, explosives only | on |
| Teamplay | Friendly fire penalty | none, 5, 10, 15 s | none |
| Teamplay | Auto team balance | yes, no | no |
| Mode page | Time limit | none, 10, 15, 20, 25, 30, 45 min | none |
| Mode page | Team play | yes, no (CTF always teams) | no |

Vehicle counts only cap how many of the map's own placements spawn.

### Mode settings (V labels; D effects)

| Mode | Setting | Values |
|---|---|---|
| Slayer | Kills to win | 5, 10, 15, 25, 50 |
| Slayer | Death bonus / kill penalty | run faster after each death / slower after each kill |
| Slayer | Kill in order | you score only on your assigned target |
| CTF | Captures to win | 1, 3, 5, 10, 15 |
| CTF | Assault | carry your own flag into the enemy base |
| CTF | Single flag | off, or teams swap attack and defence every 1, 2, 3, 5, 10 min |
| CTF | Flag must reset | touching your flag does not return it |
| CTF | Flag at home to score | |
| King | Score to win | 1, 2, 5, 10, 15 min |
| King | Moving hill | moves every minute |
| Oddball | To win | 1, 2, 5, 10, 15 min (kills for juggernaut) |
| Oddball | Ball type | normal, reverse tag, juggernaut |
| Oddball | Ball count, random start | 1-16 balls |
| Oddball | Speed / trait with ball, trait without | slow, normal, fast; none, invisible, extra damage, damage resistant |
| Race | Laps, race type, team scoring | normal, any order, rally |

### Weapon sets (V names; D behaviour)

A set swaps every placed weapon (and starting weapon) for another; the flag
and ball never change, and weapons outside CE's stock list pass through.

| Set | Result |
|---|---|
| Normal | as placed |
| Pistols | pistols, with plasma pistols for the Covenant side |
| Rifles | assault rifles and plasma rifles |
| Plasma | plasma pistols and rifles, plasma grenades |
| Sniper | sniper rifles (pistols stay) |
| No sniping | sniper rifles become shotguns, pistols assault rifles |
| Rockets | rocket launchers only |
| Shotguns | shotguns only |
| Short range | close-range weapons |
| Human / Covenant | one side's arsenal, with that side's grenades |
| Classic | no flamethrower or fuel rod |
| Heavy | rockets, flamethrowers, fuel rods |

### Presets (V names; D settings)

Classic bank (the Xbox originals): Slayer, Slayer Pro, Elimination, Phantoms,
Endurance, Rockets, Snipers, Oddball, Reverse Tag, Accumulate, Juggernaut,
Stalker, King, King Pro, Crazy King, Race, Rally, CTF, Invasion, Iron CTF,
CTF Pro, Team Race, Team Rally, Team Ball, Team King, Team Slayer. Standard
bank (PC): Slayer, Oddball, Juggernaut, King, Crazy King, Race, CTF, Assault,
Team Slayer, Team Oddball, Team King, Team Race.

## What our runtime can change

Our game types are Megalo variants (`.mglo`), built once in CI
(`.github/workflows/release-mods.yml:109-110`, Slayer and CTF only) by
`mjolnir megalo write`. When this was researched, everything except the
mode, score to win, rounds, CTF flag reset and health packs was a fixed
value in `write_base`. Since fd0e1ca0 (mods-v0.16.0), the base options a
host can change are a `BaseOptions` (`crates/blam-megalo/src/variant.rs:448`)
that `write_base` writes and `mjolnir megalo write` can set; its defaults
keep the bytes of the variant proven in game. The base options sit at the same
bit offsets in every file we write, so a host's choice can be patched into a
copy of the file before it is staged.

Routes: **patch** = overwrite a fixed field before staging; **script** = new
Megalo script or user options; **data** = new tag data in the runtime pack;
**none** = no counterpart.

| CE setting | Route | Status |
|---|---|---|
| Kills / captures to win | patch (the score field) | verified |
| Time limit | patch (misc time limit) + script (`with_time_limit`) | verified 2026-10-04: the engine counts the clock but never ends the round; the trigger does |
| Number of lives | patch (respawn lives) | untested: a GPU driver reset hit the one test (cause unknown) |
| Respawn time | patch | verified: 0 (instant) and 15 s |
| Suicide penalty | patch | verified: 10 s added to a suicide |
| Friendly fire on/off, betrayal penalty | patch (social flags) | untested; currently written 0, so FF may be off today |
| Shields | patch (shield trait 1) | verified: shield vitality 0 of 70 |
| Maximum health | patch (health trait) | untested: trait 4 leaves maximum body vitality at 45; damage scaling unmeasured |
| Invisible players | patch (camo trait 4) | verified: first-person active camo |
| Radar, friend indicators | patch (sensor traits) | radar trait 1 left the motion tracker drawn: the UE HUD does not follow it |
| Infinite grenades, starting grenades | patch (traits) | untested |
| Grenades / powerups on the map | patch (map options) | verified (0 removes, 0x1f places all) |
| Team play (Slayer) | script: Team Slayer | small |
| Respawn growth | patch exists; CE's kill refund needs script | untested |
| Odd man out, death bonus, kill penalty, kill in order | script | |
| CTF assault, single flag, flag must reset, flag at home | script (CTF script options) | |
| Oddball, King and their options | script + data (ball object, hill boundaries) | |
| Weapon sets (snipers only etc.) | data: remap tables in the object type list we ship, selected by the variant's weapon set | needs RE of where the sim applies the remap |
| Vehicle set, per team (CE's default, none, one type, custom 0-4) | data + patch: Megalo labels on the map's vehicles and object filters appended at match start (ce_map_conversion.md, "Vehicle sets") | built 2026-10-08 |
| Vehicle respawn time | respawn is baked at conversion (30-40 s) | |
| Starting equipment | data + patch: the map's kit is baked into the scenario's starting profile and the loader sets the weapon and grenade traits at match start (ce_map_conversion.md, "Starting equipment") | built and verified 2026-11-28: STARTING EQUIPMENT, CUSTOM (the map's, the default) or GENERIC (CE's assault rifle, pistol and grenades on a CE map) |
| Starting weapons | patch: `trait.primary_weapon` and `trait.secondary_weapon` on the settings line, written only for a named weapon or NONE; the loader writes them after the map's kit | built and verified 2026-11-28 (MJOLNIRLobby 0.36.0): PRIMARY WEAPON and SECONDARY WEAPON, MAP DEFAULT (the default), NONE or one of 16 weapons |
| FF shields-only / explosives-only, Race | none without major work | |
| Jump height (not a CE setting) | patch: `trait.jump_height` (`score.jump_height` on the settings line), a percent of the jump's speed ("Jump height", below) | built and measured 2026-12-25 on Blood Gulch, host and one client: HALO 3 (134, the default) or ORIGINAL (100) |
| Sprint (not a CE setting: CE has none) | tag: the globals tag's intrinsic equipment, taken out for the match by MJOLNIRLobby's DLL ("Sprint", below) | built and verified 2026-12-19 on Blood Gulch, host only: SPRINT, ON (the default) or OFF |

## Design

### The screen

One cooked screen, `WBP_MJOLNIRGameSettings`, generic so new settings never
need a re-cook:
- left: five page buttons (GAME, PLAYERS, ITEMS, RED VEHICLES, BLUE
  VEHICLES), RESET (every setting back to its default) and DONE;
- middle: twelve rows of `<   LABEL   value   >`; clicking the row steps it
  forward, `<` and `>` step either way; Lua names each row, fills it and
  hides the rest; a value away from its default is drawn in the accent;
- right: CE's help box for the highlighted row: its label, value and what
  it does.

The host opens **Game Settings** from the center card below **Map** and
**Game Type**. From **Start Game**, use **Right → Right → Down** on the
D-pad or arrow keys, then **A** or **Enter**. You can also click the card.
The card shows everyone which rules differ from their defaults. Older UI
packages keep a button on the left if the card is unavailable. See the
[illustrated setup guide](controller_support.md#set-up-a-custom-game).

### Getting a choice into every simulation (built)

1. The host's choices (`MJOLNIRLobby/Scripts/settings.lua`, saved in
   `MJOLNIRLobby\game_settings.txt`) become one line of variant fields,
   `key=value;...`, with a score to win per game type (`score.slayer`,
   `score.ctf`) so the line stays right when a post-game vote changes the
   game type.
2. The host writes it to `MJOLNIRLevelLoader\variant_settings.txt` as it
   starts a game; fireteam clients get it as the third field of the `lobby`
   message and write the same file. A host from before settings sends no
   third field, which clears it. The `lobby` message goes out on the
   lobby's poll, so the host sends the line once more as the fourth field
   of `starting` (MJOLNIRLobby 0.35.1): a setting changed in the moment
   before the start used to reach the host's variant alone. A host from
   before that sends no fourth field, and the client keeps the line it
   has. A join from FIND GAMES writes the listing's
   `settings` instead, or clears the file when the listing has none (below).
3. On every machine the level loader patches the line into its copy of
   `variants/<mode>.mglo` (`variant_settings.lua`, keeping only that game
   type's score) and stages the result.
4. MJOLNIRHud reads the staged `native\variant.mglo`: the score to win and
   the time limit for its round clock.
5. `tools/tests/test_variant_settings.lua` patches the Rust writer's default
   variants with a settings line and must get, byte for byte, what the
   writer makes with the same settings (`settings_fixtures_are_current`
   keeps the fixtures current); `test_game_settings.lua` patches every
   choice of every option.

A player who joins from FIND GAMES, including into a match under way, gets
the line from the hub: a public host sends it with its listing and every
heartbeat (`settings`, migration 0015), and `/join` returns it, which
games.lua writes for the loader before the join goes out. A listing from a
host without settings returns null, and the joiner runs the variant's own
rules.

A changed variant applies at the next match: test C0 ran straight after C1
from the post-game vote with the new file.

### Jump height

A Spartan here leaves the ground at 2.3 world units a second, as in Reach;
Halo 2's and Halo 3's leaves at 3.08 under the same gravity. JUMP HEIGHT
(PLAYERS page) writes the engine's own jump trait, a percent of that speed:
134 for HALO 3, the default, or 100 for ORIGINAL. Campaign is untouched.

| Setting | Height | Time in the air |
|---|---|---|
| ORIGINAL | 2.05 m | 1.1 s |
| HALO 3 | 3.63 m | 1.5 s |

Measured from the biped's position, three jumps each by the host and by a
client. The client's jump is the same read on either machine.

The trait is an optional field of the variant, so `blam-megalo` writes it at
100 in every variant for the loader to patch. A variant without the field
keeps the original jump, and the loader's log says so.

On the settings line it is `score.jump_height`, though it is no score: loaders
from before the setting drop `score.` keys, and refuse a whole line that has any
other key they do not know. A line without it means the original jump, which
keeps older films right.

A higher jump can reach ledges and roofs a map's author never closed off. ORIGINAL
is there for those maps.

### Sprint

Players asked for a way to play without sprint. SPRINT (PLAYERS page, ON by
default) is the one setting that is not a variant field, because sprint is
not a rule of the game type: it is an equipment tag
(`objects\equipment\sprint\sprint_intrinsic`, an `eqip` whose `sprint`
block has an element) that the globals tag gives every player. Each player
representation there names an *intrinsic primary equipment* and an
*intrinsic secondary equipment* (sprint and the flashlight on the Spartan's;
the other representations name none), and a biped is handed both as it
spawns. The key is bound to the slot, not to sprint (`IntrinsicPrimaryEquipment`,
Left Shift).

What was measured on Blood Gulch, in Unreal units a second over a straight
run, with the sprint key held from 0.3 s in:

| Match | Run | Sprint key held | A carried active camouflage |
|---|---|---|---|
| as shipped | 735 | 985 | works |
| variant trait `ability_usage` = 1 (disabled) | 738 | 740 | does nothing |
| variant trait `ability` = 255 (none) | 735 | 988 | not tried |
| the Spartan's intrinsic primary reference taken out, from the next spawn | 738 | 738 | works |

So the variant has no field that fits. "Ability usage" stops every piece of
usable equipment, powerups included, and "ability: none" does not reach an
intrinsic slot. Taking the reference out does exactly what was asked: the
player spawns with no sprint equipment at all, so there is no speed, no
sprint animation and nothing on the key, and everything else works.

How it travels: SPRINT OFF adds `sprint=0` to the settings line (ON adds
nothing, so a line from before the setting means ON). On every machine the
loader keeps the key out of the variant's fields and, as it stages the
match, calls MJOLNIRLobby's DLL: `mjolnir_sprint_off` for `sprint=0`,
`mjolnir_sprint_on` for anything else, so one match's choice never outlives
it. On the simulation thread the DLL then finds the loaded globals tag and,
in a Megalo game, sets the handle of every intrinsic reference whose
equipment has a sprint block to none (found by that block, not by a path or
a slot), from the first tick the tag is there, which is before anyone
spawns. It puts back only what it took out; a level load builds the tag
afresh in any case. A player already alive keeps the sprint they spawned
with, so the setting is a rule of the match, not a switch during it.

Not yet checked: a joiner on a second PC (each machine clears its own tags
from the same settings line, but which machine's tag decides a joiner's
biped is not measured), a Halo 2 or Halo 3 map, and Theater, which stages
no settings and so plays a sprint-off match back with sprint available.

### Weapon tuning

Not a host setting. The CE runtime pack overrides a few of the game's own
tags (`defs/tuning/weapons.json`, packed by
`tools/level/build_weapon_tuning.py` as `pakchunk990-MJOLNIRTUNE-<name>_P`).
Every map loads the shipped weapon tags, so no map is rebuilt. Campaign and
Firefight load them too while the pack is installed. The builder stops when a
game update has changed a tag it tunes. To tune another weapon, add an entry.

| Weapon | Shipped | Tuned | Full-health kill |
|---|---|---|---|
| Battle rifle | 11 damage a bullet | 6 damage a bullet, Halo 3's | 3 head-shot bursts shipped, 4 tuned |
| Needle rifle | 18 damage, spills from shield to body | 6 damage, no spill | 2 head shots shipped, 7 tuned |

Checked on Steam CU5 with two copies of the game in one match (2026-12-24):
six needles take the shield to zero with health untouched, the seventh kills.
The battle rifle the same way on 2026-12-25: eleven of its bullets leave 6% of
the shield, and the twelfth, the last of the fourth burst, kills. That takes
every bullet on the head; one miss makes it five bursts.

### Films and settings

A film runs the match's inputs again with the tags and variant loaded at
playback. Measured on one film of that match, before films carried their
settings:

| Played back with | Result |
|---|---|
| the pack and the match's settings | the last exchange, 6 minutes in, lands all eight hits and the kill within a tick or two of the match's spacing |
| the match's settings without the pack | the second needle of the first exchange kills, not the seventh, and the film drifts from there |
| the pack alone | both players hold the map's plasma pistol, not the needle rifle the host chose |

So a film needs both. Theater now saves the settings line and the runtime
pack's version with each film and plays it back with those settings
([theater_replays.md](theater_replays.md)). The tuning is not saved: a film
recorded under other tuning than is installed can still drift.

### The round clock

The engine counts the round clock down and raises `30_seconds_remaining`
and `10_seconds_remaining`, but shows nothing. MJOLNIRHud shows `M:SS` under
TO WIN when a time limit is set: counted from the first spawn (the clock
starts about 0.8 s after it), set right by those two incidents, and on a
fireteam client by the host, which sends its count every 30 s.

## Phases

**Update 2026-10-21:** phase 1 shipped in part (mods-v0.16.0, PR #146):
score, time limit, respawn time, suicide penalty, shields, invisible
players, and grenades and powerups on the map. Lives, betrayal penalty,
friendly fire, maximum health, radar and friend indicators are not offered.
From phase 3, vehicle sets per team shipped in mods-v0.19.0 (be16ef4a),
through Megalo labels and object filters rather than a remap. Weapon sets
and phase 2 are not built.

1. **Patch-only settings.** Score, time limit, lives, respawn time, suicide
   and betrayal penalties, friendly fire, shields, maximum health,
   invisibility, radar, friend indicators, grenades and powerups on the map.
   Each is verified in game before it is shown. Presets that fit: Classic
   Slayer, Slayer Pro, Elimination, Phantoms, CTF, Iron CTF (without its
   Scorpion rule), CTF Pro (without generic equipment).
2. **Script.** Team Slayer, respawn growth with refunds, odd man out, CTF
   rules (assault, single flag, flag must reset, flag at home), then Oddball
   and King with their options and presets (Juggernaut, Crazy King ...).
3. **Data.** Weapon sets (Snipers, Rockets ...) and vehicle sets, after the
   remap is understood.

## Open questions

1. When does the sim decode the staged variant relative to creating placed
   objects (the one-match lag)?
2. ~~Does the time limit end a round by itself~~ (no: the engine counts it
   down but never ends the round; the `with_time_limit` trigger does,
   verified in game in fd0e1ca0), and does elimination (lives)?
3. Is friendly fire off in team games today?
4. Do Unreal's radar, waypoints and camo follow the sim's traits?
5. Does a client's variant affect play, or only the host's?
6. How does the sim apply the variant's weapon set through the object type
   list remap?
