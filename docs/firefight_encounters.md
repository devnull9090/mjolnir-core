# Check AI encounters before and after a bake

Use `mjolnir level validate --encounters` to check a level's spawn candidates, labeled objectives, wave pools and squad budget. After baking, `--baked-bots` compares the same source file with the actual areas, starts and holds the baker kept. Both commands are read-only and work offline.

These options are in the [CLI source](../crates/blam-cli/src/level/encounters.rs). Check `mjolnir level validate --help` if your installed release predates them. The ordinary `level validate` and `level bake` commands keep their existing behavior.

## Run the two-site example

From the repository root, use the [example level](../examples/levels/encounter_check.level.json). With Rust installed, the first command builds and runs the local revision. With a matching CLI on your path, use the second command instead.

```powershell
cargo run --locked -p blam-cli --bin mjolnir -- level validate examples/levels/encounter_check.level.json --encounters
mjolnir level validate examples/levels/encounter_check.level.json --encounters
```

The example deliberately uses simple coordinates so you can check the arithmetic. It is a validation fixture. Before baking a playable level, choose walkable points on your own canvas, supply its geometry, and verify the donor squad and tags there.

| Input | Expected result |
|---|---|
| Two player starts, no bot-specific spawns | Two candidates. The four requested slots cycle through eligible starts. |
| Two regular kinds, one `wave_only` kind | Four slots × two regular kinds = eight regular squads. The wave-only Jackal consumes no regular slots. |
| One cylinder and one sphere labeled `koth_hill` | Two tasks named `koth_hill_0` and `koth_hill_1`. A repeated order on the same label receives a suffix such as `_1`. |
| Three wave squads per hold | Two sites × three = six wave squads. The scenario needs 14 new squads before retained canvas squads. |
| Radius of four world units | The recorded radius is 1,219.2 cm. The first center is the canvas origin plus the placement, or `[-2300, 200, 10]` cm. |

Try a local copy with a typo in `waves.kinds`, or change the objective label to a name missing from `objects`. The check should exit with a diagnostic identifying the missing type or site. An ordinary multiplayer map can omit `blam.bots`. The extra check is for authors who intend to use the bot baker.

## Connect a Forge objective to AI

1. Work from the **bake input**. A packaged loader manifest can include extra fields such as `landscape` or `waterfalls`. See [the level format](level_format.md) for the difference.
2. Set `blam.single_bsp` or supply `blam.active_bsps`. Select a donor in `blam.bots.squad`. Use `bots.spawns` to control AI starts independently, or supply `blam.player_starts`.
3. Put each saved site in `blam.objects`. The baker reads strings in the object's `set` dictionary. Include its exact `multiplayer data.megalo label` in `blam.bots.objectives`. Use `multiplayer data.spawn order` to make a predictable name. Avoid names already used by the roaming tasks `area_0` through `area_15`.
4. Use a `sphere` or `cylinder` with a positive `multiplayer data.boundary width or radius`. Cylinders also need `multiplayer data.boundary positive height` and `multiplayer data.boundary negative height`. Heights are nonnegative magnitudes with a positive combined extent. Boundary dimensions are in Blam world units. Object positions are relative Unreal centimeters.
5. Choose the kinds in `bots.types`. A `wave_only` entry is available to waves. With no types, the ordinary donor kind is `bot`. Tier or wave vitality currently accepts `legendary` and needs an explicit character plus `blam.script` and `blam.clear.scripts`. Verify the character vitality and script file during the bake.
6. Run the check before baking. A label with no compatible boundary fails. If one object on a shared label is a box, the baker skips that object and reports it. Compare the listed holds to your intended sites.

The link is between saved placements and baked tasks. A marker moved during a live match cannot generate new firing positions. A game type still needs a host director to place the squads and assign tasks. See [places to hold](bots.md#places-to-hold), [the CU5 director](firefight_ai.md) and the [wave planner](/docs/firefight).

## Budget pools and transports

The [baker](../crates/blam-cli/src/level.rs) clones single-actor squads. One `sqtm` cell in the [stock table](/docs/firefight#squad-cells) can request multiple actors. Convert body counts to single-actor slots deliberately. An exported planner JSON describes a candidate. It cannot be pasted directly into `blam.bots`.

| Configuration | Number of new squads |
|---|---|
| Regular bots | `count × number of regular types`. Count must be positive and defaults to the number of candidate spawns. |
| Per-site waves | `sites × squads`, with `kinds` used cyclically. |
| Tier pools | `tiers × forks × squads`. Forks default to three. A tier pool can serve different sites. |
| Transport | The vehicle's matching troop seat count replaces `squads` at bake time. The check reports the maximum seats that would fit before retained squads. |

For example, 15 slots and 14 regular kinds require 210 squads. Four tiers with three forks require 12 pools. With 16 eligible passenger seats each, that adds 192, bringing the new total to 402. The scenario's 512 entries also need room for any retained squads. A pool is a reserve of possible placements. The number of enemies alive at once depends on the director and simulation.

The roaming grid rounds its side up to a whole number, then drops empty cells. The CLI warns when a fully occupied grid and the proposed holds could exceed the 32-area budget. The actual grid is available after baking. A baked grid cannot contain more cells than the input grid before empty cells were dropped. Each hold needs at least eight valid firing positions on the main walkable ground. A skipped hold can leave unusable wave slots.

## Compare the result

Run your usual [level bake](level_authoring.md) with the appropriate `--bsp` payload. Compare the input and its matching `<CODE>.bots.json` from that same bake. The second option includes the encounter checks automatically.

```powershell
mjolnir level validate my_level.level.json --baked-bots out/MAP.bots.json
```

| Diagnostic | What to check |
|---|---|
| Start count or position mismatch | Confirm the source revision, bot spawn overrides and canvas origin. The baker can reorder, filter and cycle spawn candidates. |
| Wrong roaming task | Verify the 16 `area_N` tasks against the actual grid. Check for a record from an older bake. |
| Missing hold | Inspect the bake's firing position notices. Move or widen the boundary on the connected ground. |
| Wrong area, changed radius or extra hold | Check objective order and coordinates. Match the files from the same bake. |

The comparison reads schema version 1, checks area bounds and membership, then compares each named hold in absolute centimeters with rounding to tenths. It cannot validate the path of a moving transport, task behavior, allegiance or damage in a running match. A matching record also cannot prove that a script placed its squads.

## Verification

The offline tests use the checked-in example and a generated record. Run `cargo test --locked -p blam-cli --bin mjolnir level::encounters`. They cover duplicate spawn orders, missing labels, invalid bounds, type errors, tier budgets, transport deferral and stale records.

Separate local checks matched 96 input/record pairs across two bakes of 48 converted maps and a Pelican Warfare bake with 11 held sites. Substituting an earlier three-site source for that last record produced an extra-holds diagnostic. These comparisons validate file relationships. They do not establish live AI behavior.
