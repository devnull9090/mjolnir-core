# Converting a Halo 2 Map

**Status:** 2026-10-22. Lockout and Ascension convert through the same
command as the Halo 1 maps and start from MULTIPLAYER (`mjolnir_auto host LOK
slayer private`, `host ASC ctf private`): their own worlds, the Spartan
standing in the BSP, the pickups resting where Halo 2 put them, every
material applied. Lockout was played by a person on 2026-10-21; the glass,
snow and sky they found wrong are fixed (reflecting tinted glass, the
chambers' gas behind it, snow where Halo 2 puts it, cloud banks in place of
flat white planes). Ascension was compared side by side with MCC on
2026-10-22: its turning antennas and storm sky match. The Halo 1 pipeline is unchanged; its outputs for Chill
Out and TST are byte-identical before and after the Halo 2 work.

MCC's Halo 2 multiplayer maps (`halo2/h2_maps_win64_dx11/*.map`) become
standalone Campaign Evolved maps the way classic CE maps do
([ce_map_conversion.md](ce_map_conversion.md)): their own collision, render
geometry, materials and lightmaps, player starts, pickups and markers, under
the Megalo engine.

```bash
export HCE_PAKS=".../Halo Campaign Evolved/Meteorite/Content/Paks"
MCC=".../Halo The Master Chief Collection/halo2/h2_maps_win64_dx11"
tools/level/convert_ce_map.sh "$MCC/lockout.map" LOK out/lok --install
```

`shared.map` and `textures.dat` must sit beside the map (they do in an
install): every weapon, vehicle and most shaders live in `shared.map`, every
bitmap's pixels in `textures.dat`.

## Which game a map is from

`mjolnir cache info <map>` reads the header and names the game, the build and
the tool that stages it ([h2_cache_format.md](h2_cache_format.md), "Telling the
games apart"). `convert_ce_map.sh` asks it first:

| map | stager |
|---|---|
| Halo 1 PC or Custom Edition (version 7, 609) | halo2ue (HalcyonRing), unchanged |
| Halo 2 MCC (version 13, game index 1) | `mjolnir cache stage` (crates/blam-cache) |
| Halo 1 MCC, Halo 3, ODST, Reach, Halo 4, H2A | refused, by name, before anything runs |

The staging's `manifest.json` says which game it came from (`source`:
`halo_ce` or `halo2_mcc`), and the few steps that are CE's alone branch on it:
`ce_fog.py` and `ce_sounds.py` (they read the CE `.map` itself), the
lightmap solver (CE's radiosity: `LIGHTMAP_SCALE` defaults to 0, keeping Halo
2's own pages) and the foliage (CE detail maps: `FOLIAGE` defaults to 0).
`gen_ce_level.py` takes its tag map (`defs/level/h2-tag-map.json`), menu name
and description from the same field.

## What staging does differently

`mjolnir cache stage` writes the files halo2ue writes for Halo 1, in the same
units and axes, so every later step reads them unchanged:

- **Collision.** Halo 2's 16-bit tables are widened into the CE element layout
  (`collision_0.bin`, `layout: "ce_pc_v7"`). Instanced geometry, which CE never
  had, is placed in world space (scale, forward/left/up, position), each
  polygon fan-split into standalone two-sided triangles that keep their
  material and flags, and appended as the `scenery_surfaces` tail CE scenery
  uses; `merge_ce_collision.py` adds the props after it. Lockout: 3,162 BSP
  surfaces, 75 instances (7,312 triangles), 15 crates (840), more than one
  16-bit tree holds, so `level collision` puts the tail behind an instance of
  its own (as Timberland's trees).
- **Surface materials.** A Halo 2 shader names a global material
  (`hard_terrain_concrete`), not a CE material type; staging maps it onto the
  29 the game ships: the same name, else an alias (concrete is stone,
  `energy` is `energy_hologram`), else the name shortened a word at a time
  and tried again the same way (`hard_metal_thin_hum_grating` to
  `hard_metal_thin`), else `default_material`. Each substitution is printed.
- **Render geometry.** Clusters and instanced geometry go into one
  `bsp_0.gltf`, a primitive per (shader, lightmap page), with each cluster's
  and instance's page from the lightmap tag and Halo 2's lightmap
  coordinates. Halo 2's triangles already wind counter-clockwise, so their
  order is kept (CE's are flipped).
- **Shaders.** MCC keeps no shader parameter names; each template's bitmap
  slots and tiling are read in the template's order (`h2::render::template`),
  and what the compiled shaders do was read back from the DXBC in the
  shader pass tags ([h2_cache_format.md](h2_cache_format.md)). Opaque shaders
  become environment-master summaries (base, detail, second detail blended
  by the base's alpha where it is high, the reverse of CE's, bump,
  self-illumination; alpha tested for the alpha-test templates. The
  single-pass ones' compiled lightmap pass discards where the bump map's
  alpha rounds to 0: Zanzibar's palm fronds, beach bushes and tree foliage
  keep their outline only there, so their base map is staged with the bump
  map's alpha as `<stem>__cut.png`. The other `tex_bump_alpha_test*`
  shaders keep the outline in the base's alpha, the bump map's, or both
  (of the 26 stagings' fourteen: grates on Zanzibar and Foundation in the
  base; the temple vines on Sanctuary and Warlock, Derelict's vines,
  Headlong's girders, Midship's torn pillars and Terminal's generator in
  the bump map; Lockout's grate in both), so `<stem>__cut.png` takes the
  product of the two. Cut on the base alone, the bump-map ones drew as
  black quads, 2026-11-21 playtest).
  `tex_bump_plasma_one_channel_illum` (Zanzibar's fusion coil cores) is a
  lit base and detail plus the plasma pass's glow from bitmap 3: red times
  a band of its alpha around pixel constant 2's, plus green and blue each
  times a pink pixel constant. It becomes CE's three-channel
  self-illumination (`<stem>__glow.png`: green, blue, and red x the band
  baked at the shader's level, tinted by pixel constants 3, 4 and 5; a
  colour image in one channel drew white). Read as a detail map, its
  magenta channels drew a pink and black grid. `overlay` (Zanzibar's Camp Froman sign, the
  military crates' stencils) is 2 x base x tint, drawn as a double
  multiply. On Zanzibar the multiply master draws nothing in the after-DOF
  translucency pass (a black multiply on the sign stayed invisible, and
  appeared with `r.SeparateTranslucency 0`; the same black multiply draws
  on Chill Out's glass, cause not found), so the multiply is baked into an
  alpha-blended copy,
  `<stem>__overlay.png`: black at 1 - m where the overlay darkens the
  frame by m (exact), clear at neutral grey and where it brightens: no
  blend brightens whatever lies under it, and as its hue at (m - 1) / 2 a
  crack map's near-grey laid a pale sheet over Sanctuary's dark ceilings. `water_edge_blend` (Zanzibar's flat plane at sea level)
  writes its map's alpha into the frame's alpha only, a mask the water
  fades by; its geometry is left out (drawn opaque without a map, it was a
  big white patch on the beach). Water (`water_pool`, `water_pool_cube`:
  Beaver Creek's creek, Coagulation's cave pool, Sanctuary's streams) mixes
  the rippled frame behind with its reflection map by a fresnel term (its
  fresnel map's alpha: 0 looking straight down, 0.72 at a grazing angle).
  It goes in as CE's own water (`swat`, M_CE_Water): the reflection (a cube,
  or a 2D reflection map on all six faces) along the normal rippled by its
  ripple map (bitmap 0, a normal map as CE's ripples are, in two scrolling
  layers), added into the frame, weighted from 0 straight down to 0.72 at
  the edge (flag 0 over the master's white base). Drawn as a chicago cube
  blended over the frame, Beaver Creek's creek was an unmoving glossy
  picture of its reflection map. Waterfalls (`waves`) are
  min(1, mask x A + mask x B) x C, each scrolling: CE's four-stage chain
  as (A + B) x mask x C. `tex_bump_illum_3_channel` (Backwash's blue lights)
  has a grey detail before its base, and its glow map's channels tinted by
  pixel constants 4, 6 and 7 as CE's three self-illumination colours. An
  alpha-tested template that cuts out on its bump map keeps a placeholder
  base (Backwash's canopy, color_black), taken to the bump map's size.
  `tex_detail_blend` (Sanctuary's ground, the Mombasa trees) is a base and
  two details blended by its alpha, the details' scales in vertex constants
  2 and 3; `tex_illum` and `tex_illum_bloom` (Backwash's fungus,
  Triplicate's lights) a base, a detail and a glow map; `decal_simple`
  (Street Sweeper's road stripes, Headlong's signs) its one map alpha
  blended. A template with no slot layout falls back to the shader's
  runtime diffuse map, drawn opaque, which is how these lost their details,
  glow and cut-outs.
  Halo 2 tiles each map by a u and a v scale, and many are uneven (the palm
  bark's detail and bump 2 x 12, the beach's sand 128 x 64); CE's
  environment shader takes one scale per map. The base map's tiling is in
  the UVs; a detail or bump map tiled unevenly relative to it is staged as
  a copy repeated to the ratio (`<stem>__x<nu>y<nv>.png`, at most 16 a
  side) and drawn at the smaller scale. Read as u alone, the palm's detail
  was stretched six times along the trunk.
- **Decals.** The scenario's decals (Zanzibar's 40 caution, safety and
  warning signs, the CAUTION over the beach gate) go to the placement's
  `decals` with the picture, world-unit dimensions and projection.
  The signed yaw and pitch bytes cover half a turn and a quarter turn
  in each direction respectively. The horizontal axis of a sign follows
  that direction projected onto its surface. Width is twice the radius.
  Preserving the aspect changes the height, so a tall team emblem keeps
  its full width. The BSP stores the start of each cast a tenth of a
  world unit back from the scenario point. Its exact coordinates seed
  the turn for stains, the choice of picture and the radius within the
  tag's bounds. If there is no matching BSP record, use the scenario
  point and direction to reconstruct that start.
  For sprites, stage just the chosen rectangle. The generator sizes it
  by its pixel dimensions, the tag's scale and the chosen radius, and
  positions it by its registration point. Rebuild the textures as well
  as the level for these maps. Older stages keep their original sizing.
  tools/level/gen_ce_level.py uses the closest point on triangles
  within 3 m. Measuring from triangle centres put the flywheel room's
  sign on a different, sloping wall. Lit alpha layers (0, 1) keep the
  bitmap unchanged. Multiply (3) and double multiply (2) bake the
  product into an alpha-blended copy (`<stem>__mul<gain>.png`) with
  the bitmap's own alpha. Max (4) and add (5) use the additive master. Drawn as plain alpha, the rust decals were orange blobs
  and the emblems solid bars. Glass (`one_alpha_env`) becomes CE's glass shader: the base
  map tinted by the albedo and facing tints, blended by its alpha, unlit, and
  the environment cube map reflected through the specular mask with the
  environment tint. The cube's six faces are staged in D3D order.
  `two_alpha_env_illum` (Turf's storefront and stairwell doors, Terminal's
  glass rails, the medical tent's panels) uses the same glass passes.
  On Turf, `windows_basic_glass` repeats `glass_smudged` in bitmap slots 2
  and 4. The MCC template maps slots 0, 1, 3, 2 to the four samplers of
  `default_transparent` (cube, mask, illumination, base). The repeated entry
  does not call for drawing the pane twice. The CE diffuse and reflection
  passes approximate the combined MCC shader.
  For fixed glass, `merge_ce_scene.py` checks for reverse-wound faces
  before adding the passes. All primitives sharing a slot must have matching
  backs to use the single-sided master. This keeps the medical tent's narrow
  windows clear without hiding the backs of single-face windows. Breakable
  panes are checked again individually after splitting.
  `two_alpha_env_detail` (the Forerunner "invisible" glass)
  has only placeholders and draws nothing. Read through the transparent
  catch-all, slot 0's reflection cube was drawn as a picture: Turf's
  stairwell door was an opaque dark sheet with nothing behind it to stop
  a player. `tex_bump_env_alpha_test_combined` cuts out on the base's
  alpha times bitmap 1's (Turf's damaged stucco: a solid door base, the
  splintered boards in `base_stucco1_damaged_01_alpha`; the chainlink
  fence keeps its holes in the base, alpha_white in slot 1).
  Change colours (`tex_bump_one_change_color`: Turf's panel trucks and
  crates) are base x lerp(1, the object's colour, bitmap 2) in the compiled
  lightmap pass; the mask goes in as CE's shader_model multipurpose alpha
  (`<stem>__mp.png`) and each prop placement carries its object's colour
  permutations (obje +0xAC) as `change_colors`, Halo 2's weights (shares:
  the truck's off-white 0.4, red 0.2, tan 0.2) summed into CE's running
  cut-offs and drawn by the object's position as Halo 2 draws them
  (`halo2.dll` 0x8da380), so tools/level/merge_ce_scene.py puts that one
  into the object lighting page as it does for CE scenery; a placement's own
  colours (active bits at +0x38, ARGB at +0x3C; scenery, bipeds and crates
  only, a control has its device flags there) win. A permutation that names
  a variant (+0x1C) is only drawn for an object in that variant: Turf's
  eight bins have one each for blue, yellow and orange, and all stand in
  blue. The two ends of a permutation mix by hue, the short way round
  (0x69a410): Headlong's and District's crates between yellow and blue come
  out green, where a red-green-blue mix made them grey. Read without the
  mask, every truck drew its untinted off-white base.
  Self-illumination (`tex_bump_illum` and its kin) is a pass of its own,
  `default_self_illumination`: saturate(glow map x pass constant 1),
  added over the lit surface, not lit with it (Turf's light fixtures are
  black where they glow). The template's remapping table names the pixel
  constant (2 for tex_bump_illum, 0 for tex_bump_illum_no_specular); an
  animated parameter on descriptor 0x81 drives it instead, a periodic
  colour function going in as its wave between its darkest and brightest
  non-zero colour (the storefront signs jitter between 0.46 and 0.5). The
  environment master adds it after the fog when `SelfIllumAdd` is set. The "two
  plus two" shaders (the sky's cloud banks, the containment gas) are mask x
  layer x layer, tiled and scrolling as the shader animates them, alpha
  blended; the plasma shaders (`plasma_alpha`: Zanzibar's flywheel
  lightning, the teleporter beams, Lockout's grav lifts) draw with
  `M_H2_PlasmaAlpha` (`unreal/MJOLNIRMaterials/Scripts/build_h2_materials.py`,
  `/Game/MJOLNIR/H2`, chunk 981 beside the runtime pack), the compiled
  shader as it is: noise A's blue and noise B's red, each scrolling, banded
  into a sharp ridge where they meet and twice more inside it, coloured
  between pixel constants 1 and 0 by the second band plus 3 on the
  innermost, faded by the mask's alpha, added. The staging keeps a chicago
  approximation beside it (`h2_plasma` in the shader summary; without the
  master, noise x noise x mask in the bands' mean colour drew soft clouds). All of these draw in the
  translucent mesh.
  Opaque `env` templates (the `tex_bump_env` family) reflect their cube map
  as Halo 2's lightmap pass does: the cube along the reflected eye vector,
  times a colour and a brightness each between the glancing and the facing
  value, masked by the albedo's alpha and dimmed with the light, added to
  the lit surface. The cube is whichever of the shader's bitmaps is one;
  the template's black placeholder cube reflects nothing. 22 of the 24 maps
  have such surfaces (Lockout only its grav pads; Ascension its Forerunner
  windows and panels).
- **Sky layers.** Besides the alpha and "two plus two" layers, Ascension's
  sky uses two more templates, read back from their compiled shaders: the
  cloud cover (`sky_two_alpha_clouds`: a cloud map tiled 8x and scrolling,
  times a cover mask, colour and alpha, alpha blended) and the sun shafts
  (`sky_one_add_illum_detail`: a mask's colour times its alpha, times a
  scrolling detail, tinted, added). Drawn as one map each, the cloud map
  covered the whole dome in flat grey and the shafts were white wedges.
  Additive clouds (`two_add_clouds`, `sky_two_add_clouds`: Tombstone's sky
  dome, Gemini's sky, the recharge stations' glow) are min(1, 2 x bitmap 0
  x bitmap 1), faded by pixel constant 0's alpha: CE's double multiply, or
  bitmap 0 alone where bitmap 1 is default_multiplicative (50% grey).
  The Covenant holo panels (`two_add_detail_masked`: Midship, Desolation,
  Gemini) compile to the same product of the panel map and a static map,
  plus a readout tiled 4 x through the panel's alpha; they go in as the
  clouds do, without the readout. Drawn from the static alone, they were
  solid white blocks.
  Lightning (Colossus, Triplicate) has that alpha at 0 and flashes by an
  animation the conversion doesn't carry, so it isn't drawn. The fusion
  coils' bloom (`two_add_env_illum`) is bitmap 3 tinted by pixel constant
  3, added; the storm layers and horizon gradients
  (`sky_one_alpha_env_clamped`, Colossus, Containment) take
  `one_alpha_env`'s slots. Read with the catch-all additive slots (bitmap
  1), these drew nothing or only their mask. `add_illum_detail` (Gemini's
  hologram halo: a ring map through scrolling scanlines) and
  `one_add_illum_detail` (the light volumes of Gemini, Containment and
  Waterworks) are the sun shafts' template outside the sky, drawn the same
  way; the facing colour's alpha (vertex constant 6.w: 1 on the sun shafts,
  0.15 on Gemini's white volumes) scales the tint, and `add_illum_detail`,
  whose five constants are only the maps' transforms, has no facing colour.
  Drawn from bitmap 1 alone, the halo was a solid grey ring of scanlines.
  These and the holo template fade by view angle: the vertex colour's
  alpha runs from a glancing alpha to a facing one by N.V (constants 7.w
  and 6.w; the holo template's 11.w and 10.w), so where the facing alpha is
  higher a volume seen edge-on vanishes. That goes in as CE's
  `framebuffer_fade_mode` 2 (|N.V|); without it Desolation's light shafts
  (a holo-template volume with a white mask) were solid white slabs. A
  transparent template's textures, transforms and scrolls are read the way
  halo2.dll reads them: a constant's descriptor names its texture slot
  (bits 10-12) and row (bits 5-9: 14 and 15, the 2D affine rows), the
  template's remapping table names each slot's bitmap, and an overlay's
  function is evaluated as the engine's evaluator does (identity,
  transition, periodic slide, linear with its own slope; the engine adds
  the translation, as CE's masters add their animation).
- **Sky.** The sky's lights (yaw, pitch, colour, power, diameter, whether
  the lightmaps used them), outdoor ambient and atmospheric fog go to the
  placement as halo2ue puts a CE sky's, so the level's sun, sky light and
  fog follow them. Halo 2 stores the ambient as a colour alone; it goes in
  at CE's usual power, 0.2 (at 1, Ascension's lit the player and weapons
  3.8 times too bright). Lockout's light lit nothing (its radiosity flags are
  clear; the sky model lit the lightmaps), so its sun comes from the
  lightmaps' incident directions, as for a CE map without one. The
  atmospheric fog does not cover the sky, however dense it is. A separate
  colour and density in the sky tag (0x58) does, staged as the sky entry's
  `sky_fog`, and only Backwash (density 1) and Tombstone (0.15) have one,
  both in their atmospheric fog's own colour. `gen_ce_level.py`
  (`sky_and_weather`) writes the level's `sky_fog` from that alone.
  Backwash's starts at its fog's opaque distance, 20 world units, so
  everything past it, the black sky dome included, is the fog's colour.
  Tombstone's covers the sky at an opacity of 0.15 (`max_opacity`) and
  starts 1.5 km out, past every wall, since the masters fog the walls
  already. Not yet seen in game: Unreal's real-time sky light takes a height
  fog in too, and Headlong's old one tinted the weapon in hand orange, so
  check a weapon and a vehicle outdoors before Tombstone's pack ships. Headlong has none: its painted clouds and sun shafts show over a
  fog of density 1 from 130 world units (until 2026-12-24 any fog that dense
  gave the level a `sky_fog`, and its whole sky was a flat brown). The one
  height fog Headlong keeps is the fill under its harbour's plane (see
  Planar fog), which is opaque below the horizon and gone by two degrees
  over it. The sky tag also has a rotation (0x80, radians,
  counter-clockwise from above) that turns the sky model and its lights
  together: 190 degrees on Headlong, 90 on District, 0 elsewhere. The stage
  writes each light's yaw already turned, so the sun, the sun mask and the
  lightmap's sun levels follow with nothing to add, and the angle itself as
  the sky entry's `rot`, by which `merge_ce_scene.py` turns the sky's mesh.
  Rays traced along the staged sun from the open ground agree with the
  shadows baked into the lightmaps: Headlong's correlate at 0.73 (0.13
  without the turn), District's at 0.85 (0.42).
- **Lamps and beacons.** Each lens flare uses its own picture, colour and
  scale. Hanging lamps fade between 2 and 4 world units and emergency lamps
  between 3 and 6. The material measures depth from each player's view
  and compensates for camera exposure to keep the authored glow visible.
  In the default placements, 28 direct flare attachments give 33 sprites on
  six maps, including both headlights per train on Terminal and all four
  side lights on Backwash's monitor. These add no light to the bake.
  With `--doors`, the six markers on the monitor and three on each train
  attach to their moving parts. A missing part hides its markers. The
  conversion uses peak brightness. Animated colour remains separate work.
  Rebuild the map textures and cook the updated `M_CE_Flare` master for
  aspect, exposure and fade. Include MJOLNIRLevelLoader 0.32.3 or later
  to keep the underlying spheres hidden until their pictures are ready.
- **Sun flares.** The sky light on 22 maps carries a glow. Twenty of
  those skies add ten reflections along the line through the sun and the
  centre of each view. Ascension, Backwash and Lockout have neither.
  The staged direction already includes the sky rotation. Gemini's two
  skies share a direction, so the conversion uses the first sky once.
  Rebuild the level and cook together. A coded map with visible sun
  pictures owns `Materials/M_H2_SunFlare` under its map folder and uses
  the first picture as the default texture. Its cook keeps the map's
  chunk number so the launcher opens the shader library. The map no
  longer needs this master in the shared runtime. The material projects one
  quad per picture and checks scene depth at the sun in each
  player's view. Opaque geometry within 1 km of the camera along that
  view hides the whole set. This threshold assumes the distant sky mesh.
  The check samples one point, so an edge can hide the flare abruptly.
- **Aircraft limits.** Each structure BSP can supply `flight_limits` in
  `manifest.json` under `bsps`. The optional `floor` and `ceiling` are heights
  in the source map. A positive `radius` also supplies a three-axis `center`.
  Values use Halo world units (`halo_wu`). Zero disables an individual limit,
  so Coagulation has only a ceiling of 15. Ascension has a floor of −5, a
  ceiling of 11 and a radius of 40. On single-BSP maps the level generator
  and parity splice convert those limits to level centimetres. Regenerate
  the level file from staging that includes these fields. Older level files
  have no aircraft limits.

  Each pilot's game applies a restoring force to the occupied Banshee
  outside a height limit or the three-dimensional sphere. The aircraft
  can pass the boundary and stay beyond it under sustained thrust.
  Crossing both applies the height
  response first. Players on foot and ground vehicles are unaffected.
  The loader log includes `aircraft limits` when the native simulation
  accepts them. Verify both climb and descent, lateral flight at the radius
  and a guest pilot observed by the host.
- **Placements.** Halo 2 spawns every multiplayer pickup and vehicle through
  netgame equipment (item and vehicle collections): each becomes halo2ue's
  `netgame_equipment` or `vehicle` entry naming the collection's item,
  with the game types that place it, its own and its collection's spawn
  times, what starts its respawn timer, a vehicle's respawn on empty time and
  every permutation of its collection. The scenario's starting equipment is
  staged beside them (`starting_equipment`). Only the first five collection
  slots count. Game types 13 and 14 both include Race and exclude CTF and
  Assault. What the level generator does
  with both is in [ce_map_conversion.md](ce_map_conversion.md), "Pickups by
  game type" and "Starting equipment".
  Halo 2 tilts every pickup that floats (65 on 20 maps, most of them muzzle
  up), so they carry the staged yaw, pitch and roll into the baked
  placement's own rotation field (`tilt` in gen_ce_level.py), which the match
  builds the object's forward and up from. A pickup that falls keeps its yaw
  alone: 206 of the 1,132 lean more than 5 degrees in Halo 2, but they turn
  as they land, and the height they start at (`ITEM_LIFT`, `ground_rise`) is
  worked out for an upright item. A vehicle falls into place too, so it is
  tilted only where that stands it closer to square on the ground under it
  (`leans_with_ground`): Relic's Warthog (28 degrees) and Burial Mounds' two
  tilted turrets (10 and 3), which started inside their slopes upright. It
  clears the Warthog, and leaves the steeper turret 0.08 wu inside its hill
  where it was 0.18. The
  other eleven that lean do so over level ground or a shaft, by 32 degrees
  (Containment's Banshees), 9 (District's Warthog) or under 3, and stay
  upright: tilted, the Banshees would start 0.1 wu inside the floor. The
  other games' vehicles still keep their yaw alone.
  Netgame flags take CE's names where CE has the thing (`CtfFlag`,
  `OddballSpawn`, `HillFlag` with its hill index, `TeleportFrom`/`TeleportTo`
  paired by identifier). Territories and headhunter keep names the tag map
  leaves out. One-sided Assault reads the scenario flags directly. Attackers
  take the objective at their own pickup and score at either defending post.
  The 25 maps supply 49 one-sided pickups and 51 posts, including both red
  sites on Ivory Tower. Red on Relic only has a multi-bomb pickup, so when
  the sides swap it uses the red flag position. The HUD directs a carrier
  to the nearest valid post. A new conversion and updated Assault rules,
  loader and HUD are needed together. Older maps keep their flag stands.

  Neutral Flag and Neutral Bomb each have a shared pickup. The converter
  reads the neutral variant bit on the scenario flags and checks the team
  and identifier. It keeps the two origins separate even where they happen
  to coincide. A flag carrier scores at their own team's neutral return
  post. A bomb carrier scores at an enemy plant site. Bomb sites reuse the
  Assault cylinders only when both variants specify the same sites.
  Each mode appears in the map's mode list only with its complete layout.

  To add both to an existing Halo 2 pack, run
  `python tools/level/add_objectives.py <pack> --h2-neutral <conversion-dir> --paks <Paks> --work <work-dir> --out <output-dir>`.
  This also supplies missing one-sided Assault points. Check the result with
  `python tools/level/release_loss.py <pack> <new-pack> --h2-neutral <conversion-dir>`.
  The pack needs the matching Level Loader rules, lobby and HUD. Both
  neutral modes use a silver flag with a gold compass and score on delivery.
  A separate bomb model and timed arming and defusing remain open.

  Single-ball Oddball places only the first ball flag
  in scenario order. All the other flags stay in the level's markers.
  In Oddball and Team Oddball a loose ball returns after 40 seconds
  continuously outside the stand's half-world-unit sphere. Holding it or
  bringing it back inside clears the timer. Rebuild the scenario with
  `add_objectives.py` and use the new variants to update an older pack.

  A loose flag, Assault objective or skull that falls below the map's
  reset height expires immediately. The height is set on 24 of the 25
  maps, including a positive height on Headlong. Zero disables the check
  on District. The converter applies the canvas translation only after
  testing for zero. Use a fresh conversion and updated game variants.
  Existing level files do not have the height for an in-place upgrade.

  King keeps the hill marker identifiers. Pairs of outline flags control
  cubic curves sampled at 32 points around the hill. Each hill gets the
  closer fit of a circle and a rotated rectangle, measured by the area
  shared with the outline divided by the area of their union. Across 131
  hills the median rises from 82% to 92%, with 89 boxes and 42 cylinders.
  The result is an approximation. The wall starts at the median height
  of the outline markers. Height markers extend the scoring volume only.
  It reaches 0.8 world units above the highest flag and stops at the lowest
  flag because the target simulation also counts a player's head.

  For an older pack, pass `--hill-markers path/to/fresh.level.json` to
  `tools/level/add_objectives.py` with one archive. Use a new conversion of
  the same map. The tool copies only missing identifiers, checking every
  hill marker in order. Without the identifiers it keeps the old cylinders.
  Ship the updated HUD with these maps so the visible edges match the boxes.

  **Player starts.** Stage the map again for the two lists of spawn zones.
  Halo 2 considers every start in every multiplayer game. The four game
  types and spawn types on each start stay in staging for inspection.
  Earlier staging files without zones keep the nearest-flag assignment.

  In `placement.json`, `spawn_zones.dynamic` records only the scenario's
  overrides for moving influences. Optional `lower` and `upper` heights apply
  independently. The optional `overrides` list keeps source order, the
  numeric `h2_type`, a readable `type` (`Unknown` for unrecognized values),
  `inner` and `outer` radii and the signed `weight`. All distances use Halo
  world units. Missing fields inherit multiplayer defaults in Halo 2.
  Staging these values does not change which starts the converter bakes or
  which spawn the simulation picks during play.

  In CTF and Assault, each team gets up to eight positively scored opening
  points plus ties. Ordinary spawns can serve both sides. The converter
  keeps points within one random roll of the best respawn score and the
  opening points, except where the respawn zones strongly discourage them
  (a total of -4 or lower). That cutoff also keeps 17 points out of Oddball
  on Terminal and seven out of King on Relic. Soft weights and moving
  influences still use the simulation's rules. A static map variant uses
  the flags-at-home layout throughout the match.

  The shared `player_spawn` tag has the initial bit. An ordinary point uses
  the map's own `player_respawn` tag without it. The converter builds that
  package in `machines/` and the pack check rejects a missing tag. For a
  manual bake, pass the same three-character `--code` to the level generator
  and run `tools/level/build_spawn_point.sh <output>/machines --respawn <CODE>`.
  On an existing pack, `add_netgame.py --spawns-only` adds this package
  once and keeps the game types of the original pickups, even when the
  new spawn sets have different numbers. Check any removed or moved
  starts before supplying their exact old records to `--removed-starts`.

  Props are scenery and crates (`bloc`), staged with their
  render and collision models. For fixed props, each collision face picks
  the model material at its index. Staging resolves that material through
  the global palette and writes one `surface_materials` entry for each
  triangle cut from the face. A truck can have metal bodywork, glass
  windows and rubber tires. The merge uses the asset name only for
  ordinary triangles without a material, including older stagings.

  A prop can block movement and still let shots through. If it has only
  a physics model (`phmo`), the stage reads the phantom index on each
  shape (signed byte at +0x1E). A value of −1 means solid even when the
  material's phantom type is zero. This recovers the two invisible boxes
  under the wreck on Burial Mounds. The stage closes each box or polyhedron
  into a triangle mesh and approximates a pill with its enclosing box.
  It skips single-body scenery in the two smallest size classes, including
  Zanzibar's beach bushes. This rule applies to scenery alone.

  For these `physics_only` meshes the converter keeps the polygons in
  the static Havok tree and removes their line-test references. Shots can
  travel through the eight invisible boxes on Elongation and two on Gemini.
  When a prop has a collision model and every physics shape points back
  to a matching phantom, the converter instead keeps that model for line
  tests alone (`ray_only`). This covers 14 lift and jump pad placements on
  Ascension, Backwash, Colossus, Desolation and Midship. A mixed model such
  as Gemini's gravity column keeps ordinary collision.

  Start with a fresh staging to pick up these rules. The merger places
  the two runs at the end of the scenery, after any replacement geometry.
  `level collision --own-bsp --receipt <path>` records each separate
  instance's `collision_mode` and original surface range. Older stagings
  without these fields keep ordinary collision.

  Game-type props
  (the CTF and territory flag bases) are left out: the level's own CTF
  stands replace them. So is every placement marked as not placed
  automatically (flags +0x04 bit 0): Halo 2 starts the map without the
  object, lift and all, until a script creates it. That is 63 props on six
  maps: Elongation's 24 crates, Colossus's 12 dropped gas containers,
  Backwash's nine resupply capsules and two short vents, Relic's five pods,
  crate and shield gate, two of Turf's crates, and on Zanzibar three coils,
  a battle rifle, an energy sword, an Elite and a Master Chief. The scripts
  of Elongation and Colossus do create theirs (16 and 12); that is not
  converted, so those crates and containers never appear.
  A prop wears its variant (`crate::h2::variant`): the one its placement
  names, else its object's default, else its model's first. The variant
  picks one permutation for each region of the model, or hides the region,
  for what is drawn and for its collision alike. On MCC's maps that changes
  what is drawn of 13 props: the nine teleporters placed as a `receiver`
  (Ascension 1, Coagulation, Containment, Waterworks and Gemini 2 each) get
  their one ring and their own plasma, and Colossus's four empty gas
  containers lose the gas. No prop's collision changes, and no door or other
  machine does. A model whose parts are not every region's first ones is
  staged as `<name>__<variant>__<class>.gltf` (its collision as
  `<name>__<variant>.json`), so every other file keeps its name. Where Halo
  2 draws a region at random each game (Zanzibar's pillars pick their core
  from two), the heaviest choice, the first of equals, always stands, and
  the stage notes it.
- **Atmospheric fog.** On 17 Halo 2 maps the material spec sets `FogCurve`
  to 1. Distance fog then follows a half cosine from `FogStart` to
  `FogOpaque`, reaching about 15%, 50% and 85% of the tag's density
  a quarter, half and three quarters of the way through. Existing maps
  without that input keep a linear fade. Cook the shared masters and
  regenerate the map's material parameters to pick up the curve.
- **Open seas** (#668). The BSP water block at `0x214` has 0xAC-byte
  records. A sea needs both a resolved open-water shader and a valid
  projection. Gemini has a field of view and height but no shader.
  Beaver Creek's pool has a shader and zero field of view.
  `manifest.json` records `open_seas` on the relevant BSP, with heights
  in Halo world units, field of view in radians and the shoreline input.
  Zanzibar (−3), Relic (−5) and Uplift (−3.2) use a separate
  `water_edge_blend` pass. Headlong (3.7) projects a bitmap over the
  harbour. A full-width plane there would reach dry rooms. The converter
  records these inputs without adding a surface or changing fog or shots.
- **Planar fog.** A BSP's fog plane (Ascension's cloud deck, Lockout's
  haze below the map, the water of Dune, Needle and Zanzibar) goes to
  `fog.json` as `ce_fog.py` writes a CE map's, so the masters fog what lies
  below the plane by its depth under it and its distance, as CE's planar
  fog does. The cluster's byte at 0x70 selects its fog. 0xFF is dry.
  A set high bit picks a 24-byte BSP plane. A clear high bit selects
  the scenario fog directly for the whole cluster. These clusters go in
  `fog.json` under `volumes`. The material holds the depth at full strength
  and keeps the fog's distance fade. Headlong's plane is
  its harbour's water surface
  (olive, 90% at most, opaque a world unit away), and only the harbour, 1
  of its 65 clusters, is in it; drawn under the whole plane, it filled dry
  rooms elsewhere whose floors sit a world unit below the water's height
  (the room of fusion coils 159 and 160, cluster 39) with that murk, and
  from inside them it fogged their walls above the plane too (the eye under
  the plane). Ascension puts every cluster in its cloud deck, Lockout only
  the space below the map, and Zanzibar, Needle and Dune their water.
  Waterworks uses a plane at z -9.58 in cluster 17 and fills all of
  cluster 18 below it. The staging writes the clusters in
  the fog into `fog.json` with each collision BSP leaf's cluster (sbsp
  0x2C, 8 bytes each), and `split_planar_fog.py` moves every triangle of a
  cluster outside the fog onto a `<shader>__nofog__lm<k>` copy of its material
  without the planar fog: its cluster is the leaf the collision BSP finds
  just in front of it (Headlong: 42,623 of 42,717 triangles out, the
  harbour's 94 kept), and a breakable prop type standing only outside the
  fog takes those copies too. A face no leaf claims keeps the fog only
  inside a fog cluster's box. Checked in game on Headlong (PC 1,
  2026-12-01): the coil room is clear, and from under the harbour's water
  the harbour is still fogged; the lightmap bake took the same
  triangles onto the same pages as without the split, on Headlong and
  Waterworks. CE maps keep their fog under the whole plane
  (docs/ce_map_conversion.md): they were matched to MCC that way. Halo 2
  draws planar fog per surface only (every opaque
  template's `fog_planar` pass; no fog-plane mesh, no full-screen pass), so
  that is all there is to it. The cloud sea MCC shows under Ascension's
  island, wisps drifting through it, is not fog: it is a transparent cloud
  plane in the BSP 12.6 wu under the fog plane (`ascension_clouds`, a
  `two_alpha_clouds` shader), a static disk of cloud puffs times a cloud
  tile scrolled over it, drawn unfogged over the sky's lower half. Drawn as
  one static grey map, it was the flat pale plane the rocks stood in.
  Halo 2's transparent templates other than glass have no fog in their
  compiled shaders, so they go in `fogged: false` and the material spec
  leaves their fog out. Where the view passes below the plane and finds no
  surface, MCC draws the fog's colour (its fog pass lays a depth copy for
  the engine's full-screen fog shaders): the rocks' fogged lower ends vanish
  into it, where ours stood out against the sky's dark lower edge. A level
  plane gets that as the loader's height fog at the plane, in the fog's
  colour, starting 1.5 km out past the cloud plane
  (`gen_ce_level.h2_fog_fill`, `environment.haze`). The plane names its fog through the scenario's
  planar fog palette; Beaver Creek's names an entry the scenario does not
  have and gets none.
- **Machines.** A gear whose device animation turns its one node about one
  fixed axis is placed like scenery, with its turn: the axis and the keys
  of its `device:position` animation as (seconds, degrees) over its
  position transition time, read by `crate::h2::animation` (the keyframe
  codecs 4-7, and codec 3, which stores every frame). That covers
  Ascension's three antennas (the big arms that swing around the central
  pillar every 40 s, about +Z), Zanzibar's big wheel, its blades and three
  flywheels (+Y; two flywheels are placed tilted) and Foundation's two fans.
  `merge_ce_scene.py --machines` writes each such placement as a mesh of
  its own (`scene_machine_<k>.gltf`, built as `SM_<code>_Machine<k>`; its
  transparent parts, such as the flywheels' lightning, as
  `scene_machine_<k>t.gltf`, since a rewritten mesh enters the translucency
  pass by its slot 0) with its pivot, keys and, when the axis is not the
  world's +Z, the axis in
  Unreal's axes beside it (`.motion.json`); the level's decor entry carries
  them as `motion`, and MJOLNIRLevelLoader turns the actor about the pivot.
  A machine that opens or runs in several parts (doors, Triplicate's train)
  becomes machines of the simulation's own (see "A door" under "Props that
  move and break" below). One whose motion does not decode is left out,
  listed in staging's notes. A lift's push does not need its motion; see the
  next item.
- **Lifts, jump pads and vents.** Halo 2 pushes through physics model
  phantoms (`crate::h2::phantom`): shapes nothing collides with, each with a
  phantom type (accelerations and top speeds along a render model marker's
  forward, towards its axis and towards its point, and whether it holds off
  gravity). The stage writes every placed object's phantoms that push
  players to placement.json `lifts` (object space, whether or not the prop
  is drawn), `gen_ce_level.py` puts them in the level file in Unreal space
  (`lifts`: planes or a pill, a bounding sphere, the marker, the pushes in
  cm). MJOLNIRLevelLoader's `lifts.lua` hands them, in the simulation's
  units, to MJOLNIRLobby's DLL once a map, and the DLL sets the velocity of
  a player inside one through `(object_set_velocity (player_get N) ...)` on
  every simulation tick (`native/lobby/lifts_runtime.h`,
  [re/lift_push.md](re/lift_push.md)).
  Each game pushes its own players only: a joiner's motion is its own game's,
  and a push the host sends a joiner's unit does nothing (two PCs,
  2026-10-25). Maps with player lifts: Lockout, Midship, Cyclotron (Ivory
  Tower), Colossus, Coagulation, Headlong, High Plains (Tombstone, hvac),
  Backwash, Foundation, Warlock, Derelict (Desolation), Dune (Relic,
  watchtowers), Ascension and Gemini (jump pads).
  `lifts` is a key only the loader reads, so a published pack gets them
  without a rebake: `tools/level/add_lifts.py` stages the map, adds the block
  to the pack's level file and packs the next version, and checks nothing
  else changed (the bots stay as baked). Those 14 maps shipped this way at
  1.3.0 on 2026-11-04, with the gaps in testing listed in
  `docs/h2_lifts_release.md`. The other 11 maps have no phantom that pushes
  players and stay at 1.2.0.
- **Moving collision.** The simulation does all collision, never reads
  Unreal geometry, and its structure BSP cannot move: an arm's collision
  baked at rest stood where the arm only sometimes is. Rewriting a live
  object's transform moves the object but not its Havok body; a device
  machine moves its collision with its animation. So each turning part
  becomes a machine of the simulation's own (`tools/level/h2_machines.py`,
  run by `convert_ce_map.sh`), five tags cloned from B40's elevator, whose
  nodes and Havok layouts agree, each a container
  `pakchunk986-MJOLNIRMACH-<CODE>-<k><g>` under `objects\mjolnir\<code>\`:
  - an animation graph whose one resource member turns the root by the
    part's keys, every frame with codec 3 (the shipped turning props' own;
    its header is Halo 2's), beside the static pose, node flags, an
    uncompressed copy and object-space frames the resource carries;
  - a collision model holding the part's own Halo 2 collision BSP, which
    staging writes as `collision/<part>.bsp.json` and `mjolnir level
    machine-collision` packs with its Havok MOPP. The simulation's own
    line tests use it (what projectiles hit);
  - a physics model of boxes lying in the part's own collision faces
    (`h2_machines.slabs`): what players and vehicles stand on and bump
    into. A machine with a collision model and no physics model let a
    player walk straight through it, and where the physics model left a
    hole a player fell through though the collision model was whole
    (Containment's gate ramp, #496). Each face that is a rectangle is one
    box whose top is the face, turned with it (the convex transform's
    rotation i, j and k are the box's own axes) and reaching up to 0.25 wu
    in behind it, less where the part is thinner; any other face is bands
    inside its outline (half as high on a face players stand on), so no box
    stands proud of the part, and the notches the bands leave along a
    face's slanting edges hold no disc of radius over 0.12 wu on a
    walkable face or 0.16 wu elsewhere, on every Halo 2 door and gear
    converted so far (a Spartan's capsule radius is 0.175 wu). A part needing more
    than 400 boxes keeps the grid (Zanzibar's big wheel). A grid of
    axis-aligned boxes over the triangles, which this replaced, stood up to
    a cell above every slope: a ramp was a stair of 0.25 wu (76 cm) risers
    that players could not walk up and wheels bumped down. The elevator's
    lift phantom goes with it;
  - a model, and a gear machine whose "position transition time" is the
    rate 1 / period (the engine reads it as a rate: 40 ran the antennas 40
    times a second, aliased into a seven-second wobble). The engine shows a
    gear at frame position x N, held at the last frame (Halo 2 used N - 1),
    so frame f is the angle at f / N of the turn, one every 0.1 s: with
    Halo 2's five frames Zanzibar's wheel turned a full circle in 24 s of
    its 30 and stood still for 6.

  The generator places each machine where its part is, with its full
  rotation (`blam.objects`, group `machines`), and gives the part's mesh
  `motion.follow`; the merge leaves the part's collision out of the BSP
  (`merge_ce_collision.py --sim-machines`). The machine draws through the
  elevator's Blueprint, whose turning part follows the root; the loader
  hides that part's mesh, attaches the Halo 2 mesh to it, and fits the
  turn's phase (the simulation starts its gears about 25 s off the world
  clock) for the sounds. Checked on Ascension: a player dropped on an arm
  stands on it and is carried round as it turns.
- **Props that move and break.** A crate (`bloc`) whose physics model has
  a rigid body that is neither keyframed nor fixed moves in Halo 2. One
  with constraints is left still by the conversion, but not by Halo 2: of
  the 24 placed on five maps, the hanging lamps, Turf's sprung doors and
  Headlong's beam and plate swing from the start, and Zanzibar's crane and
  awnings and Turf's brace bridges are rigid only until damage loosens a
  joint (16, 30 and 20 damage). `crate::h2::props` reads it from the tags and
  the stage
  writes it onto the placement: `h2_physics` (mass, motion type, bodies,
  constraints), `h2_damage` (the model's damage info, 0x60: vitality and
  every instant response with its effect, damage effect, and the sounds
  and decals the effect references, the sounds staged as one-shots) and
  `h2_functions`. `tools/level/h2_physics_props.py` turns every movable
  type into crate tags (a physics shape of the model's box, mass from
  Halo 2's, and a death response when Halo 2's kills it: the fusion coil's
  15 vitality), takes the props out of the merged meshes and builds their
  meshes; the level loader (props.lua) dresses each crate as the prop placed
  nearest where it first appears, so every type shares one crate actor
  class. Zanzibar: 11 types over 55 placements (52 from its next
  conversion: three of the coils wait for a script). A dying prop plays our
  fuel-rod explosion and fire, a plasma scorch and Halo 2's own death sound
  (`sound\visual_effects\fusion_coil_destroyed`, 13 variants; this game's
  Wwise events cannot be posted from a mod), and stays, burnt. A coil's
  core (`tex_bump_plasma_one_channel_illum`) is a one-channel mask lit by a
  colour running from its damaged pink-red (pixel constant 3) to its
  healthy orange with the object's `health` function; read as a picture
  its green channel drew the coils green. A prop's `overlay` stencil (the
  crates' MKT1 EMERGENCY FOOD) is drawn as masked paint on the prop: the
  level's darkening copy loses text that brightens.

  **Stencil pictures vary by placement** (#667). When an `overlay` shader
  selects an image with `random_constant` over the full bitmap range,
  staging saves all the pictures and records a choice in the placement's
  `h2_stencils`. A hash of the scenario object's persistent ID stands in for
  the random value the game chooses at spawn. All labels on the object
  use the same fraction, scaled to each bitmap's image count. Timed signs
  and other object inputs keep their existing behavior.

  Re-stage and rebuild the map to pick up the choices. Static props share
  a material slot per picture. Moving props share the same mesh and crate
  tag across pictures, with a separate `dress` entry for each look and
  its spawn positions. On the 25 multiplayer maps, 153 placed objects
  across eight maps use 185 labels. Two more crates on Turf wait for a
  script and have no placement in the build.

  **A fresh conversion makes the props players can destroy** (#497,
  `tools/level/h2_breakable_props.py`, run by convert_ce_map.sh when it
  cooks). A prop is one when its tags say Halo 2 moves it and kills it: a
  crate with one rigid body, no constraints, vitality, and an instant
  response with flags & 0x81 and an effect. No map is named; on the 25
  multiplayer maps that is 11 maps (9 of them plain conversions, see below;
  Colossus was a twelfth until the containers its script makes were left
  out), from Lockout's 14 power modules to Waterworks' 39 fusion coils. Each placement leaves the static collision
  (merge_ce_collision.py `--extra` skip_entries) and the merged meshes
  (remove_placed_props.py, after the material spec has its slots), its type's
  mesh is built into the map's mesh container in the prop's own space, its
  crate tags go into the conversion's `machines` folder as
  `pakchunk986-MJOLNIRMACH-<CODE>-PROP-<leaf>-<P|H|C|D>` (so the install and
  `mjolnir map pack` carry them as they carry the machines), and
  gen_ce_level.py `--physics-props` places a crate at each prop and writes the
  level's `dress`. District and Turf's pallets, Ivory Tower's benches and
  Headlong's barrel break without dealing area damage.

  A staged damage effect adds a fourth container (`D`). Its model
  references the damage tag in the prop's own namespace. The radius
  bounds, cutoff scale, core radius, edge damage, range of maximum
  damage and instantaneous acceleration come from the destruction
  response. A coil reaches 2 world units and a Containment core reaches
  5. Simulation settings such as damage category and material response
  still come from the donor. The previous shared damage effect remains
  the fallback for older stages. Rebuild the prop tags together and
  include the fourth container in both conversions and remasters.
  Crates that move but never break in Halo 2, such as the packing crates
  on District and rocks on Beaver Creek, stay static.

  For a private cooked conversion, `H2_JOINTS=1` adds staged props whose
  damage releases a hinge. Each assembly has one crate and one actor. In
  addition to P, H and C it needs collision L, skeleton S, animation graph J
  and actor A. The graph gives the engine the node list and a stationary
  rest pose so that it sends the physics pose to the actor. Without that
  graph a deck can fall in the simulation and still look upright. The
  actor uses the elevator's skeletal mesh to drive up to two moving
  parts in a chain. Fixed supports keep their offsets and rotations on
  the stationary parent. The converter rejects unsupported hierarchies
  before removing the static geometry.

  Check the moving surfaces after a fresh start and from a second client.
  For the wheel approach the long deck begins 75 degrees above level.
  Check that it clears the wheel on the way down, settles near level and
  can be crossed. A grid of boxes that extends beyond the wheel along
  its spin axis can hold the deck halfway up. Keep the outer cells inside
  the mesh on that axis. The two push-down decks come to rest on their
  opposite ledges, slightly below horizontal. Keep the authored hinge
  limits so each deck can reach its ledge.

  A thin steel latch with one indirect damage section and no projectile
  target needs a separate check. The new game counts melee as a direct
  hit. Its damage tag uses a resistant material and filters the bullet
  label at each release threshold. It keeps 16 thresholds spaced by the
  source vitality because a filtered hit can consume a threshold. Check
  melee both on an untouched deck and after rifle fire. This finite set
  of responses has been tested through a full magazine. It does not
  guarantee immunity to arbitrary sustained fire or other damage labels.

  For a remaster, `upgrade_ce_map.py` can use a fresh conversion's
  breakable props. Keep its level, staging, `props`, terrain list, machine
  tags and mesh container together. Enable `conversion_containers` and
  remove overrides that would replace the converted meshes or crates.
  The upgrade checks the plan against the placed simulation crates,
  the loader's `dress` list and each required container. When rebuilding
  collision it excludes the exact placement indices the conversion
  replaced, alongside any scenery replaced by the remaster. The conversion's
  machine manifest keeps a turning part out of static collision only if
  its simulation machine handles collision. A later
  bake checks the rebuilt BSP, the staging and the same indices against
  `prop-collision.json`. Rerun the collision stage after a new conversion.

  The older Zanzibar remaster has a second list of movable crates. The
  [fresh remaster workflow](#refresh-a-configured-remaster) matches them by
  tag and position, then uses the new placement indices to remove their
  static geometry, occluders and collision. A second prop list would
  duplicate those objects and still stops the upgrade.

  The crate's origin is the prop's foot, whatever the model's: a power
  module's origin is its middle, so its crate stands 0.41 wu lower than the
  placement and the loader draws the module that much above it (`dress`
  `pos`). What bullets hit is still crate_space_a's collision model, 0.72 wu
  up from the crate's origin and wider than a coil or a module: from the
  foot it covers most of a module (from the middle it covered the top half
  and the air above), but a shot just over a module's top or beside it can
  miss or hit it. Lockout, checked on PC 1 (2026-12-01): 14 crates of 30
  vitality rest where Halo 2 puts the modules; each is dressed as the module
  once the player can see it (the game culls the others), knocked over it
  stays drawn, and no copy is left in the static mesh or collision. A burst
  from the SMG kills one; it burns and stays charred. Its blast hurt nothing,
  but neither did frags at the player's feet on Lockout, Ivory Tower and
  Tombstone (two throws at one spawn each with the grenade count read
  before and after, one more throw at another spawn; Lockout on its hub
  release and on this build), while Midship, Turf and Zanzibar took the
  grenade's damage. The cause was not the props: an explosion considers only
  the first 64 objects whose bounding spheres reach it, and our multiplayer
  markers (spawn points, teleporters, flag stands, health pack spots) carried
  a 30 wu sphere each, so where 64 or more stood in reach they filled the list
  (#526). The runtime's markers are 0.25 wu since #529, which needs no map
  rebuilt.

  Midship, converted with this and checked on PC 1 (2026-12-01): its 5
  batteries (vitality 50; a battery's origin is its foot, so its crate stands
  on the placement) rest where Halo 2 puts them, and the two looked at are
  drawn as batteries. Plasma rifle bursts from a player start 1.8 wu away
  took one battery to 58%, then 16%, then killed it. Its blast killed the
  battery 1.1 wu behind it (from 100% to -400% of 50 in the one sample, after
  two bursts that left it whole) and the player (shield and health to 0).
  The two were thrown 1.6 and 1.8 wu and lie charred, and no copy is left
  where they stood. Halo 2's battery response lists a threshold of 0.25 and a delay
  of 5 s, which this does not read: ours blows the moment the crate dies.

  The other eight plain maps with such props, converted with this and
  checked on PC 1 (2026-12-01; Slayer solo, every crate compared with its
  placement, one prop shot from the nearest player start or pickup):
  Colossus's 6 crates (its full gas containers; a new conversion has none, as
  they wait for a script) and District's 4 rest on their placements, and most
  others within 0.03 wu. A few settle 0.13-0.17 wu: Ivory Tower's benches,
  Turf's two pallets, two coils each on Headlong and Waterworks, one on
  Tombstone, and Foundation's coil 71 onto its stack. Some leave their spot
  within 3 s of the start and stay where they land (the same 25 s later).
  On Foundation it is coil 66, 1.47 wu away; Halo 2 places it 0.22 wu above
  the floor, beside rubble. On Waterworks it is five of the 39: one falls
  2 wu off a ledge and lands 2.4 wu from its spot, the others 0.44-1.62 wu.
  Why is not known.
  Benches and pallets break and vanish: Ivory Tower's bench 78 in one
  burst, District's pallet 207 in four, Turf's pallet 92 in three. Fusion
  coils die in one burst and lie charred. On Waterworks a coil's blast set
  off its neighbour 0.6 wu away, threw both, and took the player 3 wu away
  to shield 0 and health 63%. On Foundation, Headlong and Tombstone the
  blast hurt nothing, and frags at the player's feet did nothing on
  Foundation, Headlong and Colossus either: explosions were dead on Lockout,
  Ivory Tower, Tombstone, Foundation, Headlong and Colossus, for the marker
  reason above (#526). With #529's markers installed, a coil on Foundation
  set off its neighbour and a frag at the player's feet hurt.
  Colossus's six full gas containers stood in two stacks of three at one
  point each (three empty ones share the points), above the ceiling and out
  of reach: its script drops them from there, and since the stage leaves
  such placements out a new conversion has none of the twelve.

  A door (machine type 1:
  Zanzibar's house gate) opens from its control (the keypad, staged as a
  `ctrl` placement; the two share position group 0). `crate::h2::door`
  reads its render model's nodes (0x48, 0x60 each: parent 0x04, default
  translation 0x0C, rotation 0x18) and decodes `device:position` for every
  node: keyframe codec 6, four turning and ten sliding nodes named by the
  three node bit fields that end the frame data, their frame info in node
  order (read last node first the gate's doors stayed shut while its bars
  slid across), sliding keys offsets added to the default translation and
  rotation keys turns added to the default rotation (default * key; every
  machine animation in MCC is an overlay, type 1 at +0x10). A node with no
  rotation key keeps its default. The key was read as the whole rotation
  until 2026-12: right for Zanzibar's gate, whose turning nodes rest
  unturned, but Gemini's door leaves came out 120 degrees off, Triplicate's
  eastbound train 180, Backwash's monitor 99 and Dune's collapsing
  teleporters 60 to 180. Each part moves from its rest pose (`anchor`), the
  pose its mesh and its collision are modelled in.
  A vertex's node is its rigid-boned vertex's index byte through the
  section's node map (resource locator 0x68), staged as `_NODE`.
  h2_physics_props.py splits the door into a mesh a node (doors.json). The
  simulation opens it and Unreal moves it: every node with a collision BSP
  (staged `h2_door.collision`, one BSP a node; the gate's 14, its frame and
  four ramps among them) becomes a device machine with tags of its own
  (h2_door_machines.py: animation, collision, physics, model and machine,
  written into the layout of B40's elevator family). Its root follows the
  node exactly, turning and sliding at once (`h2_machines.pose_resource`:
  codec 3 with the root's rotation and translation both animated, so a
  ramp swinging about its hinge is one machine); its collision is the
  node's own BSP, its physics boxes lie in the BSP's faces. Each machine
  stands on a grid about the door's origin, 0.05 wu (15 cm) apart, every
  machine of a map on a cell of its own.

  **Each placed machine draws its own part.** Its machine tag (one a
  placement; the animation, collision, physics and model tags are shared)
  names an actor of its own (`--asset-reference`): B40's elevator
  Blueprint cloned by `write_actors` (crates/ue-asset/examples/
  vehicle_actor.rs, which renames the package, its generated class and
  default object) into `/Game/MJOLNIR/Maps/<CODE>/Machines/
  BP_<CODE>_Machine<n>`, all in `pakchunk987-MJOLNIRACT-<CODE>_P`. The
  Blueprint's mesh list (BlamMeshSynchronizationComponent `RuntimeRegions
  {default}.Permutations{default}.StaticMeshes`, which held the elevator
  floor on bone `platform`) names the node's part meshes instead, each on
  bone `Root` (the simulation's root node, bones `elevator_world`, `Root`,
  `Platform`) at its rest offset from the actor, turned by the placement's
  yaw. So Unreal draws and moves the part with no elevator to hide and no
  script attaching anything; the part meshes are not spawned as decor (the
  level's `doors` parts carry their mesh and materials instead). The loader
  (doors.lua) only finds each machine's actor by its class (one scan of the
  Blam object actors); it hides the keypad's switch panel's components (the
  actor's own hidden flag is reset by the game) and watches one machine at
  4 Hz for sounds (10 Hz while moving). A gate with animation cues or
  position-driven lights shares one 20 Hz position sample between them.

  The parts' materials are cooked, as the custom vehicles' are
  (machine_instances.py): when the map's cook runs, build_terrain_meshes.py
  gives each part mesh real slots (`mesh_rewrite --asset-imports`) naming a
  material instance per slot, `<root>/MachineMaterials/MI_<mesh>_n<slot>`,
  of the slot's prop_lit material; ce_vehicle_instances_editor.py makes them
  after build_ce_level.py and the cook ships them in the map's chunk, and
  `machine_instances.py check` reads every one back (in the chunk, no static
  permutation, its textures cooked beside it). The level's parts then carry
  no materials, so nothing is dressed at spawn. The Blueprint's own
  `MaterialOverrides` cannot do it: they match slots by name, and a mesh
  rewritten from the engine's cube keeps the cube's one slot
  (`WorldGridMaterial`) unless `--asset-imports` writes its own. Without a
  cook (CE_COOK=0), and on a level built before this, the loader dresses the
  parts once a world, as before.

  A fresh project can cook moving parts before it has built any remasters.
  For a map's `MachineMaterials` folder, the editor builds a missing
  `M_CE_PropLit` or `M_CE_PropOverlay` parent on demand. Backwash's
  monitor needs the first one. These parents live under `CETrial` in runtime
  chunk 983. Gemini also needs `M_H2_PlasmaAlpha`, built on demand under
  `H2` in chunk 981. These shared parents stay in their runtime chunks.

  A moving part with an additive glow map gets a separate parent at
  `/Game/MJOLNIR/Maps/<CODE>/Materials/M_CE_PropLit`. Its short name
  lets existing loaders apply `Health` and `Charred`. Its full path keeps
  it independent of the shared parent and every other map. The converter
  selects slots from the active prop plan and moving machine meshes.
  Static scenery keeps its baked lighting. Fusion coils keep their plasma
  masks and orange bands. Batteries in Headlong and Midship use their
  blue textures. Gemini's gravity columns keep their purple and blue
  lights. Lockout's power modules alternate between two blue tints every
  1.25 s. Two-colour waves use the first and last colour slots, including
  black.

  Containment exports position to each gate light and inverted body
  vitality to the cores. The loader sets `GlowInput` on an instance of
  just the affected gate slot. The two gates can move independently.
  The material evaluates the wave from that position, from `Health` on
  the cores or from time on the panels. Unbound named inputs stay at
  their initial value. Unsupported functions keep the existing tint.

  Rebuild affected maps with cooking enabled. The map's own numbered
  chunk carries its glow parent, sampler defaults, textures and shader
  archive. The cook check rejects a missing asset or a copy of the
  runtime parent. A remaster with an older sky-only cook falls back to
  the conversion if that cook lacks the glow assets. Chunk 983 stays
  unchanged. Loader 0.32.12 adds the gate input. Earlier loaders leave
  those lights at their initial value.

  An upgraded map (upgrade_ce_map.py) does the same from its own stages.
  `h2_physics_props.py --instance-root /Game/MJOLNIR/MachineParts/<landscape>`
  builds the turning parts and the door parts naming instances in that
  folder and lists them in `<scene>/machine_instances.json`. The editor
  stage finishes each entry as assemble finished a part the loader dressed
  (the redrawn textures, `detail_fill`: `machine_parts_plan`, the same two
  helpers) and makes the instances after the landscape world, under a label
  of the folder's own (`PAL_MJOLNIR_<landscape>Parts`, the landscape's chunk,
  not recursive: the landscape's own labels are, and would take the masters
  into the chunk). The cook stage runs `machine_instances.py check` on the
  chunk (the conversion's cook container named for the textures it carries),
  and assemble leaves those gears without materials. Zanzibar: 21 slots,
  each equal to what the loader set before, checked entry by entry; in
  game all 21 draw `MI_ZAN_*` instances, in a second match on the map too.

  The cook stage also refreshes the map's own cook container
  (`refresh_map_cook`): textures imported into the map's folder after its
  conversion cooked (the door parts' and the props' stencils, by
  h2_physics_props.py) are in this cook's chunk, not in the conversion's
  container the install took, and Zanzibar's gate had drawn textured only
  beside a test container installed by hand. When the staged chunk holds
  everything the conversion's does and more, a copy in the work folder
  becomes the map's `MJOLNIRCOOK-<CODE>`. Run the stages with `HCE_PAKS`,
  `MJOLNIR` and `EXAMPLES` set (release builds): the bake's defaults are
  the debug examples, which may be older than the level schema.

  The map's own tag containers (its machines and control, their actors,
  the gears' and the movable props' crate tags) are one list,
  machine_containers.py, read by the install stage and by both pack tools
  (pack_local_map.py, pack_remastered.py), so a pack carries what the
  tested install did. The tags go in the pack folder's `machines/`, named
  `-MJOLNIRMACH-<CODE>-...` (a prop's `-MJOLNIRMACH-<CODE>-PROP-<leaf>-<g>`),
  where `mjolnir map pack` takes a map's tags from; the actors' containers
  end `-<CODE>_P` beside the map's own. Before this the packs carried none
  of them and the props' tags were in the game only as local builds
  installed by hand. Zanzibar: 123 containers, every one in a test pack
  (not signed, not published), and the map played from the pipeline's
  install alone with its 14 gate machines, 8 gears and 55 props. Two
  copies of the game (tools/remote/instances.mjs) agreed: every slot cooked
  and every prop present in both, and the gate opened by the host stood
  open in the client's own simulation and its own view.

  A placement's own flags go with it (scenario machine +0x38 device flags,
  +0x3C machine flags; the simulation's bits are Halo 2's). Containment's
  base gates are door-type machines (type 0) with no activation radius, so
  the simulation's door logic opens one for any unit within its bounding
  radius and shuts it after its open time. Halo 2 places them with
  machine flag 1, "does not operate automatically", so only their
  switches move them. Without that flag they stood open (2026-11-15).
  Zanzibar's gate parts are platforms (type 1), placed with no flags.
  Before, the fields were whatever B40 placement each map cloned (the one
  nearest its origin), and some of those are "initially open", "position
  reversed" or "does not close automatically". Of the Halo 2 machines,
  only Containment's carry a flag (`h2_machine_placements <map>` lists
  them); Gemini's, Triplicate's, Colossus's and Backwash's doors carry
  none and open for a unit nearby, as in Halo 2.
  Dressing state belongs to the world: a
  second match on the same map has the same world name and new actors, and
  parts kept from the first came back as bare grid (fixed 2026-11-15).

  The keypad gets B40's switch panel; machines and switch share one device
  group (`gate`, Halo 2's position group 0 under its own name, baked into
  the scenario), so a player pressing the keypad opens the gate, collision
  and all, for everyone in the match. The install stage installs every
  machine's containers (machine_containers.py).
  `device_group_set none gate 1` opens it from the console. The source
  conversion keeps Halo 2's initial values and flags on each machine and
  control in `device_groups`. Zanzibar's `gate` and Relic's `shrouds`
  have bit 0 set (one change only). Gemini's `lift_power` starts at 1.

  Zanzibar's remaster lets players open **and close** the gate from the
  keypad. Its `repeatable_toggles` list in `ce_upgrade_maps.json` names
  `gate`. A fresh remaster verifies that the group connects a door to a
  player toggle, then clears only bit 0 in the copy used for the scenario
  bake and packaged level. Version 1.8.0 kept that bit, so the prompt
  disappeared after one use. To test, press the keypad, let the gate
  finish moving, then press twice more, waiting between presses. Check
  that the gate opens, closes and reopens with its collision.

  What a press does is the Halo 2 control tag's own (type 0x11C, trigger
  0x11E, call value 0x120, staged as `h2_device.control`): Zanzibar's
  keypad is a toggle, Containment's two gate switches and Relic's one only
  turn on. A press with Containment's gate open does nothing, and the gate
  shuts by itself after its 75 s. A map has one switch tag for each kind it
  places (`control`, then `control1`); no Halo 2 map places two kinds.
  Every control was built as a toggle before this, and Containment's
  published pack still has that tag.

  **Every machine that moves in parts is staged the same way**, whatever
  its type. Staging tries a one-node gear first (`gear_turn`); any other
  machine whose `device:position` decodes (keyframe codecs 4-7, and codec
  3, which stores every frame) is staged as `h2_door` with its own
  behaviour (`machine`: type 0x11C, flags 0x11E, door open time 0x120,
  automatic activation radius 0x118). A machine with no animation never
  moves and is staged as scenery with its collision (Dune's watchtowers).
  `h2_machine_census <maps>` lists every machine and whether it decodes. In
  MCC that is Containment's base gates, shields and switches, Gemini's High
  Charity doors and gravity columns, Triplicate's garage gates and train,
  Cyclotron's elevator, Waterworks' crusher, Backwash's monitor and Dune's
  collapsing teleporters; all seven maps build their machines
  (h2_door_machines.py). The rules, from the tags:
  - one machine a collision BSP, and one a node that moves without
    collision (no collision or physics model: Dune's teleporter legs);
  - when the model has no collision tag, a single solid convex body can
    still block players. Its physics node must match a moving node by
    index and name. The converter builds a closed collision BSP from
    the body's faces and moves the matching physics shape with the
    machine. Players could walk through a cover with only the physics
    tag. On Relic the switch lowers both covers together. Stage the map
    again and rebuild to include both tags. Existing collision BSPs
    take priority.
  - the machine tag's type is Halo 2's: a door (0) opens by itself within
    its activation radius (proven on Zanzibar with Triplicate's garage
    gate: a Ghost parked inside its 5 wu opened it, as Halo 2 does), a gear
    (2) runs round by itself (Triplicate's train: all six parts' positions
    agree, 0.732 then 0.936 three seconds later), a platform (1) goes where
    its device group sends it;
  - a gear made of four interchangeable lift plates can carry the rider
    through consecutive stages. On Ivory Tower, resetting each plate
    after 2.4 seconds pulled the rider down at the handoff and killed
    them. Each solid now follows the same 9.6 second circuit, one stage
    apart. A new plate still arrives every 2.4 seconds. The converter
    checks the plates, translation tracks and holds, then checks the
    room collision at every placement. The descent must be inside a
    wall and both return slots must be covered above and below. If any
    check fails the original motion stays in place. Rebuild the map
    with its staged collision to pick up the new animation and timing.
  - a placement's machines stand on a 15 cm grid about its origin, so a
    door's parts measure its radius from nearly one point, every machine of
    the map on a cell of its own (Triplicate's train and its deathball are
    placed 3 cm apart; on shared cells the loader bound one actor twice and
    an elevator mesh rode the train's nose). The loader claims each actor
    once, nearest first;
  - each door keeps its compiled acceleration, depowered motion and
    opening delay. The simulation applies them to every moving part.
    Gemini's six doors wait 0.5 seconds before opening. At a rate and
    acceleration of 4, a full opening from rest takes another second.
    This is the calculated time. The delay sound is separate and still
    needs a playback cue.
  - a machine tag is built once and placed per placement (Triplicate's
    three garage gates);
  - Halo 2's position group is the device group, under Halo 2's name for
    it (`<code>_group<n>` for a group with none, or with a name
    another group of the map has taken), shared by every machine
    and control of that number (Containment's gate and its switch), each
    control placed once. A power group (device +0x34) goes along the same
    way: only Gemini's high lift has one, `lift_power`, which is its
    position group too.

  A fresh conversion (`convert_ce_map.sh`) does the same as the upgrade
  pipeline: after `level collision`, `h2_door_machines.py <staging> <CODE>
  <out>/machines --transform <name>.sbsp.transform.json` builds every
  placement's machines (positions moved with the map) and writes
  `doors.json`; `merge_ce_scene.py --doors` takes the machines out of the
  static scene as a mesh a node (`scene_machine_d<k>n<node>.gltf` with a
  `.door.json` naming its staging entry and node, which
  build_terrain_meshes.py turns into a decor id); `gen_ce_level.py --doors`
  adds the machines, controls and device groups to the scenario and the
  level's `doors` for the loader (`level bake` keeps `doors` as opaque, as
  it keeps `lifts`). The machine containers sit with h2_machines.py's in
  `<out>/machines` and install with them. Triplicate (TRI, 2026-11-15):
  seven placements, 20 machines, 18 part meshes, all bound and attached;
  a garage gate rolled up when the player was teleported into its 5 wu
  radius. Halo 1 conversions (Chill Out) and Halo 2 maps without such
  machines (Lockout) merge byte-identically. The published Gemini,
  Waterworks, Backwash and Foundation will gain their machines the next time
  they are converted.

  A moving part is lit by Unreal (prop_lit.py's M_CE_PropLit, both
  pipelines): lit by the light baked where it was placed, Triplicate's
  trains, parked in a dark tunnel, drew black through the station. The
  trains themselves run as the tag says: a 15 s loop, moving for about 5 s,
  427 m at up to about 107 m/s. (A reading that looked frozen was the
  train parked at the end of its run for the other two thirds of the loop.)

  The game hides the actors of machines the player cannot see
  (`bHidden`, the skeleton not rendered) and gives them no pose until the
  player can; then it poses them at once where the simulation has them
  (Zanzibar, 2026-11-15: all fourteen gate machines hidden with the player
  at spawn, the gate opened, nothing moved; the player teleported to the
  gate, all fourteen shown and every part open). FlyCam does not count as
  the player's view: a part that stands still in a FlyCam shot while the
  player is elsewhere is this culling, not a fault. Judge machines from
  the player's own view. (This explains every "stuck" ramp, bar and
  "frozen" train reading earlier that day; un-hiding an actor by hand does
  not pose it, the game's own visibility does.) It is distance culling, as
  for every Blam object, judged by the object's bounding radius: with the
  player 20 wu from the gate none of its machines hid, at 35 wu 11 of 14,
  from 45 wu all. Since the parts are the actors' own meshes now, a culled
  part is not drawn, as a culled crate or weapon is not; Halo 2 culls the
  gate as one object (bounding radius 2.56 wu, object +0x04, offset +0x08),
  so every machine of a placement takes the placement's largest reach as
  its radius and the parts go and come together. Gears (h2_machines.py)
  were never hidden within 75 m of the player.

  Two copies on PC 1 (tools/remote/instances.mjs up 2, one simulation):
  each found and dressed all fourteen actors; the gate opened from the
  host's console showed open on the client; each copy culls by its own
  player, and each showed every part open once its player was at the gate.
  Opaque shaders that scroll their base map are staged as `base_scroll`
  (Zanzibar's rotating_metal, the drum under the spindle grates: one repeat
  in u every 2 s); the `h2_staging` map setting applies it to the level's
  slots as CE's environment scroll (BaseUAnim).
  Turning machines are lit by Unreal (their object page drew black, and a
  black flywheel turning read as one standing still); one riding a
  simulation machine whose Unreal part stops updating (the big wheel and
  blades: the simulation's position advances, the game stops copying its
  pose) leaves the part after 2 s and turns by the clock.
- **Teleporters.** Halo 2's teleporter scenery (Ascension's
  `2way_teleporter` bases) is placed like any other prop: the generator's
  working pads on the teleporter flags draw nothing. Their trigger radius
  is 0.5 world units. Pairing two-way pads still uses 0.35. An objective
  rebake also updates older Halo 2 pads with a channel and the generated
  0.35-unit cylinder. Other shapes and radii keep their original settings.
  The beam is a
  `plasma_alpha` shader, its glow a `one_add_illum` (the base map times
  pixel constant 0, added). The bases have no collision model.
- **Sound.** Halo 2's samples are not in the maps but in headerless
  `sounds_*.dat` files beside them (Opus and Xbox ADPCM;
  `docs/h2_cache_format.md`, "Sound"). `crate::h2::sound` stages them as
  `ce_sounds.py` stages a CE map's, `staging/sounds_out` (`sounds.json` and
  its files), which `convert_ce_map.sh` imports with `build_ce_sounds.py`
  and the generator plays: the BSP clusters' background loops (2D), the
  sound scenery and the loops placed objects carry (3D), and the
  one-shots a turning machine's animation raises
  (Ascension's 12 antenna cues, at their frames). Opus packets go into an
  Ogg Opus file as they are, which the editor imports (Ascension's
  `antenna1` came in at its tag's 2.240 s). ADPCM is decoded to WAV.
  A moving sound marker carries its placement index and node name.
  The generator matches these to the part that carries the mesh and
  expresses the sound's position in that part's frame. Both Terminal
  trains carry their loops. Backwash's monitor carries four intermittent
  cues. If the node has no matching mesh the level keeps the fixed
  position. Older levels also use their original fixed positions.
  Multipart machines can also play several one-shots on the same
  animation frame. Each cue keeps the frame's fraction of the motion,
  its waves and its sound marker. The loader samples the device's
  position every 50 ms on maps with these cues. It plays sounds as the
  machine crosses each frame, including frame zero when a gear wraps.
  A new listener starts from the current position. On the classic maps
  this supplies four sounds on the Waterworks crusher, seven per step
  on Ivory Tower's elevator and three at each of Relic's two teleporters.
  On a full lift circuit, each cue follows the plate playing that step.
  If its actor is missing, the sound plays at the original landing.
  Rebuild the maps to include the waves.
  The stage applies each permutation's signed gain to its decoded samples
  before joining them. Foundation's fan uses two levels in one loop.
  Opus uses the stream header's gain. A joined Opus loop with different
  gains would use the first one with a warning. None of the 25 maps
  needs that fallback.
  The entry's `pitch` adds the scale's adjustment at scale 1 to the
  midpoint of the playback bounds in cents, then converts to a rate.
  Elongation's 100 belt emitters play their hum at half speed (-1200
  cents). Ascension's humming light plays 5 semitones down.
  A loop's distance bounds come from its `lsnd` (most loop samples
  carry none) unless the sound scenery overrides them. Detail sounds at
  an emitter use their own playback or class distances when present.
  Background details pick a position around the camera when they
  play. Ascension's thunder starts with its background at 25–35 world
  units. Relic's gulls vary by up to 200 cents either way and can be
  up to 24 dB quieter. A set change starts a new set's timers. The
  converter skips a detail when its whole interval falls on the
  silent side of its distance ramp, including a reversed ramp.
  Of 140 background details on the 25 multiplayer maps, 90 use
  directional mono, 15 have a position but keep their stereo mix, 28
  play at the listener and seven are silent. Rebuild the sound
  manifest and level together. The recordings are unchanged.
  The stage follows the two class table references in the globals.
  Classic ambient and machinery sounds use their own class gains of
  -4 and -9 dB. The class also caps how many instances of one tag can
  play at once. The loader uses this limit (`max`) to keep the nearest
  emitters playing. Stages marked `class_tables` supply both ends of the
  gain scale and get a 7 dB ambient lift. Older stages keep their 10 dB
  lift. The final balance still needs a listening comparison with MCC.

  Level Loader 0.34.0 uses Halo 2's distance fade for spatial sounds,
  including existing packs with both distances. Beyond the inner radius,
  multiply the linear ramp by the inner radius divided by the distance
  to the listener. A sound with bounds of 2 and 10 world units plays
  at one sixth of its full gain at 6 units and falls silent at 10.
  Unreal evaluates a custom curve as the closest local listener moves.
  The loader reuses key values for matching profiles. Each sound holds
  a copy of its curve so the audio engine can finish using it during
  map changes. A placed detail checks the other local cameras before
  skipping an out-of-range play in split screen.
  These changes require no new cook and leave the gain lift alone.

  Rebuild the sound manifest and level to carry directional cones on
  sound scenery. Eleven spherical placements across four multiplayer
  maps give both angles and reduce the gain behind the source. Their
  four detail sounds follow the same cones as their loops. Elongation
  switches to the outside gain at a right angle. District fades from
  full gain to a reduction of 1, 3 or 5 dB as the angle increases from
  90 to 120 degrees. The loader uses Unreal 5.5's cone shape. Its custom
  curve uses negative inputs for the angle and positive inputs for the
  distance ramp. Unreal multiplies the two gains.

  Prop deaths, doors and their switches use the selected sound's
  distance bounds, pitch and gain, with the same lift as ambient sounds.
  A fusion coil stays at full level for 8 world units and fades to zero
  at 120. A pallet uses 2 and 10. The gate and switch on Zanzibar use
  10 and 50. When a door has an end-of-close sound, the loader plays it
  once as the moving part reaches its closed position. These are spatial
  sounds at each object. For packs without per-wave settings, rebuild
  the event groups and update the loader together.
  Remasters must regenerate their physics props and door list too.

  A background loop belongs to BSP clusters. Where the mix varies, the
  loader follows the camera through the original collision tree to find
  the room. Cluster boxes can overlap. On Gemini a start in the hallway
  falls inside a smaller outdoor box. On Waterworks the old lookup cut
  the level to 40% at three starts that should play at full volume.
  The camera check runs once per background mix update (every 500 ms).
  It uses the nearest box, preferring the smallest in a tie, for older
  packs and wherever the collision tree returns solid or no room.

  Stage the cache again for `leaf_clusters` in `bsp/clusters_0.json`.
  This table maps each collision leaf to its cluster even on maps with
  no planar fog. Regenerate the level with the staged collision, cluster
  and sound data. The loader uses the resulting `room_bsp` on 23 of the
  25 multiplayer maps. Ascension and Midship have a single mix.

  The loader fades each track to the room's level, interpolated between the two
  scale bounds in linear amplitude. A room with no background fades
  the loops to silence. Sets sharing a wave at the same pitch use one
  playing component. Unreal stops a loop when a fade reaches zero, so
  the loader starts it again on re-entry. The same restart works with
  older zoned packs. Backwash uses the alternate rain loop in the 12
  weather clusters. Rebuild the pack to include that wave and the new
  room data.
  An attachment scaled
  by an object function (the jump pads' launch loop, `phantom_power`) is
  left out: it sounds only while the object drives it.
- **Lightmaps.** Halo 2 keeps its pages at half their light and doubles
  them in the shader; the CE masters take a page as it is, so the pages are
  staged doubled (clamped). Without that Lockout's interiors were nearly
  black. Its 65 small pages would each bake at 2,048 under lightmap_bake's
  default 16x, so Halo 2 maps bake at most 4x (`BAKE_ARGS` default).
- **Render models** (the sky, props) store positions and texture
  coordinates in -1..1 across the model's compression bounds; read raw,
  Lockout's sky was a 3 m knot at the origin and drew nothing.
- **Weapons** (`defs/level/h2-tag-map.json`). The game ships most of Halo
  2's under paths of its own: the battle rifle, the SMG, the Brute plasma
  rifle (`plasma_rifle_red`), the sentinel beam (`sentinel_gun`), the beam
  rifle, the energy sword. The two it lacks take the nearest role: the
  carbine the needle rifle, the brute shot the fuel rod gun. Battle rifle,
  shotgun and needler ammo are the game's own pickups; it has no SMG ammo
  (its SMG reloads from the ammo box alone), so Halo 2's becomes an ammo box.
  Until 2026-11-28 the map still dated from before the battle rifle was
  found in the game: every battle rifle became an assault rifle (a weapon
  Halo 2's multiplayer does not have), the Brute plasma rifle and sentinel
  beam plasma rifles, battle rifle and SMG ammo assault rifle ammo, and
  shotgun and needler ammo were dropped.
- **Vehicle variants.** A vehicle collection names a model variant
  (`collection_permutations[].variant`): the gauss Warthog is the `gauss`
  variant of the same tag as the chaingun one, `default`. Five placements on
  Containment, Headlong, Terminal and Zanzibar are gauss Warthogs, two on
  Containment the `multiplayer` Scorpion (a cannon of its own) and three on
  Terminal and Waterworks the `multiplayer` Wraith (a mortar of its own, and
  none of the default's two side guns). `VEHICLE_VARIANTS` in gen_ce_level.py maps a vehicle and variant
  to this game's, and is empty, so all ten spawn as the plain vehicle and the
  generator says so. This game's Warthog model does have a `gauss` variant,
  but its turret's tag names no actor Blueprint, where the chaingun turret's
  does: like the rocket turret (playtest, 2026-10-03) it would be an unseen
  gun with a gunner who vanishes. Its Scorpion and Wraith models have no
  variant like Halo 2's: the default, the destroyed ones and a Scorpion for
  cinematics.

## Specular

A Halo 2 template's postprocess definition (stem +0x58) lists its passes,
each pass's implementations and what each implementation feeds its shaders
(`specular_constants` in render.rs reads it; the example
`h2_template_blocks` prints it). Most opaque templates draw
`default_light_combined_tangentspace_specular_sphere`. Its vertex shader
passes vertex registers 10 and 11, fed from two of the shader's vertex
constants, to the pixel shader, which adds sat(R.L)^8 x the light x
lerp(register 11, register 10, sat(N.L)) through the frame's alpha (R the
view reflected about the bumped normal, L the light's direction). The
template's lightmap pass wrote that alpha first:

- min(1, 2 x base alpha x the light) for `lightmap_tex_detail` and nearly
  every other lightmap pass (`tex`, the detail blends, two and three detail,
  illum, shiny, tiling, change colour, honor guard), so the base map's alpha
  is a specular mask;
- 0 for the env passes, `detail_overlay` and `detail_no_specular`: those
  surfaces never shine, whatever their passes;
- the cut-out or other terms for the alpha-tested passes. Only
  `alpha_test_no_bump`'s (the cut-out, which is the base alpha) matches
  what staging writes; the others are left without.

That is CE's lightmap specular (`SpecLightmap`: the lobe from the
lightmap's incident direction, masked by the base map's alpha), its colour
going from parallel to perpendicular by N.V rather than N.L: perpendicular
takes register 10's constant, parallel register 11's. A template that cuts
out on another map's alpha has the cut staged in the base's alpha, so it
would shine all over; it gets none. Nor does a base map with no authored
mask (alpha 1 everywhere): 157 of 552 specular shaders on the 25 maps,
Coagulation's cliffs, Turf's stucco garage doors, Backwash's tree trunks,
shone all over like plastic where Halo 2's surfaces read flat; the shaders
with an authored mask (Turf's brushed door frames) keep it. Turf's door frames and posts
(`metal_grey_dark` on `matte_grey`, brushed streaks in the alpha: vertex
constants 7 and 8, 1.0 and 0.75 grey) drew flat grey without it. Placed objects (lit from the object lighting
page) are left without: they have no incident direction per texel, so a
flat face took one and saturated white (Turf's dumpster). 25
templates take it, 61% of the multiplayer maps' triangles
(docs/h2_shader_census.md).

Halo 2 does not decide it this way in play. The moving-light pass above
never draws in a match; the highlight comes from the lightmap pass, by a
field of the shader tag, its lightmap highlight type: 0 none, 1 sharp
(power 8), 2 broad (power 2), 3 tighter still. The strength is the shader's
own lightmap highlight brightness and the colour a constant of that pass.
Of the 758 opaque level shaders with a lightmap pass, 378 should shine and
ours agree on 230. 85 of ours shine that should not and 148 should and do
not, most of those faintly. The conversion still uses the rules above.

## Decorators

Halo 2 scatters grass, rocks, debris, litter and decals from its scenario's
decorator sets (`DECR`) over each structure BSP (`crates/blam-cache/src/h2/decorator.rs`;
the example `h2_decorators` prints a map's). The BSP's decorators block
(+0x234) is an octree of 8-unit cells around a centre (cells per side x 8
units across); each leaf names groups, and a group a run of placements in a
raw cache block, six words each. MCC's `halo2.dll` decodes them (0x979eeb;
no tag carries the finished geometry, so the decode was read from there):

- position: the leaf cell's corner + (bits 0-9 x 8/1023, bits 10-19 x
  8/1023, bits 20-31 x 8/4095) world units;
- internal word: bits 0-2 the class, 3-8 the permutation, 9-12 the yaw
  (v/15 of a turn), 13-15 the tint blend, 16-19 the scale (v/15 across the
  permutation's range), 20-31 an up vector the "align to normal"
  permutations turn to: the yaw then turns from Halo 2's own perpendicular
  to it (0x6fcf30: the smallest component zeroed, the other two swapped,
  one negated), and any other perpendicular turns every aligned piece by a
  fixed angle (Turf's cans lay 180 degrees round);
- tint and lightmap colours, two light directions.

On Zanzibar, Turf and Beaver Creek the decoded placements lie on the BSP's
surface (median 0.1 units). A group names its set (+0x00) and its class in
that set (+0x01, equal to the class bits of every placement on all 20 maps).
It carries no type: the class does (`DECR` class +0x04). The 20 maps with
decorators hold 38,606: 8,843 models, 3,872 floating decals and 25,891
axis-rotating sprites.

DXT1 bitmaps decode with their one-bit alpha (a three-colour block's
index 3 is transparent black, as D3D samples it). Read opaque, the debris
atlas drew each piece in a black box where Halo 2 cuts it out; elsewhere
one to five textures a map gain transparent texels (Coagulation's light
bands, Ascension's light strips, Zanzibar's hazard strips).

Model decorators are staged as scenery: each set's model
(`models/<set>__decorator<k>.gltf`, its run of the set's indices, double
sided, `decorator_tex` cut out on its base map's alpha), one placement entry
each with its rotation as `basis` (forward, left, up) and `scale`, which
merge_ce_scene.py places like any object, and its `light`.

Every decorator is lit and coloured as Halo 2 colours its vertices
(`halo2.dll` 0x7fa1d0): the permutation's tint 1 to tint 2 by the
placement's blend, times the placement's tint by the base map tint
percentage; times its light, the placement's lightmap colour by the
lightmap tint percentage, grey (0.5) for the rest. The decorator pixel
shaders draw 2 x texture x that colour. A model's entry carries the doubled
product as `light`; a decal's or sprite's vertices already hold the product
(their stored colour equals it on Turf and Coagulation to 8-bit rounding),
doubled into the mesh's `_LIGHT`. merge_ce_scene.py lights each from that
in place of the ground under it: one object page block a distinct colour
(in 32nds), the incident direction along the normal so it draws flat, as
Halo 2's does.

Decal decorators need no decode: the map stores them as geometry. Each
cache block carries decal vertices (locator 0x08: 0x20 each, position,
texture coordinate, a second coordinate, colour) and indices (0x10), 4
vertices and 6 indices a placement over its group's run (+0x0C vertex
start and count, +0x10 index start and count); `halo2.dll` draws them as
they are (0x9795c0). Their coordinates already point into the decal
bitmap's atlas. `decorator::decals` reads them; staging writes one mesh a
group and shader (`models/<set>__decals<group>_<shader>.gltf`, at the
quads' centre): `decorator_decal_paint` alpha blended,
`decorator_decal_paint_multiply` (stains, blast scorches) multiplying the
frame by the map where its alpha covers, baked into an alpha blend as the
overlay's is. Turf's 322 (posters, rubble, stains) draw in game.

The axis-rotating sprites (grass: Coagulation's 14,362, Relic's, Beaver
Creek's, Containment's) are stored the same way, in the block's sprite
vertices (locator 0x48: 0x30 each, base position, the corner's offset
across and along the axis, the axis, texture coordinate, colour) and
sprite indices (0x50), 4 and 6 a placement. Halo 2 turns each about its
axis to face the camera, and so does ours: each comes out as one card in
its rest pose (across Halo 2's perpendicular to the axis turned by the
placement's yaw) on `M_H2_Billboard`
(unreal/MJOLNIRMaterials/Scripts/build_h2_materials.py, chunk 981), the
masked two-sided environment master with a World Position Offset that
turns it. The vertex normal is the axis (the card draws flat lit, so it
needs no face normal), and two extra UV channels carry, in Unreal
centimetres, the way from the vertex to its base point on the axis
(TEXCOORD_2 x, y and TEXCOORD_3 x) and its offset across (TEXCOORD_3 y):
`_BILLBOARD` in the staged mesh, converted by merge_ce_scene.py, written by
mesh_rewrite as channels 2 and 3 when a mesh has them. A runtime pack
without the master draws the cards unturned (the level loader falls back
to `M_CE_EnvironmentMaskedTwoSided`). A block
may hold both buffers, and the group's class type says which is its own: 3
to 5 the sprite vertices, 1 and 2 the decal ones. Our reader took the class
index for the type until 2026-12-24, so on six maps the grass that shares a
block with decals was read from the decal vertices, 2,069 cards missing or
drawn as another group's quad: Beaver Creek 862, Uplift 476, Warlock 366,
Terminal 208, Relic 82, District 75. Staging notes how many of a map's
models and quads it placed and how many it skipped (none on any map).

merge_ce_scene.py merges every decorator primitive of a material into
one: each glTF primitive becomes a section of the terrain mesh, drawn in
every pass, and Coagulation's 2,639 pieces as their own sections drew
14,808 draws a frame (1,623 merged). Measured on PC 1 (RTX 5090, 3840x2160,
Epic, `mjolnir_bench` at a held view over the grass, 2026-11-11):
Coagulation without decorators 9.21 ms (GPU 6.53); with them as sections
10.34 ms; merged 9.63 to 9.84 ms (GPU 7.02), so the decorators cost about
0.5 ms, on the GPU. Their World Position Offset costs nothing measurable
(off: same frame, GPU -0.2 ms). All three were benched in sessions in PC 1's
slower state (the game thread on its V-Cache cores, by the 9 ms baseline;
docs/performance.md, "Reading the numbers"); a control in the faster state
read 7.80 ms.

## Effects

The 25 multiplayer maps have 109 placed effect attachments (object +0x94).
Staging lists them in `placement.json` under `vfx_descriptors`, marked
`world_placed`. Of these, 28 on eight maps match one of the game's own
Niagara systems. The published levels already list those 28 in
`niagara_fx`. Rebuilding from fresh staging corrects 12 positions on
four maps.

An effect (`effe`) holds its locations at +0x0C, its events at +0x14 (0x38),
an event's particle systems at +0x30 (0x38: the particle, emitters +0x30)
and an emitter's numbers as functions (0xB8: movement +0x00, speed +0x28,
size +0x48, tint +0x58). `crates/blam-cache/src/h2/effect.rs` chooses the
system from those and from how the particle's shader template blends, never
from the path: the two-way teleporters' effect sits in a folder named
`waterworks`, and words made it a waterfall. A light volume's group is
spelled `MGS2`, in capitals.

| System | Chosen when | Effects |
|---|---|---|
| `NS_CE_Waterfall` | pale blended sprites thrown out, growing, falling back | 10: Sanctuary's falls 6, Ivory Tower's fountains 2, the feet of Warlock's streams 2 |
| `NS_CE_Steam` | the same, not falling | 16: `hvac_steam` 10, Warlock's `air_jet` 4, `steam_slow_small` 2 |
| `NS_CE_Sparks` | small additive sprites, thrown fast, falling | 2: Relic's and Elongation's `spark_iceblue`, in their blue |

The emitter that selects the system also supplies its position and aim.
Its particle system's location index (+0x08) counts every slot in the
effect's location list, including empty ones. A named marker can occur
more than once on the object. Each instance carries the emitter offset
(+0x9C, world units) and direction (+0xA8, yaw and pitch in radians)
through the marker, its node and the placed object. The offset is applied
before the emitter turns. `up` and `gravity` start at the object origin
and point vertically in world space. `root` can use the object transform
when there is no explicit root marker. An unresolved location keeps a
null system in staging.

All ten `hvac_steam` effects start at `direction_up` and tilt ten degrees
from vertical. Foundation's four vents are 0.30 world units above the
object origin. The six on Headlong, Ivory Tower and Tombstone sit about
0.016 world units above it. Headlong's two attachments say `direction_in`,
but the particle systems use the same marker as the lift's upward push.
Ivory Tower's two fountains also move 0.10 world units along the marker's
negative Y axis. These corrections change only emitter transforms in
`level.json`. Lift physics and the Niagara assets stay the same.

The native steam system stops after a few seconds. Starting with
MJOLNIRLevelLoader 0.33.1, the existing 1.5-second world tick restarts an
inactive steam component in place. A burst can therefore pause until the
next tick. The loader stops checking a component after a failed call or
if it stays inactive through the next check. A reload clears the handles
and travel drops them with the old world.

This applies to Halo 2's `effe` placements using the standard
`NS_CE_Steam` asset. The v1 converter exports only looping attachments
for that combination. Set `looping` to `false` on an individual emitter
to keep it a one-shot. Later manifest versions must set `looping` to
`true` to opt in. Sparks and waterfall spray keep their native timing.

The rest get a null and are not drawn, since none of the systems is near
them: 28 teleporters' motes, 11 drips, Warlock's 2 streams, 11 lifts and
antigravity effects, Containment's 6 cores, Turf's 4 bins, 2 glow bugs,
Relic's smoke, Elongation's fire, Burial Mounds' meteors, Midship's debris
and the 5 light volume beams (Relic's watchtower, Terminal's headlights). Terminal's other 8 are the trains' kill effects, which hold
damage and no particles. Staging notes each map's.

## Breakable glass

Halo 2's glass (Turf's stairwell doors) is solid until shot, meleed or hit
hard, then breaks and lets players through, as in Halo 2.

- **Collision.** `mjolnir level collision` makes the glass breakable surfaces
  of the sim's own kind (`blam_sbsp::convert::rebuild_breakable`): each
  polygon is a pane (its front and back), and a set is what one break clears.
  Halo 2 cuts a window into shards that go one at a time, and numbers them (a
  collision surface's breakable index): each number is a set, whichever
  planes it lies in, so Ivory Tower has 19, Headlong 38, Tombstone 25,
  District 98, Zanzibar 27 and Beaver Creek 4. Instanced glass has no number
  (Turf 6, Terminal 32): there each connected sheet in one plane is a set.
  Sets are closed at their edges, so the sim's flood fill never reads a
  missing surface: a pane with one face is given the other, and an edge that
  is still open stops the build. The shell and its copy in definition 0 are
  cut from the same first corners, or the bake would not know the copy and
  lower it (`lower_shell_copies`); the builder warns when they differ. A
  set's number is one byte: a map with more than 256 shards would go back to
  whole sheets.
  `cargo run -p blam-sbsp --example breakable_check -- <map.sbsp>` walks a
  built pack as a break does and fails on a missing surface, on a pane a
  break would leave standing, on glass in a definition too big to open, and
  on a second copy of a pane anywhere a shot can meet it. `brittle_glass`
  takes the `brittle_glass_reinforced` material: plain `globals\glass` breaks
  at any touch, so walking into it broke it.
- **A definition of its own.** Glass that is part of Halo 2's structure BSP
  (Headlong, District, Ivory Tower, Tombstone, Zanzibar, Beaver Creek) goes
  behind an instance after the scenery's, out of definition 0 and out of what
  the world shell's tree names (`blam_sbsp::glass`). Left where Halo 2 has it,
  it failed twice in game:
  - Broken glass still stopped players on Headlong and District. Movement
    tests a pane for broken by its surface key, and the simulation takes an
    instance apart into those only when its definition has at most 8,192
    surfaces; definition 0 had 8,737 and 17,001. The build now stops when a
    definition with glass has more.
  - Shots passed glass without breaking it, by the side they came from. The
    shell held a second copy of every pane, one that cannot break; a shot
    meets the shell first, and rounding decided which copy took it.

  The game's own glass is laid out this way: the panes in small definitions,
  none in the shell. The shell keeps the glass in its tables, unnamed, so the
  pathfinding built from them does not change. Glass that comes as an
  instance in Halo 2 (Turf, Terminal) stays in its scenery piece, which is
  neither and is kept to 8,192 surfaces. Any other map with a breakable
  surface is laid out the same way (Halo 1's Prisoner, Coldsnap): those two
  have not been rebuilt and tried in game yet. A BSP too big for the 16-bit
  tables gives up its glass whole before it is cut up (`split::shed`).
- **Drawing.** The sheets go beside the BSP (`<map>.sbsp.breakables.json`,
  world units); `tools/level/split_breakable_glass.py` moves each sheet's
  transparent triangles into mesh slots of their own, and the level entry
  lists the sheet, bounds in cm, polygons (`panes`) and slots in `breakables`.
  The splitter takes only triangles on the collision polygons. This separates
  interlocking shards and keeps metal frames intact around unnumbered panes
  such as Turf's stairwell doors and Terminal's rails. Each shard has a slot
  for glass and another for reflection (196 slots on District, 38 on Ivory
  Tower). Each slot has its own vertices. When every triangle in a glass
  slot has a reverse-wound copy, each pass draws only front faces. A sheet
  modelled on one side still needs the two-sided material.
  The glass Halo 2 leaves in the frame stays drawn, and stays solid.
  The level loader hooks the game's break effect
  (`BP_BaseBreakableSurfaceEffect_C:Spawn`, which names the point it broke
  at): the sheet there, by its polygons if it has them
  (`Scripts/glass.lua`), loses its slots (`M_CE_Hidden`) and throws glass
  chips (`NS_Impact_Glass_Lrg` without its crack decal, over a 3 x 3 grid,
  fewer on a small shard or in a big blast). A sheet stays broken until the
  map loads again.
- **Remasters.** `upgrade_ce_map.py` builds the collision again but keeps the
  conversion's meshes. Where those are split by whole sheets (Zanzibar's
  shipped conversion), it builds the collision by the same sheets
  (`level collision --whole-glass`); shards need the map converted again,
  which waits on its breakable props (`breakable_props_guard`, above).
- Not done: the break's sound (the game's `HaloAudioSound` has no script call
  to play it). On District, `--whole-glass` makes sheets that a break clears
  only in part, some by a third (`breakable_check`); its shards are sound. The
  loader ignores a break named more than 30 cm off the glass; by the
  simulation's code (HaloSimulation 0x25a030) a break always names a point on
  it. A blast breaks every pane within 1.3 wu, but the simulation then clears
  the rest of one set a tick and forgets the blast after about 0.15 s
  (0x679d54, 0x266e50), so one that reaches more than about ten shards may
  leave parts of some solid after the loader has hidden them. Worked out from
  the code, not seen in game: try a grenade at District's largest window
  before its pack ships.

## How the open items were closed

- A prop's collision on a child node (Zanzibar's crane and hinged lights,
  Derelict's trees) is placed by the render model's rest pose; a scaled
  placement (Zanzibar's bushes at 2x to 4x) gets a copy of the model and
  collision with the scale baked in (`<name>_x2__scen.gltf`).
- Every instance's incident light direction, and the light of vertex-lit
  instanced geometry (Lockout's 26 light fixtures), come from Halo 2's
  lightmap vertex buckets. A vertex-lit instance draws its vertices' mean
  light from a texel of its own on a page after the last (the CE masters
  sample light through lightmap coordinates, so per-vertex colour has no
  slot); the incident direction still varies per vertex.
- Cube maps and the scrolling shader animations (cloud banks, gas, grav
  lifts) are converted; see Shaders above.

## Not yet done

- Only BSP 0 is converted (every multiplayer map has one).
- Placed object models are staged at their most detailed level only.
- Specular's colour blends by the view (N.V) where Halo 2's blends by the
  light (N.L), and alpha-tested templates other than `tex_alpha_test` have
  none (see Specular).
- The sun shafts' fade towards edge-on (the vertex colour going from the
  facing colour to black as (N.V)^2) has no CE chicago equivalent; they draw
  at their facing colour.
- An env reflection's colour is one hue (the mean of the facing and
  glancing colours) baked into a copy of the cube, and its facing-to-glancing
  blend uses CE's squared view term rather than Halo 2's linear one.
- `plasma_alpha`'s fade comes from its vertex shader
  (`transparent_generic_reflection`), not read back: M_H2_PlasmaAlpha takes
  it as the facing term |N.V|, weighted by pixel constant 2's alpha as the
  pixel shader weights it. The level needs chunk 981
  (`pakchunk981-MJOLNIRH2-Windows`) installed: without it the level
  loader finds no parent for the plasma's slots ("parent material not
  found").
- Older levels without `listener` on their background details keep
  centred playback and a random first wait. Reversed ramps still use
  the launch gain. If Unreal cannot bind a custom curve, the loader
  logs the failure and keeps linear playback for subsequent sounds.
  The 18 cylinder placements still use spherical distance. The converter
  skips cones on named markers and partial angle overrides. Halo 2
  ignores direction within 0.001 world unit of the source. Unreal's
  cone keeps evaluating the angle inside that 3 mm radius.
- On maps other than Lockout, CTF sides and vehicle teams come from the
  nearer CTF flag and vehicle game types from Halo 2's; Lockout and
  Ascension have been started, Ascension only by a test camera.
- Install the way a local test map is installed (`level bake --install-test`
  and the map's 985/986 containers): `--install` also copies this project's
  material cook over chunk 988, which on a box with the hub's runtime
  replaces the runtime's masters.
- 81 of the 109 effects on objects draw nothing (see Effects), 8 of them
  because they hold no particles. Most of the rest need one sprite system
  fed with the tag's own bitmap, rate, life, speed, size, tint and alpha;
  the light volumes and the effects whose particles are models (`PRTM`:
  Midship's debris, Turf's bins) need more than that. The three systems used
  are also the game's own, at their own sizes, not the tag's.
- All 24 multiplayer maps stage; Lockout, Ascension and Zanzibar have been
  converted end to end and started.

## Remasters

A converted Halo 2 map goes through the same pipeline as the CE remasters
(`tools/level/upgrade_ce_map.py`, configured in
`tools/level/ce_upgrade_maps.json`). Coagulation (`COA`) is the first, built
2026-11-12 and published on the hub as `h2-coagulation`.
Convert from the `.map` itself, not from a staging folder elsewhere: the
pipeline reads the staging beside the conversion (`<conversion>/staging`),
and the level takes the map's name.

- **Stages:** land, foliage, swap, collision, editor, cook, bake, assemble,
  install. `collision` adds the swapped trees and rocks and the cladding to
  the conversion's collision and writes a BSP to the work folder. The bake
  uses that one whenever it is there, so run `collision` again after
  anything `swap` places has moved.
- **Ground and cliffs by name.** Halo 2's detail bitmaps are not named
  `detail_grass` or `detail_cliff`, so the config names them: `shaders`,
  `cliff_shaders` (Coagulation's boulders, `coag_rocks`, among them, which
  draws them in the game's rock) and `details` (`ground_dirt_pebble` as
  sand, `coag_grass` as grass: the base map's alpha then says where each
  grows, as on a CE map).
- **A look of its own.** A landscape with no `MAP_LOOKS` entry in
  `build_landscape.py` gets Death Island's beach. Coagulation (`LCO`) takes
  Blood Gulch's: packed earth, stones on soil, its cliff mix.
- **A pond is not a sea** (`"sea": false`). The pipeline and the loader take
  any water mesh for the sea. Coagulation's pool by the cave sits 7 m up:
  grass grew only above it, so 1.8 of 2.2 million clumps stood on the
  plateau and none in the valley, and the valley floor drew as a beach
  (sand, ripples, shells).
- **`foliage_ceiling`** (cm): nothing is scattered on ground above it.
  Coagulation's plateau, 50 to 107 m up and out of sight, is left bare;
  the valley keeps about 290,000 clumps, Blood Gulch's count.
- **Light.** The conversion's sun stood at 28 degrees and the cliffs shaded
  the valley floor; the config raises it to 55, turns the baked sun mask
  off (`sun_mask: false`, as Blood Gulch) and sets `sun.lightmap_sun` to
  [0.35, 0.62]: Halo 2's ground lightmap is a lavender 0.6 where CE's
  sunlit ground is 1.0. Blood Gulch's skylight, exposure and clouds, and
  `haze: "ce"` (a Halo 2 slot carries its fog as a CE one does).
- **Halo 2's grass sprites are hidden** (`hide_materials:
  ["M_H2_Billboard"]`): the scattered grass replaces them. A decorator
  placement is ground cover, not scenery the grass keeps clear of or a
  boulder to swap (`decorator` in `placement.json`): Coagulation's 218
  decal fields cleared 20 m circles of grass until the scatter skipped them.
- **Trees.** Coagulation's trees are instanced BSP geometry, which
  `placement.json` never names. `mjolnir cache stage` writes every
  instance's name, frame, shaders and bounds to `bsp/instances.json`, and
  `instance_swap: {"redcedar": "tree_pine"}` has
  `tools/level/instance_scenery.py` turn the instances with such a shader
  into scenery entries for the swap: its three red cedars stand as A30's
  pines, sized to each cedar's height, their Halo 2 slots hidden. The swap
  plants the trunk just below the rendered landscape. A pine's longest
  roots reach several metres below its trunk. Over a hole or where no
  landscape crosses the source root span, the swap uses the model bounds,
  which can leave the trunk in the air: it names each such tree, and its
  last line counts them. After moving a tree run `collision` to `assemble`
  again, so its trunk, branches, leaf clusters and falling leaves stay
  together.
- **Chunk 1001.** Halo 2 remasters take numbers from 1001 up
  (docs/chunk_numbering.md). The landscape container's library holds the
  same two shader maps as every CE remaster's, so a textured landscape on
  a machine with a CE remaster installed does not prove library 1001
  opened.
- **Desert biome** (`"biome": "desert"`). Coagulation's dirt and cliff feet
  are dressed from the game's dry-country plants and Poly Haven's
  Namaqualand pack (flowers, succulents, granite stones) instead of the
  beach's shells and driftwood: docs/remaster_asset_inventory.md. The pack
  cooks into the map's landscape container, so the map needs it in the
  editor project and a credit when published.
- **Zanzibar** (`ZAN`, chunk 1002, `"biome": "coast"`). A fresh configured
  remaster sets the existing Fluid Flux coast to the tagged sea height
  of −914.4 cm, 11.4 cm below the old setting. The coast has sea life on
  the bed, sea campion, small palms at the walls' feet and the beach
  bushes as young palms. Its ground shaders list grass before
  sand, the reverse of CE: the bake and the mesh ground slots turn that
  over (docs/remaster_asset_inventory.md).
- **Containment** (`CNT`, chunk 1003, landscape `LCN`, `"biome": "snow"`,
  2026-11-16). Ice Fields' and Sidewinder's snow: B40's glacial rock on
  the cliffs (`containment_cliff_a` and the boulders' `containment_rock_medium`),
  Sidewinder's ground look, snowy stones and rubble scattered, the game's
  falling snow kept out of the bases (11,755 roof cells). Its terrain
  shader is not a blend, so it would have baked as one flat snow; with
  `real_base` the ground keeps its base map's own colour, which paints the
  tyre tracks and the dirt by the bases. Its bases are Forerunner, so the
  Forerunner plate stays on their metal (no `structure_metal: false`).
  Its 56 instanced rocks (`containment_rock_medium`) stand as B40's
  glacial boulders (`instance_swap`), with their collision. Its other
  scenery is 8 brambles and twig decals (the twigs are `M_H2_Billboard`,
  hidden). Its gates and switches
  come from the conversion's own machines, as a fresh conversion places
  them; the install takes their actors (`pakchunk987-MJOLNIRACT`) from the
  conversion's `machines` folder (tools/level/machine_containers.py). In
  game, solo and in two networked copies: all 8 machines start shut, a
  switch group opens its own gate in both simulations, and the 8 part
  slots draw their cooked instances.
- **Ascension** (`ASC`, chunk 1004, landscape `LAS`, `"biome": "desert"`,
  2026-11-16). Its ground is a blend of bare slate and pale sandstone
  paths, so both detail maps are `sand` (stones and dry plants): taking
  the slate for grass grew 2.3 million clumps on bare rock. Grass stays on
  the cliffs' up-facing faces, where the cliff master draws its turf, which
  greens the rock pillars' tops. Blood Gulch's look, as Coagulation's.
  Reconverted first (`ASC_flags`) so its machines carry their own
  placement flags. Its three antennas are the conversion's turning
  machines, cooked. In game, solo and in two networked copies: the
  antennas turn in step and draw their cooked instances; a frame takes a
  median 11 ms at 4K. A ground with no grass class had crashed the scatter
  where a cliff's turf met it (scatter_foliage.py).
- **Keep corridors clear.** `split_planar_fog.py` labels solid surfaces
  with `__nofog` or `__fog<N>` before their lightmap suffix. The scatter
  ignores these labels when filtering out fog planes, so walls, floors
  and ceilings still keep cliff rocks out. Rebuild foliage, collision and
  the cooked world together. Check both ends of Zanzibar's seawall stairs
  and the side corridors inside the base.
- **Cladding only within reach.** Ascension first loaded in 4.2 s solo and
  7.3 s on a client (the hub copy: 0.7 and 2.3 s). The loader dresses each
  cladding rock, a mesh actor, with its group's material, and Ascension had
  120,427 of them: its pillars fall 150 m under the lowest spawn, and their
  walls took 80,000. The scatter now puts no rock more than 30 m under the
  map's lowest player spawn (`--clad-floor`, upgrade_ce_map.py's
  CLAD_BELOW_SPAWNS), which of all the remasters trims only Ascension and
  Gephyrophobia's chasm (3,905). Ascension: 40,390 rocks, 2.3 s solo, 3.5 s
  on a client. The loader's log now lists the queued jobs' time by kind
  (`load timing: queued jobs:`).
- **Structure surfaces** (`structure_surfaces`). Zanzibar's concrete and
  steel draw in Poly Haven PBR surfaces through the cliffs' master, each
  wall's Halo 2 base map kept as its colour and its lightmap as shade
  (docs/remaster_asset_inventory.md). The surfaces cook into the runtime
  container, so they too need a runtime release.
- **Shared runtime.** Earlier remasters cooked their cliffs into the
  trial masters' container (983). A fresh configured upgrade ships generated
  meshes in the map's own cook. Keep the shared runtime with the Halo 2
  masters in 981 and trial masters in 983 installed.
- **Measured** on PC 1 at 4K, standing in the grass: 13.9 ms a frame, 2.5 ms
  of it the foliage.
- **Not done:** no side-by-side from fixed cameras. The three cedars' own
  trunks are still in Coagulation's collision, since merge_ce_collision.py
  can leave out a placed object but not an instance. They are inside the
  pines' trunk collision near the ground and stand out of it by under a
  metre from about 9 m up.

### Refresh a configured remaster

Use `--conversion` with an existing recipe for ASC, CNT, COA or ZAN.
It keeps the authored terrain, lighting, foliage density and vehicle
adjustments while taking gameplay, doors and props from the new conversion.

For a configured Fluid Flux coast, re-stage the map and rebuild from a
fresh conversion to apply the tagged height before ground capture. This
requires one BSP with one sea, a separate shoreline mask and no coordinate
shift. Other recipes keep their existing settings. Packing checks that
the assembled level uses the height selected for the capture.

Use the same prepared UE 5.5 project for both cooks. Build the current CLI
and release examples, set `HCE_GAME`, `HCE_PAKS` and `MCC_TAGS` (HCEEK),
and keep the MCC resource maps beside the source map. Ascension,
Coagulation and Zanzibar require Poly Haven's Namaqualand pack at
`/Game/Namaqualand`. Include its CC BY 4.0 credit when publishing.

For Zanzibar, set `MCC_MAPS` to the map folder and `RUN` to a new build
directory. Copy the 35 finished PNGs from the previous redraws into
`$RUN/work/ZAN/redrawn`, leaving out `*.raw.png`. Export `H2_RETAIN_PROPS`
with the released `map/level.json` path for the conversion and first upgrade.
If the converter reports missing crates, review each placement against MCC.
Zanzibar 1.7.0 includes three script-only coils. For approved removals,
export `H2_REMOVED_PROPS` with the path to a JSON array containing only the
complete old object records in their original order.

Run these commands from the repository root in Git Bash.

```bash
CE_COOK=1 bash tools/level/convert_ce_map.sh "$MCC_MAPS/zanzibar.map" ZAN "$RUN/conv/ZAN"
python tools/level/upgrade_ce_map.py ZAN --conversion "$RUN/conv/ZAN" --work "$RUN/work" \
  --stages land,foliage,swap,collision
python tools/level/upgrade_ce_map.py ZAN --work "$RUN/work" --stages editor,cook,bake,assemble
```

For the other maps, omit the two prop variables and the redraws. Keep
`editor,cook` together. Use the same `--work` for `pack_remastered.py`
with the previous Hub release installed. Keep the conversion's `staging/textures`
through packing. The pack includes each placed decal's original PNG under
`map/decals/` alongside its cooked texture. Keep the build receipts private.
Changed inputs require a fresh work directory. Test the unsigned pack,
including moving props, switches and collision, before signing.
