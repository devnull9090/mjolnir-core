# Match history and stats

Every public multiplayer match is reported to the hub when it ends: the final
standings, and every incident the simulation raised, in order, with where the
players involved stood. The hub shows the history at `/matches`, one match at
`/matches/<id>`, a player's matches at `/players/<name>`, and a linked
account's on its profile (`/users/<id>`). Matchmaking and ranking will build
on the same records later; for now the job is to collect everything.

To investigate kills with a missing victim seat, [review the recorded events](firefight_match_review.md).
The recorder stores both unknown indices and named bot seats above 15 as `-1`.
The optional [personal AI feed](firefight_feed.md) checks local bodies before the
record loses that distinction. Its manually saved diagnostics stay on the local machine.

## The pieces

```text
host's game                                         hub (mjolnircore.com)
  MJOLNIRHud   Scripts/matchlog.lua                   POST /api/v1/matches
    records incidents + positions,                    POST /api/v1/matches/claims
    writes match_<id>.json        ─┐                  GET  /api/v1/matches[/{id}]
  MJOLNIRLobby Scripts/matches.lua │ match_outbox.txt  GET  /api/v1/players/{name}/stats
    sends the outbox to the hub  <─┘                  GET  /api/v1/users/{id}/match-stats
                                                      D1: matches, match_players,
participant's game                                        match_events, match_claims
  MJOLNIRHud   asks the host for the match id,        (migrations/0014_matches.sql)
               writes claim_<id>.json
  MJOLNIRLobby sends it
```

### Recording (the host)

The host's incident handler gets every player's incidents; a fireteam client's
gets almost none (multiplayer_hud.md), so only the host records. MJOLNIRHud
already hooks `OnIncident_Event` for the kill feed. While its match log is
recording, the hook also reads `K2_GetActorLocation()` of the incident's
`CauseObjectActor` and `EffectObjectActor`: for a kill, the killer's and the
victim's bipeds, at the moment the incident arrives. Every incident is kept
except the respawn countdown (`respawn_tick`, `respawn_final_tick`): kills,
deaths, suicides, spawns (with the spawn point), medals and commendations,
flags, joins and quits, the end.

Each player row includes a kill assist count. The simulation identifies the
helper and victim in the base `assist` incident. In six public matches with
three to eight players, all 65 such incidents matched another player's kill
of the same victim within 500 ms. A spree or commendation adds no extra
assist. The scoreboard tally survives the event limit and resets when
someone else takes the seat. Apply migration `0034_match_assists.sql` before
deploying the Hub changes. It fills historical totals from base incidents
with distinct, valid seats. Reports from older hosts use the same fallback.
Match pages and profiles use the stored count once (#252).

Positions are the map's Unreal world space, in centimetres, Z up. They are
real biped positions (checked 2026-10-03 on Blood Gulch: a bot standing still
died a few centimetres from where it spawned). The cause object can be a
vehicle when the killer drove one.

A match is **public** if MJOLNIRLobby listed it on the hub at any point while
it ran: the Lobby writes the listing's id to `MJOLNIRLobby\listing.txt` while
listed, and the HUD reads it every five seconds. A private match is recorded
and thrown away at its end.

The record is `MJOLNIRHud\match_<id>.json`, already in the shape the hub's
`MatchReport` takes. It is rewritten every 30 seconds as an *abandoned* match,
so a crash leaves what happened up to then. `match_current.txt` names the match
being recorded; found at the next start, it marks a match a crash cut short,
whose checkpoint is then sent. At the end (`round_over`, `game_over`, or the
host leaving the map: abandoned) the file is written a last time and its id is
appended to `match_outbox.txt`. An abandoned match under a minute long with no
kill is not kept.

The id is 32 random hex digits, made by the host. The hub never shows it; it is
what a participant cites to claim its seat.

### Sending

MJOLNIRLobby's `matches.lua` reads `match_outbox.txt` every 15 seconds and
sends one file at a time through the native hub call public games use
(`mjolnir_hub_call`, the launcher's key). A file is deleted once the hub has it
(200/201) or refuses it for good (400, 409, 413, 422). No connection or a 5xx
retry in a minute, a 429 in five; 401/403 (an old launcher sign-in) and 404 (a
hub without these routes) in ten. Lua has no directory listing, hence the outbox.
The HUD only appends to it; the Lobby rewrites it to the entries whose files
remain. Both run on the game thread, so they never interleave.

### Seats and accounts

A seat is a player as the host's game named them. Names are not identities,
so each participant's own game claims its seat with its own hub key:

1. A client's HUD asks the host: `ServerExecRPC("MJOLNIR|matchid")`, every ten
   seconds until answered.
2. The host's HUD hook (`self` is the asker's controller) answers on that
   controller: `ClientMessage("MJOLNIR|match|<id>|<public>|<index>|<name>",
   "MJOLNIR")`, with the seat as the host recorded it. The host ignores its
   own outgoing answers, which its hook also sees.
3. If public, the client writes `claim_<id>.json` and queues it. A private
   answer is asked again every 30 seconds, since a game can go public.

These are the RPCs MJOLNIRLobby's messages already ride
(multiplayer_postgame.md); the Lobby and the level loader ignore the new verbs.
No object scans on either side.

The hub keeps claims apart from seats (`match_claims`) so either can arrive
first; whichever lands second links the seat (`match_players.user_id`). A
claim links only a seat of the same name, one account per seat and one seat
per account per match; a newer claim replaces the account's own older one. The
host's seat is linked by the report itself (`host_index`).

Both writes take the `lobbies:write` scope every launcher key already has
(migration 0013), so nobody signs in again.

## The hub

`hub/src/lib/api/matches.ts`. The report is validated (16 seats, 20,000
events, six hours), stored in one D1 batch, seats and events each inserted by
a single `json_each` statement (D1 counts statements against a request's
budget). The hub works out each seat's place and outcome (win, loss, draw; none
for an abandoned match) and the match's winner: the team with more points, or
the top score alone (a shared top is a draw). The host's clock is trusted only
to the last week and never ahead of the hub's. Reporting the same id twice from
the same account is a no-op; from another, 409. A listing id that still exists
must be the caller's.

Chat: the host's game also sends each match's chat log (`POST /matches/chat`,
migrations/0020); a reported public match shows it on `/matches/<id>`, naming a
hub account only for a line from a seat linked to that account, while a
private game's log is read only by moderators from the report queue.

Pages: `/matches` (filters by game type and map, player search),
`/matches/<id>` (scoreboard by team, the timeline, and the kill and death
positions over the map, per player with `?p=<index>`), `/players/<name>`
(the combat record below), and the same record on `/users/<id>`.

### Bot kills

Anyone can fill a lobby with bots, so a kill on one is counted apart from a
kill on a player. A report gives the kills the game's scoreboard had for a
seat, bots included. The hub stores that in `match_players.kills`, and next to
it `bot_kills`: that count, less the seat's `kill` events on another seated
player. Counting the `-1` victims instead would come out too high: the log also
has AI that never had a seat, Pelican Warfare's among them, and the scoreboard
counted none of those.

The API and the pages give a reported match's kills as two numbers. `kills` is
on players: it is what K/D, the weapons, the career map and the leaderboards
use. `bot_kills` is a number of its own on a profile, a match history and a
match's page. A match's score, places and winner stay as the game had them, a
death to a bot is still a death, and a medal earned on a bot is still a medal.
Two numbers still have bots in them: the kills of a match under way, which are
the game's own scoreboard, and the home page's total of kills recorded.

Checked on the 323 public matches up to 2026-12-25: every kill on the
scoreboard is in the log as one on a player or one on a bot. A seat that passes
to another player starts from nothing on the scoreboard while the log keeps the
first one's kills, so `bot_kills` can come out low there; none of the 38 seats
that emptied and filled again in those matches did. A kill past the log's
20,000 events counts as one on a bot; the longest of those logs has 3,434.

### The combat record

`players/_components/PlayerRecordView.tsx` draws a career from the match
tables (`lib/api/player-record.ts`), read on each view; no rollup table yet.
Kills are kills on players throughout; the ones on bots are the Bot kills
figure and nothing else.

- The **career signature** (`CareerRing.tsx`): every match the player fought
  in as a spoke around a ring, oldest at the top and clockwise, kills reaching
  out and deaths reaching in, wins gold. A match with no death and no kill, not
  even on a bot, is left off it, and it keeps the newest 200.
- **Form**: career K/D match by match, and personal bests.
- **Battlegrounds**: where the player stood for each kill and died, over the
  map (`?map=<CODE>`, the newest 600 marks). It defaults to their busiest map.
- **Arsenal**: kills by weapon and class. The class with 40% of 15 or more
  kills names the player's style; otherwise "All-rounder".
- **Rivals**: who they traded the most kills with, one row a person, by
  account when the seat is linked and by name when it is not.
- **Medal case**: only the incidents in `MEDAL_TYPES`. A kill raises a run of
  sibling incidents (`sniper_kill`, `precision_comm`, ...), so a new medal has
  to be added to that list and to `MEDALS` in `players/_components/record.ts`.
  A medal the game sends together with one that stands for it (a headshot
  beside a sniper headshot, `MEDAL_HIDDEN_BY`) is counted once.

A match's page (`/matches/<id>`) shows the same medals for that match: a
Medals column on the scoreboard and, under it, each player's medals by kind
(`matches/_components/medals.ts`, from the match's own events, with the same
list and the same hiding).

Win rate counts finished matches only: an abandoned match has no outcome. A
name page links a hub profile only when every linked seat under that name is
the same account.

### Leaderboards

`/leaderboards` ranks hub accounts by kills, K/D, wins, win rate, headshots and
best match, all time or over 30 or 7 days (`lib/api/leaderboards.ts`). Four
rules decide what counts, all about trust:

- Only a linked seat places. Anyone can play under any name, so a name on a
  board would be a way to wear someone else's record.
- Only a match three linked accounts took part in counts, and only for the
  accounts that did (each has a score, a kill or a death: holding a seat is not
  enough). A report is its host's word, and a host alone, or with one friend,
  could otherwise fill a board.
- There must be something in the match to rank. For wins and win rate somebody
  scored or killed, so three friends who only died to Pelican Warfare's AI beat
  nobody. For the other boards somebody killed a player, so a match of nothing
  but bot kills is not one of the three that K/D needs.
- A kill on a bot counts for nothing, and a match with one in it, whoever made
  it, is left out of wins and win rate, because bots can decide who won. Three
  linked accounts took part in 12 finished Slayer and Team Slayer matches with
  bot kills, and 4 of those would have gone another way without them
  (2026-12-25). Taking bot kills off the winner's score is not enough: outside
  Slayer they are no points, and three friends could beat a team of bots to a
  hill. So a loser can void a result by killing a bot, but only where the host
  added bots, and a host can void one anyway by going back to the lobby.

So a board can read lower than the career total on a profile, and the page says
so. K/D needs 20 kills over 3 matches, and win rate 3 finished matches, to place. Banned
accounts never show. Three colluding accounts can still report what they like:
weighing host trust is what real ranking still has to add.

### The map under the positions

A match on a map the hub has a preview model of draws its kills and deaths
over the level with three.js (`MatchMap.tsx`, `mapViewer.ts`): a top-down
minimap (orthographic, panned and zoomed) or the level in 3D to orbit. A cut
slider takes off everything above a height, so a lower floor shows on
Prisoner or Chill Out; the map's faces point into the play space, so an
indoor map is seen through its roof either way. Hovering a dot shows the
kill. Other maps, and a browser without WebGL, get the plain SVG plot.

Under the map, a replay (`MatchReplay.tsx`): play the match at 10× to 120×
(the default plays it in about a minute) or scrub it, and the map, either
kind, shows only what had happened by then, the last moments larger and the
rest faded. Ticks on the scrub bar mark when each kill (gold) and death
(red) came. The timeline follows the replay, and a row jumps the replay to
it. "Show all" goes back to the whole match.

The models are `hub/public/map-previews/<CODE>.glb`, listed in
`hub/src/app/matches/_components/map-previews.json`, made from a converted
map's output folder ([ce_map_conversion.md](ce_map_conversion.md)):

```bash
python tools/level/export_map_preview.py out/bgl BGL hub/public/map-previews   --manifest hub/src/app/matches/_components/map-previews.json
```

It takes `scene.gltf` (the BSP with its scenery; no sky, no glass or water),
quantized (`KHR_mesh_quantization`) to 100 KB to 1.2 MB a map, with a vertex
colour for the textures: CE's texture pass with the base map shrunk to 16×16
and each detail map as its average colour, times the lightmap. The model is
glTF metres, Y up, at CE coordinates; a recorded Unreal position is
`(x, z, y) / 100` in it. Checked 2026-10-05 against 12 prod matches on 12
maps: every recorded position falls inside its map's model. Re-export a map
whenever it is re-converted.

## Trust

A report is the host's word. The hub records who reported it, and seats link
only to the accounts that claim them, but standings are not verified. Ranking
built on this should weigh hosts (agreement between participants' own views,
per-host history) before it trusts a report.

## Migration

`0014_matches.sql`. Migration 0001 carried unused placeholder `matches` and
`match_players` tables; 0014 renames them to `legacy_*` rather than dropping
them unseen. Like every migration it must be applied to production by hand
before the hub deploy that uses it (`pnpm db:migrate:prod`).

`0037_bot_kills.sql` adds `bot_kills` and fills it in for every stored match
from its events. The old hub leaves the column at 0 in a match reported between
the migration and the deploy, so run the file's `UPDATE` once more after the
deploy. It gives the same numbers however often it runs.

## Testing

- Hub: `hub` dev server with local D1 (`pnpm db:migrate`), a seeded user and
  key, then POST reports and claims. Claim before and after the report,
  a wrong name, a taken seat, a duplicate report, another account's id.
- Game, one PC (2026-10-03): host BGL Slayer with a `CreatePlayer` bot and a
  hand-written `listing.txt`; `blam unit_kill (unit (list_get (players) 1))`
  for deaths; `mjolnir_auto endgame`. The record, posted to the local hub,
  rendered as written.
- Two PCs (2026-10-03, `tools/remote/jip-test.mjs`, PC 2 joining PC 1's
  public BGL match under way): PC 2 claimed seat 1 in the match PC 1
  recorded. The host's record held two real kills (an assault rifle first
  blood; a Warthog splatter, `WarthogDriver` modifier 3, the cause position
  the vehicle's), with positions for both players. Posted to a local hub,
  claim first, both seats linked. The first run had claimed seat 0: a joiner
  reads index 0 on the host for a few seconds after it is seated, so the host
  now answers only with the asker's own recorded seat.
- A host's ban list kicks a banned joiner about a second in; an old ban of
  the test account looked like a failed join until it was cleared.

## Next

- Heatmaps across matches per map, from `match_events` (indexed by type),
  over the same preview models.
- Periodic position samples (where players walk, not just where they die).
- Ranking: per-account ratings from linked seats in completed matches.
