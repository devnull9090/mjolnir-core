# MJOLNIR working rules

These hold for every change in this repository.

## Let the engine do the work; Lua last

Choose the cheapest route that works, in this order:

1. **The Blam simulation.** It owns collision, networking and timing. Anything
   that moves with collision or must look the same for every player is a
   simulation object (device machines, controls, scenery), so it syncs and
   collides with no code of ours.
2. **Unreal natively.** Attach a mesh to the simulation actor's moving
   component instead of copying its pose. Use engine components and
   materials (rotating/movement components, material time and panner nodes,
   Niagara, audio attached to a component) instead of script.
3. **Cooked or baked data**: whatever can be decided at build time
   (tools/level, upgrade_ce_map.py) is decided there, not at load.
4. **Lua, for setup only**: find, bind, attach, hide, then stop. A Lua loop
   that polls or poses every frame is a last resort. Write down why 1-3
   cannot do it, pace it (a slow idle rate, fast only while something
   changes), cache bound UFunctions, and allocate nothing per run. Every
   loop's garbage comes back as 10-15 ms collector frames.

Measure the idle and busy cases when choosing between Lua and native code.
If repeated engine lookups dominate, batch them into a native call and
measure again. Compare game-thread time and rendering cost separately.

## Respect the tags; no one-map special cases

If something moves, glows, breaks, opens or plays a sound on one map, it is
because a tag says so: a machine type, a device group, an animation, a shader
flag. Read that field and handle it in the tool, so every map whose tags say
the same gets it with no further work. Map configs carry only what the tags
cannot say, such as which textures were hand-redrawn. A map's name may appear
in a comment as an example. It must never be a condition in code. Before
calling a feature done, check that a second map with the same tag data builds
it too.

## Local reference sources

`reference/` at the root of the main checkout (worktrees do not have it)
holds other projects, for reading only. Git ignores it; `reference/README.md`
lists each project and the commit it was taken at.

- **`reference/halo-3`** is a decompilation of retail Halo 3 for the Xbox 360,
  plus a PC port. Of these sources it is the closest relative of our engine.
  Look there when you need to know how something works, especially
  objects, crates, damage responses, Havok physics, devices, scripting (HS),
  the simulation, networking, and the cache and tag layout. `include/` has
  the types and `tu/` the code. Its `port/` loads retail Halo 3 maps, which
  is where to start when we convert Halo 3 maps.
- **`reference/halo-ce-decomp`** is a decompilation of Halo 1 for the Xbox.
  It is the reference for Halo 1 maps and their tags.
- **`reference/OpenH2`** is a complete decompilation of Halo 2 for the Xbox
  (without Havok). It is the reference for Halo 2 maps and their tags. MCC's
  scenario and structure BSP layouts are the same; its bitmaps, vertex
  formats, raw geometry, compiled shaders and sound storage are not. Check a
  struct's size against the element stride in an MCC map before using it.

Halo 3 is still not the Reach engine. Offsets, flag bits, struct layouts and
HS tables can differ in our build, so check against the game itself (Ghidra
or a live read) before code depends on them.

Use these sources to understand behaviour, then write our own code. Never
copy their code, names or comments into this repository, and never cite
files or line numbers inside them in docs, commits or changelogs. Never
build or run them on this machine.
