# Grass Detail 2 · Move the Warthog

“Just a hair to the left.” A tiny hand gesture sets up a canyon-sized parking job. This Director breakdown follows the Warthog from the driver’s seat to the jump, the landing and the one inch that actually matters.

[Watch in 4K](https://www.youtube.com/watch?v=OXJNW1hJDBo) · [Watch the Short](https://www.youtube.com/shorts/_ODmaxj7AFY) · [TikTok](https://www.tiktok.com/@devnull9090/video/7723116129798950157)

[Compare the wide and portrait cameras](/director#part-2) · [Download the shot list](/director/grass-detail-2.csv)

![Frame 272. The camera passes underneath the Warthog. A strip of sky separates all four wheels from the canyon walls.](images/director/orbit.webp)

## Give the stunt a unit of measure

The first shot travels from a tire to Orange leaning out of the driver’s seat. At frame 90 we cut to the spotter. Both gloves are open. The gap narrows on “hair” and the pair moves together on “left.” The audience can now measure everything the driver does against that gap.

We used the same Armory looks and voices as [Part 1](director_grass_detail.md). For the gesture, we aimed each wrist from the wrist joint toward the knuckles and used the line across the palm to keep the glove upright. The arm solver reached for those two moving targets. In the driver’s seat, the Warthog idle animation supplied the base pose and separate targets kept both hands on the wheel.

**Try it in silhouette.** Mute the take and watch the two hands at phone size. Can you tell how far to move and which way? If the gloves merge, widen the gap or move the camera off the line between them.

## Separate the road, the jump and the camera

The custom rig used the in-game Warthog’s parts and materials. We hid the original vehicle from the capture camera, then animated the separate rig. That let us turn the wheels, steer the hubs and compress the suspension independently while keeping the same path for both edits.

| Frames at 30 fps | Direction |
| --- | --- |
| 175–231 | Spin the rear wheel, kick up dust and slide past Red Base. The phone camera starts near tread height. |
| 232–244 | Cut ahead to the lip of the ridge. The engine carries across the missing stretch of road. |
| 245–306 | Ease time near the apex. Sweep the camera underneath the chassis and bring the horizon back into view. |
| 307–330 | Cut to a low landing angle. Front tires hit at 310 and rear tires at 313. |
| 331–395 | Let the suspension recover into the slide. Keep the driver visible through the dust. |
| 396–689 | Push toward Orange, cut to Mac lowering the Magnum and come back for the driver’s downward glance. |
| 690–833 | Rack focus to the trapped blade. Reverse 2.54 cm between 783 and 795. Hold as the tip springs up. |

### Slow the clock, keep the arc

On the ground we sampled terrain under each wheel. In the air we used gravity and a separate clock. The table shows how much simulated flight had elapsed at each output frame. Only **0.098 seconds** of flight pass over the twelve frames from 270 to 282. That gives the camera time to get underneath.

| Output frame | 245 | 253 | 261 | 270 | 282 | 291 | 302 | 310 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Flight seconds | 0 | 0.36 | 0.657 | 0.83 | 0.928 | 1.036 | 1.506 | 1.84 |

To try the arc on a simple block, choose takeoff and touchdown heights in centimetres. Sample this curve at the times above and key the result on the block’s vertical axis. Advance horizontally by the same fraction of flight time, `t / 1.84`.

```lua
local function height(startZ, endZ, t)
    local duration = 1.84
    local velocity = (endZ - startZ) / duration + 490.5 * duration
    return startZ + velocity * t - 490.5 * t * t
end
```

At 0 the block should sit at the start height. At 1.84 it should touch down at the end height. Keep the camera on the output clock. Aim at the chassis, use a consistent sideways axis as you pass underneath, then ease in the roll. This prevents a sudden flip when the lens points straight up.

We checked the pose at full speed before adding blur. For the fastest action we sampled the moving camera, wheels and dust **16 times per frame** and averaged the exposures in linear light. We kept every exposure on its own side of a cut so a new shot never inherited a ghost of the old one.

## Try the slide camera

Use [the FlyCam setup](director_first_film.md#set-up-the-shot) on Blood Gulch. The following wide marks come from frames 331, 365 and 395. The exercise follows the slide with two straight camera moves. It leaves the Warthog where it is in your match.

Check `mjolnir_camera list` and `mjolnir_camera shots`. **Set** saves named poses across maps. Choose fresh names throughout if any are already in use. Enter each line separately.

```text
mjolnir_camera set gd2_slide_a 25728.1 52862.02 320.75 -2.19 -150.6 -4.99 38
mjolnir_camera set gd2_slide_b 26673.31 52276.27 332.18 -4.37 -175.74 -0.8 35.91
mjolnir_camera set gd2_slide_c 26760.28 51566.88 282.52 -2.82 156.23 1 34.06
mjolnir_camera play 2 linear gd2_slide_a gd2_slide_a gd2_slide_b gd2_slide_c gd2_slide_c
```

Close the console during the opening hold. Watch the camera turn through the −180° / +180° boundary on the second move. It should follow the short turn. Try **smooth** instead to feel the pause at the middle mark. Exit with **F8**.

## Let the engine follow the picture

We mixed the map’s outdoor ambience with in-game Warthog engine, gear, tire and suspension sounds. The engine follows the slow flight clock. At the landing, space the two suspension hits **0.10 seconds** apart. Reset any speed-based pitch effect across the jump cut to the ridge or it will sound like the vehicle covered the whole distance instantly.

Nearby lines follow the helmets. The two distant replies come over radio. Leave space for the tiny grass pop after the reverse whine. Listen to both stereo edits before you export.

![Frame 744. The tread pins the same blade Mac cut in Part 1. The next move only needs to clear the tip.](images/director/tread.webp)

Both episodes use **834 frames of action and 60 frames of end card**. That makes 894 frames, or 29.8 seconds. For the 3840 × 2160 and 2160 × 3840 masters we kept the same timing and gave each camera its own framing and mix. Use [the first-film checklist](director_first_film.md#cut-mix-and-check) to finish your own edit.
