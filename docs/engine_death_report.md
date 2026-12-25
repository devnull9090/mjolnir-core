# Death report: who killed a player, and who hurt them most

Part of the [engine reference](engine_reference.md). This page covers how the
simulation remembers who damaged a unit, how a player's death becomes the
"KILLED BY" panel on that player's screen, and why a multiplayer match never
sent it before MJOLNIRLobby 0.55.0.

| | |
|---|---|
| Subsystem | Attacker records of a unit, and the death report to the HUD |
| Tag data | `unit` > `attacker cutoff time`, `attacker cutoff shield threshold`; `character` and `unit` > `campaign metagame bucket` |
| Simulation code | `HaloSimulation_tag_release.dll`, CU5 (build pin below) |
| Our code | `native/lobby/death_report_core.h`, `native/lobby/death_report_runtime.h` (MJOLNIRLobby), `mods/MJOLNIRHud/Scripts/native_deaths.lua` |
| Tools | `native/lobby/test-death-report.ps1`; `fireteam.log` (`deaths:` lines) |
| Status | Traced from the damage to the panel. In use from MJOLNIRLobby 0.55.0 with MJOLNIRHud 0.40.0. Seen live on a host and a joined copy of the game on one PC, and in split screen. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Each unit keeps up to four **attacker records**: who hurt it in the last
seconds, with what, and how much of its body and shield they took. When a
player dies, the machine that runs the match can queue a **death report** built
from those records: the killer, and all four. The dead player's own HUD gets
it and shows who killed them and who did the most damage. The records are kept
in every mode. The report is not: the code that queues it asks for the
campaign or Firefight, and a multiplayer match is neither. That one test is the
whole difference. Past it nothing asks for the mode again. There is also a gap
the campaign has too: a blow that kills outright, as a melee from behind does,
makes no record. Unless the same attacker had done damage before, there is then
no report at all.

## The tag data

| Field | Where | Role here |
|---|---|---|
| `attacker cutoff time` | `unit` | A record goes this long after its attacker's last hit: 5 s for the Spartan **[data]**. |
| `attacker cutoff shield threshold` | `unit` | All records go once the shield is back above this part of full: 0.95 for the Spartan **[data]**. |
| `campaign metagame bucket` | `character`, `unit` | What kind of attacker this was. An AI's comes from its character or a parent of it, a player's from the unit **[traced]**. |
| `player_death_point_count` | `globals`, metagame block | Campaign points a player's death costs: 0 **[data]**. |

The bucket decides the name and the picture that the HUD gives an attacker who
is no player. A lobby bot of the Spartan kind has a Marine's character, so its
bucket is Marine **[live]**. The Elite, Grunt and Jackal kinds have their own
**[data]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` |
| Game build | CU5, 1174353 (`config/hce-build.lock.json`) |
| Size | 14,463,760 bytes |
| SHA-256 | `5A4F430A1514BD7A31EEC8CBEDC7C7C04CB0C87D30660A4342CFA603B5301DD2` |
| PE timestamp | `0x6b21bb78` |
| Image base | `0x180000000` (addresses below are RVAs: add the base for Ghidra) |

The Xbox app's file is another build of the same code. The bytes around the
test, and its RVA, are the same there **[data]**.

### Code map

| RVA | Role | Label |
|---|---|---|
| `0x602410` | Adds one hit to the victim's attacker records. Called while the damage is applied (`0x66481c`), on every machine and in every mode. | traced |
| `0x5f67d0` | Drops old records: one 5 s after its attacker's last hit, all of them once the shield is back. | traced |
| `0x65da10` | Whether a hit kills outright: a melee from behind (`0x608420`), or damage that carries the flag for it. | traced |
| `0x666940` | Kills the unit. Keeps the life that was left. | traced |
| `0x663c30` | Writes the result of a hit down, for the records and everything else that hears of it. | traced |
| `0x6655ac` | Raises the `death` incident (`0x680002`). Not on a joined client. | traced |
| `0x28a220` | The tick's awards: turns incidents into queue entries, then works through them. | traced |
| `0x28afb9` | **The mode test.** 1 (campaign) or 2 (Firefight) queues the incident, anything else skips it. A multiplayer match is 3. | traced, live |
| `0x28bafb` | Skips the queue on a joined client. | traced |
| `0x28bd5d` | Handles a queued death: finds the killer among the records, fills the report. | traced |
| `0x28bdbb` | Its call to `0x291e80`, which writes the death into the match's list of statistics. | traced |
| `0x28c1ea` | Sends the report to the other machines (message `0x2b`). | traced, live |
| `0x4c92c2` | Where a joined client takes it in. | traced, live |
| `0x1f430` | Hands the report to the game's Unreal side, once for each local player who is the dead one. Called from the two places above only. | traced |

An attacker record is `0x18` bytes, four from unit `+0x508`: the tick of the
last hit (-1: the record is free), the body and shield damage so far, the
owner's object and player, and the damage type, modifier and bucket
**[traced]**. In the result of a hit, `+4` bit 0 says that it killed, `+0x0c`
and `+0x10` are the owner's player and object, `+0x4c` and `+0x50` are its body
and shield damage, and `+0x48` is the life it took beyond them **[traced]**. The
queue holds five entries in a tick, with the count at `+0x1c4` of its block and
a score multiplier at `+0x1c8`; both start again each tick. Nothing checks the
count **[traced]**.

### Finding it again

After a game update, `fireteam.log` says whether the lobby still found both
places it changes. The bytes it looks for are in
`native/lobby/death_report_core.h`: `DEATH_GATE` for the mode test
(`0x28afb9`), `DEATH_RECORD` for the function that adds a hit (`0x602410`). The
rest hangs on those two:

- `0x28bafb` to `0x28c1ea` come after the test in the same function,
  `0x28a220`.
- The damage starts in `0x65ddb0`. It calls `0x65da10`, `0x666940` and
  `0x65eb00`. That one calls `0x663c30`, then `0x663f10`, which has the call to
  `0x602410` (`0x66481c`, through the unit's own table of functions) and the
  one to `0x6655ac`.

### The behaviour, step by step

```text
on a hit (every machine, every mode):
    if it kills outright:                       # a melee from behind
        its body and shield damage are 0
    if it has an owner and did damage:          # a fall or kill volume has none
        record = the owner's record on this unit, or a free one of the four,
                 or else the oldest, the one with the most damage excepted
        record.body += body part taken          # 1.0 is the whole of it
        record.shield += shield part taken
        record.tick, type, modifier, bucket = this hit's

on a player's death (the machine that runs the match):
    if mode is not campaign or Firefight: stop  # the test
    queue the death

when the queue is worked through:
    if the death is put down to somebody:
        killer = their own record
    else:
        killer = the newest record
    if there is none: stop                      # even if others have records
    report = the killer and all four records, each part at most 1.0
    send it to every machine in the match; each hands it to the HUD of a
        local player only if that is the dead one
```

### On the Unreal side

`BP_MeteoriteHUD.OnUnitAttackerDeathEvent` receives it. The HUD's function
opens the panel only when the mission is scored (`IsScoring`), which a match of
ours never is **[traced]**. Turning scoring on is not a way round: other parts
of the game follow the same flag. `ShowDeathInfoWidget(report)` opens the panel
from the report without asking. [The panel](firefight_hud.md#the-panel-in-mjolnir-matches)
has its layout, names and life.

The report names an attacker by the simulation's player number. The game's exe
(RVA `0x7db8010`, called from `0x8047d60`, same build) goes through the match's
player states and hands over the one whose own `BlamAbsolutePlayerIndex` is that
number. It skips a state that says -1 **[traced]**. So the number on the state
is the attacker's seat, even where the state is another player's, and an
attacker whose own state has no number comes with a body only.

What a joined PC is sent is good, but its own damage sums are not: hits reach
it in 5 bits, steps of a tenth of a shield and half a body bar **[traced]**.
Build nothing on a client's own records.

## What a writer must get right

- **Let only the death through the test.** The same place counts kills,
  assists, suicides and betrayals for the campaign's score. Let in, they would
  fill the queue of five and cost points.
- **Check the count.** Six deaths in one tick would write past the queue.
- **Set the score multiplier to 0** for the tick, so a death takes no points
  whatever the globals tag says.
- **Leave out the statistics line.** In a multiplayer match the game has
  already written the death to that list, and handling the queued one would
  write it a second time.
- **Record the blow that kills outright.** Without that, nobody learns who hit
  them from behind: with no earlier damage by the same attacker the game sends
  nothing (seen live between two players at full health).
- **Only where there is room for it.** With four other attackers on the list
  the game drops one of them for the new record. That happens before it counts
  the assists, so that attacker would lose theirs.
- **Patch only the machine that runs a multiplayer match**, and put the code
  back for anything else. A joined client needs no change.
- Test the bytes around the site, not only the site. The new code relies on
  where the incident, the score block and the count are.

## Our implementation and how to run it

MJOLNIRLobby finds the test by its bytes once and checks its surroundings
(`death_report_fits`). While this machine runs a multiplayer match, the test for
mode 2 is a jump to a small cave that answers mode 2 as before and lets a
player's death through in mode 3, if the queue has room. The second call to the
statistics list does nothing meanwhile. Both changes are written between two
ticks and taken back at the end of the match.

It also hooks `0x602410`. In such a match, a blow that killed and has neither
body nor shield damage is recorded with the life it took (`+0x48`) as its body
damage. The report then reads "Melee, 100 %, 0 %": all of the body, none of the
shield. With four other attackers on the list the blow is left as it is
(`death_report_room`), and that one death has no panel, as the game ships it.
Kill credit, assists and medals change by this in two rare cases only: they skip
the killer's own record or compare times **[traced]**. The game's own credit code
gave the same answer with and without that record for 40 million random kills
(2026-12-25). The two cases: a player leaves whose last attacker has left too,
with a new player in that attacker's seat, all within about six seconds. Or the
engine's debug variable `guardian_kills_awarded_to_most_damage`, which is off,
is switched on.
`fireteam.log` says all this:

```text
deaths: the simulation's death report found (1 matches)
deaths: a kill without damage, as from behind, is recorded
deaths: a player's death is reported to their HUD (a multiplayer game here)
deaths: reported as the game ships it
```

MJOLNIRHud then opens the panel in a hook on the HUD's function.

The host's MJOLNIRLobby decides whether anyone in the match gets a report, and
each player's own MJOLNIRHud whether their panel opens. An older version on
either side means no panel and nothing else.

`powershell native/lobby/test-death-report.ps1` runs the patched bytes on plain
memory: every mode, incident and count, every changed byte around the site, and
what the record is given for each kind of blow, with and without room for it.

## Open questions

| Question | Why it matters | How to settle it |
|---|---|---|
| Does the campaign report a kill from behind? | By the code it does so only when the same attacker had done damage before, and then with too little of it. | Let an Elite hit a player at full health from behind in Firefight and watch for the panel. |
| What does the exe's filter byte stand for? | While it is set the game drops the report. The code near it is about cinematics **[inferred]**. | Read the byte during a cutscene and in a match. |

## History

- 2026-12-24: traced from the panel back to the damage, for the request to use
  Firefight's "KILLED BY" in our matches.
- 2026-12-25: built into MJOLNIRLobby 0.55.0 and MJOLNIRHud 0.40.0, and checked
  with two copies of the game on one PC, one of them joined over the network.
  One death in the first match had no panel: a melee from behind. Traced to the
  hit that kills outright, and recorded since.
