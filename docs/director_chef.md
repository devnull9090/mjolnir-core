# Yes, Chef! · A side dish for New Year’s

Orange asked for a side dish in [Cleared for Landing](director_landing.md). In the galley, two Grunts mistake an oven timer for a grenade. By the time the chef asks for butter, the audience knows exactly how his crew will pass it.

[Watch in 4K](https://www.youtube.com/watch?v=-Rhv5pDtpZY) · [Watch the Short](https://www.youtube.com/shorts/fM8h8OlF__M) · [TikTok](https://www.tiktok.com/@devnull9090/video/7724413401660689694)

[Compare the wide and portrait cameras](/director#chef) · [Download the shot list](/director/chef.csv)

![Frame 107. The bottom of the copper pan fills the shot, with the Grunt just visible underneath it.](images/director/chef-107.webp)

## Put the counter on your own set

We built the galley in Blender and staged it high above Snow Gulch in Unreal. The ship outside the window, kitchen and performers belong to the film. If you enter the original world coordinates in a normal match you’ll see sky.

1. [Start FlyCam](director_first_film.md#set-up-the-shot) on a private map. Pick a flat area with room for a camera to back up three metres. Use a crate as a stand-in for the counter.
2. Fly to a point on the floor below the middle of your worktop. Use `mjolnir_camera where` to read X, Y and Z in centimetres. Allow for the distance from the camera to the floor.
3. Choose **Counter** on the [shot comparison](/director#chef). Open **Try frame 540 in FlyCam** and enter the three numbers under **Move the kitchen cameras**. Enter the resulting commands one at a time.
4. Face the chef toward positive X. The camera looks back toward the chef from about 2.7 metres away. Switch to **Landing** and see how close the lens gets to the plate. The panel keeps your new floor position as you change shots and formats.

The CSV keeps the filming coordinates. For any additional angle, subtract **30200, 43900, 27700** from its X, Y, Z and add the floor point you chose. Keep the rotation and horizontal field of view. The oven insert used a separate elevated set, so reframe that one around your own oven.

## Get two jokes out of one saucepan

Hang a pan above the cooks. In the wide frame we see the startled Grunts first. In the Short there’s enough room over their hats to catch the pan on its way down. Cut to the underside at frame 92. Give the ring of the pan a sharper attack than the soft hat it lands on.

Leave the pan on the hat. When the Grunt complains about the crispy potato at frame 356, we get a second look at what happened. The chef answers that Mac saved him a seat. Give the old [Christmas place card](director_christmas.md) a full second on screen before the next request.

## Animate one throw for three cameras

![Frame 694. The chef ducks while the butter clears his hat on its way to the dish.](images/director/chef-694.webp)

The butter leaves the hand at **625** and lands at **727** on the 30 fps edit. Those are frames **626** and **728** on our Blender timeline, which starts at one. We stretched about 0.67 seconds of flight over 3.4 seconds of screen time.

Try it with a yellow cube. Mark the release and the reserved potato, then interpolate between those two points. For each frame, set `t = (frame − 625) / 102` during flight. Add `220.84 × t × (1 − t)` centimetres to the interpolated height. That puts the cube about 55 cm above the straight line at the midpoint. Give it a full turn so a flat face lands on the potato.

| Edit frames | Camera | Where to look |
| --- | --- | --- |
| 565–624 | Windup | Keep the hand visible through the last frame before release. |
| 625–671 | Follow | Move beside the butter. Ease focus toward the chef in the second half. |
| 672–712 | Duck | Back off to show the hat, the flight path and the dish together. |
| 713–754 | Landing | Hold on one potato and let the steam lift as the butter settles. |
| 755–815 | Reaction | Return to counter height for the Grunt’s explanation. |

Watch the cuts at 671 and 712 one frame at a time. If the butter seems to reverse direction, move the next camera around the same trajectory. Keep the landing sound on the first contact. The finished film lasts **900 frames**, including the closing greeting. Look for the same dish in [Everybody In](director_everybody_in.md).
