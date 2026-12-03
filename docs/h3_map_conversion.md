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
- **Models.** Props, the sky and weapons are listed in `placement.json` with
  their render model paths, but no model is staged.
- **Decals, sounds, fog and atmosphere, machines, effects** are not read.
- Glass, water, decal and other non-opaque shader families go through the
  one opaque/masked/blended summary; none has a master of its own yet.
- The steps built on Halo 2's tags (turning machines, doors, breakable
  props, planar fog) do not run for Halo 3.
- The lobby's map picker and the hub know two games; a Halo 3 level's
  `game` is `halo3`.
