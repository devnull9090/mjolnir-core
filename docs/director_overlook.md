# Overlook · Blood Gulch Lager

How do you take a sip through a sealed helmet? In Overlook, Red does it in full view of the camera. The trick is to make everything up to that moment, from the pull tab to the tap on the visor, look and sound convincing.

The [original clip](https://x.com/gamingnostaIgia/status/2135424533247017284/video/1) shared by [@gamingnostaIgia](https://x.com/gamingnostaIgia) on X inspired this remake. We kept the slow push across the canyon and added the close-up of the can opening.

[Watch in 4K](https://www.youtube.com/watch?v=lqVq5vxoajU) · [Watch the Short](https://www.youtube.com/shorts/ZIY5R_ZKxuI) · [TikTok](https://www.tiktok.com/@devnull9090/video/7723117147790036238)

[Compare the wide and portrait cameras](/director#overlook) · [Download the shot list](/director/overlook.csv)

![Frame 48. Red lifts the tab as the scored panel folds inward and the first drops rise through the opening.](images/director/overlook-48.webp)

The film has **two shots and one cut**. At 30 fps the close-up lasts 90 frames. The view over Blood Gulch lasts another 302. The shot list divides the action into ten beats and gives a camera position, rotation and horizontal field of view for each format. Frame numbers start at zero.

## Give the lid two moving parts

In Blender, start with a cylinder. Round the lip and recess the top so light catches the rolled edge. Cut an opening and fit a separate panel into it. Leave a narrow gap around the panel to show the score line.

Keep the rivet fixed to the lid. Give the pull tab a pivot just in front of the rivet, and put the panel’s pivot on its uncut edge. Lifting the back of the tab should drive its nose down. Animate the panel separately so it stays inside the can when the tab springs back.

| Film frame | Tab lifts | Panel folds in | What to check |
| --- | --- | --- | --- |
| 0 | 2° | 0° | The tab clears the lid. The seal is intact. |
| 42 | 13° | 4° | The glove has tension on the lever. |
| 44 | 28° | 24° | A dark opening appears under the nose. |
| 54 | 61° | 78° | The raised tab leaves room for the spray. |
| 69 | 6° | 79° | The tab falls back. The hole stays open. |

If your Blender timeline starts at 1, add one to each frame in the table. To check the contact, look along the rim from the side. Place the fingertip on the moving edge of the tab, then solve the wrist and elbow from that point. We used the same geometry and pivot positions for the props in Unreal.

### Let the spray outlast the snap

Place the sharp click on **frame 43**. Start the hiss just after it. The first few drops leave at slightly different times over the next six frames. Our droplets advance 0.0102 seconds per output frame, about 31% of normal speed. The glove and camera keep their own timing.

For a quick test, animate one bead relative to the opening. In centimetres, its height above the lid is `v × t − 490.5 × t²`, where `v` is the initial upward speed in cm/s and `t` is elapsed time in seconds. Try **100 cm/s**. The bead rises about 5 cm in ten frames on that slower clock. Hide it when it drops back through the surface.

## Cut from the rim to the road

![Frame 127. The Warthog on the road sits between the players and the far base. The launcher and rifle are close enough to show the camera move.](images/director/overlook-127.webp)

Cut on **frame 90**. Carry the last of the fizz into the wind and birds. Start focused on the Warthog, then pull focus back to the helmets. On the [camera comparison](/director#overlook), alternate between **Reveal** and **Settle**. The weapons move toward the bottom of the picture while the distant ridge barely shifts.

We studied the original clip one frame at a time. Tracking the foreground and the ridge separately helped us estimate the push. The portrait camera travels about 98 cm forward and 64 cm down with a fixed 46° lens. The wide view starts lower, travels about 59 cm forward and uses 81°. Both keep the same 30 fps timing.

## Try the push in FlyCam

Use the [private Blood Gulch setup](director_first_film.md#set-up-the-shot). You can rehearse this move with the map alone. The actors, ledge, lighting, focus pull and animated props came from the film’s custom stage. The commands below move only your camera.

Check `mjolnir_camera list` and `mjolnir_camera shots` first. Named poses persist across maps. Use fresh names if either one is taken. Enter each line separately.

```text
mjolnir_camera set bgl_overlook_start 8040.49 29569.35 2327 -16.7 37.8 0 81
mjolnir_camera set bgl_overlook_end 8087.17 29605.56 2289.59 -16.7 37.8 0 81
mjolnir_camera play 10 smooth bgl_overlook_start bgl_overlook_start bgl_overlook_end
```

The repeated first pose gives you ten seconds to close the console and start recording. Keep the next ten seconds. This rehearsal uses the wide camera’s endpoints with a simple ease. Try `linear` in place of `smooth` and watch how the foreground moves at the start. Press **F8** to return to the player.

For a vertical pass, use a 9:16 viewport. Copy the portrait values for **Reveal** and **Settle** from the shot list, in the same order as the wide values above. Compare how much of the ring you can see.

## Sell the sip

Red lifts the can at frame 147. The rim touches the visor at **184**. Hold that point against the helmet while the head tips back, and let the elbow rise with the can. Check a side view for daylight between metal and glass. At frame 242, release the contact before returning the hand to the thigh.

Put a light metal tap on the contact frame and leave a beat before the gulp. We positioned those sounds at Red’s helmet and mixed them separately for each camera. Blue stays still enough that the eye follows the can. Watch the shot once with the sound off, then listen for the moment you believe Red actually took a drink.

Both finished views run **392 frames, or 13.07 seconds**. For the single take, start at the reveal and subtract 90 from each remaining cue. The visor tap lands at frame 94. See [Cut, mix and check](director_first_film.md#cut-mix-and-check) for the export checklist.
