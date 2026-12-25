# How our multiplayer compares with Halo 3, by the numbers

**Author:** MJOLNIR Core
**Summary:** Playtesters told us the BR kills too fast, jumps feel low and weapon swaps drag. We compared the game's own data with Halo 1, 2, 3 and Reach. They were right about a lot, and a few of the numbers surprised us.
**Tags:** multiplayer, tag-data

After a recent session, a playtest group sent us ten thoughts on movement and combat from a competitive point of view. Campaign Evolved was built as a campaign game, so its weapons and Spartans were never tuned for players fighting each other. We wanted to know how far off they are.

So we compared the values in the game's files with the ones in Halo 1, Halo 2, Halo 3 and Reach, and checked how the engine uses them. Halo 3 is our main yardstick, because so many players name it as the best balanced. Reach matters because this game's engine descends from it.

**None of this has changed in the game yet.** Shot counts and times below are calculated from the game's data, assuming every bullet hits. We still have to confirm them in live matches.

## What needs fixing

| | MJOLNIR today | Halo 3 | Reach |
|---|---|---|---|
| Needle rifle, head shots to kill | **2** (0.30 s) | not in the game | 7 (1.80 s) |
| Battle rifle, bursts to kill | **3** (0.93 s) | 4 (1.47 s) | not in the game |
| Jump height | **1.93 m** | 3.47 m | 1.93 m |
| Putting a gun away and drawing the BR | **1.40 s** | 0.77 s | not in the game |
| Shields full again after the last hit | 9 s | 7 s | 9 s |

**The needle rifle** is the furthest off. Each needle does 18 damage, three times Reach's 6, and needles do double damage to shields. Two hits strip a full shield with just enough left over for the headshot.

**The battle rifle** does 11 damage a bullet where Halo 3's does 6. That one number is the difference between a 3-shot and a 4-shot BR.

**Jumping** is the biggest movement gap. We have Reach's jump exactly, 44% lower than the one in Halo 2 and Halo 3, so jumps on those maps that need full height can't be made. The engine has a jump setting for each match, and 134% should match Halo 3.

**Weapon swaps** are slow for the BR, needle rifle and magnum because a gun can't fire until its draw animation ends, and theirs run long. The DMR takes 0.77 s, the same as in Reach.

The assault rifle, SMG and magnum also kill faster than in Halo 3. If we slowed down only the BR, they would take over, so we'll tune them together.

## What surprised us

**Shields aren't weak.** Ours are the same as Halo 3's: 70 points of shield over 45 of health. Fights end quickly because some guns hit too hard. Stronger shields would slow down every weapon, including the ones that are fine.

**We're already faster than Halo 3.** Strafing is 9% faster than Halo 3's default, and within 1% of its MLG settings. What's slower is changing direction: about 0.47 s for a full reversal, against 0.42 s in default Halo 3. More top speed would make that worse, so if strafing needs help, acceleration is the thing to change.

**Sprint is slower than Reach's**, 1.34 times run speed against 1.62. But ours never runs out, and Halo 3 had no sprint at all. Hosts can already turn it off in GAME SETTINGS.

**The BR's zoom isn't slow on paper**: 0.18 s, against 0.20 s in Halo 3. If it feels slow, something outside the engine's zoom timer is adding to it, or it's the slow weapon swap. We'll time it on screen.

## What we need help with

- **Aim assist through walls.** The game does check for walls, and the BR's aim assist matches Halo 3's, so we can't explain this one yet. If it happens to you, send a clip with the map, the spot and the weapon, and tell us whether bullets went through the wall too.
- **Flag returns.** A dropped flag should return as soon as a teammate touches it, or after 30 seconds. If you've seen a touch do nothing, tell us the map and how the flag was lying. We also plan return options for hosts, like the ones in Halo 3 and Reach.

## What happens next

1. Count the shots and time the swaps in live matches, to confirm the numbers above.
2. Find a way to change multiplayer **without touching campaign**, which uses the same guns and the same Spartan.
3. Start with the needle rifle, then the battle rifle and jump height.
4. Playtest each change before moving to the next.

We haven't decided yet whether Halo 3 style tuning becomes the default or a choice for the host. Tell us which you'd prefer.

The Pit, Narrows, Countdown and Zealot were also requested. We have source maps to work from for all four, and they're on the list. Coliseum, Recharge and Live Fire come from Halo 5 and Infinite, so those would have to be built from scratch.

You can follow all of it, with the full tables for all five games, in the [balance tracking issue](https://github.com/devnull9090/mjolnir-core/issues/659).
