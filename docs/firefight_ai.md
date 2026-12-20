# Firefight AI, wave selection and reinforcement timing

A Firefight wave can end with six enemies alive. The director asks how many more non-swarm enemies must die before it can advance. The map decides where squads can enter, tasks decide where they pursue or hold, and a character's style controls how it fights.

[Try the wave planner](/docs/firefight) · [Inspect map tasks](/docs/firefight#ai-tasks) · [Calculate progress](/docs/firefight#progress) · [Build and evidence](cu5_firefight.md)

## How Firefight AI picks a wave

The [official guide](https://support.halowaypoint.com/hc/en-us/articles/56570983494292-Firefight-in-Halo-Campaign-Evolved) documents four-player Firefight, ten maps and nine modes. In Classic a set contains three rounds of five waves, followed by a timed bonus. That explains the apparently odd **16** in the `survival` variant's wave count. The script increments its completion counter again after the bonus. Unlimited uses zero for the count, Fiesta has −1 shared lives, and Gruntpocalypse uses five waves. The shipped Classic key is `survival`. Selecting the older `firefight_classic` by its name would select a different configuration.

### 1. Select an encounter

1. **Rules.** `game_engine_settings_definition` (`wezr`) selects the round, permitted team, skull selection, lives, dropship preference and pool. In `survival`, the initial pool is `initial_wave`. Primary and boss stages choose among five alternatives each. The bonus uses `bonus1`. A suffix such as `primary4` identifies a pool alternative. Wave order is a separate field.
2. **Resolve the name.** `firefight_globals` (`smdt`) maps 48 strings to wave tags. Two important aliases are `initial_wave → initial` and `bonus1 → bonus`. Its other data includes co-op spawn settings and 56 skull incidents.
3. **Choose the faction.** Scenario mask, variant team and map script all matter. `prophet` is the Sacristan team in these pools. The shared selector remembers repeated teams and passes an exclusion on the next selection. Backwater requests Covenant for the first two waves if permitted. Ziggurat requests it for the initial wave. Deliverance also explicitly allies Covenant and Prophet in both directions.
4. **Choose legal squads.** Each `wave` specification references a `sqtm`, a team, a placement category, spawn bounds, weight, conditions and a dropship exclusion. All 177 standard rows have weight 1. Difficulty, min/max, available sites and the cells inside the chosen squad still differ. A zero in a bound is preserved as authored. Its exact sentinel behavior needs a runtime test.
5. **Populate the cells.** A squad cell has a normal count, a swarm count, its own conditions and weighted character and weapon choices. The character points to its parent, biped, style, combat parameters and metagame bucket. Individual choices also support conditions. Read those before generalizing the sample.

**Worked example.** `initial_wave` row 0 selects `sq_surv_cov_grunts_tier1`, a Covenant light-infantry squad. The ungated cells request two minor Grunts, a Jackal and a major Grunt. A 3–4 player cell adds a Spec Ops Grunt. A separate round 2–4 cell adds an Elite. The minor Grunts have plasma pistol and Needler weights 5 and 3. The same entry can therefore request four, five or six bodies before any engine adjustment. A fixed “five squads equals twenty enemies” budget would fail immediately.

| Scope | Wave tags | Specifications | Unique squads | Cells |
|---|---:|---:|---:|---:|
| Classic selection including bonus | 12 | 177 | 109 | 514 |
| Union across the nine menu modes | 14 | 179 | 111 | 521 |

The extra pools are `grunts` and `sentinel`. Fiesta includes the Sentinel option in round one's primary choices and lists four boss alternatives. Across the union, **129 cells** carry the 3–4 player condition. The 37 direct character references cover 16 starting weapon tag names. These are possible choices, including alternatives within the same cell. Map extras, crew and later weapon pickups have separate sources.

### Follow one selection through the planner

1. Select `initial_wave`, Covenant, Normal, one player and round one. Open row 0. The three unconditional cells request four ordinary bodies.
2. Change the party to three players. Cell 0 adds a Spec Ops Grunt. Keep three players and advance to round two. Cell 2 brings the total to six. Copy the [six-body plan](/docs/firefight#planner?players=3&round=2) from the address bar to share it. Choose **Inspect cells** to follow a character into the data browser. Return to **Wave planner** and select one player in round two to see five bodies.
3. Switch to Flood and enable the dropship filter. The empty result follows from the exclusion on every Flood specification. Clear the filter to inspect the ground candidates. A passing dropship filter still requires a compatible map, ship and loadable squad.

The planner treats `(0, 0)` as no range restriction, reads positive bounds inclusively, uses one-based rounds, and treats an absent difficulty mask as unrestricted. It evaluates specification and cell conditions separately. Those are planning assumptions. It preserves the raw min/max fields, choice weights and upgrade policy. Engine selection, individual choice conditions, crew, transport capacity and preference overrides can change the result. A cell's `x5` weight does not create five enemies.

### 2. Place squads and choose what they do

The ten Survival scenarios carry byte-identical copies of four common source files, one each for the director, audio, hills and ordnance. Map scripts bind the local objective, spawners, survivors, bonus area, side events and transport routes. The common director resets the objective, requests a number of squads, places them, waits for progress and migrates survivors.

| Stage | Observed behavior | MJOLNIR implication |
|---|---|---|
| Initial setup | Establishes allegiances and requests 40 full-detail AI. `cs_lod` can force full detail on specific task actors. | Full-detail budget and hard population cap are different quantities. Measure both. |
| Requested squads | Defaults to 5 for 1–2 players and 6 for 3–4. Touchdown (Backshore), Salvation (Docking Bay) and Ziggurat request 6 from two players. Deliverance subtracts one. | Scale at both wave and cell levels. A map override can materially affect the budget. |
| Direct placement | The four-argument `ai_place_wave` receives a wave handle, map AI group, count and team. | The group is a set of authored placement opportunities. It cannot be replaced with a position. |
| Transport | Requires an enabled map transport, a variant dropship request and `ai_wave_compatible_with_dropship`. It uses `ai_place_wave_in_limbo`, loads eligible squads and releases the ships. | Keep staging and ground locations separate. Exclude empty squads and those already in a fireteam. |
| Objectives | Task gates, priorities, capacities, group filters, area references, follow modes and command scripts distribute the attack. | Bake alternatives for pursuit, holding ground, side attacks and cleanup. Let the simulation run movement and combat. |

All **69 Flood specifications** in the standard set block dropships, as does the one Sentinel specification. The 53 Covenant and 54 Sacristan rows do not carry that exclusion. Backshore has six limbo-only squads and eight that prohibit limbo. The initial Flood Marine row uses a *flying vehicle* placement filter despite referencing infantry. Interpret that field as a site compatibility key. Inferring the enemy type from it would produce false labels.

**Why the AI keeps moving.** The ten scenarios contain 538 tasks, including 144 with player follow, 29 with player-front follow and 176 with the flag named `magic player sight`. These categories overlap. The maps have 632 areas and 16,164 firing positions in total. Each has one AI zone and one hint block, with one to three pathfinding blocks. The totals describe authored data. Occupancy varies during a match.

### Reading the task tree

Open the [AI task tree](/docs/firefight#tasks) or choose **Trace task** on a row in the [task reference](/docs/firefight#ai-tasks). A task belongs to one objective on one map. The link keeps all three identifiers. Zero Four alone has two objectives with their own task #0. Even names can repeat inside an objective.

Start at the selected task and follow each parent. Check the permitted group, filter and area count before interpreting priority. Priority alone cannot put a squad on a task that excludes it. Compare tasks under the same parent first. The viewer keeps the authored row order. A capacity pair of `(0, 0)` is shown literally because the table does not resolve its runtime meaning.

All 538 rows resolve to a root within their own objective. Across 12 objectives, 76 tasks have no parent, 160 have children and 378 have no children. Of the 149 rows with a `gate` flag, four have no children. Conversely, 15 parents have no gate flag. Build the tree from the parent field. Counting flags or interpreting an empty area list alone gives a different result.

| Trace | What to compare |
|---|---|
| [High Roads · Sentinel pursuit](/docs/firefight#tasks?map=sur_two_bridges&objective=obj_two_bridges_survival&task=18) | Under #17, hero follow #18 has priority 100 and capacity `(0, 1)`. The sibling gate #19 has priority 99 and `(0, 6)`. Fallback #22 has priority 98. Hero follow calls `survival_sent_hero_refresh` on exhaustion. |
| [Cesspool · main follow](/docs/firefight#tasks?map=sur_cesspool&objective=obj_sur_cesspool&task=27) | Walk up from #27 through #26 and #24 to #20. The top gate specifies group #2. The Sentinel task references nine areas. Its sibling #28 references 32. Both have the same capacity and refresh callback. |
| [Ziggurat · backup route](/docs/firefight#tasks?map=sur_ziggurat&objective=obj_ziggurat_survival&task=66) | One of four six-level paths. Follow #28 → #46 → #47 → #64 → #65 → #66. Select #64 to compare the right and left gates. Both have capacity `(0, 6)`, under a parent with `(0, 12)`. Adding parent and child capacities would count the same branch twice. |

On Cesspool, the main follow task has priority 99, capacity 0–4 and 32 area references. The hero follow task has capacity 0–1. A separate carrier task filters for carrier forms. When pursuit tasks exhaust, map callbacks wait and reset them. With ten or more non-swarm actors in the main group the shared wait samples 20–30 seconds on Normal, 10–20 on Heroic and 5–10 on Legendary. Below ten it waits 30 script ticks. The hero callback waits twice. This is a concrete way to change pressure without increasing movement speed or forcing every actor to chase every frame.

Open the [Cesspool `main_follow` tasks](/docs/firefight#ai-tasks?q=sur_cesspool%20main_follow). The Sentinel-specific task has priority 100, and the regular task has 99. Both call `survival_refresh_follow` on exhaustion. Compare [the `hero_follow` group](/docs/firefight#ai-tasks?q=sur_cesspool%20hero_follow) with its one-slot capacity and `survival_hero_refresh_follow`. Some tasks have zero areas because their job is to gate other tasks. A common design for a custom map is one broad pursuit task, a limited high-priority flanking task and an overflow task with a route back to combat.

For an encounter of your own, specify which branch a squad can enter, how many can take the narrow route, and what releases them when their job runs out. The [encounter checker](firefight_encounters.md) can verify authored holds and baked squads. A successful bake still needs a navigation and exhaustion test in the map.

### 3. Decide when reinforcements arrive

The key value is **enemies left until the next wave**. The script counts non-swarm actors in the current and remaining groups, then adds each of four transport groups after subtracting the crew allowance and clamping each contribution to zero. It subtracts the wave threshold and clamps the result to zero again. The HUD receives that last number.

| Difficulty or override | Ordinary threshold | Before boss | Boss |
|---|---:|---:|---:|
| Easy / Normal | 6 | 3 | 0 |
| Heroic | 6 | 4 | 0 |
| Legendary | 6 | 6 | 0 |
| Map requests minimum, as on Deliverance | 3 | 3 | 0 |

For example, 12 counted enemies on a normal opening wave leave **6 to kill**. At six survivors the progress requirement is met. Those survivors can migrate into the next wave. The script also waits on transport state, and on hill capture for a hill boss. A full bar does not guarantee the next spawn is immediate.

### Work through a transport example

Suppose nine current enemies and two survivors are on the ground. Two transports contain five and one counted occupants, each with a crew allowance of two. The ships add three and zero respectively. With an ordinary threshold of six, the HUD has **eight left**. Subtracting a pooled crew allowance would incorrectly produce seven.

```text
ship contribution = sum over ships of max(0, counted occupants - that ship's crew allowance)
counted enemies   = current non-swarm + remaining non-swarm + ship contribution
left to advance   = max(0, counted enemies - threshold)
```

If a wave first shows eight left, reaches two, then gains two reanimations, the target goes from 75% to 50%. If a later reinforcement raises the remaining count above eight, the newly observed maximum becomes the denominator. A new wave starts a new peak. The [progress calculator](/docs/firefight#progress) lets you reproduce both cases and alter each of four transports independently.

### Cleanup, timing and bonus play

* Below seven, cleanup activates for current, remaining and bane groups. The end-of-round path can emit 5, 2 and 1 remaining incidents. Simultaneous kills can skip announcements. A mod should read the count directly.
* The main panel tracks the highest remaining count seen in the wave. Outside bonus play it targets `1 − remaining / peak` when the peak is positive. Reanimation can reduce displayed progress. Reset the peak at the wave boundary.
* Flood reanimations go to the remaining squad. The script can suppress infection by phase and refreshes non-swarm target markers when the count rises late in a fight. Never use the number of corpses, spawned actors or feed entries to decide completion.
* The normal inter-wave delay field defaults to 4 seconds. Touchdown (Backshore) sets 6, Backwater and Zero Four set 3, and Cesspool and Plague Ship set 0. The sleep is conditional. The older difficulty timer helpers are commented out at startup. Between ordinary rounds the scheduled delays are 5, 4.5 and 20.5 seconds for weapon refresh, skull application and the remaining wait.
* The shared life routine respawns dead players and adds one life per player when limited and below the maximum. The Classic preset starts at seven, lists a maximum of 20 and requests one random skull from Tough Luck, Catch or Fog in the first round. Its 60-second bonus uses a separate timer, free respawns, a refill test at 20 or fewer counted actors and cleanup without statistics. Unlimited continues into another set.

Source landmarks in `global_survival.hsc` are lines 150–203, 284–376, 496–621, 658–681, 692–984, 1006–1120, 1375–1458, 2240–2249, 2372–2432 and 2497–2666. See also `sur_d20_cesspool.hsc` lines 91–109 and `WBP_Firefight_MainPanel.HandleEnemiesLeftChanged`.

## Enemy variants and map events

The [official enemy names](https://support.halowaypoint.com/hc/en-us/articles/56570983494292-Firefight-in-Halo-Campaign-Evolved) below are matched to the closest stock characters by equipment, stats, style and squad usage. A recap bucket alone cannot identify a specific variant.

| Enemy and candidate tag | Measured difference | Reuse |
|---|---|---|
| Vanguard Carrier · `flood_carrier_fast` | Speed scale 1.62 vs 1.0, melee consideration range 12 vs 6, abort range 18 vs 7, Normal body 35 vs 50, Legendary body 95 vs 110. Base 15 vs 10 points. | A fast, fragile flanker. It still uses the Carrier style. |
| Feral Jackal · `jackal_specops` | Jackal biped and sniper parent, Skirmisher style, plasma rifle cells, grenade dive chance field 0.8, Normal body 60, specialist worth 35. | Keep biped, style, held shield model and vitality separate. The absence of a handheld shield does not imply a zero shield vitality field. |
| Floodified Zealot · `floodcombat_elite_shielded-zealot` | Normal body/shield 80/180, Legendary 95/280, hero worth 150. The new style adds shield-depleted, shield-down, proximity berserk and cornered charge behaviors. | A major-enemy ping override and a distinct character make a useful high-threat target. The generic recap still groups it with Flood Elites. |

**Situational reactions.** The Carrier's stimulus responses map `tower_jump` and `carrier_prox_berserk` to two other character profiles. The Flood combat base maps `survival_berserk` to a berserk profile. A tank also has a tower-jump override. Nine scenarios contain AI cues, including tower jump. Some cues are not initially placed. Follow the map cue, character filter and stimulus override together before asserting a reaction can fire.

**Boons and banes.** The generic director has a pausable event timer and separate enable queries. The map decides which events can run. Cesspool sets a 45–90 second roll interval, can request another roll on a standard wave and renews surviving support Marines. Deliverance can send Johnson or Williams as a boon and choose snipers or a Grunt surprise as a bane. A custom encounter can reserve a separate group for these events so a surviving side objective does not block the main wave.

There is a subtle interaction in the compiled `survival_roll_boons_and_banes`. The two comparisons use the same roll and independent branches. With Cesspool's configured 30 and 100, a roll of 20 can request **both** callbacks. Map readiness and spawn checks still apply. Treat these values as thresholds. Both events can pass on the same roll.

**Hill mode.** The `survival_hill` variant, a progress widget, a navpoint and compiled hill logic exist. `global_survival_hill.hsc` limits the next index to the last non-boss wave below a 75% defender capture fraction, then requests the boss. Shared code also waits for capture at the boss. This suggests a useful cooperative hill rule. Neither menu data set lists it among the nine modes. Generator, Versus and Score Attack rows likewise do not prove supported launch paths.

## Designing a cooperative encounter

Use a host-owned director for wave selection, transitions and casualty counts. Give it separate groups for active enemies, carryover, transport staging, friendly support and temporary threats. Keep entity placement and tactical movement in the simulation. On each transition, publish a new wave ID, the active objective and the current progress count. A local HUD can animate between updates.

| When | Check | Recovery to design |
|---|---|---|
| Before placement | Compatible site, faction, filters, available pool, firing positions and navigation | Skip an unusable site. Report a pool with no candidates. |
| During staging | Live passengers, valid route, reserved crew, departure and unloading | Reassign survivors or safely retire a stranded group after a bounded wait. |
| During pursuit | Task capacity, exhaustion, remaining and revived enemies | Refresh or choose a fallback task while preserving normal AI perception. |
| At wave change | Remaining count, transport state, optional hill objective | Migrate survivors once. Keep side-event groups out of the progress calculation. |
| At bonus end | Timer, cleanup and team lives | Reset the wave peak, bonus state and temporary spawn rules. |

These are implementation recommendations. MJOLNIR's [existing bot tasks](bots.md#places-to-hold) and [Pelican Warfare runtime](../native/lobby/warfare_runtime.h) are concrete starting points. [The CU5 comparison](cu5_firefight.md#where-forge-fits) explains the relevant limits. A complete native Survival match on an arbitrary Forge map still needs a separate feasibility test.
