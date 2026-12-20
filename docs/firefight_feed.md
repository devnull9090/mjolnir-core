# Use the personal AI kill feed

See which AI you killed and which AI killed you in a MJOLNIR multiplayer match. A grenade can produce one compact **You → Grunt x3** row while the local summary still counts three victims. Players and named bots keep their usual rows and scoring.

This is an opt-in feature in the **MJOLNIRHud 0.31.0** source. It uses the incident listener in LevelLoader matches. It does not enable the MJOLNIR HUD in stock Firefight, Campaign or Theater. The simulated HUD tests cover the logic. Live CU5 coverage still needs verification.

## Turn it on for one match

1. Start a supported MJOLNIR match with encounter AI, such as [Pelican Warfare](pelican_warfare.md). A solo host makes the simplest first check.
2. Open match chat with **T**. Enter `/pve grouped`. The reply shows your local counts. The command stays on your machine.
3. Kill an AI whose body is recognized. A row shows **You**, the weapon or fallback, any supported modifier and the unit family. When a recognized attacker kills you, the order reverses. Allow the HUD time to match player and bot incidents first.
4. Enter `/pve` to review your observed kills, headshots, deaths, most frequent victim and weapon, and last death to AI. An overflow warning counts incident callbacks lost because the shared HUD queue was full. Some of those callbacks may have been unrelated to AI.

| Chat command | Effect for this match |
|---|---|
| `/pve` | Show the current mode and local summary, or help when off. |
| `/pve grouped` | Combine consecutive kills of the same family with the same damage tag and modifier within 0.8 seconds of the first. |
| `/pve all` | Show one row per recognized kill. Switching between enabled modes keeps totals. |
| `/pve off` | Stop observing and clear the local totals. Rows already on screen expire normally. |

## Set a default

In the launcher, open **My Mods → MJOLNIRHud → Settings → Personal AI encounters**. Select **Grouped** or **One row per kill**, then save. The HUD reads the setting when a match starts. The default is **Off**. A chat change lasts only for the current match.

The [settings reader](mod_settings_api.md) uses the key `pve_feed` with `off`, `grouped` or `all`. Missing, malformed or unknown settings leave observation off. A new match gets fresh counters. No AI summary is written to the match report, sent in chat or used for medals, Slayer points or official challenges. A player's ordinary death still counts as a death.

## What the feed can identify

The [listener](../mods/MJOLNIRHud/Scripts/main.lua) checks local `Kill` incidents with an unseated victim and `death` incidents with an unseated attacker. The [observer](../mods/MJOLNIRHud/Scripts/pve.lua) requires index `-1` on the AI side, a valid actor, a recognized synchronization class and a valid unit component reporting no controlling player. It rechecks seat assignment after the HUD resolves bots for the entire batch.

| Seen at capture | Label or behavior |
|---|---|
| Grunt, Jackal, Elite, Brute, Hunter, Marine or Sentinel families | Family label and the corresponding installed CU5 unit texture when available |
| Flood Carrier, Elite, human or tank | Separate family labels. A fast Carrier and an ordinary Carrier may share a class. |
| Player-controlled biped, Spartan, unknown class, unresolved actor or relay without actor data | No inferred AI label. Existing player and environmental handling continues. |
| Named lobby bot | Existing bot name, seat and medal path. A guest with a named bot roster pauses personal AI observations because local `-1` bodies are ambiguous. |

This is a count of **observed encounters**. It cannot tell a friendly Marine from an enemy by class, infer a rank or prove every AI death reached a client. Only the basic `Kill` and `death` routes are used. Swarm creatures, vehicle destruction, assists, betrayal-only incidents and AI fighting other AI have no separate credit here. Spawn eligibility, wave progress and scores are independent.

## Why a line might be missing

- The local seat must be known. A joining guest can briefly appear to own the host's seat, so observation waits for a nonzero guest seat. Check `/pve` for a waiting message or a pause caused by a named bot roster.
- A guest can receive a host relay before its own actor-bearing event. The relay alone has no body to identify. A late local death explanation can still attach during the normal grace period, 0.4 seconds for the host or 1.5 seconds for a guest. A player kill or suicide takes precedence.
- The observer saves scalar identity data while the actor is valid. It suppresses repeats with the same actor address and available object datum within 0.5 seconds, retaining the last 64 identities. Two known, different generations count separately. When either report lacks a datum, the address alone identifies a repeat. Rapid reuse without a datum can undercount.
- The HUD has 64 incident slots per drain and six visible rows. A burst can push a row out of view. Check `/pve` before inferring a dropped event.
- An absent icon leaves the text label. The weapon glyphs and headshot marker follow the [existing HUD](multiplayer_hud.md#the-kill-feed). The last-death line describes the final attacker only. [The stock recap](firefight_hud.md#reading-a-death-recap) has a separate contributor list.

## Verify a change

Run `lua tools/tests/test_mod_settings.lua` and `lua tools/tests/test_multiplayer_ui.lua` with Lua 5.4 from the repository root. The latter drives the real listener and row renderer with simulated game objects. It compares identical encounters with the feature off and on, including a named bot, a separate Grunt, another player and a competing death explanation.

For an in-game check, compare a host and guest in a private MJOLNIR match. Start without registered bots, try a single kill and a burst, then repeat with a bot that shares a body type. Check that the regular scoreboard and final report agree across settings, that a guest with named bots stays conservative, and that changing maps clears the previous summary. Record the build, mode, body class and which machine saw each event. Avoid collecting player names or account identifiers.
