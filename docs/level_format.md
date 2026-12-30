# The MJOLNIR level format (`.level.json`)

The interchange format of the level authoring pipeline: what the Blender exporter writes, what
`mjolnir level bake` turns into a scenario override, and what the `MJOLNIRLevelLoader` UE4SS mod
reads at runtime. One file describes one custom level.

A level is baked one of two ways. Every published map is a **standalone scenario** with its own
BSP and world ([map_distribution.md](map_distribution.md)). The older lane, still used for
authoring and tests, is the **map variant**: a shipped campaign scenario's world and BSP stay as
the canvas, and the level is everything placed on top. That split exists because the Blam simulation
collides only with its own world — BSP plus Blam objects — and ignores Unreal geometry entirely
(verified 2026-08-19, [multiplayer_investigation_notes.md](multiplayer_investigation_notes.md)).
The format therefore carries two kinds of content:

| Lane | Section | Spawned by | Solid? |
|---|---|---|---|
| Blam objects | `blam.*` | the sim, from the baked `scnr` override | **yes** — pawns, vehicles, projectiles all collide |
| Unreal decor | `decor` | `MJOLNIRLevelLoader` at runtime | no — visuals only |

Anything the player must stand on, drive over, hide behind, or shoot goes in `blam.*`.
Anything that only needs to look right can go in `decor`.

A standalone bake (`mjolnir level bake --standalone CODE`) ships the result as a new launchable
scenario instead of an override of the canvas, and can give it a structure BSP (`--bsp`) and an
Unreal world (`--world`) of its own; the converted CE maps are built that way
([ce_map_conversion.md](ce_map_conversion.md)).

## Units, axes, angles

The file stores **UE-native values**: centimeters, Unreal's left-handed Z-up axes, rotations in
degrees as `[pitch, yaw, roll]`. The Lua loader consumes them conversion-free; the two converters
live at the edges:

| Edge | Conversion |
|---|---|
| Blender → file (exporter) | meters → cm (×100); **negate Y**; Blender Z-up right-handed → UE Z-up left-handed |
| file → Blam (`level bake`) | cm → world units (÷304.8); **negate Y**; rotation mapping is verified against live spawns during bake development |

Worked example: a Blender object at `(2.0 m, 3.0 m, 0.5 m)` exports as `[200, -300, 50]` UE cm.
Baked to Blam (with origin `[0,0,0]`): `(0.656, 0.984, 0.164)` wu — the double Y-negation means
**Blam Y equals Blender Y**. Sign bugs live here; when in doubt, spawn something and read the
engine position back (the proven check: a weapon placed at Blam `(8.0, 47.0, 65.5)` appears at
engine `(800, -4700, 6551)` relative cm — see [tag_data_pipeline.md](tag_data_pipeline.md)).

All positions in the file are **relative to `canvas.origin`** (a UE-space point on the canvas
map). Author around your own origin in Blender; move the whole level by editing one value.

## Top-level shape

```jsonc
{
  "schema_version": 1,
  "name": "proving_ground",          // slug: [a-z0-9_]+, used in filenames
  "title": "Proving Ground",         // display name
  "canvas": {
    "scenario": "B40",               // one of the 13 shipped scenario names
    "origin": [76200, -30480, 1800]  // UE cm, absolute; all positions below are relative to it
  },

  "environment": {                   // spawned by the loader; the bake ignores it
    "sun":       { "pitch": -50, "yaw": 30, "intensity": 8.0 },
    "skylight":  { "intensity": 3.0 },
    "atmosphere": true
  },

  "blam": {                          // consumed by `mjolnir level bake`. The loader also reads named_locations.
    "clear": {                       // neutralize the host mission
      "squads": true,                // zero AI squads
      "bipeds": true,                // remove placed bipeds
      "weapons": true,               // remove the mission's own weapon placements
      "vehicles": true,              // remove the mission's own vehicle placements
      "equipment": true,             // remove the mission's own equipment placements
      "scripts": true                // stub the mission's HSC scripts
    },
    "player_representations": [ { "third person unit": "bipd:..." } ], // this map's players: every row, as `--set` values
    "player_starts": [               // >= 2 for co-op
      { "pos": [0, 0, 0],    "yaw": 0 },
      { "pos": [4000, 0, 0], "yaw": 180 }
    ],
    "vehicles": [
      { "type": "warthog", "pos": [800, 600, 0], "yaw": 90 }
    ],
    "weapons": [
      { "type": "assault_rifle", "pos": [200, 0, 50], "yaw": 0 }
    ],
    "equipment": [                   // pickups: grenades, powerups, ammo
      { "type": "active_camouflage", "pos": [2000, 0, 0] }
    ],
    "objects": [                     // the structures lane — these are SOLID
      { "tag": "objects\\props\\covenant\\cov_portable_shield\\cov_portable_shield",
        "group": "scenery",
        "pos": [1000, 0, 0], "rot": [0, 45, 0] }
    ]
  },

  "decor": [                         // consumed by MJOLNIRLevelLoader, ignored by bake — NOT solid
    { "id": "banner_l",
      "mesh": "/Engine/BasicShapes/Cube.Cube",
      "pos": [0, -2000, 300], "rot": [0, 0, 0], "scale": [0.2, 6, 4],
      "tint": [0.8, 0.2, 0.2, 1.0],
      "materials": ["", "/Game/.../MI_Ground.MI_Ground"] }   // slot 0, slot 1, ...
  ],

  "markers": [                       // named points; ce_objectives.py turns some into objectives
    { "name": "flag_red", "pos": [0, 0, 0] }
  ]
}
```

[`defs/level/level.schema.json`](../defs/level/level.schema.json) is a JSON Schema for the
format, but it has fallen behind the keys below and nothing in the repository reads it.
`mjolnir level validate <file>` checks a file the way the bake reads it (`LevelFile` in
`crates/blam-cli/src/level.rs`): no unknown keys, one of the 13 canvas scenarios, a slug `name`,
known palette types, and `scenery`, `crates`, `machines` or `controls` objects. The keys a remastered map adds for the
loader alone are unknown to it (see *Keys a converted map adds*).

## Section notes

### `canvas`

`scenario` must be one of the 13 launchable names (`A15 A30 A50 B30 B40 C10 C20 C45 D20 D40
E10 E20 E30`) — the canvas has to be a shipped scenario; a new launchable name comes from a
standalone bake, which registers its codename (`pakchunk996-MJOLNIRREG_P`). The default
canvas for the pipeline is **B40** (fullest vehicle palette, large flat canyon floors).
`origin` should sit on walkable BSP: the level's playable area must lie on the canvas map's
Blam collision, because that is the only floor the sim knows.

### `environment`

Sun, skylight and atmosphere, spawned by `MJOLNIRLevelLoader` when the world
arrives. It exists because `blam.clear` is now the default for an exported
level: once the host mission's own placements are gone, so is anything that was
lighting them, and an unlit canvas reads as a black void rather than a level.

All three keys are optional and each falls back to the shown default. `sun`
becomes a `DirectionalLight`, `skylight` a real-time-capture `SkyLight`, and
`atmosphere: false` suppresses the `SkyAtmosphere`. The bake never reads this
section, so lighting changes are a `mjolnir_level_reload` away — no re-bake, no
restart.

A converted CE map also carries `post` (a fixed exposure, docs/re/fork_renderer.md)
and may carry `light_scale` (default 256). With a fixed exposure, the loader
multiplies the sun and skylight by the scale and lowers the exposure by
log2 of it. The CE materials divide the exposure back out, so the level looks
the same, while the game's own physical lights (headlights, muzzle flashes,
effects) come down to their designed strength next to it. At scale 1 a
Warthog headlight was 160 times the sun and turned whatever it reached white.
`mjolnir_light_scale <k>` tries a value live; `default` hands it back to the file.

`skylight` takes more than `intensity`. `color` tints it. `physical: true`
leaves the intensity as written (not multiplied by the light scale), for a
sky that already draws in the scale's frame. `realtime: false` makes it one
capture of the scene in place of the real-time capture, which holds only the
atmosphere, clouds and height fog; `recapture_after_load: true` takes that
capture once the level is dressed. `cubemap` (`texture`, `intensity`, `color`,
`below`) names a cube texture to use in place of any capture, at its own
strength and colour, with `below` the lower half's one colour as a share of
the upper's: a Halo 3 map names the masters' white cube and colours it from
its lightmap (docs/h3_map_conversion.md), since the level's own surfaces take
no sky light and the game's weapons, players and vehicles take all of theirs
from it. The keys beside `cubemap` are what a loader older than 0.23.2, or a
runtime pack without the cube, lights by. Such a level also sets
`post.sky_leak` to 1, past the range below: half its sky light is traced and
half let through, so a closed room is not black.

`post.auto_exposure` replaces the fixed exposure with Unreal's own auto
exposure: `min_brightness` and `max_brightness` (EV100, the range the metered
brightness is held in), `bias`, and optionally `speed_up` and `speed_down`.
The loader sets them once. The light scale still applies, and the level's
bounds and materials must already include it. Halo 3 maps set it from their
camera FX (docs/h3_map_conversion.md).

`post.bloom` sets the bloom's intensity and `post.bloom_threshold` the exposed
brightness below which nothing blooms (Unreal's default, -1, blooms the whole
frame). Halo 3 maps set both from their camera FX (docs/h3_map_conversion.md).

`post.max_traced_roughness` caps which surfaces get ray-traced Lumen
reflections: anything rougher reflects from Lumen's radiance cache instead.
Use it only where the surfaces are actually rough. The cache is too coarse for
near-mirror metal: on the Forge pieces' first material, the game's layered
`+MIP_FR_Gen_Metal` at roughness 0.15, a cap of 0.1 turned the metal blotchy.
With the UNSC painted and rough metal the packs use now, the Forge maps' 0.1
looks the same as tracing and took a floor-heavy 4K view on Crossline from 7.61
to 5.86 ms of GPU time (RTX 5090, 2026-11-02). Turning Lumen reflections off
instead leaves metal black.

`post.sky_leak` (0 to about 0.3) lets that fraction of the sky light into
enclosed spaces (Lumen's skylight leaking). Lit by Lumen alone, Zanzibar's rooms
(`lumen_cells`) took their light from the sunlit sand and walls outside and went
yellow; 0.2 brings back neutral concrete and keeps the stairwells' shade.

Two more keys come from a CE map's sky and BSP:

- `sky_fog: { color, start, density, height, max_opacity }`. A CE sky with no model,
  such as Coldsnap's, draws as its outdoor fog colour. The loader spawns an
  `ExponentialHeightFog` that starts at `start` (cm, CE's opaque distance),
  so everything farther away turns `color`, the empty sky included. `color`
  is linear and is raised by the light scale like a light. `density`
  defaults to 0.5. `height` (default 400,000 cm) is how far above the canvas
  origin the fog sits. `max_opacity` (default 1) lets the sky show through:
  a Halo 2 sky tag gives its own fog a density, 0.15 on Tombstone
  (MJOLNIRLevelLoader 0.32.1 and later; an older one draws it at 1).
- `weather: { system, copies, params, follow }`. A Niagara system the game
  ships, `copies` of it (1 to 16), each given `params` (user parameters by
  name, floats). The PNW snow fills a box around its component, not around
  the view, so the copies are spawned in the world at the camera and follow
  it (checked ten times a second, moved once the camera has gone half a
  metre) unless `follow` is false. Attaching them to the camera draws
  nothing, because the camera manager is a hidden actor. `roofs`
  (`{ cell, reach, cells }`, written by `gen_ce_level.py`) lists the
  ceilings over the level by cell; while one is within `reach` above the
  camera the copies are hidden, as CE's weather polygons kept snow out from
  under Coldsnap's roofs.

`MJOLNIRWorldBuilder` stands down for any world that has a level file, so its
auto-built sun and floor pad cannot land on top of an authored environment.

### `blam.vehicles` / `blam.weapons` / `blam.equipment` — `type` values

Friendly names resolve through [`defs/level/palette-map.json`](../defs/level/palette-map.json)
to tag paths. A type the canvas palette lacks gets a palette entry of its own, cloned from entry
0 and re-pointed (B40 has no shotgun or fuel rod, for example); the canvas needs at least one
placement and one palette entry of that kind to clone from. The palette map records what each of
the 13 canvases already carries (B40: warthog, ghost, scorpion, banshee, wraith, shade, pelican).
The added object's assets may still not be streamed for that map; treat cross-map placements as
experimental.

A placement can also name a tag of its own with `tag`, a path built with `mjolnir new-tag`; `type` then only labels it. The tag's container must be installed beside the map. A clone of the Warthog placed this way loads, boards and drives, also when bound to a cloned Blueprint.

### `blam.objects` — the structures lane

Each entry becomes a `scenery`, `crates` or `machines` placement in the scnr (palette entry
appended as needed, element cloned from a donor and re-pointed). Object tags bring their own
collision and render models, so this is how ramps, walls, bases, and cover are built. Block
capacity is generous (scenery 2000, crates 1536, palettes 256 each). A machine is cut loose
from the donor's device groups (power and position group `none`), so it runs on its own: a
gear turns from the map's start. Controls need device-group wiring and are not supported. Tag
paths must exist in the shipped tag set (`mjolnir list --paks ... --group scenery`, or `--group
crate` for crates) or in a container installed beside the map (Halo 2's machines,
`tools/level/h2_machines.py`).

### `blam.clear`

The host mission keeps running under the variant — its AI, objectives, and scripting are noise
for an arena level. The bake runs its placement passes **first** and the clears afterwards, so each
clone still has a shipped donor to copy from; the clear then keeps only the
elements this bake appended (`Op::KeepLast`) and drops the mission's prefix.
`clear` empties the relevant placement blocks (counts set to zero or
elements disabled; `equipment` covers the mission's equipment placements, and `blocks` names any
other root block to empty, e.g. `["machines", "scenario kill triggers"]`) and `scripts: true`
swaps the scenario's HSC source for one startup script (mechanism proven — script sections already resize through `blam-tag::write::Edits`). Expect
per-mission iteration on how much clearing a mission tolerates before something native asserts.

That startup script is not optional dressing. A Blam map boots faded to black with the HUD
hidden and **every player input faded out**; the mission's own script hands them back, and this
engine's missions do it through `f_insertion_fade_to_gameplay` (decompile any shipped scenario
with `mjolnir script --tag B40 --decompile`): wait for `(game_all_players_active)`, then
`(player_control_fade_in_all_input 1.0)`, `(chud_cinematic_fade 1.0 30)`, `(fade_in 0 0 0 30)`
and `(unit_raise_weapon player0 30)`. A stub that only fades the screen in and calls
`player_enable_input` leaves the player able to look around but not move, shoot or switch
weapons — a cutscene lock with no cutscene. The stub the bake writes does the full handoff.

Until 2026-11-02 that stub never actually loaded, in any bake: the bake dropped the script source
(since the first stub), and from 2026-09-10 the stub also carried an unregistered string id. Either one makes the engine load the scenario with no
scripts at all ([re/ce_map_scripts.md](re/ce_map_scripts.md)). The bake now keeps the source and
refuses any `string_id` literal missing from `defs/hce/string-ids.json`.

### Names, volumes and flags for a script

`blam.object_names` lists names a script can use; a placement claims one with
`name`. A name no placement claims stays in the block, and the engine drops any
script that uses it. `placed: false` leaves a placement for `object_create`.
`blam.trigger_volumes` are box volumes (`name`, `pos` their corner, `forward`,
`up`, `extents` in wu). `blam.cutscene_flags` are `pos`, `yaw`, optional `pitch`
and `name`, and go past the canvas's count by cloning. `blam.device_groups` are
`name`, `initial_value`, `flags`, for a placement's `power_group` and
`position_group`; a device with neither gets private groups, which is all a
script watching a control needs. `objects[].group` takes `controls`.

Machines and controls stay out of the map variant's palettes: a tag listed there
is not created from its placement.

`tools/level/add_devices.py` writes all of this for a converted CE map
([re/ce_map_scripts.md](re/ce_map_scripts.md)), and the runtime level's `devices`
list, which `MJOLNIRLevelLoader/Scripts/devices.lua` rides the map's meshes on.

### `blam.named_locations`

Optional callouts beside the motion tracker. This example puts one name over
a triangular platform. Omitting the block keeps the map title in uncovered areas.

```json
{
  "names": ["platform"],
  "labels": { "platform": { "en": "Platform", "es-419": "Plataforma" } },
  "volumes": [{
    "key": "platform", "height": 400, "sink": 25,
    "points": [[0,0,0,0,0], [600,0,0,0,0], [0,600,0,0,0]]
  }]
}
```

- Keep the source order of `names` (1–255 entries). Duplicate and unused
  slots are valid. Each used key needs a slot and English text. Labels are
  single lines of 1–127 UTF-8 bytes. Missing Spanish text falls back to English.
- Use 1–128 regions total. The first matching polygon wins. Each has 3–32
  points with canvas-relative XYZ in Unreal cm followed by two source normal
  angles. Vertical limits include minimum Z minus `sink` through maximum Z
  plus `height`. A negative sink raises the lower limit.
- Optional `territories` follow the polygons. Each row has a numeric `id`,
  `key`, `markers` (XYZ triples), positive `radius` and nonnegative `above`
  and `below` in cm. The first marker is the cylinder center. The converter
  derives the dimensions from the original Halo 2 flags. Use `"volumes": []`
  for a territory-only map.

Keep the block in the packaged level file. The baker can link matching
stock names to a scenario location table. The loader and HUD use map-local
text for imported names. See [conversion and updating older maps](re/named_location_volumes.md#updating-older-conversions).

### `blam.script` — the level's own scripts

`"script": "my_level.hsc"` (a path relative to the level file) is compiled into the scenario
beside the startup stub, so it needs `clear.scripts`. Object, device-group, trigger-volume and
flag names resolve against the scenario as the bake leaves it, so don't clear the blocks the
script names (for example, keep `machines`, `controls` and `object names` for a script that
drives doors). Startup, dormant and continuous scripts all run in a multiplayer match. Script
names need not be registered string ids, but `string_id` arguments must be.

Names compile to block indices when the clears run, before `map_variant`, `single_bsp`, `bots`
and `set`. A later pass that adds or removes elements of `object names`, `trigger volumes`,
`cutscene flags` or `device groups` would silently point the script at the wrong element.
None does today. Keep it that way, or move the compile after them.
`examples/levels/device_test/` is a worked example: a switch that opens a door, on B40's
elevator room.

### `blam.world_bounds`, `blam.set`, `blam.active_bsps`, `blam.single_bsp`, `blam.map_variant`, `blam.forge`, `blam.cutscene_flags`

- `world_bounds`: `[{ "bsp": 8, "min": [x, y, z], "max": [x, y, z] }]`, Halo
  wu. Sets a structure BSP's box in the scenario; the boxes decide which BSP a
  point belongs to, and a point outside every box is outside the world.
- `set`: `{ "field path": "value" }` for any other scenario field, in the form
  the inspector prints (`"type": "multiplayer"`). Applied last.
- `active_bsps`: `[8]` makes the starting zone set (zone set 0) load only these
  BSPs, and trims its PVS to match. A map on its own BSP needs this: every other
  canvas BSP left active claims its own space. Each kept BSP's PVS clusters
  keep their bit vectors and seam cluster references for the kept BSPs only.
- `single_bsp`: `8` (the BSP `active_bsps` lists) makes that BSP the
  scenario's only one, at index 0. The bake applies it after `--bsp`, so
  `--bsp` and `world_bounds` still name the canvas index. The per-BSP tables
  keep its element; only zone set 0 and its PVS and audibility entries stay;
  the designs, soft ceilings, seams, other insertion points and their player
  starts go; and every placement's origin BSP becomes 0. The BSP tag must be
  built for index 0 (`level collision --own-bsp --bsp-index 0`).
- `map_variant`: `true` adds the `map variant palettes`: one per category
  (weapons, vehicles, equipment, scenery), listing every tag the level places
  and every kind `defs/level/palette-map.json` knows (not the pelican, space
  banshee, seraph or battle rifle, unless the level places one), with no
  quota. Under a multiplayer (Megalo) engine,
  objects whose tags carry multiplayer data exist only through the map
  variant, which the simulation builds from the palette-listed placements; in
  Forge the palettes are what the Monitor places from
  ([forge.md](forge.md)).
- `forge`: Forge's limits, with `map_variant`. `{ "budget": 500, "price":
  { "scorpion": 150 }, "maximum": { "scorpion": 2 } }`. `budget` is the
  scenario's `sandbox budget`; `price` (`price per instance`, counted against
  the budget) and `maximum` (`maximum allowed`, 0 for no quota) are per
  palette-map kind, or tag path for scenery. Each value replaces the default in
  `defs/level/palette-map.json`'s `forge` section, which sets none. The
  simulation enforces them when placing; with no budget, only free objects
  can be placed, so set a budget whenever you set prices.
- `cutscene_flags`: `[{ "pos": [x, y, z], "yaw": 0 }]` moves the canvas's first
  cutscene flags to these points, so their names stay valid for
  `player_teleport` / `object_teleport` from the Blam console.
- `point_sets`: `[{ "name": "ps_way_out", "points": [[x, y, z], ...] }]`
  replaces the canvas's script point sets, for `blam.script`'s command scripts
  (`cs_fly_to ps_way_out/p0`). Each is a clone of the canvas set with the
  longest run of points named `p0`, `p1` ... (the engine finds a point by that
  name; B40's longest is 14), renamed and moved, as flying points with no
  sector. A `clear` of "scripting data" keeps them. Pelican Warfare's Spirits
  leave this way (`levels/warfare/pwr/prepare_runtime.py`).

A `blam.objects`, `vehicles`, `weapons` or `equipment` element also takes `set`:
fields of the placement, relative to its element
(`"multiplayer data.owner team": "neutral"`).

The bake creates every placed object at rest (`object data.placement flags`
0x20). With `blam.map_variant`, MJOLNIR Lobby holds an at-rest weapon or
equipment where it is placed, as a levitating pickup (#535). A pickup meant to
fall into place sets `"object data.placement flags": "0x0"`, as the CE
conversions and Crossline do.

### `blam.forge_packs` and `blam.forge_objects`

Both add palette entries without placing objects in the starting layout and
require `blam.map_variant: true` and `level bake --standalone`. The baker also
adds their tag packages to the scenario's cooked preloads. Missing references
fail the bake; their runtime/pack containers must be in its input Paks view.

`forge_packs` declares exact community pack versions and an ordered subset of
their block IDs/tags. The map packer keeps these declarations and emits exact
Hub dependencies. See [the Forge pack contract](forge_packs.md#add-a-pack-to-a-map)
for the complete shape. There are at most 63 packs and 200 custom references.

`forge_objects` lists up to 64 existing runtime tags, for example:

```json
"forge_objects": [
  { "group": "scenery", "tag": "objects\\multi\\spawning\\player_spawn" },
  { "group": "scenery", "tag": "objects\\multi\\teleporters\\teleporter_sender" },
  { "group": "scenery", "tag": "objects\\multi\\teleporters\\teleporter_receiver" },
  { "group": "scenery", "tag": "objects\\multi\\teleporters\\teleporter_2way" }
]
```

Groups are `scenery` or `crates`; tag path segments contain lowercase letters,
digits, underscores or hyphens. Duplicate group/tag pairs are rejected. Paths
under `objects\mjolnir\forge\` must use `forge_packs` so a model cannot lose
its versioned dependency. Preplaced objects that also appear in either list
retain the declared palette order instead of gaining a second scenery entry.
The combined palette, including standard weapons/vehicles/equipment, must fit
the engine's 255-entry limit.

### `kill_floor`

Top-level `"kill_floor": -600` kills players below absolute Unreal Z −600 cm.
The value must be finite. This is a runtime host check in MJOLNIRLevelLoader;
the bake does not create a collision plane or kill volume. The original level
JSON is retained in the map archive, so the value reaches the loader. Omit it
or use `null` to leave the loader's per-map default in effect.

### `blam.pathfinding` — sectors from instanced geometry ([engine_ai_pathfinding.md](engine_ai_pathfinding.md))

```jsonc
"pathfinding": {
  "instances": "static",    // which instances get sectors: "static", those whose policy in the BSP is
                            // static already; "ground", every instance that carries walkable ground
                            // (the bake sets their policy to static in the --bsp payload)
  "plane_tolerance": 0.2,   // how far a sector's points may lie from its plane, wu
  "dent": 0,                // how far a sector's corner may lie inside its convex hull, wu
  "border": 0,              // how far a border between two sectors may move when straightened, wu
  "max_corners": 16,        // corners per sector, straight runs not counted
  "min_ground": 0,          // connected ground smaller than this (wu², in plan) gets no sectors
  "min_island": 0,          // floor sharing edges with less floor than this (wu²) is left out first:
                            // rock facets
  "headroom": 0,            // a floor with another piece of ground less than this (wu) above it is cut
                            // away there, so a slab or platform on the terrain joins it. 0: never cut
  "seam_step": 0.1,         // how far apart in height two floors' edges may be for a seam to join them:
                            // how far a slab may stand above the ground it lies on
  "water": {                // optional: floor too deep under water gets no sectors
    "states": ["flux_state/river/state.json"],  // the level's baked Fluid Flux states, relative to this file
    "max_depth": 0.5        // wu under the surface, judged at each polygon's middle
  }
}
```

Replaces the AI pathfinding of the level's BSP (`single_bsp`, or the first of
`active_bsps`) with sectors generated from its instanced geometry, for ground
that lives in instances: a campaign BSP, or a converted terrain. The BSP's
payload comes from `--bsp <index>=<payload>` or `--pathfinding-bsp <payload>`.
Firing positions on that BSP are looked up again on the new sectors. With
`blam.bots` too, the bots stand and fight on this ground instead of the
shell's.

### `blam.bots` — AI bots ([bots.md](bots.md))

Run [the encounter checks](firefight_encounters.md) with
`level validate --encounters` before baking. Use `--baked-bots` to compare
the result against the original input.

```jsonc
"bots": {
  "squad": "insertion_cov_elites", // the canvas squad each bot is cloned from
  "count": 15,                     // squads bot_0 .. bot_14 (default: one per spawn)
  "spawns": [{ "pos": [x, y, z], "yaw": 0 }], // default: player_starts; those on the
                                   // main ground, cycled farthest first
  "weapon": "plasma_rifle",        // a weapon palette entry's path, by substring
  "spacing": 2.5,                  // firing position grid, wu (widened to fit 2048,
                                   // narrowed to 1 wu for 8 per area)
  "areas": 16,                     // the firing positions' grid of areas
  "objectives": ["koth_hill"],     // Megalo labels whose objects are places to hold:
                                   // an area and a task <label>_<spawn order> each
  "waves": { "squads": 4,          // squads wave_<place>_<k> per place, outside it,
             "kinds": ["elite_heroic", "grunt_heroic"], // whose first task holds it;
             "distance": 6 },      // kinds (bots.types names) taken in turn
  // or, to fill the vehicle that brings them: one squad per troop seat its tag
  // has (AI seat type passenger, label starting `seats`; tuning_fork: 16)
  // "waves": { "transport": { "vehicle": "objects\vehicles\covenant\tuning_fork\tuning_fork",
  //                           "seats": "fork_p" }, "kinds": [...],
  //   "vitality": "legendary" },  // scripts wave_vitality_<place>: each squad's
  //                               // character's legendary body and shield
  // or waves that get harder: a pool per tier of `forks` transports' worth,
  // squads wave_t<tier>_<fork>_<seat>; a director sends them (ai_set_task) and
  // calls wave_vitality_t<tier> (legendary vitality times `scale`)
  // "waves": { "transport": {...}, "forks": 3, "tiers": [
  //   { "kinds": ["elite_heroic", "grunt_heroic"] },
  //   { "kinds": ["elite_legendary"], "vitality": "legendary", "scale": 1.25 } ] },
  "types": [                       // kinds of bot, `count` squads each: <name>_<k>
    { "name": "spartan", "character": "objects\\characters\\spartans\\ai\\mjolnir_bot_spartan",
      "weapon": "assault_rifle", "team": "covenant" },
    { "name": "elite", "character": "elite\\ai\\elite", "weapon": "plasma_rifle" }
  ]
}
```

A type's `character` is a substring of a `character palette` entry, or a full
character tag path, which the bake adds to the palette; `weapon` falls back to
`bots.weapon`, `weapons` (a list) hands its entries out in turn across the
kind's squads, and `team` sets the squads' team. Without `types` there is one
kind, `bot_<k>`, from the donor squad.

The bake clones, before the clears (which keep them): one single-actor squad
per bot, one zone (`mjolnir_bots`) whose firing positions cover the walkable
ground the spawns stand on (a `spacing` grid, finer down to 1 wu where narrow
ground leaves fewer than eight per area), one objective (`mjolnir_bots`: task `hunt` over
every area, then `area_0` .. `area_15` sharing the areas out, all with `magic player
sight`; MJOLNIRHud orders bots to those sixteen whatever the map has), and one
`ai user hint data` element with every hint list emptied: the AI reads element
0 without checking the block has one, and a map that cleared it crashed.

`objectives` makes places to hold ([bots.md](bots.md#places-to-hold)): every
placed object whose `multiplayer data.megalo label` is listed and whose
boundary is a cylinder or a sphere gets a zone area after the grid's, firing
positions inside its boundary, and a task named `<label>_<spawn order>` over
that one area. `bots.json` lists them under `holds`.

After `single_bsp` it writes the kept BSP's `ai pathfinding data`, generated
from the `--bsp` payload's collision shell (`blam_sbsp::pathfinding`), and
clears that BSP's `no default structure pathfinding` flag. So `bots` needs the
level's BSP named by `single_bsp` (or `active_bsps`) and given with `--bsp`.

Beside its output the bake writes `<CODE>.bots.json` (`--install-test`: in
the loader's `levels/`, beside the level file): `{"schema_version": 1,
"starts": [[x, y, z], ...], "areas": [[x0, y0, x1, y1], ...], "tasks":
[[area, ...], ...]}`, in absolute Unreal cm: where squad `k` of every kind
stands, each zone area's extent (the grid cell its firing positions came
from), and the areas each task `area_<k>` covers. `mjolnir map pack` ships
it as `map/bots.json`. MJOLNIRHud picks each bot's squad from `starts` as
the bot comes in, and from `areas` and `tasks` sends a bot that stays put
somewhere else and places it again if it does not go
([bots.md](bots.md) "Bots frozen in place").

### `multiplayer`

Top-level `"multiplayer": true` asks MJOLNIRLevelLoader to start the level
under the simulation's Megalo engine rather than the campaign
([re/megalo_engine.md](re/megalo_engine.md)). The bake ignores it.

### Keys a converted map adds

A converted CE map's level file carries more. All but `modes` are read by `MJOLNIRLevelLoader`,
and the loader's comments beside each are the reference.

- Accepted by `level bake` and passed over: `variant` (the Megalo game type the map starts
  with), `modes` (the game types the multiplayer menu offers, listed in the `maps.json` an
  install writes), `vehicle_sets` (CE's vehicle sets, from which the loader picks the labels a
  game type requires), `starting_equipment` (what a player spawns holding, by family of game types: `families`,
  up to two `weapons`, `frag_grenades`, `plasma_grenades`, `profile` on the one kit the bake writes
  into the scenario's first player starting profile, and `traits`, the variant's weapon and grenade
  traits for that kit, which the loader writes into the staged variant;
  [ce_map_conversion.md](ce_map_conversion.md), "Starting equipment"; the bake checks it, unlike the
  other keys here),
  `generic_equipment` (a CE map's "generic" starting kit, the same shape less `families` and
  `profile`, which the loader writes instead when the host chooses GENERIC starting equipment),
  `spawn_sets` (the hidden spawn points' and pickups' labels, `spawn_set_<k>`, each
  with the families it serves: `[{"label": "spawn_set_0", "families": ["king", "oddball",
  "slayer"]}]`; the loader adds a filter for each set the game type's family is in, see
  [ce_map_conversion.md](ce_map_conversion.md), "Spawn sets"), `ctf` (Capture the Flag's look: the flag mesh, its materials, the
  stands), `health_pack` (the CE health pack's look), `koth_hills` (King's hills in rotation order, for
  the HUD's hill line: x, y, z and radius in cm, from `tools/level/ce_objectives.py`),
  `koth_bounds` (optional, one row per hill with half width, half length,
  yaw in degrees, height above and depth below the wall's origin, all
  distances in cm. Zero half extents use the radius in `koth_hills`), `race_flags`
  (Race's checkpoints by rank, in the same form) and
  `foliage` (the game's grass, tufts and stones, from a file beside the level). Also `game`
  (`halo1` or `halo2`: the map select's game filter), `warfare` (`{protocol, layout_revision}`,
  Pelican Warfare's layout contract), `lifts`, `doors` and `gears` (Halo 2's lifts, part-moving
  machines and turning parts, from `gen_ce_level.py`), `author` and `description`.
- A Halo 2 level's optional `flight_limits` object gives a Banshee's
  `floor` and `ceiling` heights and a spherical `radius` with a three-axis
  `center`. All values are in centimetres relative to the canvas origin.
  Omit unused limits. A height of zero here is a real boundary because
  the generator has already translated the source map.
- Written by `tools/level/upgrade_ce_map.py` for a remastered map, and unknown to
  `level validate` and `level bake`: `landscape` (an Unreal Landscape for the ground), `flux`
  (Fluid Flux over rivers and the sea), `decals` (the game's decal materials), `lights` (CE's
  placed lights as shadowed point lights), `effects` (the game's Niagara ambient life),
  `slot_meshes` (translucent terrain slots as meshes of their own), `shadow_shell`,
  `lumen_cells` (the terrain as a grid of editor-built meshes Lumen can light, drawn in its
  place: `{ item, cells: [{ mesh, slots }] }`; the structures' fill goes to zero) and
  `waterfalls`.
- Under `environment`, beside the keys above: `haze` (Unreal's height fog as distance haze),
  `clouds` (volumetric clouds), `water` (CE water drawn as rolling, reflecting water),
  `sun_mask` (a cooked mask of where the sun reaches the terrain), `sounds` (CE's or Halo 2's
  background sound and sound scenery; an entry's optional `pitch` is a playback rate
  multiplier) and `fade_in` (`false` opts out of the fade-in the loader asks the Blam console
  for).

Halo 2's optional `environment.sounds.room_bsp` selects a zone for the
local camera when the background mix varies within a single BSP.
Subtract its `origin` in level-local centimetres, divide by 304.8 and
negate Y to get the camera in Halo world units. The two lowercase hex
strings encode little-endian records. Each `nodes` record holds a
zero-based plane index (u16) and the back and front children (i16 each).
Each `planes` record holds four floats `nx, ny, nz, d`. Starting at node 1,
take the front child for `dot(n, camera) >= d` and the back child otherwise.
A positive child names a one-based node, a negative child names a
one-based zone by its magnitude and zero falls back to the nearest box.
The same fallback applies to older levels without the tree.

Halo 2's `environment.sounds.zones` are cluster boxes in level-local
centimetres (`min`, `max`). Each selects a background `set` or silence
(`-1`). Optional `levels` gives a linear multiplier for each one-based
`track` in the set. The optional `fade` is in seconds. Older boxes use
unit levels and a one-second fade. Background entries with the same
`voice` share one component at their common `peak` gain. Each entry
keeps its own `source` for the mixer and its own `gain` in that set.

Halo 2 background one-shots in `environment.sounds.details` can carry
a `listener` object. Its `immediate` flag skips the first `period` wait
when the background set starts. Optional `pitch_cents` gives two
endpoints and `gain_range_db` gives a signed adjustment from zero.
Choose each independently on every play. For a positioned sound,
`distance` gives two radii in centimetres around the camera. The
`yaw` and `elevation` pairs are world angles in Unreal axes, in radians.
`inner` and `outer` are the two radii of the fade in centimetres.
`stereo` keeps the recorded channel mix. An entry without `distance`
plays in 2D. A placed emitter instead has `pos` and its own range.

For a Halo 2 spatial sound with positive `inner` and at least 1 cm of
`falloff`, the outer radius is `inner + falloff`. Inside the inner radius
the distance multiplier is 1. From there to the outer radius it is
`(outer - distance) / falloff * inner / distance`. It is zero beyond
that radius. A positioned background detail supplies `outer` directly.
Unreal applies both parts of the fade, so the launch gain excludes
this multiplier. A reversed ramp keeps its launch-time adjustment.

A Halo 2 emitter or placed detail can also have a `cone`. Its `pitch`
and `yaw` face along the source's forward axis in Unreal degrees.
`cone.inner` and `cone.outer` are angles in degrees from that axis.
Multiply the distance gain by 1 inside the cone and by `cone.gain`
outside it. Interpolate linearly in amplitude between the two angles.
Equal angles switch directly to the outside gain at the boundary.

### `decor`

`mesh` is a full UE object path: `/Engine/BasicShapes/*`, any shipped `SM_` package
(catalog via `mjolnir mesh list`), or one of our own packages under `/Game/MJOLNIR/`. The loader
spawns `StaticMeshActor`s with `Mobility=Movable` (the `SetStaticMesh`-refuses-when-Static edge
is handled) and applies `tint` through a dynamic
material instance when the base material exposes a color parameter (BasicShapeMaterial does;
WorldGridMaterial does not). Decor never blocks anything — do not fake floors or walls with it.

`materials` assigns a material per slot, in order, an empty entry leaving a slot alone. An entry
is a material path (a shipped instance, or one of our own cooked materials) or a runtime
material, `{ "parent", "textures", "scalars", "vectors", "linear" }`, which the loader makes into
a dynamic instance of `parent`. They go on the **component**, not the mesh: a mesh whose
geometry was written into a donor package (see [ue_mesh_write.md](ue_mesh_write.md)) still reports the
donor's single slot however many the package declares, while `SetMaterial` grows the
component's override list to as many sections as the render data names. That is what makes a
transplanted mesh come out textured rather than default grey — Blood Gulch's terrain is one
decor entry with three. `mesh_rewrite --material` prints the list to paste here.

If a runtime material has `"required": true`, the loader keeps the mesh
hidden until all its slots have been applied. A missing texture in a required
slot fails that slot. This keeps an untextured flare from appearing as an
opaque sphere while the level loads or if the pack is incomplete.

A Halo 2 `doors[].sounds` entry or `dress[].death_fx.waves` has `paths`
and a legacy `gain`. New groups supply `playback` with one record for
the whole group or one per path, in path order. Each record supplies
`inner` (full-volume radius) and `falloff` (additional distance to
silence), both in centimetres, plus `pitch` and `gain` as multipliers.
This gain includes the level adjustment. Apply the player's volume
once. Groups without `playback` retain the earlier mix, fixed range for
prop sounds and unattenuated sound for doors.

A 3D entry in `environment.sounds.emitters` (loop) or
`environment.sounds.details` (intermittent cue) can also have a
`machine` with the matching part's `class` and a socket-local `offset`
in Unreal centimetres. Keep `pos` for loaders that only read fixed
positions. When the mesh appears the loop attaches to its socket.
An intermittent cue checks the listener's distance from the moving
marker when it falls due and waits for the part if it is still loading.

On a Halo 2 machine, `doors[].machines[].flares` holds decor entries whose
`pos` is a local offset in centimetres from the machine's attachment socket.
The loader attaches each sprite to the same socket as its part once the
part appears. A missing part or failed attachment leaves no sprite in the
world. These entries do not also belong in the top-level `decor` array.

A converted map's decor also uses `cast_shadow` (false on level geometry whose shadows are
baked), `sort_priority` (translucent sort order, for the sky), `pulse` (one runtime-material
scalar driven by a CE periodic function), `scalars` (values on the mesh's own materials),
`static` (no world-position offset), `capture_only` (seen by the Fluid Flux ground capture,
then hidden) and `motion` (a Halo 2 gear that turns: `pivot_cm` from the actor, `period` in
seconds, `keys` as `[seconds, yaw degrees]`, linear between them; with `axis`, a unit vector,
the keys are degrees about it instead of yaw; `events`, `{t, wave, gain, inner, falloff}`,
are one-shots played at the pivot as the turn passes `t`; `follow`, `{class, pos}`, names a
machine of the simulation's own (its Unreal Blueprint class and position, from the canvas
origin) whose collision turns with the part: the loader attaches the mesh to that actor's
turning part once it finds it, and fits the turn's phase, for the sounds, to what the part
does; meshes with the same `entry` (a part's opaque and translucent ones) share that actor,
and each other part claims its own; until then, and without `follow`, the loader turns the actor about the pivot on the
world's clock); see the loader's `spawnDecorItem`.

### `markers`

Named points the bake does not place. An authored level names them, following the MapKit convention (`flag_red`, `hill_1`,
...); a converted CE map lists its netgame flags as `{ "type", "team", "pos", "yaw" }`
(`ctf_flag`, `hill`, `oddball`, ..., from `defs/level/ce-tag-map.json`).
`tools/level/ce_objectives.py` turns `hill`, `oddball` and `race_track` markers into labelled
objects (`koth_hill`, `oddball_spawn`, `race_flag`) and the map's `koth`, `oddball` and `race`
modes; the bake and the game read nothing else from them.

On Halo 2 maps a single `oddball_spawn` has a spherical boundary of radius
0.5 world units. Its spawn order of 40 selects a 40-second return timer
that runs only while the loose ball is outside that boundary. Older stands
use spawn order 0 and keep the variant's timeout regardless of distance.

One-sided Assault on Halo 2 adds hidden `ctf_spawn_none` cylinders.
Orders 110 and 111 mark red and blue pickups. Orders 112 and 113 mark
the first red and blue goals and 114 and 115 a second goal if present.
The variant picks the attacking team's pickup and the defending team's
goals. The loader uses `ctf.assault_stands` to pin the objective at home.
Each entry has `pos`, `yaw` and `team` keyed by the objective's colour,
which is the defending team. The HUD reads `ctf.assault_red` and
`ctf.assault_blue` by defending team. Each array lists that team's
plant sites as `[x, y, z, radius]` in Unreal centimetres. The simulation
reads the cylinders in the scenario. The original flag stands remain
in place for ordinary CTF and for maps without these fields.

Halo 2 maps can explicitly list `neutral_flag` and `neutral_bomb` in
`modes`. CTF by itself does not enable either variant. The hidden
`ctf_spawn_none` markers use order 116 for the shared flag and 117 for
the shared bomb. The matching `ctf.neutral_flag` and `ctf.neutral_bomb`
objects store `pos` in centimetres and `yaw` in degrees for the loader.
Orders 118 and 119 are the red and blue flag returns, each a sphere of
radius 304.8 cm. The HUD uses `ctf.neutral_flag_red` and
`ctf.neutral_flag_blue` in the same array format as the Assault goals.
The neutral bomb uses the opposing team's existing Assault cylinders and
HUD coordinates. Keep all these markers on unused team 7 with spawn flag
`0x4`. They must never serve as player starts.

A Halo 2 scenario with a nonzero `spawn_zones.objective_reset_z` places
two invisible boxes below that height. Both use spawn order 101 and
`hide unless megalo required` on an unused team. CTF and Assault use
`ctf_spawn_none`, and both Oddball variants use `oddball_ball`. These
labels already have filters, leaving all 16 filter slots apportioned
as before. Keep ordinary starts and balls at their usual spawn orders.
Only a loose objective in the matching box has its timer cut short.

A CE hill keeps CE's first 12 flags in marker order, which is tag order, and a one-flag hill is
CE's 2 by 2 wu square. A Halo 2 hill keeps every corner. Race flags take spawn order 0 to n-1 from
their sorted team index, and share one radius: 6 m, less where two flags in a row, the closing leg
included, are closer than two radii, and never under 2.5 m.

`modes` lists engines only: `slayer`, `ctf`, `koth`, `oddball`, `race`. The lobby derives the
rest (Team Slayer, Crazy King, Rally and so on), which keeps a hub manifest within its 8.

`tools/level/add_objectives.py` does this for a published map: it rebakes the pack's scenario and
writes the next release.

A rebake does not always give back a shipped scenario byte for byte, even with the level
unchanged. Until 2026-11-08 the bots' pathfinding seams came out of a hash map (`blam-sbsp`
`pathfinding.rs`, the crack search), so seams that tied on score were numbered, and could be
chosen, differently from run to run: of 28 maps rebaked on 2026-11-07, 16 came back exact. Ties
now go by segment index, so a bake gives the same bytes every run (Damnation and Chill Out, each
baked twice). A map without tied seams bakes as before; one baked before with ties keeps its
shipped numbering until it is rebaked, which then numbers its seams the new way. A map baked
before a bake change also picks that change up (Crossline's equipment palette, which saved Forge
layouts index). For an edit to a few fields,
`tools/level/fix_teleporter_teams.py` shows the other way: set the fields in the shipped scenario
with `mjolnir tag-file`, rebuild the map container around it with `ue-iostore`'s `replace_chunk`
example (the writer `level bake` uses; unchanged, it rebuilds a container byte for byte), and
check with `mjolnir tagdiff` that only those fields moved.

## File placement and flow

```
Blender (+ addon)                        tools/blender/mjolnir_level
   └─ exports <name>.level.json
        ├─ mjolnir level bake <file>     → canvas override: pakchunk998-MJOLNIRLEVEL-<name>_P .utoc/.ucas
        │  … --standalone CODE           → a new scenario: pakchunk997-MJOLNIRMAP-<CODE>_P, plus the
        │                                   shared registration container pakchunk996-MJOLNIRREG_P
        │                                   (--install-test writes either to Meteorite/Content/Paks,
        │                                   with a stub .pak)
        └─ copied verbatim               → .../ue4ss/Mods/MJOLNIRLevelLoader/levels/<KEY>.level.json
                                            KEY = the canvas scenario, or CODE for a standalone map;
                                            read by the loader when that world arrives
```

A map installed from a map pack lives at `ue4ss/MJOLNIRMaps/<CODE>/level.json`, which the loader
reads in preference to `levels/` ([map_distribution.md](map_distribution.md)).

A standalone map is hosted from MJOLNIRLobby's MULTIPLAYER menu (or `mjolnir_auto host <CODE>
<mode> private`). Launch a canvas mission through the game's own menu (CAMPAIGN → mission select, or the debug
map menu — `mjolnir_mission` does not cold-start the simulation on current builds; see the
2026-08-19 investigation notes). The loader detects the world, spawns decor, reports via
`mjolnir_level_status`.
