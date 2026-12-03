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
  blue at 7, sandbox's near black at 0.25. Nothing reads them yet. The
  lightmaps agree on the azimuth (`examples/h3_sun_check.rs`): their
  dominant light points along the yaw on guardian, zanzibar, deadlock,
  riverworld, snowbound and shrine.
- **Lighting.** The lightmap BSP's spherical harmonic coefficients are
  decoded as the engine reads them (each coefficient a pair of layers,
  `((a.rgb + b.rgb - 0.5) * 2 - 1) * scale * a.a * b.a`) and turned into
  the light each surface receives for its own normal
  (`crates/blam-cache/src/h3/lighting.rs`). Clusters and atlas-lit
  instances bake onto `h3_lightmap_0.png` through their lightmap
  coordinates (instances take theirs from the render geometry's
  per-instance coordinate buffers); instances the map lights per vertex
  get a page of per-triangle cells, `h3_vertex_light.png`. Guardian: 71
  clusters and atlas-lit instances, 426 instances per vertex, none flat.
- **Decals.** Placed decals (scenario +0x348) from their decal systems
  (`decs`), each decal's own render method giving the base map, its radius
  times the bitmap's aspect the long side. Multiply decals are baked to
  black with the darkening as alpha (as Halo 2's), additive ones go to the
  add material. `gen_ce_level.py` lays each on the nearest surface. 235 of
  guardian's 237.
- **Fog.** The sky entry's `outdoor_fog`, from the atmosphere's first
  setting, as the engine scatters it: the stored coefficients already
  carry their multipliers; each thins with height above the setting's sea
  level by its own scale, taken at the players' mean starting height; the
  distance bias moves the start (guardian's first 20 wu are clear); opaque
  at 3 / coefficient past that; the colour is the sun's in-scattered light
  seen across the sun. Maps whose fog is opaque only past 2000 wu get none
  (zanzibar, armory, fortress and others); `examples/h3_fog.rs` prints
  every map's. The raw fields stay in `h3_atmosphere`. Patchy fog sheets
  and later settings are not read. Sandbox and Turf come out thick near
  sea level and dark (dim suns); not checked against MCC.
- **Lifts.** Man cannons, lifts and other pushing phantoms
  (`crates/blam-cache/src/h3/phantom.rs`) in the Halo 2 `lifts`
  vocabulary: the shapes whose physics model material names a phantom type
  (MCC's 64-bit shape records), the push towards and along a render model
  marker. Guardian: both man cannons, the minilift and eight small pulls.
- `manifest.json` says `"source": "halo3_mcc"`, `"game": "halo3"`.

## Not yet done

- **Lighting, still open.** The baked light is the irradiance for each
  surface's normal, so normal maps do not see the directional terms, and
  the page encoding (`lighting::page_value`, exposure 0.6) is a choice, not
  the engine's tone curve. Probes for objects are not read.
- **Items.** `defs/level/h3-tag-map.json` names the game type for every
  Halo 3 weapon, pickup and vehicle. What the game lacks takes the nearest
  role (the file's comment lists them); deployable equipment and the
  mongoose are dropped.
- **Terrain shaders** draw their first material only; the blend map and the
  other materials are not converted.
- **Models, still open.** Weapons, vehicles and equipment are not staged.
  Machines (zanzibar's wheel, gate and barricade) draw as still props.
  Instanced meshes inside a model (placed by the model's instance block) are
  not drawn; no model on guardian, zanzibar or sandbox has any. Skinned meshes draw as stored, in the rest pose, and only the
  first permutation of each region is drawn.
- **Sun, still open.** Only the first atmosphere setting is read. Sandbox's
  sun is on the horizon (pitch 0), as its sky's disc is. When the entry has
  a sun, it replaces the sun `gen_ce_level.py` would derive from the
  lightmap. No outdoor ambient is staged.
- **Sounds, machines, effects** are not read. A lift's push is the tag's;
  riding one in game is not yet checked.
- Glass, water, decal and other non-opaque shader families go through the
  one opaque/masked/blended summary; none has a master of its own yet.
- The steps built on Halo 2's tags (turning machines, doors, breakable
  props, planar fog) do not run for Halo 3.
- The lobby's map picker and the hub know two games; a Halo 3 level's
  `game` is `halo3`.
