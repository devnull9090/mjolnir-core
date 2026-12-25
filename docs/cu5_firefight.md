# Firefight in CU5

Start with a question. To find out why six enemies survived a wave, trace the [AI director](firefight_ai.md). To find out why four victims produced one medal, trace [incidents and the HUD](firefight_hud.md). To try the same ideas in a MJOLNIR match, turn on the [personal AI feed](firefight_feed.md).

To play together on one PC, follow the [two-player split-screen guide](split_screen.md).
Local Firefight uses **Create Match → Settings → Serverless**.

[Explore the wave planner and data tables](/docs/firefight) · [Review a recorded match](firefight_match_review.md) · [Download the data](#reference-tables) · [Repeat the checks](#repeat-the-checks)

## What the evidence covers

This study compares stock Windows **CU5, Steam build 27436018, revision 1174353** against archived **CU4, revision 1121610**. The installed simulation and both chunk 600 container hashes matched the [build lock](../config/hce-build.lock.json) at revision 1174353. The [December 15 release notes](https://support.halowaypoint.com/hc/en-us/articles/56464777703700-Halo-Campaign-Evolved-Patch-Notes-December-15-2026) describe an earlier CU5 revision, 1171633. Use the exact build when comparing field layouts.

| Evidence | What it establishes | What still needs a playtest |
|---|---|---|
| Tags, settings, local map data and cooked tables | Choices, IDs, defaults, references and counts | Server availability, final random choices and spawn rates |
| Shipped HaloScript checked against compiled expressions | How the common director branches and where map scripts override it | Scheduler timing, path reachability and every engine-side adjustment |
| Cooked Unreal Blueprint control flow | Event routing, visibility checks and display inputs | Which machines receive each event in a given mode |
| MJOLNIR source, prior playtests and the Lua HUD test harness | What the existing framework consumes and what simulated inputs produce | Whether each live CU5 actor exposes enough identity at callback time |
| [Public host records and personal HUD checks](firefight_match_review.md) | Which events appear together and how often a complete sequence follows a kill | Victim identity, bot attribution and the callbacks a guest actually receives |

## What changed

| Stock evidence | CU4 | CU5 | Consequence |
|---|---:|---:|---|
| Scenario tags | 13 | 24 | Ten under `Halo1/Survival` plus a second `Solo/a30_survival`. Use full paths. |
| Survival variant rows | 7 | 16 | Nine mode IDs appear in both the Firefight custom choices and matchmaking data. Several old presets and a hill preset sit outside that set. |
| Wave templates | 31 | 48 | 18 additions and one removal. The ordinary Classic pool uses only 12. |
| Squad templates | 343 | 465 | 122 additions. Cells can condition individual reinforcements on player count or round. |
| Characters / bipeds / styles | 132 / 32 / 38 | 142 / 33 / 39 | Much of the variety comes from existing units with different tuning, equipment and tasks. |
| Formations | 4 | 7 | Adds `combat_wedge`, `points` and `spawn_linear`. |
| `survival_mode_*` signatures | 52 | 75 | 74 distinct CU5 names. Compare overloads as well as names. |
| Main / survival incident definitions | 418 / 103 | 422 / 143 | New events include creature kills and destroyed resurrectable bodies. Many familiar kill routes already existed. |
| Engine presentation rows / medals | 510 / 116 | 550 / 119 | The 40 new engine rows are skull-related. CU5 also adds Unreal medal, recap and scoring UI. |

The [CU4 engine study](engine_survival_and_ai.md) already found a Survival engine and a distinct multiplayer AI path. CU5 ships working content around that machinery. Treat the prior memory layout and [Rust model](../crates/blam-sim/src/survival/runtime.rs) as historical until checked against this revision. A script in a Survival scenario does not establish that a Forge or Megalo match can call it successfully.

The stock sandbox preset gained a built-in GUID. Its other decoded fields and the 18 multiplayer object types matched CU4. The console inventory shows no new names beginning with `forge` or `sandbox`. There is a new heavy Forge man-cannon gravlift effect. The substantial Forge opportunity is to expose the encounter data through **MJOLNIR's editor and bake**, with a separate test for each native capability.

## Public modes and local IDs

The [Firefight guide](https://support.halowaypoint.com/hc/en-us/articles/56570983494292-Firefight-in-Halo-Campaign-Evolved) describes four-player cooperation, the modes, lives and scoring. The two local selectors agree on these nine keys. A value of `-1` in the Fiesta lives field represents unlimited lives. A zero wave count on Unlimited serves a different purpose.

| Menu | Key | Starting shared lives | Local maps |
|---|---|---:|---:|
| Classic | `survival` | 7 | 10 |
| Unlimited | `survival_endless` | 7 | 10 |
| Fiestafight | `survival_fiesta` | Unlimited | 10 |
| Gruntpocalypse | `firefight_gruntpocalypse` | 10 | 10 |
| Covenantfight | `survival_cov` | 7 | 5 |
| Floodfight | `survival_flood` | 7 | 6 |
| Sacristanfight | `survival_prophet` | 7 | 5 |
| Rocketfight | `survival_rocketfight` | 10 | 8 |
| Sniperfight | `survival_sniperfight` | 10 | 8 |

The custom game data and `DA_FirefightMatchmakingMapModes` name the same nine variants. The latter contains **72 map/mode pairs**. Cesspool has four, Plague Ship five, Backshore seven and the others eight each. The map's faction mask and this list answer different questions. For example, A30 defaults to Covenant yet has a Floodfight entry. Keep both inputs. The service can change availability.

### Map names and scenario paths

Use the full `Halo1/Survival` path, especially for A30. The names below are the working crosswalk between the public map list and the local scenario identifiers. Script names and level names can differ from both. The [scenario table](/docs/firefight#scenarios) keeps the raw identifiers and all nine mode columns.

| Map | Scenario leaf | Default faction mask | Areas | Firing positions | Tasks |
|---|---|---|---:|---:|---:|
| Zero Four | `a30_survival` | Covenant | 56 | 1,667 | 75 |
| Touchdown | `sur_b30_backshore` | Covenant | 86 | 1,794 | 72 |
| High Roads | `sur_two_bridges` | Covenant | 57 | 1,833 | 47 |
| Backwater | `sur_c10_night` | Covenant, Flood | 21 | 1,011 | 33 |
| Ziggurat | `sur_ziggurat` | Covenant, Flood | 60 | 2,013 | 73 |
| Cesspool | `sur_cesspool` | Flood | 41 | 1,137 | 57 |
| Plague Ship | `sur_plagueship` | Flood | 57 | 1,107 | 52 |
| Salvation | `sur_e10_dockingbay` | Prophet | 107 | 1,987 | 41 |
| Convict | `sur_e20_breakout` | Prophet | 99 | 1,782 | 41 |
| Deliverance | `sur_deliverance` | Prophet | 48 | 1,833 | 47 |

## Changes that affect tooling

* The [CU5 schema](../defs/hce/tag-definitions.json) doubles the wave specification limit from 16 to 32. The row is still 40 bytes, but the dropship flag is at 32, weight at 34, min/max at 36/37, placement at 38 and campaign team at 39. The old enum order changed. Use named fields and build-specific definitions.
* CU5 adds the four-argument `(long, ai, short, team)` overloads to both wave placement calls. The [recovered script corpus](../defs/hce/scripting.json) has 22 static uses of each across 11 scenarios including the extra A30. The compiled sites give no execution frequency. Old overloads are still present.
* The [console inventory](../defs/hce/console.json) marks `survival_mode_get_wave_squad_name` and `survival_mode_override_wave_squad_type` as probable stubs. Use the actual handle and registry data for inspection. The hill, boon and bane enable functions are boolean queries. `survival_mode_free_respawns_enable(boolean)` is a setter. A compiler accepting a name does not prove the function works.

For a compatible reader, key off the build and field names. Preserve unknown enum values when displaying a row. On a later patch, recheck the aliases, limits, player bounds, team order and placement flags before exporting any authoring data.

## Where Forge fits

Start with [the two-site example and encounter validator](firefight_encounters.md).
It checks the inputs a map author controls and compares them to the baked AI record.

* **Compile authored sites.** [The level baker](../crates/blam-cli/src/level.rs) already converts labelled cylinders and spheres in `level.blam.objects` into task areas. [The level format](level_format.md) supports zones, firing positions and AI objectives. Map saved Forge labels, order and bounds to a validated site, hold area, reinforcement route, fallback and optional transport staging area. Start with pre-baked sites. Moving a live marker cannot create navigation by itself.
* **Validate before play.** Require appropriate pathfinding and hint data, navigable firing positions, team and filter matches, sufficient compatible sites, a reachable fallback and an exit or timeout for transports. Report unusable combinations in the editor. A map has 21–107 authored areas in this sample. The existing baker's 32-area budget needs a smaller choice of sites or a redesigned allocation.
* **Reuse the host simulation.** [Pelican Warfare's runtime](../native/lobby/warfare_runtime.h) already checks live squad counts, reuses empty pools and issues placement, task and boarding commands. Generalize that path to drive a small subset of the measured wave rules. [The Lua encounter helper](../mods/MJOLNIRLevelLoader/Scripts/ai_encounters.lua) updates bookkeeping when it sends commands. Its cached count cannot detect ordinary combat casualties. Use simulation counts and one authoritative director. Never run the native Survival director and a custom director over the same groups.
* **Keep AI allegiance separate from the scoreboard.** The campaign team determines hostility, and the multiplayer seat determines scoring and presentation. Respect the existing Covenant-side conflict guard and test allied, hostile and neutral actors. [The bot notes](bots.md) explain the current mapping limits.

A useful first test is a labeled hold area with a ground reinforcement route and an alternate position. Repeat the bake on a second map with different navigation. Only add a transport after the ground version can recover from a blocked route. [Pelican Warfare waves](pelican_warfare_waves.md) describes the separate problem of bringing dead players back together.

## Reference tables

The CSV files contain derived metadata and reference names. No game scripts, textures, audio or packaged assets are included.

| File | Rows | How to read it |
|---|---:|---|
| [Scenarios](/firefight/cu5/scenarios.csv) | 10 | AI authoring counts, team mask and membership in the local map/mode data. |
| [AI tasks](/firefight/cu5/ai-tasks.csv) | 538 | [Trace a task to its root](/docs/firefight#tasks). Parent indices are local to one of 12 map objectives. Area references can overlap. |
| [Wave pools](/firefight/cu5/wave-pools.csv) | 179 | One row per specification across the 14 mode-referenced tags. Join to cells by `squad_tag`. |
| [Squad cells](/firefight/cu5/squad-cells.csv) | 521 | One row per cell. The `xN` beside a choice is its chance weight. Use the count columns for quantity. Bounds are raw. |
| [Characters](/firefight/cu5/characters.csv) | 37 | Direct character choices from those cells. Empty values mean no local field or block, so inspect the parent before inferring zero. |
| [Incidents](/firefight/cu5/incidents.csv) | 396 | 332 responses with an explicit Firefight mode bit plus 64 named definitions with zero responses for context. The latter are not assumed to fire. Predicates and execution need separate verification. |
| [HUD lookup](/firefight/cu5/hud-lookup.csv) | 242 | Exact keys for 39 units, 84 damage sources and 119 medals. Join `medal` to the medal row key. Preserve the key even when icons coincide. |

Join tasks on `scenario + objective + task_index`. Join the wave's `squad_tag` to all of its cells. Split each character choice into the name and its trailing weight, then join the name to `character`. For an incident, retain the source, definition and response indices together. Several responses can share one incident or one medal. A response at index `0` exists. An empty response field means there is no row.

## Repeat the checks

The comparison used the MJOLNIR CLI to read stock Windows containers only. An unfiltered listing also included mod scenarios. Exclude those containers when comparing stock builds. A clean stock index gave 12,428 tags. The CU4 reference gave 12,292. The simulation SHA-256 begins `5A4F430A1514BD7A`. The CU5 source verification compared 4,070 scripts across the ten scenarios. It reported 3,934 matches, 53 desugared conditions and 83 differences. Of those, 78 were quoting differences and five paired a stub with a map-specific static definition. The study cross-checked the central spawn, threshold, resurrection and event logic against compiled Cesspool expressions. Verification did not produce a perfect round trip.

To spot-check, use the current checkout's definitions, a CLI with `script`, `values` and `ue disasm`, and set `HCE_PAKS` to the stock-only directory. The script verifier returns a nonzero exit status for the differences above.

```powershell
mjolnir list --paks $env:HCE_PAKS --group scenario --limit 50
mjolnir script --paks $env:HCE_PAKS --tag /Survival/ --verify --show 100
mjolnir script --paks $env:HCE_PAKS --tag /Survival/sur_cesspool --decompile survival_wave_spawn
mjolnir values --paks $env:HCE_PAKS --group wave_template --tag /initial-wave_template --elements 32
mjolnir values --paks $env:HCE_PAKS --group squad_template --tag /sq_surv_cov_grunts_tier1-squad_template --elements 10 --depth 6
mjolnir values --paks $env:HCE_PAKS --group incident_globals_definition --tag /survival_game_incident- --elements 1000 --json
mjolnir ue disasm --paks $env:HCE_PAKS --package BPC_MeteoriteIncidentHandlerComponent --export HandleHudDeathMessage
mjolnir ue disasm --paks $env:HCE_PAKS --package WBP_DeathRecap_Panel --export GetMostDamageSource
mjolnir ue disasm --paks $env:HCE_PAKS --package WBP_Firefight_MainPanel --export HandleEnemiesLeftChanged
```

The HUD lookup comes from the cooked name maps and serialized DataTable rows of `DT_HudData_UnitTypes`, `DT_HudData_DamageReportingTypes` and `DT_Medals`. Checks covered row counts, row boundaries, numbered names, soft references and the installed texture inventory. Map and mode pairings come from the repeating map-name, mode-name and weight records in the local data asset. These are build-specific reads. Recheck them after a content update.

## Live checks still needed

| Test | Pass condition |
|---|---|
| One human kills a regular AI, a registered bot and another human | Three distinct victims. Only the eligible PvP events affect PvP totals. Inspect which AI fields survive at capture. |
| Four enemies die to one explosion, then a late medal arrives | Four victim lives, one feed line per viewer with the highest tier, each medal once in the earner's row, no duplicate scoring. Queue overflow is observable. |
| One attacker breaks shields and another kills the player | Recap distinguishes final blow and top damage. Equal-total case is tested separately. Toggle scoring and compare callbacks to visible UI. |
| Flood carrier dies, swarm appears, a body reanimates | Swarm cannot hold the wave open. A revived non-swarm actor can change progress and count as a new life. |
| Repeat on a second map with a transport | Incompatible squads stay on the ground. Crew and surviving allies cannot stall progress. A destroyed or stranded transport has a defined outcome. |
| Compare host, guest and film, then restart the map | Determine event visibility empirically. One authoritative result survives duplicate local events. No cross-match or playback credit. |

Use supported MJOLNIR test sessions for the custom path and ordinary clean gameplay or Theater for visual comparisons with stock Firefight. Native Firefight support for arbitrary custom maps, full AI event replication and an exact score formula remain unverified.
