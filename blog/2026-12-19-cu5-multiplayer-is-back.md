# MJOLNIR multiplayer is back on CU5

**Author:** MJOLNIR Core
**Summary:** Friends can join a MJOLNIR lobby again. Update for a lower score display, a two-handed flag carry and an Oddball grip that keeps the skull out of your sightline.
**Tags:** multiplayer, cu5, performance
**Image:** /blog-images/cu5-multiplayer-is-back/featured.jpg

**You can join a friend’s MJOLNIR lobby again.** In [our last CU5 test](/blog/cu5-december-17-steam-update), the guest landed back at the main menu after about four seconds. This time we played Team Slayer on Wizard for 20 minutes and 53 seconds. Blue won 50–38. Both PCs agreed on every kill and death for all 16 players, including the 14 bots.

## How to get back in

For a MJOLNIR lobby on Steam, follow these steps on both PCs.

1. Open the [MJOLNIR launcher](/download). If you set your mods aside for Firefight, choose **Restore Mods** on Home first.
2. Choose **Updates → Update all**. Let the launcher restart and finish the downloads, then check that both PCs have the same map installed.
3. Select **Launch EXE directly** in Settings. Choose **Launch Game** and open **Multiplayer**.
4. For a private match, have the host share the lobby code. The guest can enter it under **Find Games → Join with Code**.

For Firefight or another protected mode, choose **Set Aside Mods for Protected Play** on Home and select Steam or Game Pass in Settings.

[Code mods 0.70.0](/changelog/mods/0.70.0) fixed the disconnect. [Launcher 0.29.2](/changelog/launcher/0.29.2) added the Steam sign-in check. Both fixes are included in the latest versions.

## What’s in the update

We tested the Steam version on two PCs. Our first **Update all** installed [Launcher 0.29.3](/changelog/launcher/0.29.3), [code mods 0.71.0](/changelog/mods/0.71.0) and [CE runtime 1.34.0](/mods/mjolnir-ce-runtime). The guest joined through a private launcher link. We spawned at opposite bases in the same game of Capture the Flag on Blood Gulch.

We went back to Blood Gulch for [code mods 0.71.1](/changelog/mods/0.71.1) to fix the blocky gloves. If you installed the first update, choose **Update all** again to get the new hands.

Drag the handles below to compare the gloves from the same angles, or open the [Oddball](/blog-images/cu5-multiplayer-is-back/oddball.webp) and [flag](/blog-images/cu5-multiplayer-is-back/flag.webp) screenshots at full size.

### The score moves down

You told us the score was crowding the shield bar. We moved it to the bottom of the visor, between grenades and ammo. The numbers sit below the visor line. The taller bars have angled ends and a transparent background, so you can still see the map through them.

![Red leads Blue 2–1 in a game to three captures. The two progress bars sit below the visor line.](/blog-images/cu5-multiplayer-is-back/score.webp)

Red stays on the left, Blue on the right, and **YOU** marks your side. In free-for-all, the leader’s Discord avatar appears when there’s a clear leader and a portrait available. The kill feed stays on the left.

### Oddball, at arm’s length

Picking up the skull used to put it right against the camera. Your Spartan now holds it in one hand, below the crosshair. Run or strafe and the arm moves with you. We also fixed the CU5 scoring event that counts each second of possession.

![In Team Oddball, look at the fingers around the skull and the armor on the left wrist.](/blog-images/cu5-multiplayer-is-back/oddball.webp?before=/blog-images/cu5-multiplayer-is-back/oddball-before.webp&labels=Before,Now&start=after)

Team games were using the simpler Classic gloves close to the camera. We switched to the game’s detailed first-person arms and matched the armor to your team. In free-for-all, your own wrist plates now follow your hands. A little light on the gloves and skull keeps them visible inside the bases.

On Backwash, Blue held the ball for 68 seconds before dying. Red picked it up and scored 48. Blue recovered the skull and took the game 120–48. Both PCs recorded the same handoff and final score.

### A flag you can carry

Our first attempt looked like a miniature flag. We checked how far apart the hands sat on the flags in Halo 3, Reach and Halo 4. Then we brought our CE pole back to its full size and set the grips about half a meter apart. The left hand sits higher, so the cloth streams off to the left and you can still see where you’re running.

![A Red player carrying the Blue flag on Blood Gulch. Compare the knuckle plates on both hands.](/blog-images/cu5-multiplayer-is-back/flag.webp?before=/blog-images/cu5-multiplayer-is-back/flag-before.webp&labels=Before,Now&start=after)

In our first Blood Gulch test we checked both colors, a dropped flag and a return. Both PCs recorded the same 3–1 finish. We also tried the new gloves in Assault. Each side scored once, and both players got their regular weapons back after capturing the flag.

The off-screen arrows are sharper, too. When both flags are behind you, the markers move apart so you can read both distances.

### One voice and one postgame report

We fired rockets into groups of bots on Derelict and heard two voices call the same Double Kill. We’ve handed six announcements over to CU5 in our matches. The game calls Double Kill, Triple Kill, Overkill, Killing Spree, Killing Frenzy and Game Over. A four-kill rocket gets one Overkill line in the feed, and you still get credit for each medal in the report.

When the Wizard match ended, both PCs went straight to the MJOLNIR report and map vote. The game’s own carnage report used to flash up first. You can still open it manually.

### Fewer long pauses

We caught the HUD reapplying its default colors after grenade swaps and pauses. We cut out that work and compared the first 13 minutes and 57 seconds of two Wizard matches with 14 bots. On the host, the earlier build had 27 frames that took at least a quarter of a second. The updated build had none. Combat and background activity varied between runs, and the longest frame in the second match still took 212 milliseconds.

If you’ve been waiting to play with a friend, give the join fix a try. If you get sent back to the menu, tell us in [Discord](https://discord.gg/9gxYZsByW9) which map and mode you picked, who hosted, and how far the guest got.
