# Review Firefight match events

A kill with no victim seat is a lead. To find out what the simulation reported, inspect the events that immediately followed it. To find out which body the HUD recognized, run a local check during the match. The two views answer different questions.

[Open Match review](/docs/firefight#review) · [Turn on the personal AI feed](firefight_feed.md) · [Look up CU5 incidents](/docs/firefight#incidents)

## Choose the right input

| Question | Use | What survives |
|---|---|---|
| Did this kill have a Grunt, Elite or specialist sequence? | A public MJOLNIR match or a saved host report | Ordered incidents, time, seats, damage type and modifier |
| Why did the feed skip a kill? | `/pve check` during a supported MJOLNIR match | Local counters for the current observation period |
| Do the hints and recognized bodies agree? | `/pve save` followed by **Open JSON** | Local counts by family and sequence, plus skipped events and the host or guest role |
| Why did a medal, message, score or death recap differ? | [Read the HUD routing notes](firefight_hud.md) | Mode flags, display rules and distinct scoring paths |

Both tools work with MJOLNIR custom matches. Neither reads a stock Firefight save, a Theater film or a game process. **Try match example** and **Try HUD example** use invented data. A pairing in an example is a test case, including the Hunter with a specialist hint.

## Inspect a host report

1. In [Match review](/docs/firefight#review), start with the synthetic example. Five grenade kills in six milliseconds have five separate rows. Open one to see the following incidents. A multikill can sit between the kill and the final marker.
2. Select **Seat 1** and **No hint**. A lone `kill_elite` is an incomplete sequence. A subsequent kill starts a fresh window, even at the same timestamp.
3. On a hub match page with an unseated victim, choose **Review enemy events**, then **Read public events**. For example, [open the Pelican Warfare review](/docs/firefight#review?match=e89b7f06-50a0-4879-ab64-3d41610ff438). On the standalone copy use **Open JSON** instead.
4. For a file, save **full event data** from a match page as JSON, or use a local copy of a host's `match_<id>.json`. Keep the recording order. The hub's [match API](../hub/src/lib/api/matches.ts) returns events in sequence order. Sorting on time can change the result when times tie.
5. Filter the list by attacker seat and hint. Expand an entry to see its one-based position in the report, elapsed time and markers. **Look up** opens the first marker's CU5 data row. Return to **Match review** to keep working with the same report.
6. **Save totals** downloads counts for the whole report regardless of filters. **Clear report** releases the selection. Opening a new file replaces the previous result.

The page reads local files in the current tab. It does not upload them or put their contents in a share link. A public review link carries only the public match ID. Choosing **Read public events** requests the existing public record from the same hub. The reader discards players, chat, positions, map details and account fields. Keep original reports private when sharing findings. Use the totals download or the dedicated HUD check instead.

The reader accepts a JSON object with an `events` array or the array alone, up to 12 MiB and 20,000 events. It reads `t_ms` (0 to six hours), `type`, `cause` and `effect` (−1 through 15), plus optional `weapon` and `modifier` (0–64). Missing seats are rejected because substituting −1 would manufacture candidates. An empty array is valid. A totals download deliberately lacks an event list.

## Read a personal HUD check

With MJOLNIRHud 0.32.0 or later, start a supported local match and enter `/pve grouped`. After a few kills, enter `/pve check` and then `/pve save`. Open **MJOLNIRHud → pve_check.json** from the installed mod directory in [Match review](/docs/firefight#review). A private test can use this path without listing a game on the hub. Each explicit save replaces that file. Copy it before the next save if you need to compare runs. The snapshot counts observed lives and body checks. [Personal medal previews and callouts](firefight_feed.md#see-medals-with-the-text) add no records.

The [observer](../mods/MJOLNIRHud/Scripts/pve.lua) writes aggregate counts only. There are no player names, seat numbers, actor addresses, object IDs, weapons, timestamps or individual events in this file. It stays outside the match outbox. Turning off the feed clears memory and leaves the last saved file alone.

* **Kills counted** requires a recognized body, an uncontrolled unit, an unseated victim after bot resolution and a distinct observation. **Kills with hints** is the subset that also has a complete sequence in that HUD batch.
* **Body** is the family the HUD read. The columns divide each family's counted kills among the three sequences and **No hint**. A conflicting pair is useful evidence. Keep it visible and check the actor in another run before changing any family mapping.
* **Hint totals** include hints without a verified body and hints on repeat reports. For a consistent snapshot, all three hint totals together equal paired kills plus those two categories. A missing hint does not invalidate a good body read.
* **Body reads** cover incoming and outgoing events. A death can still be pending, attributed to a player or explained by a suicide. A queue warning covers all kinds of incidents. Avoid subtracting it from a kill tally.

The local file records only the interval during which that player had observation enabled. It cannot restore a timeline or other players' views. Two players' totals can overlap. Do not add them to estimate the size of a wave.

## How the review identifies hints

A candidate is exactly `kill` with `cause` in 0–15 and `effect` equal to −1. The [recorder](../mods/MJOLNIRHud/Scripts/matchlog.lua) maps every out-of-range seat to −1, including a named bot at seat 100 or higher. The timeline no longer distinguishes that bot from an encounter AI or an unresolved object. A `death` from −1 to a player is counted separately. It cannot identify the attacker by itself.

For each candidate, examine up to the **next ten events within 10 ms**, inclusive. Stop at another `kill`, `death`, `kill_betrayal`, `suicide`, `player_spawn`, `round_over`, `game_over`, a backward time step or a time beyond the window. Keep only `kill_` markers with identical seats, damage type and modifier. Missing, `Invalid` or `None` damage gives no hint. A missing modifier is zero. Intervening events still consume positions in the window.

| Hint | Complete ordered sequence |
|---|---|
| [Grunt](/docs/firefight#incidents?field=incident&value=kill_grunt) | `kill_grunt` → `kill_infantry_comm` → `kill_enemy_infantry` |
| [Elite](/docs/firefight#incidents?field=incident&value=kill_elite) | `kill_elite` → `kill_enemy_leader` → `kill_leader_comm` |
| [Specialist](/docs/firefight#incidents?field=incident&value=kill_enemy_specialist) | `kill_enemy_specialist` → `kill_specialist_comm` |

Any extra, missing, reordered or conflicting eligible marker leaves the candidate without a hint. The words “specialist” and “leader” describe events. They cannot prove a Jackal, an Elite rank or a point bucket.

The [CU5 incident table](/firefight/cu5/incidents.csv) has explicit Firefight responses for `kill_grunt`, `kill_elite` and all three `_comm` entries. The three `kill_enemy_` definitions have no response rows there. These names still occur in MJOLNIR recordings. A simulation event, a configured response and a visible HUD row are three distinct facts.

The [saved-report reader](../hub/src/lib/firefight-events.ts) keeps all candidates, even identical inputs at the same time. The live observer looks only at local events in the current HUD drain, after resolving bots. A recorded report omits some callbacks, quantizes time to milliseconds and loses queue boundaries. A sequence can therefore differ between the two views. Neither view awards points for a marker.

## What the recordings show

These are public MJOLNIR host records, reviewed on December 20, 2026. The first predates CU5. The four December 19–20 records are from the CU5 period. Host reports do not establish an exact game revision. The dates below are the hub's UTC end dates. Two records ended early.

| Match | Events | Kills | Seat → −1 | Grunt | Elite | Specialist | No hint |
|---|---:|---:|---:|---:|---:|---:|---:|
| [Nov 29 · PWR Warfare](https://mjolnircore.com/matches/e89b7f06-50a0-4879-ab64-3d41610ff438) | 794 | 74 | 62 | 28 | 18 | 16 | 0 |
| [Dec 20 · COA Team Slayer](https://mjolnircore.com/matches/7e0a8081-412f-4397-8f92-30e46bb3244e) | 252 | 50 | 50 | 0 | 0 | 0 | 50 |
| [Dec 20 · BGL CTF](https://mjolnircore.com/matches/4a5020c3-8ca8-48eb-90e7-5b1be295588f) | 463 | 64 | 34 | 8 | 6 | 3 | 17 |
| [Dec 19 · BGL Team Slayer, abandoned](https://mjolnircore.com/matches/02b68bed-0256-4213-ac32-ff9ce942481c) | 32 | 12 | 4 | 0 | 0 | 2 | 2 |
| [Dec 19 · BGL CTF, abandoned](https://mjolnircore.com/matches/eff7b127-c1dd-4695-9a94-8e25f5a00ebd) | 82 | 17 | 14 | 0 | 0 | 0 | 14 |

The Pelican Warfare host recorded **62 of 74 kills** with a seated attacker and an unseated victim. Each had a full sequence. The other 12 kills had seated victims. In the four later reports, **19 of 102 candidates** had a full sequence. Their remaining 41 kills comprised 21 seated targets and 20 with both indices −1. Map, mode, bot mix, host build and coverage can all differ. These records cannot measure a CU5 change in AI accuracy or spawn rates.

Two examples explain why the window preserves every base kill.

* At 221,533–221,539 ms, five `FragGrenade` kills began at entries 85, 93, 101, 111 and 119. Four had Grunt sequences and one had a specialist sequence. Multikill events up to `multikill_x5` accompanied the burst.
* At 403,499 ms, entries 507 and 513 were separate `BansheeBomb` kills with identical seats, damage and modifier. Collapsing on those fields would erase one. In total, six candidates in this report shared a timestamp with another candidate.

## Check against other matches

After setting the window, we checked every completed report ending December 1–14 in the 50 most recent public matches at review time. This second set predates CU5. It covered 2,743 events, 497 kills and 425 candidates. Only the second December 6 pair below contained full sequences, all in BCK.

| Additional public records | Candidates | Complete hints |
|---|---:|---:|
| [Dec 13 · LOK Slayer](https://mjolnircore.com/matches/76fa95a7-6627-415d-8e87-444c5c1cbba2) and [Dec 12 · BGL CTF](https://mjolnircore.com/matches/80a61df3-8dca-402d-bf56-af72df997e17) | 25 | 0 |
| [Dec 6 · LOK Team Slayer](https://mjolnircore.com/matches/d5dbd240-d48b-435e-ac1e-806e66afe1ac) and [WIZ Team Slayer](https://mjolnircore.com/matches/f1f67242-2307-48ba-8905-cf8850556673) | 183 | 0 |
| [Dec 6 · ZAN Team Slayer](https://mjolnircore.com/matches/e116ad38-7dae-47b1-8318-b562ff2fa1c5) and [BCK Team Slayer](https://mjolnircore.com/matches/8f523a06-6983-4d15-98f0-dbb238c405ea) | 45 | 14 (10 Elite, 4 specialist) |
| [Dec 3 · LOK Slayer](https://mjolnircore.com/matches/4d2ed4e3-a2bd-42e8-ac2b-4e026e2a5b3d), [BGL Slayer](https://mjolnircore.com/matches/867ce67f-52e9-43e8-a10e-444230fbcf9e) and [a second LOK Slayer match](https://mjolnircore.com/matches/b6f03763-ff7e-4b69-a897-f4ca7bff005f) | 77 | 0 |
| [Dec 3 · DMN Team Slayer](https://mjolnircore.com/matches/118fa405-4623-4ece-be3c-a62fb3391c26) and [UPL Team Slayer](https://mjolnircore.com/matches/7cb83034-94e8-4e92-ac33-77b00e6405ed) | 95 | 0 |

Across the 16 reports, the Lua and hub readers agreed on **589 candidates from 714 kills in 4,366 events**. There were 36 Grunt, 34 Elite and 25 specialist hints. Of these 95 sequences, 44 ended in the same millisecond and 43 ended one millisecond later. The latest end was 8 ms later. The furthest final marker was nine events after its kill. The 10 ms and ten-event limits are working bounds for diagnosis. There is no guarantee that other modes or slower hosts fit them.

For a second check, we fed the ordered combat fields into the simulated HUD once per attacking seat. With no actor data it counted zero AI kills. With a distinct simulated Grunt body attached to every candidate it counted 589. The hub accepted all 36 saved checks from those two passes. Those deliberately artificial extremes test the counting rule. The original reports cannot tell us how many of the 589 victims were encounter AI.

## Repeat the checks

Run `lua tools/tests/test_multiplayer_ui.lua` at the repository root and `pnpm exec tsx scripts/test-firefight.mts` from `hub`. The HUD harness writes a [synthetic snapshot](../hub/src/app/docs/firefight/check-example.json) in memory and compares it byte for byte with the file used by the hub. The hub tests cover boundary events, malformed inputs, same-time kills and mismatched seats, damage and modifiers.

For a live comparison, save a check after one kill, a mixed burst and an incoming death. Repeat with a named bot, then with a guest. Record the build, role, enabled interval and whether a bot roster was present alongside each file. Compare families and missing-body counters before using these hints for new features. See [the personal feed guide](firefight_feed.md#verify-a-change) for the remaining live checks.
