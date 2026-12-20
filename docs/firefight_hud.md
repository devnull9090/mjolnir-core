# Firefight kill feed, death recap, medals and scoring

When one rocket downs four enemies, the useful count is four victim lives. A medal can arrive later, a popup can combine points and a banner might name only a teammate. CU5 gives each of those jobs a different input.

[Look up an incident](/docs/firefight#incidents) · [Find a HUD key](/docs/firefight#hud-lookup) · [Use the personal AI feed](firefight_feed.md) · [Build and evidence](cu5_firefight.md)

## What the kill feed actually receives

CU4 already had an incident dispatcher, kill telemetry and four audience routes. CU5 adds distinct handling for Firefight events, HUD death banners, death audio and earned medals. The inspected Blueprint has no single callback that names every AI casualty. The useful data arrives through several paths.

| Source and concrete entry point | Observed behavior | Recommended consumer |
|---|---|---|
| `BlamIncidentSubsystem.OnIncident` → `BPC_MeteoriteIncidentHandlerComponent.OnIncident_Event` | Both `kill` and `kill_betrayal` branch to `HandleKill`, which builds telemetry. The helper reads actor identities, locations, team relations and damage info if available. | Snapshot a combat event immediately. Do not send telemetry or depend on its routing. |
| `death` → `HandleHudDeathMessage` | Requires valid game info, engine type 4 and a player state for the effect index. Formats `survival_player_died` with the victim's name and posts a banner. | A teammate-down message. It cannot supply a weapon, killer or arbitrary AI victim name. |
| `BP_MeteoriteHUD.UnitAttackerDeathEventDelegate` | `OnUnitAttackerDeathEvent` goes through `IsScoring`, which tests valid game info and `bScoringEnabled`. `ShowDeathInfoWidget` passes `KilledBy` and `DamagedBy[]` to the recap. | Explain the local death and major damage sources. Test which modes and machines see it before general use. |
| `BlamIncidentSubsystem.OnMedal` → `OnMedal_Event` | Resolves `MedalName` against `DT_Medals` for the local earner. In film playback it compares the viewed player. `WBP_HUD_Main` gates medal visibility on the Survival or scoring HUD. | Record awards by earner, separate from which widget displays them. Never credit a replay to the live match. |
| `HudDataAssetMetagameState` | The main panel listens for player score and multiplier. `WBP_Firefight_FloatingScore` listens for `ChangedMetagamePlayerTransientScoreDelegate` and displays nonzero updates, including negatives. | Use authoritative totals for the scoreboard. A transient value may combine awards. Never sum repeated popups as kills or totals. |
| Generic incident handling | `HandleHudBannerMessage` looks up `DT_IncidentBannerMessages` by incident name. `HandleFirefightEvents` separately forwards the name and Survival state to `WBP_HUD_Main.PostFirefightEvent`. | Deduplicate presentation per audience. Preserve the underlying incident even if no banner appears. |
| `HudDataAssetSurvivalState` and the HUD | Delegates cover set, round, wave, lives, bonus flag and timer. The main panel binds `ChangedSurvivalEnemiesLeftUntilNextWaveCountDelegate` on the HUD. | Drive a wave strip from state changes. The stock boss announcement tests zero-based wave index 4. |

## Reading a death recap

The recap is the most useful discovery for AI attribution. `WBP_DeathRecap_Panel.GetMostDamageSource` chooses the largest **body plus shield damage** among contributors. The panel shows it alongside the killer only if that sum reaches **0.5** in the stored units and differs from the killer's sum. `BPFL_DeathInfo_Utils.IsSameDamage` compares numeric totals, so two attackers with equal damage can collapse. This is a display rule. Keep contributor identity and assist credit separate.

Consider a final attacker that dealt 0.25 and an earlier contributor that dealt 0.35 to shields and 0.30 to the body. The contributor's total of 0.65 clears the extra-entry threshold. If each attacker had contributed 0.65, the numeric equality check could hide the other entry. A mod storing contributors should keep their identities even if it draws only one.

### Which assets to use for names and icons

* `WBP_DeathRecap_Entry.SetData` reads `DamageReportingInfo`, `BucketType`, `DamageOwnerPlayerState`, `BodyDamageInflicted` and `ShieldDamageInflicted`. `BPFL_DeathInfo_Utils.GetUnitData` prefers a valid player name and uses the metagame enum name for AI. `GetDamageTypeData` uses the damage gameplay tag. In a mod, keep a custom label or glyph available for every unresolved key.
* **39 unit rows → 38 icon assets.** Blam `jackal` corresponds to the Unreal enum suffix `Jackel`. `FloodCombatHuman` and `FloodCombatElite` share a label key but have different icons. There is no matching Flood Combat Brute row here. A unit bucket is a category. Keep its key separate from identity and player index.
* **84 damage rows → 47 icons.** `MarksmanRifle` and `BattleRifle` both resolve to the Battle Rifle label and art. Six keys use the unknown icon. Keep the original tag alongside the display mapping.
* **119 medal rows → 106 textures.** All 119 simulation medal IDs matched HUD rows, including numbered Unreal names. Five point to `T_Medals_Undefined`. All 77 distinct medal IDs in explicitly Firefight-enabled responses resolve to non-placeholder references. The banner table contains 165 rows. Use installed soft references when available and retain MJOLNIR's own art for custom events.

The texture column in the [lookup table](/docs/firefight#hud-lookup) records object names. Resolve the appropriate asset on the user's installation. Unit portraits live under `/Game/UI/Hud/DeathRecap/Textures/UnitTypes/`, damage art under `/Game/UI/Hud/DeathRecap/Textures/DamageTypes/` and medal art under `/Game/UI/Hud/Medals/Textures/`. A shared icon says nothing about the number of kills. A missing icon should leave the label visible.

## Why counting lines gives the wrong result

The simulation separates raw incidents, their response conditions, medal IDs and engine presentation events. The same raw incident can select different responses by match type. The Unreal component also has direct handlers that do not require an engine presentation event.

| Example | Authored consequence |
|---|---|
| `kill` and `headshot_kill` | The generic kill event has killer, victim and two team routes. Headshot suppresses those ordinary routes and ordinary medal display, while retaining the distinction between display and statistics. This can still represent one death. |
| `multikill_x2` | Firefight event `ff_multikill_x2`, award `medal_multikill_2`, cause-player string `flavor_multikill_2`. Three IDs for one award. |
| `rocket_5x`, `fuelrod_5x`, `beamrifle_5x` | Each awards a medal with a blank engine event field. The beam rifle response suppresses the sniper award's display and stats. |
| `survival_10_in_a_row` | Counts ten kills since death, awards `ff_medal_kill_spree_10` and suppresses the ordinary ten-kill award. The 11–19 aura has no presentation response. |
| `survival_500_in_a_row` and `survival_1000_in_a_row` | CU5 equality predicates use **250 and 500** respectively. The names and some aura bounds retain older thresholds. Read the predicates and test boundaries before writing a scoring model. |
| `creature_kill` and `resurrectable_body_destroyed` | Both have zero response rows. Track separately until a trace establishes how they relate to ordinary kills. |
| `survival_reinforcements`, `survival_end_round`, `survival_end_set`, `survival_awarded_weapon` | The main HUD switches on these names for boss, countdown and intermission presentation. The 5/2/1 remaining events target the player campaign team. |

### Trace a double kill

Search for `multikill_x2`. In the main incident table, definition 176 has Firefight responses for the public and matchmaking path and the custom game path. Keep the response number when comparing routes. Look up `medal_multikill_2` in the medal table to get `T_Medals_Kills_DoubleKill`. The incident name, engine event, string ID and texture are useful search terms for different stages of the same event.

A second comparison is `headshot_kill`. The response targets the ordinary `kill` with mask `0x1f`. The sniper headshot response targets `headshot_kill` with `0x3f` and `kill` with `0xf`. A suppression changes what can be shown or credited. Deleting all records of the underlying death would also erase the identity needed for attribution.

The [incident table](/docs/firefight#incidents) contains 332 responses with an explicit Firefight bit and 64 no-response definitions for context. Read the match flags as well as mode flags. A blank engine event can coexist with a medal. An empty response index means no response exists in the definition. The scope excludes responses without an explicit Firefight bit. The table alone cannot prove whether an incident actually fires.

## Score and award timing

The local globals give a **3 s** campaign/Survival multikill window versus **4 s** for multiplayer, a 0.3 assist damage threshold, 0.4 assist fraction and 3 s transient score time. Base scores include Grunt 10, Elite 50, Elite General 200 and Hunter 250. A Ghost awards 200 with a rider condition. The Infection Form's creature tag carries one point while the character bucket is zero. Score needs the correct object type and rules.

**Unresolved multiplier.** The installed metagame difficulty rows read 0.75, 1, **2.0**, 4. The [official scoring guide](https://support.halowaypoint.com/hc/en-us/articles/56570983494292-Firefight-in-Halo-Campaign-Evolved) lists Heroic as **2.2**. A headshot style field is 1.1, but those numbers alone do not explain the discrepancy. Compare a plain kill and a headshot against the same enemy with the same skulls while logging displayed multiplier and score deltas. Read the game's total until stacking and rounding are proven.

Official [challenge progression](https://support.halowaypoint.com/hc/en-us/articles/56548299427220-Halo-Campaign-Evolved-Firefight-Challenges) and Service Record statistics are separate from MJOLNIR observations. The personal feed neither reports awards to those systems nor calculates a Firefight score.

## Applying this to MJOLNIR

[The HUD listener](../mods/MJOLNIRHud/Scripts/main.lua) already reads incident name, cause and effect indices, actors, damage tag, modifier and custom value. It activates for recognized LevelLoader matches, discards entries beyond a 64-item queue and resolves registered bots before retiring seats. Its kill scoring rejects negative victims. The [native medal filter](../native/lobby/medals_core.h) intentionally excludes unseated AI to keep PvP clean. An earlier Pelican Warfare sample recorded an effect index of −1 on 62 of 74 wave kills. The [prior CU5 playtests](cu5_multiplayer_ui.md) also found medals can arrive after the kill.

The [personal feed](firefight_feed.md) uses the local actor during the incident and a family name confirmed by a short allowlist. The stock `KilledBy` and `DamagedBy[]` callback remains a research target. A presentable local killer row requires much less evidence than a reliable host ledger or a multi-attacker recap.

| Fact to retain in a future host ledger | Why it matters |
|---|---|
| Match, simulation tick, victim object handle and generation or spawn serial | Distinguish two victims in one tick and a new life after resurrection. Keep an unresolved life unknown. |
| Cause and effect seats, campaign allegiance and multiplayer team | Preserve registered bots and players. An unseated Marine might be friendly. |
| Damage tag and modifier, death source and contributor list | Keep the killing blow separate from the largest damage contribution. |
| Incident, response, audience, earner and award time | Join a late medal only with evidence. A missed medal animation cannot erase a kill. |
| Authoritative total, transient score, multiplier and wave ID | Replay transitions and score deltas without counting transient displays twice. |

The [announcer](../mods/MJOLNIRLevelLoader/Scripts/announcer.lua) already leaves six previously doubled lines to CU5. Prefer one display and audio owner per audience. Preserve other listeners when attaching to a shared delegate. Before relying on recap or score events, compare a host, guest and viewed Theater player with scoring enabled and disabled. Include a mixed AI and bot encounter, equal attacker totals, an environmental death and a reanimated Flood form.

See the [multiplayer HUD review](cu5_multiplayer_ui.md) for the existing player path and [Firefight AI](firefight_ai.md) for the reason a kill counter cannot drive a wave bar.
