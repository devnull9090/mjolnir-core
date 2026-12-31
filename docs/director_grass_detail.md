# Grass Detail 1 · Follow the Magnum

Mac can see every blade of grass at Red Base. Can he hit one? This Director breakdown follows a single Magnum shot from the flash at frame 360 to the snip at frame 528. That gives the audience 5.6 seconds to guess wrong.

[Watch in 4K](https://www.youtube.com/watch?v=ogXF4wltZYQ) · [Watch the Short](https://www.youtube.com/shorts/xdLozzoRXbU) · [TikTok](https://www.tiktok.com/@devnull9090/video/7723115453995961614)

[Compare the wide and portrait cameras](/director#part-1) · [Download the shot list](/director/grass-detail-1.csv)

![Frame 486. The camera slips behind the copper prop. Red Base is still out of focus.](images/director/chase.webp)

## Start with the punchline

We put a boot, one blade and the parked Warthog on the same patch of ground. A dew drop introduces the blade before anyone speaks. The camera visits it again on the way up to Orange. By the time we come back for the snip, the audience already knows where to look.

The cast used in-game cinematic Spartans dressed through the Armory. Blue is Mac, teal is the spotter and orange marks the other side of the canyon. Give each speaker a distinct silhouette, voice and direction to face. At frame 105 the wide shot holds both helmets. In portrait, the spotter gets the frame alone and Mac enters on the reverse angle.

## Build the flight around two fixed frames

Our custom in-game capture used a HUD-free Unreal scene camera. We sampled the action by output frame at 30 fps. The game world slowed down around the action, while the camera, props and performances followed the same frame numbers in both renders.

| Frames | What we did | Try it with your own prop |
| --- | --- | --- |
| 330–359 | Followed the two-handed raise and shifted focus to the muzzle. | Pick a start point on the moving object. Check it again after the pose settles. |
| 360–392 | Fired the flash, moved the slide and followed the empty case out of the ejection port. | Cut on the brightest frame. Give the departing case its own direction of travel. |
| 393–494 | Followed a spinning copper prop across the valley. | Attach the camera move to a point travelling with the prop. Keep the camera independent of the spin. |
| 495–518 | Slipped behind the prop and pulled focus to Orange. | Keep the foreground shape in frame while the far subject sharpens. |
| 519–565 | Cut low. On 528 the intact blade gave way to two pieces. | Match the pivots at the cut, let the tip tumble and make the stem spring back. |

The flight was a directed visual effect. The in-game Magnum supplied the muzzle and ejection marks. The copper prop travelled about 296 metres without dealing damage. We covered very little ground near the flash and near contact. Most of the distance went by while the camera was beside the prop.

### Pull focus without losing the subject

In the chase shot the camera moved up to **26% farther out** for the vertical take. We also reduced the roll and used a narrower horizontal field of view. Compare **Flight** and **Focus** on the [frame viewer](/director#part-1).

For a focus pull, measure depth along the camera’s forward axis. Use the same units for both positive distances. We blended their reciprocals so a change from centimetres to metres stayed visible through the move.

```lua
local function focusDistance(near, far, t)
    return 1 / ((1 - t) / near + t / far)
end
```

The blend weight was **0** at frame 494, **0.38** at 501 and **1** at 508. Try those three keys on a foreground object and a distant performer. For depths of 10 and 1,000 cm, the middle key gives about 16 cm. Scrub through the focus change before adding motion blur.

## Rehearse the last stretch in FlyCam

Follow [the private match setup](director_first_film.md#set-up-the-shot). These two wide camera marks come from frames 494 and 518. The exercise slows the move down to two seconds. FlyCam interpolates between the marks. Staging the bullet, focus and cast requires separate animation.

Run `mjolnir_camera list` and `mjolnir_camera shots` first. **Set** saves a named pose across maps and reusing a name replaces its value. If either name is taken, change it throughout. Enter the lines individually.

```text
mjolnir_camera set gd1_flight_in 23651.61 48270.32 307.24 -4.32 53.53 -5 44
mjolnir_camera set gd1_flight_out 24716.28 50550.67 159.57 1.98 62.26 0 30
mjolnir_camera play 2 smooth gd1_flight_in gd1_flight_in gd1_flight_out gd1_flight_out
```

Close the console. After a two-second hold, the camera should travel toward Red Base as the view tightens from 44° to 30°. Try **linear** in place of **smooth** to see how a constant-speed approach changes the cut. Press **F8** to return to play.

## Make the cut audible

We placed the game’s Magnum report at **12.00 seconds** and let its echo run under the close-ups. A separate flight sound followed the prop. The tiny snip lands at **17.60 seconds**. Keep the Blood Gulch ambience running so the slow shot still belongs to the canyon.

We made separate dialogue takes for the three characters with ElevenLabs. Sound supplied the extra armor movement, air, snip and radio clicks. The edit used local audio files. You can record your own lines and effects for the same workflow without a voice service or an API key.

For each frame we logged the camera and each helmet’s position and facing. Those measurements let us place the voices in a separate stereo mix for each edit. To try a simpler version, pan by the speaker’s position on screen and soften a voice as it moves away. Check the reverse angle by ear.

The headphone mixes for both films used [KEMAR measurements](https://sound.media.mit.edu/resources/KEMAR.html) by Bill Gardner and Keith Martin, © 1994 MIT Media Laboratory.

The 16 camera shots run through frame 833. The end card holds from 834 to 893 while the engine starts. That sound sets up [Part 2 · Move the Warthog](director_warthog.md).
