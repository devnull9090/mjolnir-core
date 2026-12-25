# Converting a Halo 3 Map

**Status:** 2026-12-03, first pass; shaders by class. MCC's Halo 3 multiplayer maps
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
- **Prop collision.** Each placed scenery, crate, machine and control that
  every game places gets its collision model (`coll`, from the object's
  model) as `collision/<coll>.json`: every region's first permutation, each
  BSP placed by its node's rest pose, fan-split into triangles and scaled
  by the placement. `merge_ce_collision.py` adds them to the structure BSP,
  since the simulation collides with nothing else. Objective markers (one
  game only) and equipment stay out. Guardian 8 placements (the man
  cannons, crates), sandbox 122 (the Forge blocks), zanzibar 135.
- **Render geometry.** Clusters and placed instances in one `bsp_0.gltf`, a
  primitive per shader. Triangles are lists and wind counter-clockwise, as
  Halo 2's do. Mesh parts of type 5 (lightmap only: the light-casting
  `z_invis_lightquad` quads) are not drawn, as the game skips them. The
  `h3_part_types` example lists them per map: light quads on every map, and
  also Guardian's interior light cards, Sandbox's copper and Zanzibar's blue
  lit doodads.
- **Materials.** Halo 3 keeps its shader parameter names, so a material is
  built by name (`base_map`, `detail_map`, `bump_map`, `self_illum_map`, each
  with its tiling) and given a CE shader class by its blend mode, group and
  options: see [Shaders](#shaders). No template table is needed.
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
- **Sky light.** The engine lights a sky object by the sky render model's
  own light (`crates/blam-cache/src/h3/sky.rs`): 200 samples of the sky
  at +0xE8 (direction, linear colour, solid angle 4π/200; the sun one more
  with a tiny solid angle) and their projection onto second-order
  spherical harmonics at +0xF4/+0x134/+0x174 (red, green, blue; the x and
  y terms' signs flipped). Projecting the samples gives the stored floats
  on Zanzibar and Guardian. The samples are the sky as it looks, so a sky
  surface with no texture of its own (Zanzibar's white `constant_color`
  dome, Sandbox's default-albedo `skydome` with no base map) gets a
  texture baked over its texture coordinates from them
  (`<sky>__sky_dome.png`), on the lightmap pages' scale (each sample's
  radiance times π through `lighting::page_value`), so the sky stands as
  bright against the ground as it does in game. Its own material does
  not fog it, but the haze does (see Haze): Guardian's bare dome drew
  (77, 94, 94) where MCC's sky is about (112, 219, 199), so the samples
  alone do not carry the atmosphere as MCC shows it. Where its coordinates tile
  (Sandbox's), it is given new ones from each vertex's direction: the sky
  seen from above, zenith at the centre, horizon at half the radius. Every other lit sky surface (a
  shader with a material model and no self-illumination) gets a copy of
  its base (`<base>__sky_lit.png`) brightened by the probe's light on its
  faces (their mean by area times its `diffuse_coefficient`, on the same
  page scale). A transparent sky surface (a chicago) draws its stage maps,
  not its base, so the lit copy replaces the base in those too, or
  Guardian's fog plane draws its plain mask unlit. Halograms and glowing surfaces keep their
  own colour. The light is one value per surface, so a cloud card lit
  from one side is no brighter there than on the other.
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
  riverworld, snowbound and shrine. A sun under 10° (Sandbox's) is raised
  to the elevation of the lightmap's summed dominant direction, when that
  is higher: a sun on the horizon shadows every dune and wall in Unreal,
  while the baked light shows the ground lit from well above (Sandbox's
  comes out at 72°). The tag's own pitch stays in `atmosphere_pitch` and
  the stage notes say so.
- **Lighting.** The lightmap BSP's spherical harmonic coefficients are
  decoded as the engine reads them (each coefficient a pair of layers,
  `((a.rgb + b.rgb - 0.5) * 2 - 1) * scale * a.a * b.a`) and turned into
  the light each surface receives for its own normal. The stored terms
  are linear; the engine rebuilds the quadratic band from a dominant
  light, the lightmap's second bitmap (+0xF0, a layer pair with the fifth
  scale, Guardian 131) holding its colour, or for per-vertex light the
  first of each vertex's five packed vectors (a colour, never negative,
  not the direction it was once read as). That light lies along the
  direction the linear terms point, so its quadratic coefficients are its
  colour times the basis there, and through the cosine lobe it adds
  `colour x 5/16 x (3(n·d)^2 - 1)/2`: on Guardian faces towards the light
  gain about 30% and faces across it keep about 60%
  (`crates/blam-cache/src/h3/lighting.rs`). Clusters and atlas-lit
  instances bake onto `h3_lightmap_0.png` through their lightmap
  coordinates (instances take theirs from the render geometry's
  per-instance coordinate buffers); instances the map lights per vertex
  get a page of per-triangle cells, `h3_vertex_light.png`, with the
  dominant light's direction and colour in the same cells beside it
  (`h3_vertex_dominant.png`, `h3_vertex_intensity.png`, each vertex's
  own, encoded as the atlas's are below). Guardian: 71
  clusters and atlas-lit instances, 426 instances per vertex, none flat.
  Atlas-lit vertices also carry the light their bump turns against
  (`_INCIDENT`, `lighting::bump_light`). The bump reads the linear
  terms only, so the light for a normal is `a + b·(n·d)`, and
  the directional share `b / (a + b)` is exactly the weight of the masters'
  `lerp(1, N·L, w)`. The direction is the normal leaned towards the
  dominant light by at most 30°: the full direction darkened every flat
  texel facing away from it, while the lean keeps a flat texel near its
  baked light and still lets the bump's relief catch it. What the bump
  term leaves of a flat texel (`1 - w + w·cos(lean)`) is divided back out
  of the page, so flat surfaces draw as before (Guardian's corridor floor
  and walls within 1%, its ceiling 5% darker). A master that reads the
  page without the bump term (the glass diffuse) draws up to a third
  brighter where the light is most directional. Guardian's wall glyphs and
  panel relief, all in the bump maps, drew flat before this (MCC,
  2026-12-03). Per-vertex-lit instances take theirs from each vertex's own
  coefficients, and their cells on the vertex page are divided the same
  way. A page texel within one texel of a triangle takes that triangle's
  light (its normal, the texel's own coefficients) even where its centre
  falls just outside: a thin chart (a wall's base strip) otherwise left its
  edge rows to the hole fill, which took the next chart's light, and
  Guardian's wall bases drew a blue band lit from below.
- **Decals.** Placed decals (scenario +0x348) from their decal systems
  (`decs`), each decal's own render method giving the base map. Multiply
  decals are baked to black with the darkening as alpha (as Halo 2's),
  additive ones go to the add material. Like the engine, `merge_ce_scene.py`
  (`decal_prims`) builds each decal as a mesh of the surfaces it covers,
  a section of the translucent scene per bitmap. The engine
  projects along minus the placement rotation's up axis (`up`), with minus
  its forward as the projection's up and that crossed with the projection
  direction as its left. A surface point's texture coordinate is its left
  offset over the width plus a half and its up offset over the height plus
  a half. The width is twice the radius times the bitmap's aspect
  (definition +0x70) and the height twice the radius (+0x48/+0x4C), so the
  bitmap's u grows along minus the rotation's left axis and its v along
  minus its forward. The decal lies on the first surface along the
  projection from a little behind its point and spreads from there over
  the surfaces joined to it (triangles sharing a corner), for as long as
  its texture reaches them. Each surface is met with the projection of
  the one it was reached from: one turned further from it than the
  definition's cull angle (+0x64, degrees) takes nothing. The clamp angle
  (+0x60) is the shallowest the projection may meet a surface: where it
  would be shallower, the projection is turned about the edge between the
  two surfaces until it meets the new one at that angle, so the texture
  folds round a corner, stretched by the angle. Guardian's roots clamp at
  40 degrees, its water stains at 20 and its forest floor at 10: MCC's
  stains run up the walls beside the lift as streaks about three times
  their length, and its forest floor up a block as near stripes. (Read
  as the angle from the surface's normal, the fold left no stretch and
  the stains a sliver at a wall's foot.) A surface of another mesh that
  crosses the one a decal lies on, inside the decal, takes it too, folded
  up from the line where they meet: the blocks beside Guardian's lift
  stand on the floor as instances, and MCC's roots and stains climb
  them. Nothing outside the box the decal was placed with is touched
  (its width and height, and along the projection the mean of its two
  half sizes, which is fitted to how high MCC's roots and stains climb,
  not read from a field); without the box a root unfolded round the
  lift's base onto the wall beyond. The pieces are cut to the texture
  and lifted 1 cm. One flat quad per decal, as at first, could lie in
  only one plane: Guardian's water stain at a ramp's foot was laid flat
  and drew a dark line across the ramp. Where the level's mesh is not
  welded a decal stops at the gap. A system with flag bit 5 set (`decs`
  +0x00) keeps its decals to the material they land on, which is the
  material the shader names for physics and effects (`h2_material` in
  the staging), not the shader: a stain on a metal floor runs up a metal
  wall of another shader and stays off wood. Halo 2's decals, which give
  no projection, are still quads from `gen_ce_level.py`.
  A decal's render method says how it meets the surface. All of
  Guardian's are `render_pass: pre_lighting`: they change the surface's
  colour before it is lit. An alpha-blend one (roots, forest floor)
  becomes a lit, alpha-tested surface of its own on the lightmap page of
  the surface under it (`M_CE_EnvironmentMasked`, a section per page,
  the lightmap coordinates and incident direction carried over from the
  surface), so it takes the shade's light; unlit, Guardian's roots drew
  the bright brown of their bitmap where MCC's are dark green. Drawn
  solid, two such decals at one height flicker, so each lies 4 mm above
  the highest one already under it, in placement order. Their edges are
  cut at half alpha and their bump and specular options are not drawn.
  A multiply one (stains) is still an unlit black overlay with the
  darkening as alpha. What a stain leaves of the surface's light is the
  bitmap's value to the 1/2.2, as measured in MCC: a core of 0.05 leaves
  0.23 of a wall's light and one of 0.49 leaves 0.73 of a floor's. Taken
  as stored, stains drew near black. The tag multiplies the albedo and
  leaves specular alone, which the overlay cannot do, so the fit is to
  those two surfaces. Unreal decals with our own materials fail the
  game's pipeline.
- **Decorators.** The BSP's decorator sets (`dctr`: ferns, creepers,
  vines) and their instances (`crates/blam-cache/src/h3/decorator.rs`):
  each instance a 16-bit position in its group's box and a quaternion of
  four bytes that is not unit length, its squared length the instance's
  scale. They are merged into the level geometry by material, lit by
  each instance's own baked light, alpha-tested where Halo 3's decorator shaders test
  (alpha 0.3: the texture's alpha is scaled by 0.5 / 0.3 for the
  master's 0.5 cut, as Halo 3 scales it for alpha-to-coverage) on mips that keep the top
  level's share of texels past the cut (a box-filtered mip averaged the
  thin fronds below it and the ferns vanished a few metres out). Guardian:
  6533 instances. A set's render type picks its shader: type 5
  (`decorator_shaded`, Guardian's ferns, creepers and hanging vines) lights
  a texel by its light times `contrast.x + contrast.y * sat(n . sun)`,
  where contrast is the set's third constant (0.5 and 1 on the ferns), n
  the direction from the model's origin to the vertex, turned into the world,
  and the sun the sky render model's last light sample (its sun; straight
  down when the sky has none). The merge gives each such light a row of
  sixteen steps of that factor on the object page, on the page's curve,
  and each vertex points at its step, so a triangle reads only the ramp
  between its corners: fronds facing the sun stand out brighter and the
  far side falls to `contrast.x` of the light. The default
  shader (type 0) has no such term, and its sets carry zero there.
- **Light volumes.** The glowing columns of light an effect draws
  (Guardian's lift beams, man cannon glow and mini lift pads, Sandbox's
  tower searchlights), from the scenario's effect scenery, scenery and
  crates (`crates/blam-cache/src/h3/light_volume.rs` has the layouts):
  each placed object's attached effects, their `ltvl` parts at every
  instance of the marker the part's effect location names (else the
  attachment's marker), along the marker's forward axis. Guardian's mini
  lift is a crate whose effect names `fx_minilift_pad`, three instances:
  read at the attachment's (empty) marker it drew one column at the
  object's origin, and from the scenery alone none. A volume's profiles are evaluated
  at build time (thickness, colour, alpha and intensity, each a function of
  the profile's place along the volume: constants, ramps and cubic curves)
  and staged as scenery `{"tag_class": "ltvl", ...}`: a card per profile,
  `profile length` long along the axis and its thickness across, and a ramp
  of a texel per card (`textures/<volume>__ramp.png`: colour, and alpha
  times intensity over the volume's brightest). `M_CE_LightVolume` adds
  the glow map times the card's texel to the frame, unlit, each card turned
  about the axis to face the camera (the Halo 2 sprites' `_BILLBOARD`).
  Halo 3's light volume pixel multiplies no exposure; its vertex shader
  (MCC's compiled one) multiplies the colour by the exposure a glow takes
  (see A glow's exposure) under every blend mode but `multiply`, which
  takes none. The stager writes the render method's `blend_mode` and
  `glow_exposure` beside the volume, the camera exposes the cards as it
  does the level, and `H3Glow` gives them the glow's share. Every volume
  on Guardian and Sandbox blends `add_src_times_srcalpha` (source alpha,
  one), so the alpha weighs the colour; plain `additive` is one and one,
  which ignores the alpha and is drawn the same for now (noted when a
  volume uses another blend). A runtime pack without the master hides
  them (MJOLNIRLevelLoader).
  The volume's fog option is not drawn, nor the system-wide functions
  (the inputs other than a profile's place). Against MCC on Guardian
  (2026-12-04, judge view `nbase`) the beams stand where MCC's do, in its
  colours and about its width. Halo 3's light volume vertex shader (MCC's
  compiled one) sizes and dims each card by the view, and the master does
  the same: a card is `lerp(thickness, profile length, s)` long (s the sine
  of the angle between the view and the axis; seen down the axis a card
  is a square of its thickness), and its alpha is multiplied by
  `(brightness ratio + s (1 - brightness ratio))` and divided by how many
  cards overlap there, `min(card length / (s x profile distance),
  profiles)`. The brightness ratio is the volume's f32 at +0x48 (2 on
  Guardian's man cannon), the profile distance one over the density. The
  staged cards carry the profile length; the master shortens them.
- **Lights on placed objects.** An object tag's attachments (+0xBC, 0x20
  each: the reference, the marker's string id at +0x10, the string ids
  of the object functions that scale it at +0x18 and +0x1C) can hold a
  `light` tag. Sandbox's two base lights are crates with no model and
  one such attachment, red at one base and blue at the other, and they
  are what turns the Forge blocks and the ground near each base orange
  or blue. The light: u32 flags, i16 type at +0x04 (0 a sphere, 1 a
  frustum), f32 radius at +0x08, near, far and field of view after it,
  the colour at +0x18 and the intensity at +0x3C (each an input's string
  id, then function data at +0x10: a constant's scalar at byte 4, a
  colour's bytes blue, green, red at byte 4), the gel bitmap at +0x60,
  the simple light intensity at +0x70 and the duration at +0x7C. A light
  whose flags leave bit 0 clear is one of the engine's simple lights:
  MCC's compiled pixel shaders loop over them in the surface's own pass
  and add each to the lightmap's light over pi, before the albedo. With
  C the colour times the intensity, s the simple light intensity, R the
  radius and d the distance, a sphere gives
  `C (R^2 - d^2) / (R^2 (s + d^2)) max(N.L, 0.05)`, nothing at R or
  beyond, with no shadow and no conversion of the colour. Sandbox's red
  light is colour 255 39 11, intensity 50, radius 100 world units, s 1.
  `dynamic_light.rs` reads them: the stager adds the sphere lights on
  scenery and crates to the atlas and per-vertex light pages (pi times
  the above, the pages being irradiance), and each placed object's entry
  in `placement.json` lists its lights, which `merge_ce_scene.py` adds
  to every placed object's vertices. That light does not fit the object
  page's one texel and incident direction (it changes across one block),
  so an object's whole light, probe and bounce and lights, is written per
  vertex in linear light in its third and fourth texture coordinates,
  and the masters draw from those (`ObjLightRG`, `ObjLightB`, the second
  of the last pair 2 where they are written). Left out: a light with a
  duration (an effect's flash), one whose colour or intensity follows a
  function, one its attachment scales by an object function (headlights,
  muzzle flashes, engine glows), frustum lights, lights with a pass of
  their own (bit 0 set, with shadows and gels; Zanzibar's three hinge
  spots), and lights on machines, which would have to move with them.
  Of the 27 MCC maps, Sandbox places two such lights and Rat's Nest one (a
  flare). Players, weapons and vehicles do not take these lights, their
  specular is not drawn, and the glowing orbs MCC shows at the lights
  are not staged. An object takes the light at its vertices, so a wide
  face close to a light loses the bright spot the light draws on it per
  pixel (it halves one world unit out). Two things changed together on
  Sandbox and its frames show both: the lights, which are nearly pure
  red, and the objects' light per vertex in place of one texel's colour
  and a share of it, which lifts all three channels of the blocks' tops.
  The view from the red base towards its light went from 0.57 of MCC's
  brightness to 1.03 (linear, mean of the frame's middle), the blocks'
  tops beside it from 0.53 to 1.14 and the base seen from above from
  0.81 to 1.13; the sand around them drew 0.8 of what it did, the light
  pages having only gained light, because the frame's exposure follows
  the brighter blocks (the tag's range is 0.75 of a stop). The face of
  the pillar behind the spawn takes the red (0.058 added to its red in
  linear light, where MCC's share of red over its green and blue says
  0.049), but its light without the lamp is 2.4 times MCC's, as it was
  before: MCC draws that face at 0.09 of the blocks' tops and we at
  0.17, and whether that is the cast's light on upright faces or the
  third material these shaders blend, which we flatten, is not settled.
  Guardian, which places no such light, drew its five views as before
  (frame means within 2%), and Rat's Nest stages its one flare in both
  the pages and the objects' list.
- **Effect part frames.** An effect part (0x60 bytes) is placed at its
  location's frame, moved by its offset (+0x44) and turned by its yaw
  (+0x50) and pitch (+0x54) in that frame. Two location names are not
  markers: `up` and `gravity` are the world's up and down at the
  attachment's marker, the frame's forward along that vector and its up
  the vector perpendicular to it (its smallest component zeroed, the other
  two swapped and one negated: +y for straight up). Guardian's man cannon
  volume sits at `up` pitched 22.5 degrees, so it leans along +y, the way
  the cannon throws. `crates/blam-cache/src/h3/effect.rs` has the frames,
  for light volumes and particles alike.
- **Particles.** The same attached effects' particle systems (an event's
  +0x38, 0x5C each: its `prt3` at +0x04, location at +0x14, emitters at
  +0x4C, 0x2F0 each) are baked as cards on `M_CE_H3Particle`. Only an
  emitter that emits continuously (a rate above 0) is read, and only
  additive particles without distortion (blended ones are noted and left
  out). Each emitter's properties are evaluated at build time: its rate,
  life, speed, size and scale, radius, cone, tint and alpha (each a
  constant, a random range, or a curve over the particle's age), and it is
  staged as `{"shader_class": "h3prt", "particle": ...}` with as many
  cards as live at once (rate times the longest life, at most 128) and a
  ramp of colour and alpha over the life. The master moves each card with
  no state: card k lives a life picked by k, staggered over the cards,
  and each cycle picks a new speed, size, start within the radius and
  heading within the cone. A card's corners come from the particle tag's
  sprite rectangle (+0x17C: left, bottom, width, height, in sizes; the
  corner (cx, cy) sits at (left + cx width) times the aspect along the
  card and (bottom + cy height) across it), so a size is a half-height:
  Guardian's light beam rectangle is [-2, -1, 4, 2], a card twice as long
  as it is wide, and the energy sparks' [-1, -1, 2, 2]. The sprite's frame
  in the bitmap is the second float4 of +0x188. Billboard 2 lays the card
  along the particle's heading, turned about it to the camera; the rest
  face the camera. Halo 3's particle vertex shader multiplies the colour
  by the exposure: a glow's share of it for the `additive` and
  `add_src_times_srcalpha` blends (`glow_exposure`, the master's
  `H3Glow`), all of it for the rest, none for `multiply`. Not drawn: a
  particle's own lighting and constant self-illumination colour (noted
  when a particle sets either), the motion blur stretch (appearance flag
  0x100, which no Guardian particle sets), curvature, collisions,
  accelerations, sprite animation, and one-shot effects.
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
  sea level and dark (dim suns); not checked against MCC. Halo 3 fogs its
  sky object too (a plain grey dome the scattering colours), so the entry
  carries `fogs_sky` and `sky_density`: one minus the transmission of the
  air column straight above the players (each coefficient times its height
  scale), the least fog any part of the sky gets. Guardian 0.83, sandbox
  0.74. `ce_material_spec.py` fogs sky materials at that density, except a
  dome coloured from the sky's own samples (see Sky light). On a map with
  the haze, `gen_ce_level.py` then turns every environment material's own
  fog off, the sky's included, and the haze fogs them all. The engine itself fogs the sky at the setting's
  maximum distance (+0x40, 65536 wu on most maps, Sandbox's first 4000),
  not along the column; that is not modelled. With `fogs_sky`,
  `gen_ce_level.py` also gave the level a `sky_fog`: an Unreal height fog,
  opaque from the opaque distance on, to fill whatever the sky model leaves
  uncovered. It covered the sky model as well: every Guardian and Sandbox
  sky seen in game before this was that fog, not the model. A sky entry
  whose dome was coloured from its samples carries `sky_dome`, and then
  gets no `sky_fog`. Checked live by switching the fog off: Sandbox's
  dome, planet and distant dunes appear. Guardian's dome
  (`skydome_dark`) was a plain white until its coordinates were replaced,
  so with the fog off it drew white behind the trees.
- **Haze.** `gen_ce_level.py` (`h3_haze`) gives the level an exponential
  height fog from the same setting: density from the Mie coefficient's
  luminance per wu, falloff from the Mie height scale, a second layer from
  the Rayleigh coefficient and height, the fog height at sea level, the
  colour the setting's fog colour made linear (by the gamma 2.2 it was
  encoded with: the sRGB curve read it a third too red), and a sun glow
  from the phase function's `g`. The colour is the in-scattered radiance;
  the surfaces show irradiance through the pages' exposure (0.6), so the
  haze takes pi over that: at the plain colour Guardian's
  fogged trunks drew 5.3 times darker than MCC's, the hue already right.
  That fit was made with the frame at 0.47 of the light and a fixed
  camera: Guardian's far haze drew at 0.9 to 0.95 of MCC's at the
  horizon. The camera now exposes the fog with everything else, so the
  colour goes in as light (over 0.47). MCC's
  haze brightens towards the sun, which is the glow below.
  Not yet checked on a second map. The glow is Halo 3's Mie phase towards
  the sun over its value across it, ((1 + g) / (1 + g - 2 g cos t))^1.5,
  minus one, fitted as Unreal's amplitude x cos^exponent (`h3_sun_lobe`:
  14.9 and 4.75 at Guardian's g of 0.75) and given in the fog colour's
  units (`sun_relative`), times the level's sun intensity (8). This is an
  empirical fit, measured live on Guardian (2026-12-04). The loader divides
  the glow by the intensity times the light scale; so divided, it added
  nothing, and the haze stood flat where MCC's brightens 1.6 times from the
  horizon up towards the sun. Given the intensity back, the haze came within
  a tenth of MCC's at two headings (42 to 76 degrees off the sun). The
  glow Unreal draws is then about the light scale (256) below what the
  fitted amplitude says against the fog colour. Why Unreal scales it so is
  not known. Taken as the full
  Henyey-Greenstein ratio (about 125) and times the light's 2048, the
  glow drew Guardian's sky white 60 degrees off the sun.
  It has no cutoff, so it covers the sky model too, as Halo 3's scattering
  lies in front of its sky object. Cut off at the map's bounds (80000 cm on
  Guardian), it fogged the sky model's nearer branches and not the dome
  beyond them, and every gap between Guardian's sky branches showed the
  bare grey dome as a pale shard in the hazed cyan, where MCC draws the sky
  one even pale cyan (2026-12-03; moving the cutoff live past the sky made
  them go). Unreal's fog stops at one channel of
  extinction, so a coloured haze (Sandbox's brown) comes out greyer than in
  game. With the haze on, the CE environment materials are not fogged a
  second time. On Sandbox it gives the sandstorm the map has in MCC, where
  the old `outdoor_fog` drew nothing near the players.
- **A sky shader's own atmosphere.** A render method carries flags (root
  +0x34, u16) and an atmosphere setting index (+0x38) of its own: with bit 1
  the engine draws the surface through that `skya` setting instead of the
  view's, with bit 0 through none. Sky shaders use them. Valhalla's dome,
  clouds and far mountains name setting 1 (`haze_skydome`: Rayleigh
  multiplier 0.14 where the level's `haze_level` has 0.05, no distance
  bias), its ring setting 3 and its sun ring none; the dome's own colour is
  a night sky of stars (a constant near-black blue), and the day's blue is
  all scattered light. Guardian's sky shaders set neither bit; one of
  Sandbox's (`distant_sand`) names its `sand` setting.
  The stager writes the choice in a shader's summary (`h3_atmosphere`:
  `setting`, or `off`) and every setting's constants in the sky entry's
  `h3_atmospheres`. `ce_material_spec.py` (`h3_atmosphere_vectors`) hands a
  sky material that names a setting the seven constants the engine packs
  (`H3Atm0-6`), and the environment and transparent masters work the
  scattering out per pixel (`H3_ATMOSPHERE` in `build_ce_materials.py`) as
  MCC's compiled vertex shaders do. With d the distance to the eye plus the
  bias (never over the maximum thickness), h the heights of the eye and of
  the surface over the sea level and H a height scale, the path through a
  gas is d H (e^(-h_surface / H) - e^(-h_eye / H)) / (h_eye - h_surface).
  The surface's colour is left times E = e^(-(Rayleigh coefficient x its
  path + Mie coefficient x its path)), and the air adds (Rayleigh colour
  term (1 + cos^2) + Mie colour term (1 - g^2) (1 + g + 2 g cos)^-1.5) x the
  sun's colour / the summed coefficients x (1 - E), cos between the ray to
  the eye and the direction to the sun. The setting's sun (flag bit 1) is
  its colour brought to its intensity as luminance, at (sin pitch cos yaw,
  sin pitch sin yaw, cos pitch); a setting without the bit takes the sky
  model's last light, which is not read, and such a surface keeps the fog
  it had. An alpha-blended surface is dimmed and lit like an opaque one;
  an additive one is only dimmed (assumed, not read from a pixel shader).
  In our frame a unit of Halo 3 radiance is 0.6 pi (a surface of albedo a
  under irradiance E is a E / pi there and 0.6 a E here).
  A dome that names a setting keeps its shader's colour instead of the
  sky light's samples (see Sky light). The level's own haze is Unreal's
  height fog, which would fog such a sky a second time, so
  `gen_ce_level.py` (`h3_sky_atmosphere`) cuts it off at the nearest the
  sky's model comes to the level's box (Valhalla: its wisps, about 800
  world units out). Sky surfaces that set neither bit are still drawn as
  before (the level's fog at the sky's density); drawing them through the
  view's setting the same way is the end state, and Guardian is unchanged
  until then.
- **Lifts.** Man cannons, lifts and other pushing phantoms
  (`crates/blam-cache/src/h3/phantom.rs`) in the Halo 2 `lifts`
  vocabulary: the shapes whose physics model material names a phantom type
  (MCC's 64-bit shape records), the push towards and along a render model
  marker. Guardian: both man cannons, the minilift and eight small pulls.
- **Sounds.** `sounds_out/sounds.json` and its WAVs are written in the Halo 2
  stager's vocabulary, so `build_ce_sounds.py` and `gen_ce_level.py` take
  them with no Halo 3 code of their own. MCC keeps no sample data in the
  map: every `snd!` permutation names an entry in the FMOD banks
  (`halo3/fmod/pc/sfx.fsb`, then the language banks), found by id through
  the bank's `.info` index. The samples are FMOD Vorbis, decoded with
  vgmstream (`MJ_VGMSTREAM`, else `vgmstream-cli` on the PATH, else the voice
  tools' copy). Without it, staging notes that sounds were skipped. What
  is staged:
  - placed sound scenery, with its distance overrides
  - looping sounds attached to placed scenery, machines and crates, at
    their markers
  - the BSP's background sound for each cluster
  - each looping sound's tracks, plus the detail sounds played at random
    around it

  Quad and 5.1 samples fold to stereo. A sound with no distances of its
  own takes its class's. Results: guardian has 17 sounds (10 loops, 21
  emitters, 2 background loops over 26 clusters); zanzibar has 25 sounds
  (21 loops, 95 emitters, 5 background loops over 36 clusters).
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
  (default * key). They are staged as Halo 2's are: rotations
  whole, translations as offsets. An overlay's frame 0 need not be the rest
  pose (bunkerworld's tunnel doors are modelled open and close at position
  0), so `h2_door` says `"anchor": "rest"`, and `h2_door_machines.py` moves
  each part from the rest pose its mesh is drawn in. Halo 2's doors are
  overlays too and are staged the same way (the half turn once seen between
  Triplicate's train cars at rest and at their first frame was their
  rotation key read without the rest pose it turns).
- **Sounds.** A door's device sounds (open, close, opened, closed) are
  staged as one-shots into `h2_door.sounds`, and a control's press sound
  (its device open sound, or failing that its on sound) into
  `h2_device.press_sound`, the fields Halo 2's stager writes. The loader
  plays them as it does Halo 2's. Bunkerworld's shutters and tunnel doors
  have an open sound only; its controls have none.
- **Game-type devices.** A device placed for some game types only
  (deadlock's gate and its switch) is not staged as one; its model is left
  out with the other game-type props.
- **Coverage.** Every machine animation on the 27 MCC maps decodes. 42
  placements move: bunkerworld 8 (shutter doors, buttons, tunnel doors),
  cyberdyne 8, docks 6, spacecamp 6, zanzibar 3 (wheel, house gate,
  barricade), s3d_turf 3, deadlock 2, s3d_waterfall 2, warehouse 2,
  isolation 1, lockout 1. `examples/h3_device_stage.rs` stages the devices
  alone and prints what each carries.
- **Checked in game** (bunkerworld, 2026-12-03): each base's button shows
  "Activate device"; pressing the blue one moved 22 machine parts, the
  shutters 144 cm and the tunnel doors 237 cm, and the button then took no
  second press (its group changes once). The doors played their open
  sound. A closed tunnel door blocks: walking into it stopped the player
  0.2 wu short, and once open the same walk went 4 wu through.
- **Zanzibar checked in game** (2026-12-03): the wheel turns (its part
  turned about 86° in ten seconds); the Warthog and Ghost stand on their
  pads, the player gets into the Warthog and drives it 12.7 wu; weapon
  pickups (the Fuel Rod Cannon) offer themselves.
- **Prop collision checked** on Sandbox's ramps turned a quarter round: the
  player landed on the slope within 3 cm of the drawn surface at both
  ends.

## Shaders

`crates/blam-cache/src/h3/shader.rs` turns each render method into the CE
class the staging's `materials.json` describes (the vocabulary the Halo 2
stager writes, which `tools/level/ce_material_spec.py` reads). Everything is
decided by the tag's fields, so every map whose tags say the same converts
the same way. `cargo run -p blam-cache --release --example h3_shader_census
-- <maps folder> [group]` counts what the maps use: groups, options, texture
and constant names, compiled blend modes, and the animated parameters by
what they drive (`H3_DUMP=<path text>` prints one tag's textures, constants
and function bytes).

### What the 27 MCC maps use

Distinct tags over the 27 multiplayer maps (2026-12-03):

| Group | Tags | Blend modes (compiled) |
|---|---|---|
| `rmsh` shader | 3,468 | opaque 2,822, alpha blend 307, additive 298, premultiplied 33, multiply 4, double multiply 4; 186 alpha tested |
| `rmhg` halogram | 264 | additive 214, opaque 29, alpha blend 21 |
| `rmtr` terrain | 90 | opaque |
| `rmd` decal | 53 | alpha blend 47, multiply 3, opaque 2, additive 1 |
| `rmfl` foliage | 12 | opaque, alpha tested |
| `rmw` water | 5 | opaque (the water draws itself) |
| `rmcs` custom | 3 | opaque 2, alpha blend 1 (a waterfall) |

The blend mode is the compiled shader's (postprocess +0x68: 0 opaque, 1
additive, 2 multiply, 3 alpha blend, 4 double multiply, 5 premultiplied
alpha), which pairs one-to-one with the `blend_mode` option. Flag bit 1 at
+0x6C is set on only about half the alpha-tested shaders (94 of the 186
`rmsh` with `alpha_test` simple, never on one without): the option is the
test.

### What converts to what

- **Opaque `rmsh`, `rmfl`, opaque `rmcs`/`rmhg`** → `shad` (CE's environment
  shader). The base map is tinted by `albedo_color` (a `constant_color`
  albedo is a small texture of that colour); `detail_map` is the primary
  detail and `detail_map2` the micro detail, both at their tiling over the
  base's; `bump_map` the bump. Foliage (`rmfl`, or the `foliage` material
  model) is two-sided.
- **Albedo colour**: Halo 3 multiplies `albedo_color` (and a constant
  colour albedo) into the linear albedo. Its detail multiplier, 2^2.2, is
  CE's doubling in linear terms (50% grey is neutral in both), so the
  detail needs nothing. A copy of an sRGB texture takes the colour in
  display terms, `albedo_color^(1/2.2)`: Guardian's metal floors' 0.23 to
  0.27 darken their base to about half. Multiplying the bytes by the
  colour as it is left them four times too dark.
- **Alpha test** cuts on `alpha_test_map`'s alpha. Where that is the base
  map, the base cuts as it is (`MASK`). A stand-in map is one value
  everywhere and cuts all or nothing: a surface whose stand-in has alpha
  below one half is not drawn. (`color_black`, which the `z_invis_lightquad`
  shaders cut on, is BC1 with alpha 1: it cuts nothing. Those quads are
  lightmap-only mesh parts, left out with the geometry.) Any other map's alpha
  is baked into a copy of the base (`<base>__cut<id>.png`, sampled at the
  base's tiling).
- **Self-illumination**: the map times `self_illum_color` and
  `self_illum_intensity`, added over the lit surface (the summary's
  `additive` channel, as the Halo 2 glow pass). `3_channel_self_illum` puts
  `channel_a`, `_b`, `_c` on CE's three channels. `from_diffuse` and
  `self_illum_times_diffuse` glow with the base map. A glow map left at the
  stand-in (50% grey) glows evenly: light panels set the intensity to 100 or
  200 and leave the map unset. Colours are bounded at 4 (an 8-bit copy holds
  no more). `illum_detail` multiplies the map by `self_illum_detail_map` at
  the detail's own tiling with the 2^2.2 detail gain; CE's glow has one
  map, so the product is baked into a copy (`<map>__illum_x_<detail>.png`)
  and the gain goes into the colour. A detail that time scrolls (a `kind 5/6`
  animation on `self_illum_detail_map`, such as the chevrons running along
  Guardian's man cannon strips and centre-circle lights) cannot be baked. It is
  staged as `self_illum.detail` (map, transform on the glow's coordinates,
  slide in u and v), and the environment master multiplies it in at run time
  (`SelfIllumDetail`, `HasIllumDetail`, `IllumDetailXform`,
  `IllumDetailUAnim`/`VAnim`).
- **Parallax on transparent surfaces**: a blended shader with `parallax`
  `simple` or `interpolated` stages `h3_parallax` (height map, transform,
  `height_scale`, slide). The transparent masters shift every stage's
  coordinates along the tangent-space eye by (height - 0.5) x scale. A
  scrolling height map makes the surface churn (Guardian's sky fog plane,
  whose mask is still).
- **Specular**: CE's lightmap specular (flag 4), only where the shader masks
  by the diffuse's alpha (`specular_mask_from_diffuse`), the base map has an
  authored mask (some alpha below 1), and the tints are not black: facing and
  glancing colours from `normal_specular_tint`/`glancing_specular_tint`
  (two-lobe Phong) or `specular_tint`/`fresnel_color` (Cook-Torrance), times
  `specular_coefficient`, at a brightness of `analytical_specular_contribution`
  + `area_specular_contribution` (at most 1; 0.55 at the defaults most
  shaders keep). The bump and primary detail then go in at alpha 1 (CE
  multiplies their alpha into the mask). The mask test is the Halo 2
  staging's: some alpha below 0.97. CE's lobe is Phong power 8, or 32 with
  its extra-shiny flag (2), which is set when the shader's head-on lobe is
  16 or more: two-lobe Phong's `normal_specular_power`, or a Cook-Torrance
  `roughness` r as the power 2 / r^2 - 2. Guardian's walls are power 30.
  Under the broad lobe their glyph panels lit up whole (the glyphs are in
  the base map's specular mask), where MCC shows them only inside a small
  highlight; 64 of its 68 specular materials now take the tight lobe.
- **Two-lobe Phong** (`h3_lighting`): on the BSP, a `two_lobe_phong`
  material that masks by the diffuse's alpha or not at all, with a positive
  `specular_coefficient`, on an opaque surface, is drawn by the masters'
  Halo 3 branch (H3Lighting) in place of CE's specular and reflection, as
  MCC's static per-pixel shader computes it. The page's light splits into
  the dominant light and the ambient left once it is taken out. The
  lightmap stores the dominant light's colour per texel beside the probe
  (`h3_intensity_0.png` beside the atlas page: the colour on the page's
  scale over `INTENSITY_HEADROOM`, gamma 2.2; in alpha the share of the
  probe's green power left without that light). The ambient is the page's
  light less what that light gives the face through the probe (1/4, c/2
  and the rebuilt quadratic 5/32 (3c^2 - 1) of its colour, c its angle to
  the face), and the light itself shines 0.281 pi of its colour along the
  bumped normal. The bumped normal also turns the probe's linear term, as
  Halo 3's does: its size along the dominant light, recovered from the
  page's share w as w (E - Q) / (1 - w + w c) (Q the rebuilt quadratic),
  less the light's own half, times the change in n . d. On Guardian, where
  the dominant light carries most of the probe, this adds about a tenth
  to the walls' relief. Both pages, and the per-vertex pages, carry
  `lit_scale`'s shoulder, E (1 - e^(-0.6 m)) / m with m the brightest
  channel, which this branch undoes from the page's own brightest channel
  (1 - e^(-0.6 m)); left on, Guardian's sunlit pillars drew at under half
  of MCC's while the shade matched. The shoulder was once on luminance,
  and saturated light clipped: the cyan Guardian's lift emblems throw on
  the metal next to them reached two to three times the page's white in
  green and blue. (The flat page, drawn as it stands, keeps
  `page_value`'s luminance shoulder.)
  The pages also sit under white by `PAGE_HEADROOM` (cos 30 degrees, gamma
  encoded), the least the flat bump term they are divided by can be; at
  white, that division clipped a fifth of Sandbox's sunlit atlas. The diffuse part of this
  (and the undone shoulder) applies to every BSP surface with both pages,
  not only two-lobe Phong ones. Where a level has no such page, the split is guessed from
  the share: with the irradiance a + b (n . d), the dominant light is 1.5 b
  at normal incidence and the ambient a - 0.5 b. The bump turns against
  the dominant light alone. Its direction and share come from the
  lightmap texel by texel (`h3_dominant_0.png` beside the atlas page: the
  direction in Halo axes in rgb, the share in alpha; the masters take it
  into tangent space as they do the eye vector). Taken from the vertices,
  a wall's few corners give one direction across it, and its highlight
  drew as one narrow band where MCC's spreads over the face. Surfaces lit
  per vertex take theirs, and the colour, from the vertex page's cells, so
  they split the light the same way. Without them the masters drew the
  vertex page as it stood, the shoulder left on: the metal round
  Guardian's man cannon, all lit per vertex, kept its cyan's hue but lost
  its strength. The specular is the analytic lobe (power and tint blended from
  head-on to glancing by `fresnel_curve_steepness`, the tint blended
  towards the albedo by `albedo_specular_tint_blend`, normalised by
  (P + 1) / 2 pi and dimmed by `analytical_anti_shadow_control` where the
  light is mostly ambient: by (1 - share left)^(100 x control), the share
  left being what remains once the dominant light, its own constant term
  included, is taken out of the probe; with
  that term counted as ambient, Guardian's walls dimmed their lobe to a
  twentieth and showed no highlight) at `analytical_specular_contribution`, plus
  the whole probe's light along the reflection (the dominant light's share
  included) at `area_specular_contribution`,
  times `specular_coefficient`; the cube is weighted by the tint times
  that reflected light. All of it adds to the diffuse in linear light. The
  mask is the albedo's alpha, the base's times the detail's, so the detail
  keeps its alpha (CE's path forces it opaque). Guardian's wall glyphs sit
  where the detail alpha is low: with it forced opaque, and the reflection
  four times MCC's, they shone as brightly as the bare metal around them.
  Placed objects keep CE's path.
- **Environment map**: `per_pixel` with a real `environment_map` cube → CE's
  reflection, the cube's faces tinted by `env_tint_color`'s hue, its
  luminance the brightness (at most 1). The cube is looked up along the
  eye reflected about the bump normal. `dynamic` (1,806 tags) has no cube
  in the tag: the engine hands it the level's baked cubemaps nearest the
  surface (a BSP's `<scenario>_<bsp>_cubemaps` bitmap, one cube per image;
  Guardian has one at 128 texels and 25 at 32). CE gives a material one
  cube, so the level's cubes are averaged texel by texel into one
  (`h3_level_cube__c<tint>__face<k>.png`, 32 texels): indoors it reflects
  grey walls, as MCC does, where the sky cube it replaced lit indoor trim
  bright blue. A map without level cubemaps gets a 64-texel cube baked from
  the sky's own light samples (`h3_sky_cube__c<tint>__face<k>.png`, on the
  page scale). A sky cube is tinted by the hue of `env_tint_color`, its
  brightness that tint's luminance times
  `environment_map_specular_contribution` (Sandbox's copper trim: orange,
  5). A level cube texel's radiance is its colour times its alpha times
  256, as the engine decodes both cubes it blends (Guardian's alpha sits
  near 0.06). The colour is linear only once decoded: Guardian's cubes
  are BC3 sRGB, which the sampler takes through the curve. Read as
  stored, they reflected three to seven times too brightly: Guardian's
  metal walls shone about four times MCC's, and the safe room's
  dark-tinted metal ceiling stood at two and a half times MCC's, half of
  it reflection. The faces carry that radiance times the tint, the
  contribution and `specular_coefficient`, and the masters weight the
  reflection by the page under it (the engine weights it by the baked
  light along it, 0.4231 times the probe's constant term).
- **Alpha-blended surfaces the light falls on** (a lit material model, no
  self-illumination: chain-link fences, palm fronds, signs) → `shad` cut at
  half the base's alpha. CE's chicago is unlit and would draw them at full
  brightness. Not when a map other than the base scrolls (Chill's
  waterfall, its colour running down a mask): that stays a chicago, since
  CE's environment shader scrolls only its base.
- **Every other transparent `rmsh`, all transparent `rmhg`** → `schi`
  (chicago), two-sided, on CE's framebuffer blend: additive → 3, alpha
  blend → 0, multiply → 1, double multiply → 2, premultiplied → 7. Halo 3
  draws transparents with a depth bias; on a render model a chicago is
  lifted 0.002 wu (about 6 mm) along its normals instead, so an overlay
  modelled flush with its face, or a millimetre behind it at one edge
  (Sandbox's block glyph strips), covers it whole. A multiply draws
  through the masters' scene-colour multiply (ce_map_conversion.md,
  "Materials (step 3)"), which is in the CE runtime pack, not the
  map's: those glyphs need a runtime built after 2026-12-03. The maps,
  each with its own transform and scroll, chain left to right (CE's map i
  function combines the result so far with map i + 1):
  - base (tinted by `albedo_color`) doubled by `detail_map` and
    `detail_map2`, plus the glow map in its colour;
  - `illum_detail`: glow x `self_illum_detail_map` + base;
  - `plasma`: noise A (in `color_medium` x intensity) x noise B x the alpha
    mask, kept for a runtime pack without `M_CE_H3Plasma`. With it, a
    plasma draws on that master as MCC's compiled pixel shader does: d = 1
    - |noise A - noise B| (red), three bands d^`thinness_sharp`,
    d^`thinness_medium` and d^`thinness_wide`, the colour `color_sharp` x
    sharp + `color_medium` x (medium - sharp) + `color_wide` x (wide -
    medium) (each colour times its alpha), times the mask's alpha and
    `self_illum_intensity`. Each map keeps its transform and scroll.
    Guardian's lift rings leave the medium colour black and glow only in
    the wide and sharp bands, which the medium-only chain cannot draw. A
    halogram's plasma (Sandbox's grid and light cones) is the same, plus
    `overlay_map` x `overlay_tint` x `overlay_intensity` when its overlay
    is additive, and, with `edge_fade` simple, the whole tinted from
    `edge_fade_edge_tint` to `edge_fade_center_tint` by |N.V|^
    `edge_fade_power`; the albedo is not drawn.

  A halogram draws its glow alone: MCC's compiled pixel shader for one
  samples only the self-illumination map (times its colour, intensity
  and edge fade) and never the albedo, unless the glow is itself made
  from the albedo (`from_diffuse`, `self_illum_times_diffuse`). With the
  albedo added on top, Guardian's light cones (albedo 0.51, 0.83, 1.0
  over a glow of 0.3) hung under every door lamp as pale blocks, where
  MCC shows only the lamp's strips.
  A halogram's `edge_fade` fades it edge-on (fade mode 2). A
  `multilayer_additive` glow (Guardian's weapon-holder holograms)
  averages `4 x layers_of_4` samples of its map stepped along the view
  (weighted `depth_darken^k`), raises the average to `layer_contrast` and
  adds it in the glow's colour and intensity. It draws on its own
  master, `M_CE_H3Holo`, as MCC's compiled pixel shader does: the
  coordinate is the mesh's plus the warp map's red and green times
  `warp_amount_x` and `_y`, through the glow map's transform; each sample
  is one step further along the eye, the step being the eye's direction
  along the surface's u and v (from the screen derivatives, so no mesh
  tangents are needed) times the map's scale and `layer_depth`, u also
  times `texcoord_aspect_ratio`, over the sample count. The colour is
  not bounded to 8 bits (Guardian's is 20). A line a texel or two wide
  is spread thin by the steps wherever the surface is not seen square
  on, and the contrast leaves little of it, so the holders' outlines draw
  faint and doubled and only their solid bars bright. For a runtime pack
  without the master the head-on case stays baked beside it (each texel
  `(k x map)^contrast x colour x intensity`, `k` the weights' sum over
  the sample count), which the loader draws on the additive master.
- **Glass** (`material_model` glass, any blend but opaque) → `sgla`: the base
  tinted by `albedo_color` as the diffuse, the bump map, and the per-pixel
  environment map as the reflection. The reflection carries `env_tint_color`
  once (in the cube or its brightness), so the CE tints stay white. A
  `dynamic` one takes the level cube, which is radiance Halo 3 weights by
  the baked light along it. The glass reflection master multiplies it by the
  surface's light page, as the opaque masters weight theirs: Guardian's
  platform glass then shows the inlays under it as MCC does (72-79 against
  70-72 red, about 100 green). No CE flags: bit 3 takes the bump map as a
  specular mask, and the reflection drew times a normal map's colour (the
  flat default is 128, 128, 255), a lavender film over the lift room glass
  and violet over the platform's. The reflection is bumped where there is
  a bump map.
- **Decals** (`rmd`) → `schi` with the decal and two-sided flags, the base
  tinted by `tint_color` x `intensity` where `tinting` is set, tiled by
  `u_tiles`/`v_tiles`.
- **Waterfalls** (`rmcs`, `waterfall` albedo) → `schi`: the three layers
  added, times the base mask, each scrolling.
- **Water** (`rmw`) → `swat`: the static reflection (its `environment_map`)
  added into the frame by a fresnel, `reflection_coefficient` scaling the
  grazing brightness; the ripple map is the first layer of
  `wave_slope_array` (r8g8 signed) made a normal map (`n = normalize(-sx,
  -sy, 1)`, the slopes taken about their mean: as decoded they average about
  +0.5 on both axes), under the Halo 2 water's two ripple layers.
- **A sea** (`build_terrain_meshes.py --sea`, which `convert_ce_map.sh`
  passes for a Halo 3 map): the water's triangles lying flat at its lowest
  level (within 5 cm; riverworld's sea is authored 2 cm uneven) become a
  mesh of their own, `SM_<map>_Sea`, and the rest (riverworld's stream and
  the ramp it runs down) stay `SM_<map>_Water`. The sea's decor entry
  carries its level and rectangle, and `gen_ce_level.py` writes the level's
  `flux` from them: a Fluid Flux coast over the rectangle in 100 cm cells
  (the size rounded up to 32 cells), the terrain mesh as the ground its
  shore is found on, and the sea's own mesh hidden once the coast is up
  (it draws if Flux does not load). The swell's height is the tag's:
  MCC's water vertex shader moves a vertex by each of the displacement
  array's two layers, a sample about its middle times the displacement
  range, one layer times `wave_height` and the other `wave_height_aux`,
  over the root of the array's two tilings, so the surface rises at most
  `displacement_range_z (wave_height + wave_height_aux) /
  sqrt(tiling_x tiling_y)` world units (riverworld: 0.3 x 1.1 / sqrt(3)
  = 0.19 wu, 58 cm; Flux's own default is an open ocean's 140 cm). The
  shader scales that down again by a factor per vertex (the global shape
  paint and the damping with distance), which is not applied: the swell
  is the tag's most, and still rougher than MCC's bay. A map whose water
  has no flat lowest part gets no `flux`.
  Still open: which part is the sea is found from the geometry (the tags
  have no field for it), so a map whose only water is one flat pond would
  get a coast, and no second map with a sea has been built; Flux's water
  colour is its own, not the tag's `water_diffuse` and
  `watercolor_texture`; and the water left as a mesh (riverworld's stream)
  is the reflection alone, added to the frame, which over a dark
  environment map is next to nothing: MCC's has the water's own colour by
  its depth, which is not drawn.
- **Linear colour textures.** A bitmap whose curve (image byte 0x15) is 3,
  linear, and whose texture is not sRGB holds linear light. Halo 3 samples
  it with no gamma decode, and multiplies a detail map by 2^2.2, so such a
  detail's "no change" is 0.218 as stored. On Sandbox and Guardian, 39 of 79
  detail maps and 129 of 627 base maps are linear (stored means about 0.3,
  against about 0.45 for the sRGB ones). Where a shader uses one as colour
  (`base_map*`, `detail_map*` but not a detail bump), the stager writes it
  with the sRGB curve (`<name>__srgb...png`), so CE's 2x detail and an sRGB
  base read it as Halo 3 does. Bump, mask, blend and alpha maps stay as
  stored. Before this, Sandbox's stone blocks (`stone_laminate_dif` 0.17 and
  `stone_laminate_detail` 0.22 stored) drew near black where MCC draws tan
  sandstone; found with `match_view` (see `docs/game_automation.md`) and
  `examples/h3_detail_census.rs`.
- **Faded detail levels.** A bitmap's usage (the tag's first word) of 4,
  detail map, or 3, detail bump, has its smaller stored levels faded to the
  bitmap's average: Sandbox's `stone_laminate_detail` keeps three quarters
  of its variation at 512, a third at 128 and none from 16 down, where a
  box filter keeps about half at 16. Diffuse bitmaps (usage 0) keep a box
  filter's spread; bump bitmaps (usage 2) keep about two thirds of it at
  levels 1-3 and do not fade out. Every bitmap measured has a fade factor of 0.5
  at +0x0C; the usage decides whether the fade happens. For a faded bitmap the stager writes
  the stored levels as a DDS beside the PNG (the CE import takes it,
  levels and all, see `docs/ce_map_conversion.md`), with the same sRGB
  curve, tint or solid alpha as the PNG. A copy whose edit reads other
  texels (a baked alpha, a terrain blend) keeps Unreal's levels. With
  Unreal's own levels Sandbox's wall micro detail, a 22 cm repeat, kept its
  variation at a distance and drew as a grid of dots. Measure a map's
  bitmaps with `examples/h3_mip_fade.rs`.
- **Terrain** (`rmtr`) → `shad` on its own master,
  `M_CE_EnvironmentTerrain`, which draws all four materials. The blend
  map's red, green, blue and alpha weigh materials 0-3 (checked: a material
  that is off has its channel at 0 over the whole map; alpha reads 1 when
  material 3 is off). MCC's compiled terrain shader divides the weights of
  the materials that are on by their sum, multiplies each material's base
  map by its detail map (times 4.59479, the detail's neutral grey brought
  to 1), each at its own scale, and adds them up; the master does the same
  in linear light, times `global_albedo_tint`, and hands the result to the
  environment's lighting as its base. The stager lists the materials in
  the summary's `h3_terrain` (`layers`: `on`, `base`, `detail`, their
  scales against the blend map's, `specular`), and
  `tools/level/ce_material_spec.py` turns them into the master's `Layer0-3`
  and `Detail0-3` textures and `TerrainOn`, `TerrainHasBase`,
  `TerrainHasDetail`, `TerrainSpec` and `TerrainTint` vectors. The bump is
  the weightiest material's. Before this only the two weightiest materials
  were drawn, as CE's two details: Valhalla's ground, whose four are grass
  over dirt, grass, snow over rock and cliff rock, came out as bare dirt
  (2026-12-05; with all four the grass, dirt and rock lie where MCC's do).
  A terrain reflects only through its `diffuse_plus_specular` materials: the
  per-pixel reflection is scaled by the largest of their
  `environment_specular_contribution_m_<i>`, and there is none when that is
  0 (Sandbox's Forge blocks, whose env tint is white).
- **Uneven tiling.** A map's transform scales u and v apart. The geometry's
  UVs carry the base map's own two scales; every other map's scale is its
  u repeats over the base's, and its v repeats over u (relative to the
  base's) go to the master's `PrimaryAspect`, `SecondaryAspect` and
  `MicroAspect`. Guardian's tree trunks tile bark at [8, 16] and ivy at
  [12, 24]; at u alone both drew twice as tall as Halo 3 draws them. The
  bump map has no aspect parameter yet and still tiles at u.

### Animated textures

An animated parameter routed to a texture's transform constant (the
constant shares the texture's name) moves that texture: kind 5 is the u
translation, 6 the v (3 and 4 scale, 1 colour, 8 alpha). The compiled
shader's passes name the routes (+0x44, three packed ranges each: textures,
vertex constants, pixel constants, `count << 10 | first`; +0x50 routes: u16
register, u8 animation, u8 target constant), and the animations (+0x5C,
0x24 each: type, input and range string ids, period, function data).

A function that slides becomes CE's slide (function 6) of `repeats` per
period: on an opaque shader the summary's `base_scroll` (`[period,
repeats, phase]` per axis), on a chicago each map's `u/v_animation_*`, the
offset giving back what a phased slide adds at t = 0. Function data: byte 0
the type, byte 1 flags, the output's lower and upper at +4 and +8, compact
data from +0x1C. Identity (0) slides `upper - lower` times a period. Periodic
(3) with wave 6 or 7 (slide) slides at `period / frequency` (frequency at
+0x24, phase +0x28, the wave's lower and upper at +0x2C and +0x30); a ranged
function's second wave block only matters with a range input. Measured:
Guardian's fog plane (identity, 0 to 1 over 20 s), Chill's plasma wall
(slide over 5 s), Construct's holo panel (300 s). An animation with an
object or scenario input or range is not driven by time and stays still.

### Open

- Checked in game on Guardian and bunkerworld for the overall look (the
  detail gain, the holograms, the fogged sky). The specular strength, the
  reflection brightness and the glass diffuse's darkness most need a closer
  look. Sky cards that are lit and alpha blended (bunkerworld's clouds,
  trees and river) are cut at half alpha like other lit blends, losing
  their soft edges.
- The cube face order is assumed to be MCC Halo 2's (+X, +Y, -X, -Y, +Z,
  -Z stored); no Halo 3 cube's seams have been matched.
- Of 1,232 time-driven texture translations, 87 use transition,
  multi-part or exponent functions and 89 non-slide waves (cosine, noise,
  spark); those, scale animations and animated colours (`self_illum_color`
  pulsing periodically on about 100 shaders) stay still.
- `dynamic` environment mapping reflects one average of the level's
  cubemaps, not the one the engine would pick. On MCC's maps each
  cluster lists its cubemaps (cluster +0x10C, 0x10 each: a position,
  then the image's index at 0x0E; Guardian's open cluster lists 12 and
  the rest one or two), the scenario lists them all (+0x744), and an
  instance has what looks like an index of its own, which is 0 on every
  instance of six maps and so unconfirmed. Which of them static geometry
  takes is not verified against the game. Guardian's image 0 alone at
  its full 128 texels, in place of the average, drew the walls beside
  the lift the same, so the average is not what they lack.
- Terrain: each material's own bump and detail bump (the weightiest
  material's bump is used for all four).
- **Placed objects draw without their bump.** An object lit from the
  object page (`merge_ce_scene.py`) carries each vertex's share of the
  light in its incident direction, tilted off the normal, so a bump turns
  against nothing real: where the share is low, N·L sits near 0 and the
  bump flips texels between lit and dark. Sandbox's blocks drew their sides
  as black streaks. `merge_ce_scene.py` marks such materials
  `incident_share` and `ce_material_spec.py` turns their bump off (on CE
  maps too). Objects keep their bump only once they are lit from a real
  direction.
- **A glow's exposure.** Halo 3 does not expose self-illumination as it
  does lit surfaces. Every compiled pixel shader read (shader, halogram,
  plasma, the layered hologram) multiplies its glow by a second exposure
  constant before the exposure itself: the glow is exposed by
  `(stops - offset) x scale + offset` stops in place of `stops`, the
  offset and scale being the camera FX tag's last two parameters (0xC4
  and 0xD4, each a u16 of flags then the value). Flag bit 0 leaves a
  parameter to the game's own camera FX (globals +0x4CC), which every
  map read does, and that tag holds 0 and 0.3: a glow takes 0.3 of the
  stops. On Guardian (1.25 to 2.5 stops) a glow draws at 0.55 to 0.30 of
  what the full exposure would make it. `scenario.rs` stages the two as
  `h3_camera.illum_offset` and `illum_scale`; `gen_ce_level.py
  h3_illum_exposure` gives every master `IllumExposureScale` and
  `IllumExposureRef`, and a master reads the stops off Unreal's camera
  (the reference times the inverse of its multiplier is 2^(offset -
  stops)) and multiplies its glow by 2^((scale - 1) x (stops - offset)).
  It is applied where the whole colour is a glow: `M_CE_H3Holo`,
  `M_CE_H3Plasma`, and a chicago that draws its glow alone (`h3_glow`,
  the masters' `H3Glow`). Without it Guardian's weapon-holder holograms
  drew three times MCC's brightness (an outline added 0.86 of the
  screen's range against MCC's 0.29); with it and the layers, 0.17
  against 0.29, the solid bars 0.79 against 0.72. The environment
  masters give the glow an opaque surface adds the same factor, and
  light volumes and particles take it by their blend mode (their vertex
  shaders multiply the colour by the exposure times this factor). The
  parameter's source is the first of the cluster's camera FX (the
  scenario's camera FX palette, not read yet), the scenario's and the
  globals' whose flag bit 0 is clear, else the last of them there is.
  A glow is also in Halo 3's own light units, where a lit surface's
  light reaches the frame in the lightmap page's: Halo 3's lit pixel
  shader takes the irradiance over pi and our pages hold 0.6 of it
  (`lighting.rs EXPOSURE`), so one unit of Halo 3's light is 0.6 pi
  (1.885) of ours. The masters multiply every glow by that
  (`IllumUnit`, with the factor above). On Guardian against MCC: the
  lift's beam (cards and particles together) drew 1.9 times MCC's mean
  brightness with the fitted gain, 0.7 with the exposure alone and 1.3
  with the unit; its ring 1.4, 0.9 and 1.1; the hologram's brightest
  code 244 against MCC's 237. Door lamps and light panels still read
  below MCC's, which clip to white with a bloom around them that ours
  lack. Still open: a `3_channel_self_illum` glow takes neither factor
  yet; plain `additive` particles are weighted by their alpha though
  that blend ignores it; and a light volume's profile intensity may
  count twice in Halo 3 (the vertex shader scales colour and alpha
  alike by one stored value, not yet traced to its source), which
  Guardian's volumes, all at intensity 1, cannot show. Sandbox's
  searchlights can.
- **Exposure.** A lightmap page cannot pass 1, so no surface draws
  brighter than its albedo, while Halo 3 adapts its exposure towards a
  screen brightness the map's camera FX tag names. `scenario.rs` stages
  that tag (`cfxs`, scenario +0x660) as the sky entry's `h3_camera`:
  exposure bounds in stops (0x10, 0x14) and the target as log2 (0x18;
  Sandbox -3.32, i.e. 0.1; Guardian and Zanzibar -4.47, 0.045). Those
  meanings are read from the values across the 27 maps, not a definition.
  Both are used: the bounds are the range Unreal's own auto exposure
  moves in and the target is the mean it aims for (`gen_ce_level.py
  h3_exposure`, `environment.post.auto_exposure`, set once by the
  loader). MCC's exposure was seen to move over a factor of 2.4 on
  Guardian, whose tag gives 1.25 to 2.5 stops: low under open sky, high
  in the dark rooms. Three Guardian frames whose exposure sat between the
  bounds held a mean L (see Display curve) of 0.051 to 0.059, 1.22 times
  the tag's target of 0.045, and that ratio is applied to every map's
  target; a target outside -6 to -2 (Chill Out's -16.6) holds the map at
  the middle of its bounds. A Halo 3 map's masters therefore do not
  cancel the camera (`ExposureCancel` 0, light volumes and particles
  included), and players, weapons and fog are exposed as the level is.
  In this game the camera's multiplier is 2^(bias - EV), EV the metered
  brightness held inside the bounds, so the bounds are the tag's stops
  under the bias. The loader's light scale (256, docs/level_format.md)
  stays on, so the game's own lights keep their strength: the masters'
  `DisplayGain` carries it and the bounds go up by it. On Guardian nine
  of ten judge views drew within 0.84 to 1.38 of MCC's brightness,
  against 0.9 to 3.7 at one exposure; the tree roots, held at the upper
  bound, are still half MCC's. Sandbox (0 to 0.75 stops, target 0.1) and
  the other maps are converted with the same rule but not compared with
  MCC since the change. Not staged: the tag's two adaptation rates.
  Unreal's own sun, which with the sky light (see Weapons, players and
  vehicles) lights a weapon in hand, players and vehicles, takes a
  smaller scale (`environment.light_scale` 16), set by eye and not
  measured against MCC.
- **Weapons, players and vehicles.** The game's own models are Unreal's
  to light, and Halo 3 lights them by the lightmap's probe under them.
  The sky light is that light for the whole level
  (`gen_ce_level.py h3_skylight`): each atlas probe's irradiance on a
  face looking up and on one looking down, averaged over the atlas. A
  surface the masters draw shows 0.6 of its irradiance times its colour
  in the light scale's frame (256), so a sky of one radiance over the
  upper half, 0.6 x the upward mean x 256, lights an Unreal surface
  facing up as the masters light theirs, and the lower half likewise
  from the downward mean. Guardian's upward mean is (0.99, 1.00, 0.71)
  and Valhalla's (1.30, 1.22, 1.24), their downward a sixth of that. The
  level file names the masters' white cube with that colour and strength
  (`environment.skylight.cubemap`: `texture`, `intensity`, `color`,
  `below`; docs/level_format.md). The level's own surfaces take none
  of it: their materials' ambient occlusion is 0.
  Lumen traces the sky light and finds none of it under a roof: traced
  alone, a rifle drew black in Guardian's lower rooms beside lit walls,
  at any strength. So half of the light is traced and half is let
  through whatever stands in the way (`post.sky_leak` 1, the cube at
  half the probes' strength, since Unreal adds the two): open ground
  takes the probes' mean and a closed room half of it. The half is
  ours, not the tags'; a room's own probes would say more.
  Before, the sky light was the loader's default, a capture of the
  scene scaled 48 times: real-time where the machine runs that capture
  (it holds only Unreal's height fog, the map's haze), else one taken
  after the level loads. A rifle in hand drew mint green on Guardian
  and white on Valhalla, and a Banshee glowed. One capture of the sky's own mesh at
  its drawn strength was tried first: right in Valhalla's open, next to
  black under Guardian's canopy, because what lights a weapon there is
  the light the surfaces were baked under, not the surfaces.
  Still open: it is one light for the whole level, so every closed room
  takes the same whatever its probes hold, and the sun's share is in it
  everywhere (a rifle goes white in Guardian's sunlit gold room);
  Guardian's mean is five times its median (bright patches pull it up),
  so its open ground may be overlit;
  the Unreal sun (8 x 16 lux, masked by the lightmap's shade) is added
  on top, by eye; faces looking sideways take the mean of up and down,
  not their own probe mean; and it is not measured against MCC's
  first-person view. A map with no atlas probes takes one capture of
  its sky at its drawn strength.
- **Starting equipment.** Halo 3 hands a player the first starting
  profile's two weapons and its four grenade counts when the game
  variant says "map default" (the scenario's starting profiles, 0x58
  each in MCC: primary weapon at 0x28, secondary at 0x3C, grenade counts
  as bytes at 0x50). The stager writes that profile as the level's
  `starting_equipment` (docs/ce_map_conversion.md, "Starting equipment")
  with the profile's own grenade counts. All 27 multiplayer maps MCC
  ships carry one profile: an assault rifle, no secondary and two
  fragmentation grenades, except midship's two plasma grenades. A
  profile weapon the tag map has no equivalent for is said aloud in the
  conversion's log.
- **Display curve.** MCC's response from light to screen, per channel,
  with x the exposed light (1 at the screen's white):
  1. The engine's tone curve, `1.5 x - 0.5 x^3` with x held at 1. Read
     from the running game's composite constants on Guardian
     (2026-12-05): they are the engine's cubic `1.0041494 t - 0.15 t^3`
     in units of its knee, t = 1.4938016 (MCC's library holds the same
     three numbers). The engine exposes by 2^stops over that knee, so
     x is the light times 2^stops / 1.4938016. The hue, saturation and
     contrast steps the composite runs first were all at identity.
  2. The colour grading table. MCC builds a 16-cubed table from the
     camera FX tag (`cfxs` 0xF4: flags, then blocks for curves,
     brightness and contrast, hue and saturation, a tint, levels) when
     flag bit 1 is set, and a plain ramp otherwise, whose texels hold
     0 to 15/16: the curve leaves at 15/16 of itself. Both tables the
     running game held on Guardian were read and are that ramp (bytes
     0 to 239). Flag bit 0 defers to the globals' camera FX, as the
     tag's other fields do, and that tag does not grade. Of the 27 maps
     only Waterfall sets bit 1 (with no block, so still the ramp) and
     only Edge fills a block (bit 1 clear). The converter reads the
     flag (`h3_camera.grading`) and names a map that grades; its grade
     is not drawn.
  3. An sRGB encode, less 1/16. These two are measured, not read
     (2026-12-04): a material's diffuse coefficient was stepped in the
     running game over a held view and three surfaces whose light keeps
     fixed ratios were read off the screen at each step, which cancels
     the auto exposure. With the ramp before it and no gain of its own,
     an sRGB encode with about 1/16 taken off keeps the ratios to 2%
     over a 250 times range of light (best fit 0.055 to 0.0625), and it
     puts white at code 232, where the lit world piles up in MCC's
     frames (the few hundred pixels above it, to about 242, are not
     explained). A plain encode, an offset taken before the encode, the
     console's piecewise encode and a 1.95 or 2.2 power all miss the
     ratios by 3% to 13% or the pile by 7 codes and more, unless given
     a free gain. Where MCC takes the offset off is not found: its
     colour matrix pass was looked for in memory with an offset and not
     seen, and its gamma pass's power was not located. The offset
     is the look: shade below 0.4% of white is black where a plain
     encode still shows it, and every channel loses the same code, so
     Guardian's cyan shade leaves more saturated than its light.

  The earlier table was one fitted curve (`L^0.391 - 0.131`, bending to
  0.91); it kept the same ratios to 6%. Every Halo 3 level's
  post-process takes the response as a colour grading LUT
  (`T_H3_DisplayLUT`, built in `build_ce_materials.py`, set by the
  loader from `environment.post.color_grading_lut`), addressed by x.
  One unit of Halo 3's light is 0.6 pi of ours (see A glow's exposure),
  so x is 1 / (0.6 pi) / 1.4938016 times our light times 2^stops. The
  camera supplies all of it (see Exposure). Still measured: the encode
  and its offset, the meter's ratio of 1.22, and the haze's gain. The
  table has 16 entries a side, so the step into black falls inside its
  first cell (an error of about 0.01 of the screen's range). Halo 3's bloom keeps the light
  past a knee and a small share of all light, and adds the blurred result
  at a gain: the camera FX's `bloom_knee`, `bloom_share` and `bloom_gain`
  (`h3_camera`; Guardian 1.5, 0.1, 0.1; Sandbox 1.5, 0.06, 1.0). The
  bright pass works on the exposed frame: read live on Guardian it held
  1.00415 and 0.1, the knee over 1.4938016 and the share (one map, and
  1.00415 is also the tone curve's own first coefficient, so the read
  confirms the share and not yet that the first number follows the
  tag; Guardian's gain of 0.1 barely shows the knee either, Sandbox's
  1.0 will). So the knee
  sits just past the screen's white, times `max(2^(stops x scale), 1)`
  with the scale at `cfxs` 0x2C (`bloom_stops_scale`, 0 on Guardian and
  Sandbox: the knee does not move with the exposure). Unreal's bloom
  takes the gain as its intensity and that knee as its threshold
  (`gen_ce_level.py h3_bloom`; it had been placed at 1.95, by the old
  fitted scale); the share is not modelled. Left at Unreal's default (no threshold), the
  bloom hazed every view, about a tenth of the light in Guardian's shaded
  corridors. Halo 3 surfaces draw past white (`H3Hdr` on every
  Halo 3 environment material: the masters skip CE's clamps and add the
  glow in linear light, at the tag's own intensity up to `MAX_GLOW`), so
  lights reach the knee: capped at 1 and at a gain of 4, Guardian's ceiling
  lights topped out at 0.7 of white and drew grey. Their halo is still
  smaller than MCC's. The
  composite makes colours slightly less saturated, so MCC's more saturated
  teal comes from the lightmaps or materials.
- **Per-face light on instances.** A Guardian pillar (eye -3.6, -19.5,
  17.44, facing -y) draws its angled face bluish and its side face dark,
  where MCC lights both alike. The per-vertex light is in world space (the
  dominant direction faces the rotated normal at 96% of vertices on
  Guardian and 93% on Zanzibar, the mesh's own normal at 56% and 53%), so
  the frame is not the cause; the reflection and lightmap specular were
  switched off live without changing it.
- **Hue.** With views matched pixel for pixel (`mjolnir live mcc --goto
  --yaw`, horizontal FOV 83), MCC's Guardian corridors are more teal than
  ours: in linear terms MCC over ours is about 0.81 red, 1.18 green and
  1.24 blue. Not the cause: saturation, our height fog, the page's
  shoulder (on luminance at the time, which moved the page's green over red
  only from 1.10 to 1.11), the albedo colour or the reflection (about 8% of the
  frame).
- Halograms: overlay maps, soft fade, scope blur and the change colour.
- `two_detail`, `detail_blend`, `three_detail_blend` and the change-colour
  albedos are approximated (micro detail, or the base alone); parallax,
  chameleon and the rim fresnel are not drawn.
- Water: the refraction, foam, water colour and the wave displacement; the
  slope array's reading (its signed encoding, and the recentring) is
  assumed, not checked against the game.
- Lit alpha-blended surfaces lose their soft alpha (cut at one half), and
  an opaque surface's scrolling detail or bump stays still (CE scrolls the
  base only).

## Not yet done

- **Placed objects' light.** Scenery, crates and machines have no
  lightmap. Halo 3 lights one that has no baked probe of its own (every
  crate, so Sandbox's Forge blocks) by casting down from the top of its
  bounding sphere into the level and taking the whole probe of the surface
  it hits, which then lights each face of the object by that face's own
  normal; the floor throws some back, a light shining along the floor's
  normal of the floor's diffuse colour times the probe's light along that
  normal times 1.5. The stager writes the atlas's probes beside its page
  (`h3_lightmap_0.probes`) and `merge_ce_scene.py h3_object_lighting`
  does the same for every placed object: the probe's irradiance per
  vertex normal plus the bounce, the brightest in the object's texel of
  the object page under the BSP pages' shoulder (the masters take it back
  off, `H3ObjectLight`, and no longer stop at the page's white) and each
  vertex's share of it in its incident direction. An object over a surface
  lit per vertex takes that surface's own light on every face, and one
  with nothing below the atlas's mean. Before, Halo 3 objects took Halo
  1's rule (0.4 of the light as ambient and one light from the dominant
  direction) on the page's encoded values, under the page's shoulder and
  stopped at its white: on Sandbox, whose sun is on the horizon and four
  times the page's white, a close view of a Forge block's face drew at 0.4 of
  MCC's brightness and now draws at 1.1, and over the base the blocks
  read as MCC's pale stone where they were near black (our frames
  against MCC's from the round before, whose camera was clear of the
  player). A vertex's share is taken against the light the master brings
  back from the stored texel, which stops at the shoulder's ceiling
  (5.25 of the page's units): against the true peak, every face of an
  object in Sandbox's sun drew at about half. Guardian's five views did
  not move (its lift's pedestal draws as before); 16 of its 26 objects
  stand on surfaces lit per vertex and take the flat fallback, where
  the engine reads that surface's per-vertex probe. Not staged: baked scenery probes
  (`sLdT` +0x28, 0x50 each: the placement's object id, then a dominant
  direction, a dominant colour and 27 coefficients as half floats; on
  Sandbox one for each of its 115 scenery placements, its Forge blocks
  being crates and taking the cast; the engine prefers a baked probe to
  the cast),
  the engine's other ray patterns, its per-type minimum brightness, and
  the dominant light for an object's specular. The floor's diffuse colour
  is the mean of its base map, in linear light. Sandbox as a whole
  is still at 0.7 to 0.8 of MCC's brightness in wide views: MCC's ground
  is paler and hazed, and its sun's disc and flare are not drawn.
- **Lighting, still open.** The baked light is the irradiance for each
  surface's normal; bump maps see the directional term only through the
  leaned incident (see Lighting). The page encoding (`lighting::page_value`, exposure 0.6) is a choice, not
  the engine's tone curve. Players, weapons and vehicles take the
  level's mean probe as the sky light (see Weapons, players and
  vehicles) and the default Unreal sun (8) on
  every map, aimed by the atmosphere's sun, so Sandbox's sun 3° up lights
  a weapon side-on. `examples/h3_object_light.rs` prints how
  bright each map's lightmap is (texels facing the dominant light, top
  tenth: guardian 3.5, sandbox 10.8, zanzibar 4.0, bunkerworld 1.6), the
  start of a scale for them.
- **Items.** `defs/level/h3-tag-map.json` names the game type for every
  Halo 3 weapon, pickup and vehicle. What the game lacks takes the nearest
  role (the file's comment lists them); deployable equipment and the
  mongoose are dropped.
- **Models, still open.** Weapons, vehicles and equipment are not staged.
  Instanced meshes inside a model (placed by the model's instance block) are
  not drawn; no model on guardian, zanzibar or sandbox has any. Skinned meshes draw as stored, in the rest pose, and only the
  first permutation of each region is drawn.
- **Sun, still open.** Only the first atmosphere setting is read for the
  level's sun and haze (a sky shader's own setting is drawn, see A sky
  shader's own atmosphere; the setting a cluster names through the BSP's
  atmosphere palette, +0x94, and the cluster's byte +0x19, is not). Sandbox's
  sun is on the horizon (pitch 0), as its sky's disc is, and is raised for
  the shadows (see Sun). When the entry has
  a sun, it replaces the sun `gen_ce_level.py` would derive from the
  lightmap. No outdoor ambient is staged.
- **Sounds, still open.** Class gains are not converted: the MCC class
  tag reads -64 dB on the ambient classes, which cannot be the level they
  play at. Loops scaled by a function (`phantom_power`, `audio`) are skipped,
  as Halo 2's are. Sounds on effects and in device scripts are not staged.
  A one-shot can be staged with `Sounds::sound(tag, false)`.
- **Effects, still open.** Only light volumes are read (see Light
  volumes); particles, contrails, beams and lens flares are not.
- **Scripts** are not converted. `examples/h3_scripts.rs` lists a
  scenario's scripts and globals and prints one script as source
  (scenario: script strings +0x3D8, scripts +0x3EC at 0x34 each,
  globals +0x3F8, syntax nodes +0x49C at 0x18 each; a node's low 16 bits
  index the nodes, a call's value is its function-name node with the
  arguments along `next`, a constant's value is its own by value type,
  and a name's token sits at its source offset in the strings). Every
  multiplayer scenario carries the campaign's shared helpers (cinematics,
  chapter titles) unused; what is its own is small:
  - `add_recycling_volume` on a `garbage` volume (0, 5), each 300 ticks,
    on 15 maps: clears dropped objects;
  - `vehicle_auto_turret` (vehicle, trigger volume, two angles, a time)
    at start on Chillout, Cyberdyne, Docks, Sandbox, Shrine and
    Snowbound;
  - Turf's start wakes its train and Hornet scripts (`mp_wake_script`).

  Running them needs the scenario's trigger volumes and a `.hsc` through
  the level's script lane (`blam.script`).
- **Devices, still open.** A gear's sounds (`h2_motion.h3_sounds`) are not
  played; Halo 2's gears play none either. Isolation's flood door's node
  scaling is drawn unscaled. Machines with no `device:position` animation
  (bunkerworld's door signs) stay still props; their collision goes into
  the static BSP with the other props', while a moving device's (`h2_door`,
  `h2_motion`) stays on its machine.
- The steps built on Halo 2's tags (breakable props, planar fog) do not
  run for Halo 3. Turning machines and doors do (`convert_ce_map.sh`).
- The lobby's map picker and the hub know two games; a Halo 3 level's
  `game` is `halo3`.
