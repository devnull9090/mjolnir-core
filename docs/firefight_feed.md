# Use the personal AI kill feed

See which AI you killed and which AI killed you in a MJOLNIR multiplayer match. A grenade can produce one compact **You → Grunt x3** row while the local summary still counts three victims. Players and named bots keep their usual rows and scoring.

This opt-in feed shows CU5 medal images beside your personal awards. Since **MJOLNIRHud 0.40.0** the medals themselves come up in the game's own [medal row](multiplayer_hud.md#your-medals). It uses the incident listener in LevelLoader matches. Stock Firefight, Campaign and Theater keep their own HUDs. The [live HUD check](firefight_hud.md#check-for-duplicate-medals) covers previews, registered bots and a [Grunt encounter](#live-grunt-encounter).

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
| `/pve check` | Review local events, missing bodies, duplicates, bot exclusions, identity quality and enemy hints. |
| `/pve save` | Replace `MJOLNIRHud/pve_check.json` with local diagnostic counts for [Match review](/docs/firefight#review). |
| `/pve off` | Stop observing and clear the local totals. Rows already on screen expire normally. |

## See medals with the text

In a MJOLNIR match, open the **game console** and run `mjolnir_medal_demo` for an Overkill preview. Try `mjolnir_medal_demo sniper_headshot_kill` for one that stays out of the feed or `mjolnir_medal_demo hero` for a Survival medal. These previews work with observation off. They display locally without simulating an incident, changing the score or triggering the announcer. The [Firefight incident browser](/docs/firefight#incidents?q=multikill_x2) has a **Copy command** button inside each medal response.

For real encounter awards, use **match chat** to enter `/pve grouped` or `/pve all`. The HUD listens for named incidents. Three Grunt kills alone never create a Triple Kill. If the simulation also sends `multikill_x2` and `multikill_x3` for a quick burst, you can see **You → Grunt x3**, one **You → Triple Kill** line and both medals in your row. A separate spree can follow it.

| What arrived | Personal display |
|---|---|
| `headshot_kill`, a confirmed kill, then `sniper_headshot_kill` | One Sniper Headshot. The small headshot marker on the weapon line stays. |
| `melee_kill` and `assassination_kill` for one kill | Beat Down replaces Pummel. |
| `beamrifle_5x` and `sniper_5x` for one kill | Beam Rifle Spree replaces Sniper Spree. Rocket and Fuel Rod have their own five-kill names. |
| `survival_10_in_a_row` with `10_in_a_row` | The Survival award takes priority. Its icon is Killing Spree. The ordinary ten-kill icon would be Killing Frenzy. |
| `hero` | This Survival event identifies the local earner directly and needs no victim. |

For a kill award the HUD requires a **confirmed personal kill in the same batch**. It looks up to ten incident positions and 10 ms in either direction, stopping at intervening kills, deaths, betrayals, suicides, spawns and round or game ends. The unseated effect, earner, valid damage tag and modifier must agree. When the medal carries a victim too, the two reports must identify the same life by object ID or, if needed, actor address. A nearby matching kill that failed the body checks makes the association ambiguous. The HUD skips it. Split batches or missing fields can therefore leave a kill without a medal.

Only local events declined by the regular medal path are candidates. Relayed awards and named bots keep their existing handling. Personal awards never add player medal credit, relay messages, announcer delays or report fields. A personal multikill cannot upgrade a player multikill beside it. See [how the art is selected](firefight_hud.md#medals-on-mjolnir-overlays).

## Investigate a missing kill

Use **`/pve check`** while observation is enabled. A waiting or pause message applies to new callbacks. Earlier totals remain available.

| Line | How to read it |
|---|---|
| Local AI check | Your role and accepted kills and deaths. The row count on screen can be smaller after grouping. |
| Unseated events | Eligible local kills and deaths after resolving bot seats. A separate count shows events diverted to named bots. |
| Skipped | No usable body, an unrecognized class, a player-controlled unit or a failed read. These counts include both directions. |
| Body reads | A full simulation object ID or only the actor address. Repeats still involve a read. Death credit can wait for a competing explanation. |
| Hints | A complete Grunt, Elite or specialist sequence following a kill in the same HUD batch. Even a complete sequence with a missing body earns no credit. |

For a private playtest, use **`/pve save`** and open `pve_check.json` in [Match review](/docs/firefight#review). The table compares observed body families to the hints they received. The file contains local totals only. It omits names, seat numbers, addresses, object IDs, weapons, chat, positions and raw events. Each explicit save replaces it. Copy the file between runs if you want both results. The HUD never sends this file to the match service. `/pve off` clears counters and leaves any existing file on disk.

See [how to review a match](firefight_match_review.md) for the full hint rules, the public host samples and how to tell a repeated callback from two kills in the same millisecond.

## What the other player sees

In [two-player testing](firefight_hud.md#two-player-medal-and-feed-check), a player kill showed once on both PCs. A shared First Blood badge also appeared once on both, with the medal itself on the earner's screen only. Each player's Grunt kills and personal awards stayed on their own screen. A Grunt killing the guest produced **Grunt → You** for the guest and a single death notice for the host.

If you see two nearby Grunt rows and one Double Kill, compare the kill times. The grouping window lasts 0.8 seconds from the first kill. The game can award a Double Kill even when the two kills are far enough apart to need separate rows.

## Set a default

In the launcher, open **My Mods → MJOLNIRHud → Settings → Personal AI encounters**. Select **Grouped** or **One row per kill**, then save. The HUD reads the setting when a match starts. The default is **Off**. A chat change lasts only for the current match.

The [settings reader](mod_settings_api.md) uses the key `pve_feed` with `off`, `grouped` or `all`. Missing, malformed or unknown settings leave observation off. A new match gets fresh counters. The AI summary stays local. It contributes no player medal credit, Slayer points or official challenges. A player's ordinary death still counts as a death.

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
- The observer saves scalar identity data while the actor is valid. It checks the last 64 identities for repeats within 0.5 seconds. When both reports carry the simulation component’s full `BlamObjectIndex`, matching IDs count once even through different actor addresses. A new generation at the same slot counts separately. When either report lacks an ID, the address is the fallback. Rapid address reuse without an ID can undercount.
- The HUD has 64 incident slots per drain and six visible rows. A burst can push a row out of view. Check `/pve` before inferring a dropped event.
- An absent icon leaves the text label. The weapon glyphs and headshot marker follow the [existing HUD](multiplayer_hud.md#the-kill-feed). The last-death line describes the final attacker only. [The stock recap](firefight_hud.md#reading-a-death-recap) has a separate contributor list.

## Live Grunt encounter

On CU5 build 1174353 a private Chill Out Slayer host used **Grouped** with 12 Grunts placed as encounter AI. Each kill produced an unseated victim and a `BP_GruntBipedActor_C` body. The scoreboard stayed at 0–0. The stock panel created no medal entries.

The host saw **Headshot**, **Double Kill**, **Killing Spree**, **Triple Kill**, **From the Grave** and **Stuck** with the matching CU5 images. In one burst a grenade produced a **Grunt x2** line, a Double Kill and a Killing Spree. A third kill about 2.5 seconds later produced a Triple Kill. The first award was still in the feed. Only multikill upgrades within 350 ms can replace the earlier line in place.

This test used named medal incidents from the simulation. A grouped kill count alone cannot establish an award. Other body families and guest behaviour still need separate live checks.

## Verify a change

Run `lua tools/tests/test_mod_settings.lua`, `lua tools/tests/test_bipeds.lua` and `lua tools/tests/test_multiplayer_ui.lua` with Lua 5.4 from the repository root. The latter drives the real listener and row renderer with simulated game objects. It compares identical encounters with the feature off and on, including a named bot, a separate Grunt, another player and a competing death explanation.

For an in-game check, compare a host and guest in a private MJOLNIR match. Start without registered bots, try a single kill and a burst, then repeat with a bot that shares a body type. Check that the regular scoreboard and final report agree across settings, that a guest with named bots stays conservative, and that changing maps clears the previous summary. Record the build, mode, body class and which machine saw each event. Avoid collecting player names or account identifiers.
