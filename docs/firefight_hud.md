# Firefight kill feed, death recap, medals and scoring

When one rocket downs four enemies, the useful count is four victim lives. A medal can arrive later, a popup can combine points and a banner might name only a teammate. CU5 gives each of those jobs a different input.

[Look up an incident](/docs/firefight#incidents) · [Find a HUD key](/docs/firefight#hud-lookup) · [Use the personal AI feed](firefight_feed.md) · [Build and evidence](cu5_firefight.md)

## What the kill feed actually receives

CU4 already had an incident dispatcher, kill telemetry and four audience routes. CU5 adds distinct handling for Firefight events, HUD death banners, death audio and earned medals. The inspected Blueprint has no single callback that names every AI casualty. The useful data arrives through several paths.

### Capture the kill while the actor is available

`BlamIncidentSubsystem.OnIncident` reaches `BPC_MeteoriteIncidentHandlerComponent.OnIncident_Event`. Both `kill` and `kill_betrayal` branch to `HandleKill`, which builds telemetry. Its helper reads actor identities, locations, team relations and damage information when available.

Capture the combat facts you need during the incident. A pooled actor may represent another unit by the next update. Keep this observation local and independent of the telemetry path.

### Distinguish a teammate banner from a death recap

The `death` route calls `HandleHudDeathMessage`. It requires valid game information, engine type 4 and a player state for the effect index. It formats `survival_player_died` with the victim's name and posts a banner. That gives a teammate-down message. It cannot identify a weapon, killer or arbitrary AI victim.

For a local player's death, follow `BP_MeteoriteHUD.UnitAttackerDeathEventDelegate`. The `OnUnitAttackerDeathEvent` handler calls `IsScoring`, which checks game information and `bScoringEnabled`. Then `ShowDeathInfoWidget` passes `KilledBy` and `DamagedBy[]` to the recap. The simulation makes this report [in the campaign and Firefight only](engine_death_report.md), on the machine that runs the match, and it reaches nobody but the player who died. It cannot feed an assist count for the others.

### Attribute medals and score separately

`BlamIncidentSubsystem.OnMedal` reaches `OnMedal_Event`. It resolves `MedalName` against `DT_Medals` for the local earner. Film playback compares the viewed player. `WBP_HUD_Main` gates medal visibility on the Survival or scoring HUD. Store an award against its earner even when the widget stays hidden. Exclude film playback from live totals.

The main panel reads player score and multiplier from `HudDataAssetMetagameState`. The floating widget `WBP_Firefight_FloatingScore` listens for `ChangedMetagamePlayerTransientScoreDelegate` and displays nonzero updates, including negatives. A popup can combine awards. Read authoritative totals for the scoreboard and count victim lives independently.

### Medals on MJOLNIR overlays

Since **0.40.0** the local player's medals come up in the stock row described above, awarded and drawn by the game ([how it works in our matches](multiplayer_hud.md#your-medals)). MJOLNIRHud draws CU5 art itself in the 26 × 26 slot of its feed and, where the stock row cannot serve, in the older 64 × 64 centre callout. A settled player award already has the earner and the incident name. The HUD matches it with the game's `OnMedal` so that each award comes up once. The [personal feed](firefight_feed.md#see-medals-with-the-text) can also show named awards associated with observed AI kills. Both paths use the same renderer.

1. Find the incident in [the Firefight table](/docs/firefight#incidents?q=multikill_x2). Match flags can select different responses. Follow the **medal** column to the [HUD key](/docs/firefight#hud-lookup?field=row_key&value=medal_multikill_2).
2. The [icon catalogue](../mods/MJOLNIRHud/Scripts/hudicons.lua) maps each supported incident to its installed texture name. The game’s `WBP_Medals_Entry.SetData` sets the image brush from a soft texture. The [feed renderer](../mods/MJOLNIRHud/Scripts/feed.lua) uses a plain texture brush with white tint and unit scale. The title keeps its category colour. A reused image must shed any tint left by a previous glyph.
3. Use **0.33.1 or later** for asynchronous loading. The first live preview on 0.33.0 stalled. The updated HUD reuses valid textures and asks Unreal to stream an unloaded medal with `SetBrushFromSoftTexture`. The label can appear immediately. The image slot stays closed until the brush matches the requested texture, so a late Double Kill cannot appear over a Triple Kill title.
4. After 600 ms the HUD checks once more for a loaded texture and then tries the tinted MJOLNIR symbol. If neither is available, the label remains on its own. A replaced or expired award stops waiting.

| Coverage in the inspected build | Result |
|---|---|
| Existing multiplayer catalogue | 98 of 100 incidents have usable art. The four older laser entries retain their mapping when raised. `vip_kill` names a row that the table does not have, so it uses `vip_player_kill_vip`, the one with its art. |
| Fallbacks | `inf_last_man` and `infection_survive` share `T_Medals_Undefined`. |
| Additional CU5 incident names | `hero`, `rocket_5x`, `fuelrod_5x`, `beamrifle_5x` and Survival sprees at 10, 20, 30, 40, 50, 100, 500 and 1000. Their English labels come from MJOLNIR. |
| Combined lookup | 110 incident names resolve to 101 distinct textures. All 77 distinct medals in the Firefight responses are covered. The mod distributes no game textures. |

To preview a medal, expand either its incident response or its HUD row and choose **Copy command**. Run the command in the game console during a MJOLNIR match. For example, `mjolnir_medal_demo multikill_x2` uses the incident name. Passing the engine event `ff_multikill_x2` or the table key `medal_multikill_2` will fail. A successful preview confirms the presentation path. A particular mode still has to raise the incident during play.

### The stock row in MJOLNIR matches

MJOLNIRHud 0.40.0 was checked on CU5 build 1174353 with two PCs and two accounts, in two matches of Chill Out Slayer with three lobby bots. Both games stayed open from one match to the next. **Each award made one entry in its earner's row and none on the other PC.** The trace on each PC recorded every incident, every `HandleMedal` and what the row held after it.

| Earned | How it reached the earner's row |
|---|---|
| Host, on bots: `sticky_grenade_kill`, `sniper_headshot_kill`, `melee_kill` | Awarded by the game. |
| Host, on the guest: `first_blood`, `opportunist_kill`, `revenge_kill` | Awarded by the game. |
| Guest, on the host: `first_blood`, `revenge_kill`, `opportunist_kill` and two of `sniper_headshot_kill` | Awarded by the game on the guest's own PC. |
| Guest, on bots: three of `headshot_kill`, the last with the winning kill | Handed over 0.2 to 1.3 seconds after the kill, when the host's word of it arrived. |

One host playing alone to five kills got four Headshots and a Killing Spree. The last one came up beside the final standings.

**In split screen** each player keeps the centre callout, in the middle of their own half: a First Blood, then a Headshot, on the second player's (2026-12-25).

**Not seen in a match yet.** The first keeps the centre callout too, and the Lua tests cover all but the last two:

- the two Infection awards without art
- players who came back into each other's seats
- an Assist beside its Assist Spree, and a beam rifle spree
- stock Firefight started after a MJOLNIR match, without restarting the game
- more than two players
- a line such as "NAME Left" among the names

### Check for duplicate medals

The results below are of 0.33.1, which drew its own title in the centre while the stock row stayed shut. From 0.40.0 the stock row is [the display](#the-stock-row-in-mjolnir-matches). Expect one entry there for each award, and nothing in the centre.

Two private Chill Out Slayer matches on CU5 build 1174353 tested MJOLNIRHud 0.33.1 at 3840 × 2160. A solo host played against registered bots in the first match and unseated Grunts in the second. Neither match produced a stock medal entry during play.

| Test | MJOLNIR | Stock HUD |
|---|---|---|
| Earned Sniper Headshot | One medal over **SNIPER HEADSHOT** and an ordinary kill line. The accompanying headshot and precision events produced no extra title. | Zero medal entries. |
| Earned Double Kill | One medal over **DOUBLE KILL** and one small matching badge beside the award in the feed, below the two kills. | Zero medal entries. The announcer subtitle was visible. |
| [Grouped encounter feed](firefight_feed.md#live-grunt-encounter) | The feed grouped two Grunts, displayed a Double Kill and a Killing Spree, then showed the later Triple Kill with its own image. | Zero medal entries. The player score stayed at zero. |
| Double Kill preview alongside the same stock `PostMedalMessage` | The title and feed showed the same two placements. | The banner received a message while collapsed. No stock medal spawned. |
| Stock display control, with MJOLNIR previews stopped | No custom title or row. | Enabling the stock medal flag for a single UI message created one entry. Showing its parent exposed the stock badge at the left of the screen. Both settings were restored. |

The stock panel can report itself visible while its parent `FirefightAlwaysVisibleSizeBox` is collapsed. Check `bMedalsVisible`, the parent, `Firefight_Banner` and the number of entries in `Medals_Panel.LayoutEntryBox`. A call to `PostMedalMessage` alone cannot establish that the player saw a medal. A subtitle such as **ANNOUNCER: Double Kill** can accompany the award independently. Leave accessibility settings intact.

All **112 preview commands** passed a live check of the title, the image bound to the widget and the expected placement. Of these, 83 showed a feed badge and a title, 29 showed a title only, and three used the MJOLNIR fallback symbol. The run covered all 77 Firefight mappings. It checked the presentation of each award, without implying that Slayer can award every one.

Let the previous row clear when comparing two commands with the same title. For example, `survival_30_in_a_row` and `15_in_a_row` both display **Running Riot**. Triggering them 2.6 seconds apart left two separate preview rows on screen. Each produced one row when replayed from an empty feed.

### Two-player medal and feed check

These results are of 0.33.1 too: a centre title then is an entry in the earner's stock row now. We tested three private Chill Out Slayer matches on CU5 build 1174353 with MJOLNIRHud 0.33.1 on two PCs and separate accounts. **Each of six sampled player kills produced one row on each PC.** Each match had a single First Blood badge per feed and a centre title only for the earner. Both PCs took a turn hosting.

The first two matches used the same host. The second also enabled **Grouped** on both PCs and used unseated encounter Grunts. The table covers these first two matches.

| Event | Host screen | Guest screen |
|---|---|---|
| Four player kills across the two matches | Four kill rows | The same four kill rows with the same killer, victim and modifier |
| Guest earned First Blood and Headshot together | One First Blood badge in the feed | One First Blood badge in the feed, then First Blood and Headshot in the centre, one at a time |
| Host earned First Blood | One First Blood badge in the feed and one matching centre callout | One First Blood badge in the feed |
| Fifteen Grunt kills | Eight personal kill rows | Seven personal kill rows |
| Personal AI medals | Two Double Kills, one Killing Spree and one Headshot | Two Double Kills and four Headshots |
| Six deaths to Grunts captured on both screens | Three **Grunt → You** rows and three notices that the guest died | Three **Grunt → You** rows and three notices that the host died |

For the personal AI medals, each Double Kill and Killing Spree had a feed badge and a matching centre callout. Headshot had a centre callout. Neither player's personal awards appeared on the other screen. During one exchange the host recorded both players killing a Grunt just 24 ms apart. Each player got their own row. Only the guest earned Headshot on those two kills.

The host received all 15 AI kill incidents. The guest received the seven they earned. Counting both incident streams together would count the guest's kills twice. Match each local display to the earner and the victim. Two Grunt kills on the guest were about 0.97 seconds apart, outside the [grouping window](firefight_feed.md#turn-it-on-for-one-match). The two rows correctly accompanied a single Double Kill.

**After swapping hosts**, the new guest earned First Blood with a sniper headshot. Both players saw the kill and First Blood badge. Only the guest saw **First Blood** followed by **Sniper Headshot** in the centre. The plain headshot incident produced no extra title. On the return kill both players saw one kill row. Only the new host saw **Headshot** followed by **Revenge**.

**How to repeat the check.** Start with the feeds clear. Check the kill row, the award row and the centre separately. Count a row once as it slides in, acquires its texture and fades out. For a shared award, compare the icon on both PCs and check that only the earner gets the title. For a personal AI award, check that the other player gets neither the row nor the title. Wait for queued titles to clear and allow for the respawn delay when checking a death.

Across **4,968 paired HUD samples**, each PC had one active MJOLNIR feed. The stock medal flag was off, the panel's parent and the banner were collapsed and the entry count was zero. Neither PC called the stock medal post, spawn or entry handlers. The samples include a separate local preview check. The kill totals exclude previews, three player kills and two deaths to AI outside the sampling windows. The first host's return sequence ended before we could verify its second title. We captured both titles on the return kill after swapping hosts.

### Stock Firefight comparison

With the same MJOLNIRHud installation, a solo **Serverless** Firefight Classic game on Plague Ship used the stock panel. The Firefight banner and the parent of the medal panel were visible. No MJOLNIR kill feed was in the viewport. Three earned medal events produced three calls to `PostMedalMessage`, three calls to `SpawnNewMedal` and three entries.

| Incident | Stock `OnMedal` name | Visible result |
|---|---|---|
| `first_blood` | `first_blood` | One **First Strike** medal. MJOLNIR labels the same art **First Blood** in its own matches. |
| `multikill_x2` | `medal_multikill_2` | One **Double Kill** medal with two stars. |
| `multikill_x3` | `medal_multikill_3` | One **Triple Kill** medal with three stars beside the Double Kill. |

MJOLNIRHud 0.40.0 left this display to the game as well, in a run that went straight from the main menu to the same map. The game handed over `medal_multikill_2` to `medal_multikill_5` within 16 ms. That made four entries, with the row in its own place and no MJOLNIR feed in the viewport.

In the table's run the two multikill callbacks arrived about 3 ms apart. CU5 showed both tiers on the left. The two `multikill_comm` incidents added no entries. A monitor that counts every incident, banner and medal as a separate award will overcount. Compare the event name, earner and display path. In the First Strike trace the medal callback also preceded the corresponding `kill` callback by about 8 ms. These are local callback timings from one run.

#### When both PCs join stock Firefight

In private Serverless Firefight Classic on Plague Ship, one PC earned three stock medals as host and six as guest. Each local award produced one post, one spawn and one entry. The other PC received one medal callback in the first run and all six in the second, with **zero** local posts, spawns or entries for those awards. Neither machine showed a MJOLNIR feed.

Two of those six awards had the same name, `medal_deadplayer_kill_player` (**From the Grave**). Two separate grenade kills after death each earned one. Deduplicating by title or texture would hide a legitimate award. Check the earner, distinct kills and actual entries on the local screen.

**Coverage limit.** The second PC joined the stock session but never got a playable spawn in either role. The problem also occurred in Gruntpocalypse on Zero Four. Both PCs spawned and earned awards in MJOLNIR Slayer. The stock runs verified remote callbacks and one machine earning medals in both roles. Earning medals on the second machine in stock Firefight and custom modes that enable stock scoring still need separate checks.

### Track banners and wave state

`HandleHudBannerMessage` looks up `DT_IncidentBannerMessages` by incident name. A separate path through `HandleFirefightEvents` forwards the name and Survival state to `WBP_HUD_Main.PostFirefightEvent`. Deduplicate what each audience sees. Preserve the underlying incident even when no banner appears.

`HudDataAssetSurvivalState` exposes changes to set, round, wave, lives, bonus flag and timer. The main panel also binds `ChangedSurvivalEnemiesLeftUntilNextWaveCountDelegate` on the HUD. Drive a wave strip from these changes. The stock boss announcement tests zero-based wave index 4.

## Reading a death recap

The recap is the most useful discovery for AI attribution. `WBP_DeathRecap_Panel.GetMostDamageSource` chooses the largest **body plus shield damage** among contributors. The panel shows it alongside the killer only if that sum reaches **0.5** in the stored units and differs from the killer's sum. `BPFL_DeathInfo_Utils.IsSameDamage` compares numeric totals, so two attackers with equal damage can collapse. This is a display rule. Keep contributor identity and assist credit separate.

Consider a final attacker that dealt 0.25 and an earlier contributor that dealt 0.35 to shields and 0.30 to the body. The contributor's total of 0.65 clears the extra-entry threshold. If each attacker had contributed 0.65, the numeric equality check could hide the other entry. A mod storing contributors should keep their identities even if it draws only one.

### The panel in MJOLNIR matches

Since MJOLNIRHud 0.40.0 with MJOLNIRLobby 0.55.0 on the host, the same panel opens in our multiplayer matches. Three things differ from Firefight:

| | In Firefight | In our matches |
|---|---|---|
| Who makes the report | The simulation. | The simulation, once MJOLNIRLobby [lets a player's death through](engine_death_report.md#our-implementation-and-how-to-run-it). |
| What opens the panel | The HUD's own handler, where the mission is scored. | [`native_deaths.lua`](../mods/MJOLNIRHud/Scripts/native_deaths.lua), in a hook after that handler, with the same `ShowDeathInfoWidget`. |
| How long it stays | 8 seconds. | Until the player is back, for 2 seconds at least and 8 at most. `OnTimeout`, the panel's own end, closes it. |

**Names.** For a player the game writes the account name and shows its picture for players. The HUD then writes the name that the kill feed has. A lobby bot of the Spartan kind has a Marine's character, so its bucket reads Marine: the HUD sets it to Spartan before the panel opens, then writes the bot's name. The Elite, Grunt and Jackal kinds come with the right picture.

The game picks a player's state by the number of their seat, so the HUD goes by that number even where the state is another player's (two players who came back into each other's seats keep their old states' numbers). A second player on one PC can have a state without a number all match: then the report has only their body, and the HUD asks the simulation who controls it, or goes by the last body that seat had. On a joined PC it does the latter for its own players alone: the bodies it knows of the others can be from long before, and the game gives a body to somebody else afterwards. A bot that died first keeps its name while its body lies there. Only the host knows which body belongs to which bot. A joined PC waits for the host's word of the kill, which came 0.2 to 0.35 seconds after the panel. That word names the killer alone, so another bot under **MOST DAMAGE** keeps the name of its kind there, such as "Spartan".

**Room.** The panel hangs at the lower left. At 16:9 it takes 5 to 22 % across and 81 to 91 % down with one part, 5 to 25 % and 72 to 91 % with two. That is where the grenade counter is, or the motion tracker when the radar is set to the lower left, so the panel has to be gone when the player is back. The kill feed moves up by as much as the panel needs, which in a full view is nothing for one part. The height is the game's and follows the text size setting. In split screen, where the game draws each HUD at half size, the panel is about 1.6 times as large in that HUD's units, so 0.8 of its usual height on the screen. There each player's feed makes room for their own panel. Side by side the two stand clear of each other.

**What was seen on CU5 build 1174353**, with two copies of the game on one PC, one of them joined over the network, on Chill Out and Zanzibar on 2026-12-25:

| Death | On the host's screen | On the joined player's screen |
|---|---|---|
| By the other player, from the front | Name, weapon, 100 % and 100 % | The same |
| By the other player, from behind at full health | Name, Melee, 100 % and 0 % | The same |
| By a bot | The bot's name | "Spartan", then the bot's name |
| By a bot after another had done more | Two parts, both bots' names | Two parts, the second "Spartan" |
| By your own grenade | Your name, Frag Grenade | "Spartan", then your name |
| By the map or a console command | No panel | No panel |

In split screen, on the same day and in both layouts, each player got their own panel in their own half, with the feed above it. One of those had two parts. A kill by the second player names them ("Player 2"), though [the game finds no player state for them](engine_death_report.md#on-the-unreal-side): the HUD asks who owns the body. With **RESPAWN TIME** at 0 the panel left 2.3 seconds after the death, and at 15 seconds it left after its 8. With the radar at the lower left, the two-part panel stood in the tracker's place and was gone when the tracker came back.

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

Open [the two `multikill_x2` responses](/docs/firefight#incidents?q=multikill_x2). Main definition 176 has responses 1 and 4 for Firefight. Compare the public and matchmaking path with the custom game path. Choose **Look up medal** in either record. Both lead to [the `medal_multikill_2` row](/docs/firefight#hud-lookup?field=row_key&value=medal_multikill_2) and its texture `T_Medals_Kills_DoubleKill`. The incident name, engine event, string ID and texture are useful search terms for different stages of the same event.

A second comparison is `headshot_kill`. The response targets the ordinary `kill` with mask `0x1f`. The sniper headshot response targets `headshot_kill` with `0x3f` and `kill` with `0xf`. A suppression changes what can be shown or credited. Deleting all records of the underlying death would also erase the identity needed for attribution.

The [incident table](/docs/firefight#incidents) contains 332 responses with an explicit Firefight bit and 64 no-response definitions for context. Read the match flags as well as mode flags. A blank engine event can coexist with a medal. An empty response index means no response exists in the definition. The scope excludes responses without an explicit Firefight bit. The table alone cannot prove whether an incident actually fires.

## Score and award timing

The local globals give a **3 s** campaign/Survival multikill window versus **4 s** for multiplayer, a 0.3 assist damage threshold, 0.4 assist fraction and 3 s transient score time. Base scores include Grunt 10, Elite 50, Elite General 200 and Hunter 250. A Ghost awards 200 with a rider condition. The Infection Form's creature tag carries one point while the character bucket is zero. Score needs the correct object type and rules.

**Unresolved multiplier.** The installed metagame difficulty rows read 0.75, 1, **2.0**, 4. The [official scoring guide](https://support.halowaypoint.com/hc/en-us/articles/56570983494292-Firefight-in-Halo-Campaign-Evolved) lists Heroic as **2.2**. A headshot style field is 1.1, but those numbers alone do not explain the discrepancy. Compare a plain kill and a headshot against the same enemy with the same skulls while logging displayed multiplier and score deltas. Read the game's total until stacking and rounding are proven.

Official [challenge progression](https://support.halowaypoint.com/hc/en-us/articles/56548299427220-Halo-Campaign-Evolved-Firefight-Challenges) and Service Record statistics are separate from MJOLNIR observations. The personal feed neither reports awards to those systems nor calculates a Firefight score.

## Applying this to MJOLNIR

[The HUD listener](../mods/MJOLNIRHud/Scripts/main.lua) already reads incident name, cause and effect indices, actors, damage tag, modifier and custom value. It activates for recognized LevelLoader matches, discards entries beyond a 64-item queue and resolves registered bots before retiring seats. Its kill scoring rejects negative victims. The [native medal filter](../native/lobby/medals_core.h) intentionally excludes unseated AI to keep PvP clean. The [Pelican Warfare report](firefight_match_review.md#what-the-recordings-show) predates CU5. It recorded 62 of 74 kills with a seated attacker and an effect of −1. A host file also maps named bot seats to −1. The number alone cannot establish a count of wave AI. The [prior CU5 playtests](cu5_multiplayer_ui.md) also found medals can arrive after the kill.

The [personal feed](firefight_feed.md) uses the local actor during the incident and a family name confirmed by a short allowlist. Use `/pve check` to see missing bodies and complete marker sequences. [Match review](/docs/firefight#review) can compare these counts with a saved local check or inspect a host report separately. The stock `KilledBy` and `DamagedBy[]` report opens [the panel in our matches](#the-panel-in-mjolnir-matches). It reaches the player who died and nobody else, so it cannot fill a host's ledger.

| Fact to retain in a future host ledger | Why it matters |
|---|---|
| Match, simulation tick, victim object handle and generation or spawn serial | Distinguish two victims in one tick and a new life after resurrection. Keep an unresolved life unknown. |
| Cause and effect seats, campaign allegiance and multiplayer team | Preserve registered bots and players. An unseated Marine might be friendly. |
| Damage tag and modifier, death source and contributor list | Keep the killing blow separate from the largest damage contribution. |
| Incident, response, audience, earner and award time | Join a late medal only with evidence. A missed medal animation cannot erase a kill. |
| Authoritative total, transient score, multiplier and wave ID | Replay transitions and score deltas without counting transient displays twice. |

The [announcer](../mods/MJOLNIRLevelLoader/Scripts/announcer.lua) already leaves six previously doubled lines to CU5. Prefer one display and audio owner per audience. Preserve other listeners when attaching to a shared delegate. Before relying on recap or score events, compare a host, guest and viewed Theater player with scoring enabled and disabled. Include a mixed AI and bot encounter, equal attacker totals, an environmental death and a reanimated Flood form.

See the [multiplayer HUD review](cu5_multiplayer_ui.md) for the existing player path and [Firefight AI](firefight_ai.md) for the reason a kill counter cannot drive a wave bar.
