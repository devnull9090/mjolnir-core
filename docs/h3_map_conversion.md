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
  staged as fixed props. Guardian stages 47 models, zanzibar 157, sandbox 134.
- **Sky.** `{"kind": "sky", "world_scale": 1.0, ...}`. A Halo 3 sky is
  modelled around the map at world scale: guardian's trees stand 25 wu
  from the origin, and zanzibar's water and near islands start at 9 wu and
  reach 36 km. `merge_ce_scene.py` draws a sky with `world_scale` about the
  world origin at that scale instead of pushing its nearest layer out to
  `--sky-radius`. The entry's `lights` hold one sun from the scenario's
  atmosphere tag (`skya`). Its first setting gives yaw and pitch in degrees
  (written in radians), colour and intensity. `gen_ce_level.py` aims the sun
  from it. Measured values: guardian 56/30 at 0.95, zanzibar 40/175 at 7,
  sandbox 0/320 at 0.25.
- `manifest.json` says `"source": "halo3_mcc"`, `"game": "halo3"`.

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
  Machines (zanzibar's wheel, gate and barricade) draw as still props.
  Instanced meshes inside a model (placed by the model's instance block) are
  not drawn. Skinned meshes draw as stored, in the rest pose, and only the
  first permutation of each region is drawn.
- **Sun.** It is taken from the first atmosphere setting only and has not
  been checked against the lightmap's light direction. Sandbox's first
  setting has pitch 0, a sun on the horizon. When the entry has a sun it
  replaces the sun `gen_ce_level.py` would derive from the lightmap. No
  outdoor ambient is staged.
- **Decals, sounds, fog, machines, effects** are not read.
- Glass, water, decal and other non-opaque shader families go through the
  one opaque/masked/blended summary; none has a master of its own yet.
- The steps built on Halo 2's tags (turning machines, doors, breakable
  props, planar fog) do not run for Halo 3.
- The lobby's map picker and the hub know two games; a Halo 3 level's
  `game` is `halo3`.
