# Multiplayer balance against the older games

What multiplayer's movement and weapons are tuned to, next to Halo 3, Reach, Halo 2 and Halo 1. The work is tracked in [659](https://github.com/devnull9090/mjolnir-core/issues/659). "This game" is the game as it ships. The CE runtime pack changes the needle rifle to Reach's numbers, 7 head shots, for campaign and Firefight too ([weapon tuning](host_game_settings.md#weapon-tuning)). Only the needle rifle's shot counts, shipped and tuned, have been checked in a live match.

World units are 3.048 m. "Head" and "body" kills are from full health with every bullet hitting. Times are calculated from the tags and the traced fire timing.

## Movement

| | This game | Halo 3 | Reach | Halo 2 | Halo 1 |
|---|---|---|---|---|---|
| Run forward (wu/s) | 2.42 | 2.25 (2.475 in MLG and Hardcore) | 2.2 | 2.25 | 2.25 |
| Strafe and back (wu/s) | 2.178 | 2.0 (2.2) | 1.98 | 2.0 | 2.0 |
| Acceleration (wu/s²) | 9.35 | 9.6 | 8.5 | 9.6 | 9.6 |
| Sprint (wu/s) | 3.25, unlimited | none | 3.57, limited | none | none |
| Jump velocity (wu/s) | 2.3 | 3.08 | 2.3 | 3.08 | 2.1 |
| Jump height, by formula | 1.93 m | 3.47 m | 1.93 m | 3.47 m | 2.09 m (gravity inferred) |

## Combat

| | This game | Halo 3 | Reach | Halo 2 | Halo 1 |
|---|---|---|---|---|---|
| Shield / body | 70 / 45 | 70 / 45 | 70 / 45 | 70 / 45 | 75 / 75 |
| Shield delay + refill | 6 + 3 s | 5 + 2 s | 6 + 3 s | 5 + 2 s | 6 + 4 s |
| BR damage | 11 x 3 | 6 x 3 | none | 6 x 3 | none |
| BR, head | 3 bursts, 0.93 s | 4 bursts, 1.47 s | none | 4 bursts, about 1.5 s | none |
| Needle rifle, head | 2 shots, 0.30 s | none | 7 shots, 1.80 s | none | none |
| DMR, head | 5 shots, 1.47 s | none | 5 shots, 1.47 s | none | none |
| Magnum, head | 4 shots, 1.00 s | 5 shots, 1.73 s | 5 shots, 0.93 s | 13 shots, 1.8 s or more | 3 shots, about 0.6 s |
| Assault rifle, body | 14 shots, 1.30 s | 16 shots, 1.50 s | 17 to 20 shots, 1.6 to 1.9 s | none | 16 shots, 1.0 s |
| SMG, body | 16 shots, 1.00 s | 23 shots, 1.47 s | none | 25 shots, 1.6 s | none |
| Melee damage | 79 | 70 | 79 | 75 | 50 to 60 |
| Swap to BR / magnum | 1.40 / 1.43 s | 0.77 / 0.87 s | none / 0.83 s | not read | not read |
| BR zoom | 0.18 s | 0.20 s | none | not read | none |

## How the simulation uses the values

Addresses are RVAs in `HaloSimulation_tag_release.dll`, build CU4.

- **Player numbers.** Spartans use element 0 of the globals tag's player information (campaign shares it); Elites use element 1.
- **Vitality.** The Spartan model's `damage info` block is live (6 s shield delay). `new damage info`, which says 7 s, is not used for players (`0x67c740`).
- **Breaking a shield.** Damage left over passes to the body, unless the damage effect says it does not spill over. If that hit is on the head and the effect can cause headshots, it kills (`0x6709c0`, `0x66ea80`, `0x6718a0`).
- **Fire timing.** A gun with a fixed shot count waits 2 x floor(30 x recovery) + 4 ticks at 60 ticks/s. Automatic fire is rounded to whole thirtieths of a second, so the assault rifle's 12/s is really 10/s (`0x5c97d0`).
- **Weapon switching.** The gun is locked for the length of its first-person `ready` animation (`0x5c4c00`, `0x46b130`).
- **Zoom.** A `weapon zoom time` of 0 means a built-in 0.18 s (`0x5c6f00`). The magnification comes from `zoom levels`, not `magnification range`.
- **Aim assist.** A target must pass a line-of-sight test against simulation collision (`0x27b720`, `0x280870`).
- **Jump trait.** Whole percent, 0 to 400, multiplies jump velocity (`0x21d5a0`). 134 gives Halo 3's height.
