# Bots

AI players that fill a multiplayer match (issue #247): the simulation's own
AI, given a seat and a name on MJOLNIR's scoreboard. They run on the host; a
fireteam client sees them through the simulation's own replication.

Proven on Blood Gulch on 2026-10-25, host and one joiner on two PCs: the bots
walk the map, fight the players and each other, die and respawn, and both
machines' feeds and boards name them and count the same kills. In team games
they play for red and blue (PC 1, 2026-10-31): the two sides fight each other,
a bot leaves the players of its own side alone, and its kills score for its
team.

## The pieces

| Where | What |
|---|---|
| `level bake`, `blam.bots` ([level_format.md](level_format.md)) | bot squads, a zone of firing positions, an objective, AI pathfinding for the map's BSP; `<CODE>.bots.json`, where the squads stand |
| `crates/blam-sbsp/src/pathfinding.rs` | the pathfinding tables, from a structure BSP's collision shell |
| MJOLNIRLobby's DLL, `mjolnir_bots_enable` | lets `ai_place` place squads in a Megalo game, and makes elites short enough for low doorways there |
| MJOLNIRLobby's DLL, `mjolnir_bots_teams` | in a team game, gives AI units the multiplayer team of their side |
| MJOLNIRLobby `settings.lua` | BOTS, BOT TYPE and BOT DIFFICULTY on the PLAYERS page of the host's game settings: `bots=N;bot_type=K;bot_level=L` in the settings line |
| `tools/level/build_bot_characters.sh` | the bots' characters: the Spartan, and every kind at each difficulty |
| MJOLNIRHud `Scripts/bots.lua` | places, names, respawns and directs the bots on the host |
| MJOLNIRHud `main.lua`, `relay.lua` | bot seats on the board and in the feed, on the host and its clients |
| MJOLNIRHud `commands.lua` | `/bots <0-15> [kind] [level]`: the host changes this match's bots |

## Why each is needed

**`ai_place` refuses multiplayer games.** Its core returns unless the game
mode is campaign or Firefight; a Megalo match is neither. MJOLNIRLobby's DLL
patches that one test (found by its bytes, so an update that moves it is left
alone). Nothing else gates AI: once placed they think, path and fight
([re/ai_in_multiplayer.md](re/ai_in_multiplayer.md)).

**Converted maps have no navigation.** Their BSP replaces B40's geometry, but
the scenario still carries B40's pathfinding for it. The bake builds the
pathfinding from the map's own collision: every walkable shell surface (normal
within about 49 degrees of up, not breakable) is a sector, every collision
edge touching one is a link, oriented so its walkable side is on the left (CE's
winged edges are already the rings the sim walks), and the shell gets one 2D
reference per surface naming its sector. Blood Gulch: 2947 sectors, 4930
links, one connected area of 2828 sectors.

Two things cut a converted map's ground that the edges alone miss, and the
bake handles both the way B40's own data does
([re/ai_in_multiplayer.md](re/ai_in_multiplayer.md#steps-and-seams-in-bungies-pathfinding)):

- **Steps.** A riser under 0.1 wu (where the AI globals' hoist step begins)
  between two floors becomes a step sector, walkable, linked to both. Short
  bands of a taller riser, or a slab's side face hanging below its floor, do
  not.
- **Cracks.** Maps built of separate slabs meet floor to floor without
  sharing an edge: edge to edge, overlapping a hair, or across a crack. Two
  floor edges that both drop away, face each other within 0.1 wu and lie
  less than a step apart in height join through an *intersection link*, a
  hint on each floor's edge naming a link that joins the two.

Neither is a jump, a hoist, a ladder or a teleporter: ground those reach
stays apart. On Night Lockout (PC 1, 2026-10-30) bots walked back and forth
across its slab seams (two bots, 14 crossings in two minutes) and one crossed
the lower level to kill the idle player.

**AI stand still without orders.** They hold firing positions in their task's
areas until they see someone, and AI far from every player go idle. Each bot
is forced active when placed (`ai_force_active`), the bake gives the objective
the tasks `area_0` .. `area_15` (a map with fewer areas repeats them, one
with more shares them out, so every task the HUD names is there) and makes
`hunt` follow the players (radius 3 wu, every player slot), and the host's
HUD orders each bot every 8-16 s, waking its body first (see "Bots frozen
in place" below): three times in
four after an enemy, otherwise `(ai_set_task <squad> mjolnir_bots
area_<r>)` to a random area. An enemy human is hunted: the `hunt` task and
`(ai_magically_see_object <squad> (player_get n))`, where `n` counts the
players there are (`player_get` returns the nth player in the players
table, not a seat), so the HUD passes the target's rank among the humans in
seat order. In a team game an enemy is anyone on the other side, a bot too:
a bot is no player, so it gets an area walk and `(ai_magically_see <squad>
<enemy squad>)`. A human whose side the HUD has not read yet is no one's
target in a team game.

**Where bots spawn.** On the map's own player starts. The bake stands each
bot squad on one of the starts on the ground the bots walk (`bots_finish`),
so a bot appears where a player would. Squad `k` of every kind takes the
`k`-th start farthest first: the first start, then each time the one
farthest from those already taken. A level lists its starts a base at a
time, so taken in the level's order (as before 2026-10-31) the first eight
bots on Blood Gulch all stood at one base and fought there. A map with more
starts than squads (15 per kind) never uses the rest.

The bake also writes where each squad stands, `<CODE>.bots.json` (Unreal cm,
by squad index; with each area's extent and the areas each `area_<k>` task
covers), which the map's pack carries beside its level file
(`map/bots.json`, installed to `ue4ss/MJOLNIRMaps/<CODE>/`; a test install's
goes to MJOLNIRLevelLoader's `levels/`). With it, the host's HUD picks a bot's
squad each time it places the bot, so the bot comes in where its side is.
A side has no base of its own: a converted map's player spawns are all
neutral, and on Blood Gulch Team Slayer the red host's first spawn landed at
the south base in one match and the north in another. So the HUD does what
the game's respawns do for players, in order:

1. a free squad of the bot's kind (none another bot out holds);
2. never within 2 wu of anyone;
3. with an enemy about, a start no enemy is within 25 wu of, or failing that
   the starts farthest from the enemies (within 10 wu of the farthest);
4. with its side about and the enemies clear, the starts nearest one of its
   side (within 8 wu of the nearest);
5. with no one about, its own squad `k` (the farthest-first order);
   otherwise one of what is left at random.

In Free for All everyone is an enemy, so a bot comes in away from all of
them. The first bots wait up to 5 s for the humans' first spawn. A bot
starts each life with its squad's weapon. The hub's `bots.json` gives
Spartans the assault rifle, Elites the plasma rifle and Grunts and Jackals
the plasma pistol. STARTING EQUIPMENT controls player kits. It leaves the
squad weapons in place so each kind of bot starts with a weapon its AI
can use. Bots can still pick up weapons on the map. (Until 2026-11 a
Spartan's squad carried one of a mixed list, so bots came in with snipers and
rockets.) On Blood Gulch Team Slayer (PC 1, 2026-10-31) the red host spawned
at the north base: the three red bots came in beside him and the five blue
bots at the south base. A map without the file (every map published before
it) keeps squad `k` for bot `k`, as before.

**Why bots stand still.** Seen on Night Lockout and Blood Gulch: a bot sent
to `hunt` a player it cannot reach (on ground the pathfinding does not join)
waits at the nearest point; the HUD picked `area_<r>` from 0-15 while most
maps baked fewer areas, so those orders went nowhere (every map bakes all
sixteen tasks since 2026-10-31); and on narrow ground `hunt`'s 3 wu radius
found no firing position to stand on until the bake narrowed the grid there.
An AI with no target holds its task's positions: the simulation's own
`search` follows a target it lost, it does not roam.

**Bots frozen in place.** Three things kept bots still for minutes on Blood
Gulch (PC 1, 2026-10-31,
[re/ai_in_multiplayer.md](re/ai_in_multiplayer.md#bots-frozen-in-place)):

- **A sleeping body.** A bot's body falls asleep in the physics when it
  stands still, as anyone's does, and sometimes its AI does not wake it
  again: the AI goes on thinking and its squad takes every order, but the
  body neither moves nor turns, not even when shot. A Spartan stood so on
  open ground for five and a half minutes. `ai_force_active` does not wake a
  body; `(object_wake_physics (ai_get_unit <squad>))` does, and the Spartan
  walked off within a second of it. So every order the HUD gives a bot
  starts with that line, and a bot whose body stays asleep waits for its
  next order (8-16 s), not for minutes.
- **The flag rooms.** A bot on the lower floor under a base's deck, by the
  flag, stayed there: ordered anywhere, it walked about the room, a little
  way up an exit ramp and back, and stopped; a jackal stayed over half an
  hour, a grunt over 20 minutes. A converted map's collision is there twice,
  as the map's own shell and as a copy of it placed as instanced geometry,
  at one height to within f32 rounding, and the rounding decides which one
  the simulation meets under a bot: on the flag-room floors the copy nearly
  every time, elsewhere a third to two thirds of the time. On the copy a bot
  is on no sector (the bake gives the copy no pathfinding of its own, and
  giving it the shell's crashed the game): it keeps the last place it stood
  on the shell and walks a path it already has, but cannot plan a new one,
  and wanders until it steps back onto the shell, which in a flag room means
  an exit ramp. Bots stood so beside the bases too; path followers had no
  plan in 29 to 48% of samples. Since 2026-10-31 the bake lowers the copy
  0.001 wu under the shell: in two 10-minute matches the followers had no
  plan in 0.35% and 0.38% of samples, and no bot stayed in a flag room
  longer than 53 s. A map published before then keeps the trap until it is
  rebaked.
- **Elites in the side doorways.** The ramp from a base's deck down to each
  side door passes under the door's lintel, 0.82 wu above the ramp at its
  inner edge. An upright elite (0.8 wu tall, radius 0.18) does not fit on
  that slope: one walking down jams its head on the lintel's corner, facing
  the door, twitching, and stays until it turns back (one stood five
  minutes; sent down on purpose, it jammed every time it took the ramp), and
  one climbing stops 0.1 short of the corner and backs down, so no elite
  walks onto a deck. Spartans, grunts, jackals and a crouching elite fit.
  Flagging the ramps `crouchable` in the pathfinding changes nothing: an AI
  crouches for danger, cover or a script, never for its path. Leaving the
  ramps out of the pathfinding is no answer either: they are the only way to
  walk onto a deck. An elite whose standing capsule is 0.70 tall passes both
  ways, and 0.72 still jams (tested live by writing the capsule, which the
  game builds from the tag's heights at load). Since 2026-10-31 the lobby
  DLL makes every elite 0.70 tall in a Megalo game once the host's HUD has
  started bots. It acts in Megalo games only, and a match's tags unload
  when it ends, so campaign elites should keep their height (by
  construction; not measured in a mission). On PC 1, an elite sent down
  from the south deck took the ramp
  three times out of five and walked out of the door each time (the other
  two times it dropped off the deck); HUD elites walked down two of the
  ramps, and one walked up onto the deck.

**Stuck bots are placed again.** A bot that stays within 6 wu for 40 s is
woken and sent to an area that does not hold it (an `area_<k>` order, with
no other order for 15 s); a bot that waited at a firing position or fought
in one place walks off, and one that has neither left nor reached that area
is erased and placed again on a start, as a respawn without a death (the
HUD logs `stayed ... placing it again`). With the lowered copy it catches
bots idle under their orders, jammed or blocked: on Blood Gulch with eight
bots, 12 in 10 minutes, half of them stuck by the simulation's own reading
and the rest bots whose actors had stopped following them. It judges only a
bot whose actor it has seen move since placing it: a placement sometimes
takes an actor that stays where the bot came in while the bot walks off, and
placing that bot again only takes another. A bot that wanders wider than 6
wu is not caught. The areas come from the map's `bots.json`, so a map baked
before 2026-10-31 (no `areas` there) gets no such help.

**Who bots fight** (measured in Team Slayer on Blood Gulch, 2026-10-30;
[re/ai_in_multiplayer.md](re/ai_in_multiplayer.md#teams-in-a-megalo-match)).
Every unit carries a campaign team and a multiplayer team. A player's unit
is on red or blue with no campaign team; the simulation puts a bot's on its
squad's campaign team (covenant) with no multiplayer team, every tick. In a
Megalo game a unit with no multiplayer team is everyone's enemy, and bot
against bot is decided by campaign teams: bots of one team never fight each
other (covenant, flood, sentinel and heretic bots do fight one another).
That is how bots play Free for All: every one covenant, attacking every
player and leaving the other bots alone. No script function gives an AI unit
a multiplayer team (`mp_ai_allegiance` is compiled out, `ai_allegiance` gated
to campaign).

**Red and blue bots.** In a team game each bot plays for a side.
MJOLNIRLobby's DLL (`mjolnir_bots_teams`) turns the unit update's `or dx,
0xff00` (multiplayer team -1) into a call to a few bytes of its own that look
the multiplayer team up by campaign team, in a table the HUD writes
(`native\bot_teams.txt`: covenant 3 plays for red 0, flood 8 for blue 1). A
bot's squad is put on its side's team (`ai_set_team`: covenant for red,
flood for blue) before its `ai_place`, and the new actor takes it. Moved
after placing, a blue bot was red for a tick, and a blue Spartan could keep
the red armour MJOLNIRLevelLoader tinted it as it appeared (seen on PC 1).
Red and blue bots fight on sight and bots of one side leave each other
alone, and the game's damage code knows the sides: a red bot's hit on a red
player is flagged friendly (`bDamagedByFriendly`), and a player's kill of a
bot on their side raises `kill_betrayal`.

**Players get their side's campaign team too.** An AI picks its enemies by
campaign teams alone: when it notices a unit it marks it an enemy if either
campaign team is -1 or the allegiance matrix says so, and never asks the
Megalo team rule
([re/ai_in_multiplayer.md](re/ai_in_multiplayer.md#how-an-ai-picks-its-enemies)).
A player's unit has campaign team -1 in a Megalo game, so before this every
bot took every player for an enemy: in an isolated run a red bot killed the
red host who walked up to it, as covenant, as sentinel and as human. A
player's unit copies its pair from the player every tick, so while the
table is in, the DLL gives each player on red the covenant campaign team and
each player on blue flood. A red bot then sees a red player as one of its
own and a blue player as an enemy. Tested isolated on Blood Gulch
(2026-10-31, PC 1, nobody at the keyboard): a red covenant grunt beside the
red host held fire for 35 s; with the table turned around (flood red,
covenant blue) a grunt moved to flood before its placement held fire beside
the host, now flood, and a covenant elite placed beside them took the host's
shields in seconds.

The DLL changes the code on the simulation thread between ticks, puts
it back when the HUD clears the table (the match ends), and on its own once
the game is not a Megalo one; Free for All leaves it alone. A bot's side is
chosen when it is first placed, for the side with fewer players (humans and
bots); on a tie the side with fewer humans, as a human plays better than a
bot; then blue. It keeps that side for the match, and the board files it
there (its biped reports the side too, so kills of it read right).

**Slayer's score ignores bots.** Its kill trigger counts kills of players, so
the round never ended on bot kills. With bots playing, the host's HUD ends the
match itself when anyone (bot or player) reaches the score to win, the way the
game's own `round_over` does: [the podium](multiplayer_postgame.md#the-podium),
then the post-game screen. The host relays that `round_over` to its fireteam.

**AI are not players.** Their incidents carry player index -1 and the AI
biped's actor: a player who kills a bot raises `Kill` (no `death`), or
`kill_betrayal` and no `Kill` when the bot is on their side; a bot that kills
a player raises the player's `death` (no `Kill`). The HUD gives bot `k`
the seat 100 + k (the match log records only seats 0-15, so bots never reach
the hub, which keeps a player's kills on them apart: match_stats.md, "Bot
kills") and translates -1 to the seat by actor, then counts both ways (a
`kill_betrayal` of a bot as a kill: -1 in Team Slayer).

**A bot killed by a bot raises nothing**: no `Kill`, no `death`, only kill
medals such as `first_blood` with no seats. Its body stays an actor where it
fell, so the HUD would have counted it alive and never placed it again. The
HUD reads each bot's unit on its actor instead (`BlamObjectDamage:IsDead()`,
every 0.25 s), and the actor's blueprint keeps each hit's aftermath
(`Blam Aftermath Result`: the damage owner's actor, the damage type and
modifier the incidents carry, and `bBodyDepleted` on the killing blow). When
the owner is another bot, the HUD queues the `Kill` the game would have
raised: the feed, the board, the team score and the fireteam's clients all
have it. A bot that dies with no player's `Kill` naming it within 2 s (a
fall, its own grenade) waits out the respawn time with no line.

## Kinds of bot

A map offers kinds (`blam.bots.types`), each with `count` squads of its own:
`spartan_<k>`, `elite_<k>`, `grunt_<k>`, `jackal_<k>` on Blood Gulch. The
host's BOT TYPE picks one (SPARTANS, ELITES, GRUNTS, JACKALS) or MIXED, which
takes them in turn; `/bots 6 elites` changes it mid-match. A map baked before
kinds has `bot_<k>` squads only, which every kind falls back to.

Every kind plays a character of MJOLNIR's own at each difficulty level
(`tools/level/build_bot_characters.sh`): `mjolnir_bot_<kind>_<level>` for
spartan, elite, grunt and jackal, and normal, heroic and legendary (and, for
the Covenant kinds, Warfare's wave-only veteran and ace), each with
`mjolnir_bot_generic_<level>` as its parent. A map bakes a squad set per kind
and level (`spartan_legendary_<k>`; 180 squads on Blood Gulch) and the host's
BOT DIFFICULTY (default LEGENDARY) or `/bots 6 elites heroic` picks one. A
map baked before levels has `<kind>_<k>` squads, which a bot falls back to.

- **Accuracy.** AI aim from per-weapon accuracy bounds and times for normal,
  heroic and legendary. A Megalo match always plays at Normal: the
  simulation reads the difficulty (game options `+0x1e4`) in about fifteen
  places, through two helpers and inline copies, all gated to campaign and
  Firefight, and some of them also scale the players. So the bot characters
  carry their level's values in their Normal slots instead:
  `mjolnir_bot_generic_<level>` is `ai\generic` so tuned, and each bot
  character tunes its own weapon entries the same way (normal keeps the
  shipped values). There is no Easy: the characters have no easy accuracy.
- **Spartans.** No Spartan AI character ships, so `mjolnir_bot_spartan` is the
  Marine's (`trooper`: human weapons, grenades, cover) in the players' own
  body, `objects\characters\spartans\spartans`. Their squads are on the
  Covenant team, since a Marine's own team is the players'.
- **Shields and health.** An AI unit's vitality comes from its character's
  vitality block, not its body's model, and the Marine's has no shield (0)
  and a body that heals itself. So `build_bot_characters.sh` reads the
  players' model (`objects\characters\spartans\spartans`, `new damage
  info`) and writes it into the Spartan bot characters: body 45, shield 70,
  the shield back after 6 s over its recharge time (3 s), no body
  regeneration, at every level. A Spartan bot takes the hits a player takes.
  Checked in game 2026-11-21 (Blood Gulch, values poked into the running
  game): bots had read 105 body and no shield; with these they read 45 and
  70, and a bot and the player hit by the same `damage_object` for 40 lost
  the same 57% and refilled frame for frame. The player's shield starts back
  a second before the model's stun time (7 s) says, so the bots' delay is
  the stun time less a second; at 7 a bot recharged a second late. The host's Shields setting is a player trait and does not
  reach bots.

Every machine in the match needs the characters' containers,
`pakchunk995-MJOLNIRBOT-<kind>-<level>_P` (15). They ship in the CE runtime
pack from 1.16.0, which every map with bots requires.

## Places to hold

The [encounter validation guide](firefight_encounters.md) includes a two-site
example and checks that the baked holds match the planned objectives.

A game type with zones (King's hills, Pelican Warfare's capture sites) wants
bots that go to a zone and stay in it. `blam.bots.objectives` names Megalo
labels, and every placed object with one of them and a cylinder or sphere
boundary becomes a place to hold:

- **an area** of the bots' zone, after the grid's, named after it;
- **firing positions** inside its boundary, kept 1 wu in from the rim but
  never more than a quarter of the radius (an AI stops short of its position:
  one stopped 0.3 wu outside a hill from a position on the rim). Grids from 3
  wu down to 0.5 wu are tried, coarsest first, until one gives 32; at most 64
  are kept. A place with fewer than 8 on the main ground is not held, and the
  bake says so;
- **a task** `<label>_<spawn order>` over that one area. `(ai_set_task <squad>
  mjolnir_bots koth_hill_4)` sends a squad there, and it stays.

The grid and its sixteen roaming tasks are as before, and `bots.json`'s
`areas` and `tasks` still list only the grid, so MJOLNIRHud's roaming bots
never wander onto a hill by being sent to `area_<k>`. The places follow under
`holds` (name, area, centre and radius in Unreal cm). A zone's tasks name at
most 32 areas, so grid areas and places together must fit; a level without
`objectives` bakes byte-identical to before.

The rule reads the label, not the boundary: across the converted maps, objects
with a boundary are also flag returns, Oddball spawns, race flags and
teleporters (5,620 of them unlabelled).

**Blood Gulch** (offline): Halo 1 hills are small, 2.3 wu across with 0.5 wu
below their marker. With the first rule (a 1.5 wu grid, 1 wu inset) none of
the ten was held, with 0 to 3 positions each. With the grid going down to 0.5
wu and the inset capped at a quarter of the radius, all ten are held with 8 to
39. Without `objectives` its bake is byte-identical to before.

**Pelican Warfare**, 2026-11-22 **[live]**, with `"objectives": ["koth_hill"]`:
all 11 capture spots held (26 to 46 positions each, 456 in all, 1,727 in the
zone). Solo, six Elites sent to hills: five walked there (55 to 355 wu, one
onto the north pad's structure, one across the river) and stayed for the rest
of the five minutes; the sixth stopped 0.3 wu outside its hill, which led to
the 1 wu inset. Then with two players (PC 1 hosting, PC 3 joining), seven
Elites under live Warfare rules: six reached their hills and held them on both
PCs; one stood at (-18, -20) wu touching no BSP surface, its height wobbling,
and never moved (no placed object stands within 8 wu of it).

Those runs used a 1.5 wu grid for every place. Under the final rule, ten of
the eleven come out the same; `koth_hill_5`, on uneven ground, goes from 26
positions to 64 from a 1 wu grid.

### Waves

`blam.bots.waves` gives every labelled place squads that come to hold it:
`squads` single-actor squads named `wave_<place>_<k>` (for example
`wave_koth_hill_4_0`), of the kinds `kinds` names in turn (entries of
`bots.types`), standing on the main ground in a ring `distance` wu outside
its boundary, spread round it and facing it, where nothing else stands within
2.5 wu above the ground (a rock lying on Pelican Warfare's terrain had two
squads standing on it with no sector, or inside it, never moving). Their **first task is the
place's**, baked in, so `ai_place` alone sends them: nothing has to follow
with an order. Their team is the kind's, or `covenant`. A labelled object
that is not held keeps its squads under `wave_unheld_<j>_<k>`, which no
director asks for. Without `waves` nothing changes.

Pelican Warfare's director (`warfare_waves` in
`native/lobby/warfare_runtime.h`) places them; see
[pelican_warfare_waves.md](pelican_warfare_waves.md#4-covenant-waves).

## Identity: which actor is which bot

Bot actors come from a pool (`BP_EliteBipedActor_C` and friends; a pooled one
waits at the origin), and an erased AI leaves its actor where it stood for the
next placement to reuse. So bots are placed one at a time, and the bot just
placed is the actor that came out of the pool, or jumped more than 4 m, since
its `ai_place` (a jump between two scans, 0.25 s apart, which only a teleport
makes). An actor is that bot's until the `Kill` that names it. A Spartan bot's
actor is the players' class, `BP_SpartansBipedActor_C`, so an actor a player
spawned in (their `player_spawn` names it) is never taken for a bot.

The actors come from `Scripts/bipeds.lua`, one `NotifyOnNewObject` on the
bipeds' native ancestor armed when the HUD loads, before any map. It sees every
biped actor as it is made, the pools a map makes as it loads included, so a
match never walks the object array for them. `FindAllOf` costs about 23 ms a
class in a match:

- Scanning six classes every tick held the game thread 135 ms three times a
  second.
- Scanning the seven classes once when bots started (until MJOLNIRHud 0.19.1)
  made a 108–129 ms Hud tick 3 s into hosted matches, and again on up to three
  rescans.
- A watch on a Blueprint class's own path needs the class loaded, and a
  Blueprint class can be unloaded and loaded again between maps at a new
  address. Spartans have no pool waiting, so a match starting before the first
  spawn (Forge on Yoyorast) once saw none of its Spartan bots. Each placement
  looked like a squad the map lacks, so each bot was placed four times and given
  up on: thirty-two AI with no seat on the board. A native class is never
  unloaded.

A scan (every 0.25 s) reads only the actors out of the pool at the last read:
the bots, their bodies left standing, and the players. Every pooled actor of a
class is read only from the moment a bot of that class is due to be placed
until it is seen, plus a full read every 5 s. The step uses only actors out
of the pool, and a placement must see its actor leave the pool. Reading all of
Blood Gulch's 271 pooled bipeds every scan was about 2,200 calls a second:
with 8 bots, the Hud tick went from 11.6 to 5.0 ms/s (MJOLNIRHud 0.19.1,
`tools/tests/test_bots_scan.lua`).

As a backstop, if the watch could not be armed, bots start with one scan of
each class, and a placement that times out scans its own kind's class once
before placing again (three a match at most). A try that gives up erases its
squad.

## Names on the clients

A client hears bot seats in the host's relayed incidents
([multiplayer_hud.md](multiplayer_hud.md)) and needs their names. When it
meets a seat it cannot name it asks (`ServerExecRPC "MJOLNIR|bots?"`), holding
those lines up to 3 s; the host answers that player alone with
`MJOLNIR|bots|100=Nadia (bot);101=...`, and tells every player once when its
bots change. In a team game each seat carries its side's letter
(`R100=Nadia (bot);B101=...`), which a client from before sides skips: a
relayed line has no biped to read the side from. Once it has the roster, a
client drops its own copies of AI kills and deaths (they name the AI -1) and
counts the host's.

## Making a map with bots

The map needs bot squads and pathfinding in its scenario, so it is baked with
`blam.bots`. Blood Gulch, from the hub install's own files and
`examples/levels/bloodgulch_bots.bake.level.json` (the hub level.json with the
loader-only keys left out, plus the `bots` block the PC 1 tests used):

```bash
# the installed BSP, as the bake's --bsp payload
mjolnir extract --out tags --filter "solo/bgl/"
mjolnir level bake examples/levels/bloodgulch_bots.bake.level.json --standalone BGL \
  --bsp 8=tags/Levels/Halo1/Solo/BGL/_Generated_/BSP_01_1_Start.scenario_structure_bsp \
  --world-object /Game/Levels/Halo1/Solo/BGL/BGL.BGL --out-dir out
```

Every machine in the match needs the same scenario. The test install put the
result beside the hub's as `pakchunk997-MJOLNIRBOTS-BGL_9_P`, whose `_9_P`
outranked the hub release's containers at the time. On launcher 0.24.0 and
newer every hub container sorts above a hand-named one, so install a local
build with `mjolnir dev install <container> --name <name>`, which loads above
the hub release ([chunk_numbering.md](chunk_numbering.md)).

### Giving a published map bots

Bots cannot be added at run time: the simulation reads the squads, zone,
objective and pathfinding from the scenario when the map loads. But nothing
except the scenario changes, so a published map pack is all it takes:

```bash
HCE_PAKS=".../Meteorite/Content/Paks"   python tools/level/add_bots.py ce-blood-gulch-2.1.0.mjolnir --runtime ^1.16.0 --sign
```

For each pack, `tools/level/add_bots.py` takes the map container's BSP and
world out of the pack, bakes the shipped level file (less the keys only the
loader reads) with `defs/level/bots.json` as `blam.bots`, and packs the next
minor version with the new map container in place of the old, and the bake's
`<CODE>.bots.json` as `map/bots.json`. The bots stand on the map's own player
starts. It stops unless every other container, and every package of the map
container but the scenario, comes out byte-identical. Rebaking also brings the map's Forge palettes up to the
current bake's (the only other difference from a 2.1.0 scenario).
`--bake-only` rebakes and checks without packing.

A weapon in `bots.json` that a map's palette lacks is left out of that
map's turn. A map whose level file already has `blam.bots` is refused, and
so is a container with more than one BSP or world.

## Not done

- Spartan bots all wear the default armour colour.
- Slayer's own script counts player kills only. The HUD's board counts bot
  kills, and the host's HUD ends the match when a bot or a bot's team reaches
  the score.
- Team games: a bot keeps its side when players join or leave (the teams
  can end uneven). A fireteam client's view of the sides
  (the roster's letters, its own copy of the units' teams) was tested on two
  PCs on 2026-11-07 (Team Slayer, 4 bots): both boards agree.
- Players' campaign teams: in a team game with bots a player's unit is
  covenant (red) or flood (blue) instead of no campaign team. Nothing else
  seen reads it in a Megalo game (player against player follows the
  multiplayer teams), but only Blood Gulch Team Slayer has been played so.
- Not yet seen in a whole match with the fix: what a side's bots do after a
  player of that side shoots one (the AI turns on a betrayer in campaign,
  which until now no one could see, since every bot shot every player
  anyway); whether bots now follow players of their side as allies do in
  campaign; and why, in one isolated run, a flood grunt and a covenant elite
  of the two sides stood 4 wu apart without fighting while the elite killed
  the host.
- Free for All: every bot is covenant, so bots never fight each other.
- A bot that falls or kills itself gets no suicide on the board.
- Maps with more starts than squads (15) leave the rest unused. A map
  published before 2026-10-31 has no `map/bots.json`, so each bot comes back
  on the start it first used, whichever side is there.
- A map published before 2026-10-31 keeps the copy of its collision at the
  shell's height, where bots lose their place (Blood Gulch's flag-room floors
  above all), and has no `areas` for the HUD to send a stuck bot to: a
  rebake brings both. Only Blood Gulch is measured.
- A placement sometimes takes an actor that stays where the bot came in
  while the bot walks off. The HUD reads the bot's deaths from that actor,
  so it would neither see that bot die nor bring it back.
- Elites are 0.70 tall on the host only (the lobby DLL, "Bots frozen in
  place" above). A fireteam client's elites keep 0.8; whether its view of
  one stutters at a low doorway is not tested on two PCs. The model is drawn
  at full height, so an elite's head may show through a lintel it passes
  under (not looked at). Other maps are not checked for low doorways.
- Why a bot's AI sometimes leaves its sleeping body asleep is not known.
- The HUD sends bots to hunt players they cannot reach. A map published
  before 2026-10-31 still has as many area tasks as it baked areas, so some
  of the HUD's roaming orders go nowhere until it is rebaked.
- No jump, hoist or ladder links, so bots do not use teleporters, lifts or
  man cannons, and ground reached only that way stays apart. Night Lockout's
  two levels meet only by drops and jumps: its bots play the lower one (16
  of its 33 starts; the upper level holds 14).
- Some converted shells keep a copy of the vertices along each seam between
  pieces (13 of the 48 hub maps). Those seams are cracks of width 0 now and
  join like any other.
