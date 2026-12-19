# MJOLNIR multiplayer is back on CU5

**Author:** MJOLNIR Core
**Summary:** Friends can join a MJOLNIR lobby again. We took a two-PC match all the way to 50–38 and have a first look at the lower score display, Oddball grip and two-handed flag carry.
**Tags:** multiplayer, cu5, performance
**Image:** /blog-images/cu5-multiplayer-is-back/featured.jpg

**You can join a friend’s MJOLNIR lobby again.** In [our last CU5 test](/blog/cu5-december-17-steam-update), the guest landed back at the main menu after about four seconds. This time we played Team Slayer on Wizard for 20 minutes and 53 seconds. Blue won 50–38. Both PCs agreed on every kill and death for all 16 players, including the 14 bots.

## How to get back in

On Steam, have everyone update the [MJOLNIR launcher](/download) and install the latest code mods before you start. [Launcher 0.29.2](/changelog/launcher/0.29.2) starts Steam if needed and waits for sign-in when you click **Launch Game**. [Code mods 0.70.0](/changelog/mods/0.70.0) fixed the disconnect. A guest can also leave from the menu while the host keeps playing.

This fix covers MJOLNIR lobbies. Firefight and other protected modes still use their normal launch requirements.

## A first look at the next build

The changes below are **in playtesting**. These screenshots come from our private matches on CU5.

### The score moves down

You told us the score was crowding the shield bar. We moved it to the bottom of the visor, between grenades and ammo. The numbers sit below the visor line. The taller bars have angled ends and a transparent background, so you can still see the map through them.

![Red leads Blue 2–1 in a game to three captures. The two progress bars sit below the visor line.](/blog-images/cu5-multiplayer-is-back/score.webp)

Red stays on the left, Blue on the right, and **YOU** marks your side. In free-for-all, the leader’s Discord avatar appears when there’s a clear leader and a portrait available. The kill feed stays on the left.

### Oddball, at arm’s length

Picking up the skull used to put it right against the camera. Your Spartan now holds it in one hand, below the crosshair. Run or strafe and the arm moves with you. We also fixed the CU5 scoring event that counts each second of possession.

![A red Spartan holding the Oddball skull in the right hand on Blood Gulch](/blog-images/cu5-multiplayer-is-back/oddball.webp)

On Backwash, Blue held the ball for 68 seconds before dying. Red picked it up and scored 48. Blue recovered the skull and took the game 120–48. Both PCs recorded the same handoff and final score.

### A flag you can carry

Our first attempt looked like a miniature flag. We checked how far apart the hands sat on the flags in Halo 3, Reach and Halo 4. Then we brought our CE pole back to its full size and set the grips about half a meter apart. The left hand sits higher, so the cloth streams off to the left and you can still see where you’re running.

![Both red gloves wrapped around the blue flagpole, with the banner at the upper left on Blood Gulch](/blog-images/cu5-multiplayer-is-back/flag.webp)

That’s the last pickup of our Blood Gulch test. We moved the players between the bases to check both colors, a dropped flag and a return. Both PCs recorded the same 3–1 finish.

The off-screen arrows are sharper, too. When both flags are behind you, the markers move apart so you can read both distances.

### One voice and one postgame report

We fired rockets into groups of bots on Derelict and heard two voices call the same Double Kill. We’ve handed six announcements over to CU5 in our matches. The game calls Double Kill, Triple Kill, Overkill, Killing Spree, Killing Frenzy and Game Over. A four-kill rocket gets one Overkill line in the feed, and you still get credit for each medal in the report.

When the Wizard match ended, both PCs went straight to the MJOLNIR report and map vote. The game’s own carnage report used to flash up first. You can still open it manually.

### Fewer long pauses

We caught the HUD reapplying its default colors after grenade swaps and pauses. We cut out that work and compared the first 13 minutes and 57 seconds of two Wizard matches with 14 bots. On the host, the earlier build had 27 frames that took at least a quarter of a second. The updated build had none. Combat and background activity varied between runs, and the longest frame in the second match still took 212 milliseconds.

If you’ve been waiting to play with a friend, give the join fix a try. If you get sent back to the menu, tell us in [Discord](https://discord.gg/9gxYZsByW9) which map and mode you picked, who hosted, and how far the guest got.
