# Halo Campaign Evolved’s December 17 Steam update and the state of MJOLNIR multiplayer

**Author:** MJOLNIR Core
**Summary:** Solo Blood Gulch loaded on two PCs. Both native joins ended at the main menu. We traced how far they got, compared 12,428 tags and checked what’s left in the dedicated server archive.
**Tags:** game-update, cu5, tag-data, multiplayer
**Image:** /blog-images/cu5-december-17-steam-update/featured.jpg

> **December 19 update** — [MJOLNIR multiplayer is back on CU5](/blog/cu5-multiplayer-is-back). Update the launcher and mods on both PCs before you join. The results below describe the earlier build.

**Our December 17 join test failed on two PCs.** Both PCs loaded solo Slayer on Blood Gulch with Steam build `27436018` (CU5 `2026.12.15.1174353.4`). We tried twice to join the same private match. Both times, the guest connected to the host and then returned to the main menu. We used a local compatibility build that was under review at the time.

## Where the join stopped

The host started a private 16-slot Slayer match on Blood Gulch with join in progress enabled. Both PCs ran `-noeac`. To keep the test private, we supplied **FIND GAMES** with a local list containing only the host’s live, unlisted Hub entry. **JOIN MATCH** fetched the connection information from the live Hub and handed it to the game. We restarted the guest between attempts.

| Stage | Both attempts |
| --- | --- |
| PlayFab lobby | The game accepted the join request and returned a lobby handle. |
| Network and host | Both PCs recorded a direct Party link. The host accepted `PreLogin`. |
| Guest startup | A roster message arrived. MJOLNIR was still waiting to release the world’s `BeginPlay` when the session ended. |
| Result | The guest logged `LeaveSession` and traveled back to `Frontend`. The host stayed on Blood Gulch with one player. |

The guest saw **Connection Lost** and **Disconnected from host**. On the guest, 4.02 seconds separated the first travel callback from the return callback in the first run. In the second, the gap was 3.91 seconds.

In a successful CU4 run, the guest waited for Blam to start, released `BeginPlay` and established a client simulation view. That last step is what lets the second player take part in the same game. A lobby roster and a direct connection alone can’t tell us that the world is replicating.

Our [December 15 CU5 investigation](/blog/cu5-firefight-under-the-hood) identified the client’s `UMeteoriteAntiCheatChannel` and the `ProtectedMultiplayerDisabled` condition when a `-noeac` client connected through `GameNetDriver`. The December 17 traces confirmed the disconnect after lobby admission. They didn’t expose that reason code or identify the caller of `LeaveSession` on this build.

## What we’re asking Halo Studios for

We’ve spent four months building MJOLNIR multiplayer. In CU4, players could find a match through the Hub and play together using Halo’s own simulation. We’ve already reached out to Halo Support on X about bringing that option back.

**Please give community hosts and players a supported way to opt into an unprotected custom game.** We’re asking for a documented session type for private listen servers and community dedicated servers. When the host and every client explicitly choose that mode and launch with `-noeac`, the game should identify it as a modded session before joining. For those sessions, please let `GameNetDriver` complete client startup so Blam can establish the remote simulation view.

Firefight, official co-op and protected matchmaking should keep their current checks. A Hub listing or a pair of launch flags alone shouldn’t grant entry to a protected session.

## What changed in the files

We compared Steam build `27077504`, the [December 15 Firefight release](https://support.halowaypoint.com/hc/en-us/articles/56464777703700-Halo-Campaign-Evolved-Patch-Notes-December-15-2026), with `27436018`. Halo still labels the game **CU5**. The date in the new executable’s version string is December 15. Steam delivered it on December 17.

### The dedicated server is still in the download

`server.zip` went from **278 files to 189**. All 89 removed files were in its `Build/` directory, including configuration templates and two setup scripts. The dedicated server executable and its simulation library both changed. The archive gained no new files.

The Steam client’s PlayFab Multiplayer and Party libraries have the same SHA-256 hashes as before. The server’s copies also match their own earlier versions. The game executable and its simulation library changed, so those library hashes alone can’t tell us how a join will behave.

### Windows gained 57 achievement mappings

The Windows configuration now maps **116 achievement IDs**, up from 59. All 57 added lines in that file are achievement mappings. The Firefight release already introduced achievements. The new entries tell us how the Windows build identifies them. We haven’t verified any change to unlock behavior.

### Two new seeds and a misleading damage comparison

Two campaign variants in the game settings changed their **Encounter Remix** starting seeds. The first went from `183762945` to `128450561`, the second from `183831285` to `128518057`. We haven’t measured how that affects a playthrough.

The first comparison of the global damage tables looked like a balance pass. The rows had moved. We paired entries by table, damage group and armor name, then compared their values. **All 1,148 damage multipliers matched.**

The new build adds an animation graph for the red plasma rifle and an idle entry in the plasma rifle’s frame event list. It drops three animation graphs associated with a cryo capsule, a Banshee door and a Pelican proxy. Fourteen Unreal level files changed size, split evenly between campaign and Survival maps. A size change alone tells us little about what players will see.

### Shader loading still varies by PC

The Windows SM6 shader archive for chunk 0 grew by eight bytes. One test PC still spent several minutes on **Loading Shaders**. The other reached the menu in under a minute. We haven’t established a link between the archive change and the delay.

## How we checked

We verified the 290 files in our Steam snapshot. Of the 12,428 Blam tags in the new build, 12,253 were byte-identical to the prior build, 174 changed and one was new. Three tags from the old build disappeared. The largest group of changes was level geometry data, with 133 structure BSP tags.

Every current tag passed the reader’s structural checks. One sample from each of 99 tag groups also read and wrote back byte for byte. Our field comparison reached its limit on 161 large tags, so the examples above cover only changes we could verify.

We tested Steam on two Windows PCs. Xbox app, Game Pass and console behavior remain unverified for this update.
