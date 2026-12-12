# Pelican Warfare map 0.1.5: how it was built

Map 0.1.5 is the released 0.1.4 with one change, built on 2026-11-29 and not yet
released: **warmup spreads players over the base at the top of the map.** The
scenario gains sixteen cutscene flags, `pwr_warmup_1` to `pwr_warmup_16`, on the
citadel's front court, one per player. MJOLNIRLobby 0.38.6 teleports each player in
warmup to their own (see "Warmup on the neutral base" in
[pelican_warfare.md](pelican_warfare.md)). Nothing else in the map changes: the old
`pwr_warmup` flag and every guarded marker stay where they were, so an older Lobby on
0.1.5 still warms everyone up on `pwr_warmup`.

## What 0.1.4 was

The previous recipes stop at 0.1.3 ([pwr_map_0.1.3.md](pwr_map_0.1.3.md)). 0.1.4
(hub release `05937984`, pack SHA-256 `dd10b3c5…20074a2d`, built 2026-11-28 in the
`elevenlabs_voice_clones_pelican` worktree under `C:/Users/will/.gemini/antigravity/`)
was 0.1.3 with:

- the ElevenLabs voices, a new chunk 950;
- chunk 965 from round 51 (`saturday.51/map-input` in the pelican-warfare Codex
  worktree), to go with a world baked from round 51;
- chunk 997 rebaked from `pilots-work/native-level.pilots.0.1.4.json`: the
  prepare_runtime output of the Spirit pilots, point sets, wave tiers and veteran/ace
  bots (bake-55), plus a Battle Rifle starting profile;
- `map/level.json` with that level's `blam.bots`, `point_sets`, `script` and `set`;
- `--runtime "^1.28.0"` (the veteran and ace bot characters).

Its 997 bake, recovered from that session's task log:

```sh
E=C:/haloce/.claude/worktrees/eager-swanson-9f83a1
$E/target/release/mjolnir.exe level bake native-level.pilots.0.1.4.json \
  --paks "C:/Program Files (x86)/Steam/steamapps/common/Halo Campaign Evolved/Meteorite/Content/Paks" \
  --standalone PWR --bsp "8=$E/out/pwr-rebuild/physics/pwr.sbsp" \
  --world $E/out/pwr-rebuild/world-51/LPE.umap --out-dir bake-0.1.4-pilots
```

The `--bsp` is the collision every map from 0.1.2 on carries (216,901,549 bytes,
`physics/collision_scene.bin` SHA-256 `3a96abdc…3681f58d`). The warmup spots were
planned on that scene.

## Steps

Working files are in this worktree's `out/pwr-rebuild-015/` (not in git).

1. **Plan the spots.** Run
   `python levels/warfare/pwr/plan_warmup_spots.py --scene <eager-swanson>/out/pwr-rebuild/physics --write`.
   It writes `warmup_spots_m` into `layout.json`. Then run
   `python native/lobby/generate_warfare_layout.py` to regenerate `warfare_layout.h`.
2. **Reproduce 0.1.4's 997** with the command above, the same CLI and inputs, into
   `bake-repro`. Both 997 files came out byte-identical to 0.1.4's: `.ucas`
   `d775e1fa…`, `.utoc` `f29d79ee…`. The installed game's Paks were read while the game
   ran; the bake only reads them.
3. **Level.** `level-0.1.5/native-level.pilots.0.1.5.json` is 0.1.4's level with
   `prepare_runtime.warmup_spot_flags()` appended to `blam.cutscene_flags`, after the
   twelve `pwr_` flags. Today's `prepare_runtime.apply()` returns that file unchanged,
   so it is exactly what the tool makes from 0.1.4's level. `pwr_transports.hsc` is
   copied beside it.
4. **Bake 997** with the same command, the new level and `--out-dir bake-0.1.5`.
   Its log differs from the reproduction's only by the 16 new flag lines, the flag
   count (39 to 55) and the scenario payload (3,452,819 to 3,453,914 bytes). Read back
   with `mjolnir values --group scenario --tag PWR-scenario`, the flags carry their
   names, positions and facing (-π/2, as `pwr_warmup`'s). 997: `.ucas` `d72050c5…`,
   `.utoc` `2b8bc93b…`.
5. **Map input** `map-input-0.1.5`: every member of 0.1.4's `map-input-0.1.4` is
   hard-linked, except chunk 997 (from `bake-0.1.5`) and `pwr.level.json`. The level
   file is 0.1.4's with the same sixteen flags appended. The links were removed
   before the new files were written, so no shared file changed.
6. **Pack** with 0.1.4's metadata and `--version 0.1.5`:
   `mjolnir map pack map-input-0.1.5 --code PWR --version 0.1.5 --slug pelican-warfare
   --game halo1 --size large --players 2-16 --vehicles true --runtime "^1.28.0"
   --summary "<0.1.4's>" --sign`.
7. **Loss check.** `release_loss.py` against 0.1.4 reports nothing lost. Members
   changed: chunk 997 (`.utoc`, `.ucas`), `map/level.json` (the 16 flags), and the
   pack's own `mjolnir.json` (version only) and `signature.json`.

Output: `out/pwr-rebuild-015/pelican-warfare-0.1.5.mjolnir` (not in git), SHA-256
`595617f4…a169d257b`, 705 MB. Players on 0.1.4 download chunk 997 and the level file.

## Ship the map and the Lobby together, in either order

The flags do nothing without MJOLNIRLobby 0.38.6, and 0.38.6 does nothing without the
flags. Either can ship first. 0.38.6 on 0.1.4 warms everyone up on `pwr_warmup`, as
0.1.4 always did. 0.1.5 under an older Lobby does the same.

## Proven, and not yet

Proven offline:

- The 16 spots are on the court's floor (129.7349 m). Nothing in a biped's height
  band is closer than 17.48 m to any of them in the compiled collision (the
  planner's `nearest_obstruction_m`: 17.48 to 41.29 m).
- The decor rows near the court are only the flush gate-approach paving and two
  lights at the building.
- The native tests and the layout tests pass. `test_runtime.py` and
  `test_check_native_contract.py` fail as they already do on main (2, and 5 plus
  1 error), and the new runtime test passes.

Proven in game on PC 1, solo, 2026-11-29. Setup:

- PC 1 was on the released PWR 0.1.4 and mods 0.62.3.
- This 997 was installed as a dev build (`mjolnir dev install --name MJOLNIRMAP-PWR`).
- The Lobby DLL was built from this branch on main after #490.
- A private host: `mjolnir_auto host PWR warfare private`.

Results:

- `fireteam.log` read `PWR accepted (layout 3, 16 of 16 warmup spots)`.
- The player in slot 0 stood at (-4.000, 636.000, 129.735), which is
  `pwr_warmup_1` on the court floor, facing out over the map.
- After `blam (unit_kill (player_get 0))` in warmup, the new body came back to
  the same spot.
- No HS rejection named a `pwr_warmup_` flag.
- PC 1 was then restored to its released DLL, with no dev builds.

Not yet:

- This pack installed whole (`map-input-0.1.5` through the launcher or
  `dev install` of every container).
- More than one player: a two-PC warmup, each player on their own spot.
