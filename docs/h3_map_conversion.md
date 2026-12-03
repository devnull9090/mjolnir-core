# Converting a Halo 3 Map

**Status:** 2026-12-03, first pass. MCC's Halo 3 multiplayer maps
(`halo3/maps/*.map`) stage through `mjolnir cache stage` into the staging the
Halo 2 maps use ([h2_map_conversion.md](h2_map_conversion.md)), and the same
command converts them:

```bash
export HCE_PAKS=".../Halo Campaign Evolved/Meteorite/Content/Paks"
MCC=".../Halo The Master Chief Collection/halo3/maps"
tools/level/convert_ce_map.sh "$MCC/guardian.map" GRD out/grd
```

`shared.map` must sit beside the map: most resource pages live there. The
file format is in [h3_cache_format.md](h3_cache_format.md).

## What staging writes

- **Collision.** The BSP's collision resource, widened into the CE element
  layout as Halo 2's is, with instanced geometry baked into world space on
  the tail. Halo 3's global material names go through the Halo 2 mapping
  onto the materials the game ships.
- **Render geometry.** Clusters and placed instances in one `bsp_0.gltf`, a
  primitive per shader. Triangles are lists and wind counter-clockwise, as
  Halo 2's do.
- **Materials.** Halo 3 keeps its shader parameter names, so a material is
  built by name: `base_map`, `detail_map`, `bump_map`, `self_illum_map`, each
  with its tiling, alpha test from the `alpha_test` option and blending from
  `blend_mode`. No template table is needed. The engine's stand-in bitmaps
  (`shaders\default_bitmaps`) count as unset.
- **Placements.** Player starts, objectives, teleporters, weapons, vehicles
  and props, in the Halo 2 stager's vocabulary. Halo 3 has no netgame flag
  block: these are placed objects whose tags say what they are.
- **Models.** The sky and every placed scenery, crate, machine and control
  that appears in all game types get
  `models/<object>__<class>.gltf`, named in the entry's `model`. Each model
  is drawn from the first permutation of every region, with each rigid mesh
  placed by its node's rest pose. Its shaders are built by the same material
  code as the BSP's and listed in the same `materials.json`. Objective
  markers (crates limited to one game type), pickups and vehicles are not
  staged as fixed props. Placements given a model, sky included: guardian
  47 (25 distinct models), zanzibar 157 (42), sandbox 134 (34).
- **Sky.** `{"kind": "sky", "world_scale": 1.0, ...}`. A Halo 3 sky is
  modelled around the map at world scale: guardian's trees stand 25 wu
  from the origin, and zanzibar's water and near islands start at 9 wu and
  reach 36 km. `merge_ce_scene.py` draws a sky with `world_scale` about the
  world origin at that scale instead of pushing its nearest layer out to
  `--sky-radius`. It also writes no `scene_sky.origin.json` for such a
  sky, so its sections do not follow the camera as a CE backdrop's do.
- **Sun.** The sky entry's `lights` hold one sun from the scenario's
  atmosphere tag (`skya`). Its first setting gives the pitch and yaw towards
  the sun in degrees (written in radians), plus a colour and an intensity.
  `gen_ce_level.py` aims the sun from it. Pitch/yaw: guardian 56/30,
  zanzibar 40/175, sandbox 0/320. The direction matches the sky model's
  own sun disc: zanzibar's disc sits at 37° up and azimuth 173°, and
  sandbox's at 3° up and 321°. Guardian's sky has no disc. The colour and
  intensity look like the atmosphere's tint, not the sun's: zanzibar's is
  blue at 7, sandbox's near black at 0.25. Nothing reads them yet.
- **Devices**: machines, doors and controls, see [Devices](#devices).
- `manifest.json` says `"source": "halo3_mcc"`, `"game": "halo3"`.

## Devices

`crate::h3::device` stages machines and controls in the Halo 2 stager's
vocabulary, so `h2_machines.py` and `h2_door_machines.py` build the
simulation's machines for them as they do for Halo 2's. `convert_ce_map.sh`
runs both for `halo3_mcc`. The tag layouts are in
[h3_cache_format.md](h3_cache_format.md#devices-machines-and-controls).

- **Every machine and control** (`tag_class` `mach`, `ctrl`; controls are
  placed now) carries `h2_device`: power and position groups, a machine's
  device and machine flags, a control's own flags. `h3_device_groups` names
  the scenario's groups, and `h2_door_machines.py` gives the simulation's
  device group their initial value and flags. Bit 0 is "can change only
  once": bunkerworld's base groups, whose shutters stay open and whose
  automatic tunnel doors are held open once a switch is used.
- **A gear of one node** (machine type 2: zanzibar's wheel) carries
  `h2_motion`, its turn and node-local collision BSP, and the placement's
  `collision` (its triangles in object space) for the gear's physics.
- **Any other machine whose `device:position` animation decodes** carries
  `h2_door`: the render model's nodes and rest pose, every node's pose at
  every frame, the machine's type, flags, open time and activation radius,
  and one collision BSP per node (`collision/<object>.node<n>_<k>`). The
  door's model writes `_NODE` per vertex (a skinned vertex's node, a rigid
  mesh's own), so `merge_ce_scene.py --doors` cuts it into parts.
- **Overlays.** Device animations are overlays (animation type 1): the key's
  translation is added to the node's default, its rotation turns the default
  (default * key). They are staged as Halo 2's keys are read: rotations
  whole, translations as offsets. An overlay's frame 0 need not be the rest
  pose (bunkerworld's tunnel doors are modelled open and close at position
  0), so `h2_door` says `"anchor": "rest"`, and `h2_door_machines.py` moves
  each part from the rest pose its mesh is drawn in. Halo 2's doors keep
  moving from frame 0 (Triplicate's train cars rest turned half round from
  their first frame).
- **Game-type devices.** A device placed for some game types only
  (deadlock's gate and its switch) is not staged as one; its model is left
  out with the other game-type props.
- **Coverage.** Every machine animation on the 27 MCC maps decodes. 42
  placements move: bunkerworld 8 (shutter doors, buttons, tunnel doors),
  cyberdyne 8, docks 6, spacecamp 6, zanzibar 3 (wheel, house gate,
  barricade), s3d_turf 3, deadlock 2, s3d_waterfall 2, warehouse 2,
  isolation 1, lockout 1. `examples/h3_device_stage.rs` stages the devices
  alone and prints what each carries.

## Not yet done

- **Lightmaps.** Halo 3's are spherical harmonic coefficient arrays: a
  bitmap array at +0xE0 of the lightmap BSP tag, a pair of layers per
  coefficient. Read off guardian's and zanzibar's atlases, not from a
  specification: the first layer's colour channels look like chroma and its
  alpha like luminance; the second layer of each pair is ignored. The
  clusters are lit by the constant term, scaled so the lit texels average
  0.6, which discards the map's absolute brightness and clips the brightest
  texels (16% on guardian, 0.1% on zanzibar). The directional terms are not
  used, and instance geometry (lit per vertex in the map) draws on a flat
  page of the atlas's mean. In game the result looks right indoors on
  guardian; chart placement has not been checked surface by surface.
- **Items.** `defs/level/h3-tag-map.json` names the game type for every
  Halo 3 weapon, pickup and vehicle. What the game lacks takes the nearest
  role (the file's comment lists them); deployable equipment and the
  mongoose are dropped.
- **Terrain shaders** draw their first material only; the blend map and the
  other materials are not converted.
- **Models, still open.** Weapons, vehicles and equipment are not staged.
  Instanced meshes inside a model (placed by the model's instance block) are
  not drawn; no model on guardian, zanzibar or sandbox has any. Skinned meshes draw as stored, in the rest pose, and only the
  first permutation of each region is drawn.
- **Sun, still open.** Only the first atmosphere setting is read. Sandbox's
  sun is on the horizon (pitch 0), as its sky's disc is. When the entry has
  a sun, it replaces the sun `gen_ce_level.py` would derive from the
  lightmap. No outdoor ambient is staged.
- **Decals, sounds, fog, effects** are not read.
- **Devices, still open.** Door and control sounds (no Halo 3 sound
  staging), the press sound `h2_door_machines.py` gives a control, and
  isolation's flood door's node scaling (drawn unscaled) are missing.
  Machines with no `device:position` animation (bunkerworld's door signs)
  draw as still props with no collision of their own, as every Halo 3 prop
  does so far.
- Glass, water, decal and other non-opaque shader families go through the
  one opaque/masked/blended summary; none has a master of its own yet.
- The steps built on Halo 2's tags (breakable props, planar fog) do not
  run for Halo 3. Turning machines and doors do (`convert_ce_map.sh`).
- The lobby's map picker and the hub know two games; a Halo 3 level's
  `game` is `halo3`.
