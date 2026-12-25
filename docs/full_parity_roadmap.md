# Full Multi-Game Parity Roadmap & Parallel Subagent Execution Plan

This document tracks every remaining engineering gap between original Halo engine assets (`Halo 1 MCC`, `Halo 2 MCC`, `Halo 3 MCC`, `Halo: Reach MCC`, `Halo 4 MCC`, and `Halo 2: Anniversary MP`) and full fidelity in Halo: Campaign Evolved (`blam-cache` -> `blam-cli` / `blam-sbsp` / `blam-jmad` / `blam-hsc` / `blam-sim` -> `tools/level/` -> UE 5.5 + `MJOLNIRLevelLoader`), together with a staged parallel subagent execution plan built on disjoint file ownership.

Companion references:

- [mcc_engine_deltas.md](mcc_engine_deltas.md) — Engine delta tables across all MCC titles and `stage_ir.json` architecture.
- [converter_proof_matrix.md](re/converter_proof_matrix.md) — Binary proof ledger, DXBC shader formulas, and per-batch census deltas.
- [build_lock.md](build_lock.md) — Unreal editor & cook lock rules for `unreal/MJOLNIRMaterials/`.
- [ce_map_conversion.md](ce_map_conversion.md) — End-to-end map conversion and lighting contract.
- [jmad_format.md](jmad_format.md) — Animation graph binary layout and rewrite/child tooling.

---

## 1. Verified Baseline (Shipped Today)

| Capability | Current Verified State |
| :--- | :--- |
| **Bitmap Decoding & Shader Census** | **100.00% of inspected headers** across all 6 MCC titles (`285,756 / 298,082` inspected bitmap submap descriptors with `12,326` uninspected external/resource submaps [H2A=`2,084`, H3=`500`, H4=`5,512`, Reach=`4,230`], `0` failed maps, `0` unsupported formats across `151` audited `.map` files / `163` files seen; `0` unhandled template/fallback shader keys — only `1` intentionally un-wired safety variant: `rmhg:soft_fade=on` (`19` instances in H3) guarded against `SceneDepth` crash). |
| **Native Staging (`blam-cache`)** | All 6 MCC engines (`h1`, `h2`, `h3`, `reach`, `h4` covering H4 + H2A MP) stage into unified `stage_ir.json`, `placement.json`, `.hsc`, AI squads, cinematics, and collision/render geometry. |
| **Single & Multi-BSP Baking (`blam-cli`, `blam-sbsp`)** | Automated `convert_ce_map.sh` builds 16-bit collision BSP + Havok MOPP (including oversized 32-bit Reach `cex_beaver_creek` `163,848`-node auto-split to `82,737,757`-byte `bvr.sbsp` across `53` instances), multi-BSP zone sets (`zonesets.lua`), pathfinding import, `RENDER_MODE=ue5` Lumen cells + shadow shells, `mjolnir level bake`, and registration containers. |
| **Stage 1 -> Stage 2 `--remaster` Bridge** | `tools/level/remaster_auto.py` + `upgrade_ce_map.py --auto` chain UE5 Landscape PBR, Nanite tessellated cliffs, cooked cladding, scenery swaps + rebuilt Havok collision, baked foliage/PCG, volumetric clouds, and haze in one command without breaking hub maps. |
| **Dynamic Content, Animations & Sim Sync** | `h2_machines.py` / `h2_door_machines.py`, `h2/h3/reach/h4` physics props, grav lifts, cluster reverb (`clusters.lua`), Niagara VFX (`niagara_fx.lua`), `SkeletalMesh`/`AnimSequence` (`anims.lua`), `blam-jmad` retargeting, cross-game `.hsc` translation, `mjolnir sim load-staging` 60 Hz determinism across all 6 MCC titles, and live `BP_MeteoritePawn_C` `sim-sync` / `sync-bridge`. |
| **Live Screen-2 Visual Matrix (`8/8`)** | Verified live on secondary display (`\\.\DISPLAY11`, `screen=secondary`, `1280x720`, `lua_errors=0`) for all 8 targets across every generation: `BGL` (H1 hub), `ZAN` (H2 hub), `BLG` (H1 MCC `--remaster`), `LCK` (H2 MCC), `RVW` (H3 MCC), `SWD` (Reach MCC), `V4H` (H4 MCC `z11_valhalla`), and `L2A` (H2A MP `ca_lockout`). |

---

## 2. Per-Game Parity Matrix

| Subsystem | H1 MCC | H2 MCC | H3 MCC | Reach MCC | H4 MCC | H2A MP |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Bitmaps (`bitm`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Render Geometry & Normals | Complete | Complete | Complete | Complete | Complete | Complete |
| Collision (`sbsp`) Single & 32-bit Split (`G1.1`) | Complete | Complete | Complete | Complete (`cex_beaver_creek` `82.7 MB`) | Complete (`V4H`) | Complete (`L2A`) |
| Multi-BSP & Zone Sets (`G1.2`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Surface Physics / Breakables (`G1.3`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Clusters / Portals / Weather (`G1.4`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Original Pathfinding Import (`G1.5`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Grav Lifts & Kill Volumes (`G2.1`) | N/A | Complete | Complete | Complete | Complete | Complete |
| MP Object Properties / Filters (`G2.2`) | Complete | Complete | Complete | Complete | Complete | Complete |
| `.hsc` Script Translation (`G2.3`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Campaign AI Squads & Zones (`G2.4`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Cutscenes & Cameras (`G2.5`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Physics Props / Breakables (`G3.1`) | N/A | Complete | Complete | Complete | Complete | Complete |
| Machines & Doors (`G3.2`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Decorators -> Foliage/PCG (`G3.3`) | N/A | Complete | Complete | Complete | Complete | Complete |
| Custom `vehi`/`weap`/`bipd` (`G3.4`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Scenery Variants & FX Markers (`G3.5`) | Complete | Complete | Complete | Complete | Complete | Complete |
| `jmad`/`antr` Tag Decode (`G4.1`) | Complete | Complete | Complete | Complete | Complete | Complete |
| UE5 `SkeletalMesh` & `AnimSequence` (`G4.2`) | Complete | Complete | Complete | Complete | Complete | Complete |
| `blam-jmad` Retarget Bridge (`G4.3`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Shaders & Lightmaps (`G5.1`–`G5.4`) | Complete (`0` fallback) | Complete (`0` unhandled) | Complete (`only rmhg:soft_fade guard`) | Complete (`rmgl`/`rmhg`/VMF) | Complete (`Dual-VMF + PBR`) | Complete (`Dual-VMF + PBR`) |
| UE5 `--remaster` Tuning (`G5.5`) | Verified (`BLG`) | Verified (`LCK`) | Verified (`RVW`) | Verified (`SWD`) | Verified (`V4H`) | Verified (`L2A`) |
| Audio (`snd!`/`lsnd`/`snde`) (`G6.1`) | Complete | Complete | Complete | Complete | Complete (`Wwise PCM/ADPCM/Vorbis`) | Complete (`Wwise PCM/ADPCM/Vorbis`) |
| Niagara Particle VFX (`G6.2`) | Complete | Partial (30 of 112 effects on objects) | Complete | Complete | Complete | Complete |
| `blam-sim` Coverage (`G7.1`–`G7.2`) | 60 Hz + Live `sim-sync` | 60 Hz | 60 Hz | 60 Hz | 60 Hz + Live `sync-bridge` | 60 Hz (`determinism_verified`) |

---

## 3. Complete Gap Inventory (`G1`–`G7`)

### G1 — Structure BSPs (`sbsp`) & Collision (`crates/blam-sbsp/`, `crates/blam-cli/src/level_collision.rs`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G1.1` | Auto-split oversized 32-bit `large_collision_bsp` (>65,535 nodes, e.g., Reach `cex_beaver_creek.map` at `163,848` `bsp3d_nodes`) across multiple instanced 16-bit collision shells | `crates/blam-sbsp/src/pack16.rs`, `crates/blam-sbsp/src/split.rs`, `crates/blam-cli/src/level_collision.rs` | `pack16` splits oversized world BSPs into multiple collision instances (`<= 65,535` nodes each) with zero dropped triangles; `mjolnir level collision` + `level bake` succeeds on `cex_beaver_creek.map` and unit tests prove full triangle coverage |
| `G1.2` | Multi-BSP & zone-set streaming (preserve multiple scenario BSPs and zone-set transitions for Campaign & BTB) | `crates/blam-sbsp/src/split.rs`, `crates/blam-cli/src/level.rs`, `mods/MJOLNIRLevelLoader/Scripts/zonesets.lua` (new) | Scenario bake retains all BSP slots and zone-set masks instead of trimming to single `--bsp 8=`; BSP-seam transition volumes toggle active collision/render sets cleanly in `blam-cli` tests and live load |
| `G1.3` | Exact per-surface physics/footstep/ladder/one-way material response flags + `breakable_surfaces` shatterable glass/skylights | `crates/blam-sbsp/src/ce.rs`, `crates/blam-sbsp/src/mopp.rs`, `crates/blam-cli/src/level_collision.rs` | Staged global material names map deterministically to CU4 `glbl` collision materials (metal, glass, snow, ice, water splash, climbable ladders, one-way shields); breakable BSP surfaces emit destructible segments |
| `G1.4` | BSP `clusters`, `portals`, `sound_environments` (dynamic interior/exterior reverb zones) & exact `weather_polyhedra` rain/snow masking | `crates/blam-sbsp/src/ce.rs`, `crates/blam-cli/src/level.rs`, `mods/MJOLNIRLevelLoader/Scripts/clusters.lua` (new) | Cluster portal graph and `sound_environments` export into level runtime spec; player cluster transitions switch acoustic reverb zones and exact weather masks in Screen-2 log check |
| `G1.5` | Original BSP `pathfinding_data` import (jump/flight hints, sectors, vehicle links, firing positions) | `crates/blam-sbsp/src/navmesh.rs`, `crates/blam-sbsp/src/pathfinding.rs`, `crates/blam-cli/src/level_navmesh.rs` | When original `pathfinding_data` is present, sectors/links/hints convert into CU4 navmesh JSON alongside regenerated geometry navmesh fallback; validated by `blam-sbsp` roundtrip tests |

### G2 — Scenarios (`scnr`), Scripting (`.hsc`), Campaign AI & Cutscenes (`crates/blam-hsc/`, `crates/blam-cli/`, `crates/blam-cache/`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G2.1` | Reach, Halo 4 & H2A grav lifts, man cannons (`phantom`), soft ceilings, and safe/kill trigger volumes | `crates/blam-cache/src/reach/phantom.rs` (new), `crates/blam-cache/src/h4/phantom.rs` (new), `crates/blam-cache/src/reach/scenario.rs`, `crates/blam-cache/src/h4/scenario.rs` | Staging Reach/H4/H2A maps emits lift push fields, soft ceilings, and kill/safe volumes matching Halo 2/3 (`crates/blam-cache/src/h2/phantom.rs`, `h3/phantom.rs`) so `lifts.lua` and `kill_floor.lua` drive them with zero manual edits |
| `G2.2` | Halo 3 / Reach / Halo 4 `multiplayer_object_properties` (two-way teleporter channels, spawn weights, Forge/Megalo filters) | `crates/blam-cache/src/h3/scenario.rs`, `crates/blam-cache/src/reach/scenario.rs`, `crates/blam-cache/src/h4/scenario.rs`, `crates/blam-cli/src/level.rs` | Teleporter sender/receiver pairs, channel IDs, team spawn weights, and CTF/Assault/KOTH/Oddball/Territory label filters populate CU4 scenario & variant tables reliably |
| `G2.3` | Halo 1 MCC, Halo 2, Reach & Halo 4 `.hsc` script extraction + cross-game HaloScript opcode/API translation to CU4 `blam-hsc` | `crates/blam-hsc/src/lib.rs`, `crates/blam-cli/src/hsc.rs`, `crates/blam-cache/src/h1/script.rs` (new), `h2/script.rs` (new), `reach/script.rs` (new), `h4/script.rs` (new) | All 6 engines extract `.hsc` syntax trees / globals / script entry points; cross-game opcode table translates device-group, trigger-volume, sleep, and object commands cleanly into CU4 bytecode verified by `blam-hsc` tests |
| `G2.4` | Campaign AI `squads`, `squad_groups`, `zones`, `areas`, `ai_objectives`, `character` tags, and `point_sets` | `crates/blam-cache/src/h1/scenario_ai.rs` (new), `h2/scenario_ai.rs` (new), `h3/scenario_ai.rs` (new), `reach/scenario_ai.rs` (new), `h4/scenario_ai.rs` (new), `crates/blam-cli/src/level.rs` | Staged campaign scenarios preserve squad initial counts, cell templates, spawn points, zone firing-area assignments, and AI objective links; unit tests verify serialized scenario AI blocks |
| `G2.5` | Cutscene `cutscene_camera_points`, `recorded_animations`, cinematic lighting, and scripted camera playback | `crates/blam-cache/src/h2/cinematic.rs` (new), `h3/cinematic.rs` (new), `reach/cinematic.rs` (new), `h4/cinematic.rs` (new), `crates/blam-cli/src/level.rs` | Camera point positions/FOVs/orientations and recorded animation tracks export into `placement.json` / `level.rs` cutaway blocks and play back when triggered by `.hsc` camera calls |

### G3 — Objects, Physics Props, Devices & Decorators (`crates/blam-cache/`, `tools/level/`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G3.1` | Automated `bloc`/`crate` physics props, fusion-coil explosions, and breakable damage states for H3, Reach, H4, and H2A | `crates/blam-cache/src/h3/props.rs` (new), `crates/blam-cache/src/reach/props.rs` (new), `crates/blam-cache/src/h4/props.rs` (new) | Same automated pipeline as `crates/blam-cache/src/h2/props.rs`: extracts destructible crates, coils, barrels, and debris pieces with collision hulls, health/damage responses, and spawned debris effects |
| `G3.2` | Reach, Halo 4 & H2A `mach`/`ctrl`/`device_groups` moving doors, wheels, cranes, switches, and collision-synced machines | `crates/blam-cache/src/reach/device.rs` (new), `crates/blam-cache/src/h4/device.rs` (new), `tools/level/h2_machines.py` | Machine motion curves, power/position groups, switch triggers, and separated moving collision meshes stage cleanly for Reach/H4/H2A and drive `doors.lua`/`gears.lua` without manual map-specific overrides |
| `G3.3` | Reach, Halo 4 & H2A `dctr` decorator sets routed into UE5 baked foliage / PCG | `crates/blam-cache/src/reach/decorator.rs` (new), `crates/blam-cache/src/h4/decorator.rs` (new), `tools/level/remaster_auto.py` | Decorator palettes, world placements, scale/tint variance extract into `foliage` / PCG staging inputs and cook into baked world instanced foliage on Reach/H4/H2A maps |
| `G3.4` | Automated custom `vehi`/`weap`/`bipd`/`eqip`/`proj` tag & rig synthesizer from original cache tags | `tools/level/auto_object_pack.py` (new), `crates/blam-cli/src/newtag.rs`, `crates/blam-cache/src/h3/model.rs` | Given an unmapped vehicle, weapon, or biped tag from H2/H3/Reach/H4, synthesizes CU4 physics/weapon/equipment tags, donor/skinned UE5 mesh, markers, seats, and projectiles without hand-authored per-object Python scripts |
| `G3.5` | Scenery damage states/permutations & attached particle/light markers across Reach, Halo 4 & H2A | `crates/blam-cache/src/reach/model.rs` (new), `crates/blam-cache/src/h4/model.rs` (new), `crates/blam-cache/src/h3/model.rs` | Region/permutation indices, variant selections, attached `effe` particle sockets, and `ligh` fixture mounts emit accurately into `placement.json` and UE5 level decor |

### G4 — Animations (`jmad`/`antr`) & Skeletal Meshes (`crates/blam-cache/`, `crates/blam-jmad/`, `crates/blam-cli/`, `tools/level/`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G4.1` | Decode Halo 1 MCC `antr` + Reach/H4/H2A resource-paged `jmad` codecs + frame-event sound/effect triggers + H3 `per_mesh_node_map` & H2 `rigid_node` skinning | `crates/blam-cache/src/h1/animation.rs` (new), `h2/animation.rs`, `h3/animation.rs` (new), `reach/animation.rs` (new), `h4/animation.rs` (new), `crates/blam-cache/src/h3/model.rs` | All 6 games decode `node_info`, compressed keyframe codecs, sound/effect frame events, and exact rigid/weighted bone indices (`per_mesh_node_map`, `rigid_node`) into glTF 2.0 `skins` + `animations`; verified by `blam-cache` tests |
| `G4.2` | UE5 `SkeletalMesh` + `AnimSequence` glTF 2.0 ingestion (`JOINTS_0`/`WEIGHTS_0`/`skins`/`animations`) + modular runtime `USkeletalMeshComponent` playback | `tools/level/import_skinned_anims.py` (new), `mods/MJOLNIRLevelLoader/Scripts/anims.lua` (new) | Editor cook imports skinned glTF scenery/machines/creatures/flags as cooked `USkeletalMesh` + `UAnimSequence` assets in map chunk; runtime `anims.lua` attaches/plays clips without crashing or corrupting skeleton bindings |
| `G4.3` | Automated `blam-jmad` retargeting bridge converting decoded H1/H2/H3/Reach/H4 clips directly into CU4 `.model_animation_graph` payloads | `crates/blam-jmad/src/`, `crates/blam-cli/src/jmad.rs` | Single CLI command (`mjolnir jmad ...`) ingests staged decoded clips + node map and writes a valid byte-verified CU4 `jmad` payload for custom vehicles, seat riders, weapons, and bipeds |

### G5 — Shaders, Lightmaps, Skies & Multi-Game UE5 Remaster (`crates/blam-cache/`, `tools/level/`, `unreal/MJOLNIRMaterials/`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G5.1` | Reach `rmgl` (glass/refraction) & `rmhg` (hologram displays, e.g. Sword Base atrium floor) full channel bindings | `crates/blam-cache/src/reach/shader.rs`, `tools/level/ce_material_spec.py`, `unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py` | Reach `rmgl` glass tint/refraction/Fresnel and `rmhg` hologram scroll/emissive/scanline parameters bind to dedicated UE5 master permutations; live Screen-2 Sword Base check shows proper translucent glass & crisp holograms |
| `G5.2` | Halo 4 & H2A `mat `/`mats` full constant/mask/metallic/roughness/scroll/emissive bindings + per-instance lightmap UV chart scale/offset transforms | `crates/blam-cache/src/h4/material.rs`, `tools/level/ce_material_spec.py`, `unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py` | Gen 4 `mats` parameters replace base+normal+albedo approximation with full metallic/roughness/emissive/detail masks and animated UV scrolls; per-instance UV chart transforms eliminate stretched lightmaps on `z11_valhalla` & `ca_lockout` |
| `G5.3` | Reach & Gen 4 Dual-VMF lightmap exact HLSL decode + `atgf`/`fogg`/`cfxs`/`skya` atmospheric scattering, fog, color grading & animated sky domes | `crates/blam-cache/src/reach/shader.rs`, `h4/material.rs`, `unreal/MJOLNIRMaterials/Scripts/` (modular `.ush` decode) | Dual-VMF directional lightmaps match original directional shading in HLSL (`0` shader compile errors); `atgf`/`fogg`/`cfxs`/`skya` parameters populate UE5 `SkyAtmosphere`, exponential height fog, post-process LUTs, and animated clouds |
| `G5.4` | Remaining Halo 3 (`4,644`) & Halo 2 (`34`) specialized shader options (`cook_torrance_pbr_maps`, `cook_torrance_rim_fresnel`, `lit_alpha_blend_hard_cut`, secondary scrolls, dynamic change-color; excluding `soft_fade` blocked by fork `SceneDepth` crash) | `crates/blam-cache/src/h3/shader.rs`, `crates/blam-cache/src/h2/render.rs`, `crates/blam-cache/src/census.rs`, `unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py` | `mjolnir cache census` shows monotonic drop in approximated shader slots across all 151 MCC maps toward zero non-fork-blocked fallbacks while compiling cleanly (`0` HLSL errors) |
| `G5.5` | Multi-game `--remaster` 4-layer `M_CE_EnvironmentTerrain` splat -> UE5 Landscape weight layers & auto-remaster tuning for H3 (`RVW`), Reach (`SWD`), H4 (`z11_valhalla`), and H2A (`ca_lockout`) | `tools/level/build_landscape.py`, `tools/level/remaster_auto.py`, `tools/level/ce_material_spec.py` | `build_landscape.py` paints UE5 Landscape weight layers directly from Halo 3 / Reach 4-layer splat maps; `convert_ce_map.sh --remaster --install` produces full Landscape + Nanite cliffs + PCG visuals on Valhalla (`RVW`) & tuned indoor PBR on `SWD` |

### G6 — Audio (`snd!`/`lsnd`/`snde`) & Particle VFX (`effe`/`prt3`/`beam`/`cntl`/`ltvl`) (`crates/blam-cache/`, `tools/level/`, `mods/MJOLNIRLevelLoader/`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G6.1` | Halo 1 MCC, Reach, Halo 4 & H2A FMOD/FSB/XMA audio bank extraction + 3D cluster reverb zones (`snd!`, `lsnd`, `snde`) | `crates/blam-cache/src/h1/sound.rs` (new), `reach/sound.rs` (new), `h4/sound.rs` (new) | Looping environmental soundscapes and spot emitters extract to playable `.wav`/manifest metadata for H1 MCC, Reach, H4, and H2A matching H2/H3 `sound.rs`; zero failed sound loads in live `UE4SS.log` |
| `G6.2` | Parametric UE5 Niagara templates mapping original `effe`/`prt3`/`beam`/`cntl`/`ltvl` (waterfalls, steam vents, sparks, teleporter beams, lens flares, muzzle/explosion VFX) | `crates/blam-cache/src/reach/effect.rs` (new), `h4/effect.rs` (new), `tools/level/vfx_niagara_map.py` (new), `mods/MJOLNIRLevelLoader/Scripts/niagara_fx.lua` (new) | Emitter descriptors map color/size/rate/velocity/sprite curves onto cooked parameterized Niagara templates and spawn at scenario marker sockets on Screen 2 |

### G7 — Simulation World Bridge (`blam-sim`) (`crates/blam-sim/`, `crates/blam-cli/src/sim.rs`)

| ID | Gap | Exact Target Files | Done-When Verification Criteria |
| :--- | :--- | :--- | :--- |
| `G7.1` | Extend `mjolnir sim load-staging` for Reach/H4/H2A physics, machines, multi-BSP, and AI squad 60 Hz deterministic digest verification | `crates/blam-sim/src/`, `crates/blam-cli/src/sim.rs` | `mjolnir sim load-staging --verify-determinism` passes across staged maps from all 6 MCC games (including Reach/H4/H2A props, machines, multi-BSP seams, and AI squad spawns) with identical SHA-256 digests |
| `G7.2` | Live runtime state sync bridge between `blam-sim` and Campaign Evolved | `crates/blam-sim/src/`, `crates/blam-cli/src/sim.rs`, `tools/mcp/game/` | Bidirectional tick/object/trigger snapshot bridge verifies live UE5 actor transforms and machine states against `SimulationWorld` over `mjolnir` pipe/bridge without frame drops |

---

## 4. Parallel Subagent Architecture & Disjoint File Ownership

Up to **5 independent implementation subagents** (`Track A`–`Track E`) can run concurrently in isolated branches (`workspace: "share"` or `"branch"`), provided no two concurrent subagents ever edit files in another track's column or touch any **Serialization Chokepoint** outside a Wave Integration Merge.

### Track Ownership Matrix

| Track | Focus Area | Assigned Gaps | Exclusive Owned Paths (Disjoint Write Scope) |
| :--- | :--- | :--- | :--- |
| **Track A** | **BSP & Collision** | `G1.1`–`G1.5` | `crates/blam-sbsp/src/*`, `crates/blam-cli/src/{level_collision.rs,level_navmesh.rs}`, `mods/MJOLNIRLevelLoader/Scripts/{clusters.lua,zonesets.lua}` (new) |
| **Track B** | **Reach / H4 / H2A Tag Depth** | `G2.1`, `G3.1`–`G3.3`, `G3.5`, `G6.1` | `crates/blam-cache/src/reach/*`, `crates/blam-cache/src/h4/*`, `crates/blam-cache/src/h3/props.rs` (new) |
| **Track C** | **Animations & Custom Objects** | `G3.4`, `G4.1`–`G4.3` | `crates/blam-jmad/src/*`, `crates/blam-cli/src/jmad.rs`, `crates/blam-cache/src/{h1,h2,h3}/animation.rs` (`h1`,`h3` new), `tools/level/{import_skinned_anims.py,auto_object_pack.py}` (new), `mods/MJOLNIRLevelLoader/Scripts/anims.lua` (new) |
| **Track D** | **Scenarios, Scripts, AI & Sim** | `G2.2`–`G2.5`, `G7.1`–`G7.2` | `crates/blam-hsc/src/*`, `crates/blam-sim/src/*`, `crates/blam-cli/src/{hsc.rs,sim.rs}`, `crates/blam-cache/src/{h1,h2,reach,h4}/{script.rs,scenario_ai.rs,cinematic.rs}` (`new` as needed) |
| **Track E** | **Shaders, Remaster & VFX** | `G5.1`–`G5.5`, `G6.2` | `tools/level/{build_landscape.py,remaster_auto.py,ce_material_spec.py,vfx_niagara_map.py}` (`vfx_niagara_map.py` new), `unreal/MJOLNIRMaterials/Scripts/*.ush` (new modular shader includes), `mods/MJOLNIRLevelLoader/Scripts/niagara_fx.lua` (new) |

### 5 Mandatory Serialization Chokepoints

These shared files and stateful tools are **strictly off-limits** during parallel track execution and may only be modified sequentially by the coordinator during **Wave 0** or **Wave Integration Merges**:

1. **`crates/blam-cache/src/ir/` (`stage_ir.json` schema)** — Additive schema extensions for new fields (BSB clusters/zones, `jmad` skin refs, AI squads, Gen 4/Reach shader/atmosphere/VFX metadata, `.hsc` IR) must be finalized and committed in **Wave 0** before Tracks `A`–`E` branch.
2. **`unreal/MJOLNIRMaterials/` (`build_ce_materials.py`, UE5 `.uasset` cooks, `UnrealEditor-Cmd.exe`)** — Protected by [build_lock.md](build_lock.md). Only one editor/cook job runs at each wave boundary.
3. **`mods/MJOLNIRLevelLoader/Scripts/main.lua`** — Subagents author standalone modules (`anims.lua`, `clusters.lua`, `zonesets.lua`, `niagara_fx.lua`) with zero edits to `main.lua`; the coordinator adds 1-line module registrations during wave merge.
4. **`tools/level/{convert_ce_map.sh,upgrade_ce_map.py,gen_ce_level.py}` & `crates/blam-cli/src/level.rs` & `crates/blam-cache/src/census.rs`** — Coordinator wires track outputs into orchestrator scripts and multi-game census counters only at wave merge.
5. **Live Screen-2 Game Testing (`tools/mcp/game/cli.mjs` on `\\.\DISPLAY2`) & `ConverterProofJudge` Audits** — Single local Steam game install per machine; runs once per wave integration gate.

---

## 5. Staged Wave Execution Schedule & Verification Gates

```mermaid
flowchart LR
    W0["Wave 0: Freeze stage_ir.json Schema Additions & Tests"] --> W1A["Wave 1 Track A: G1.1 Large-BSP Split + G1.3 Surface Materials"]
    W0 --> W1B["Wave 1 Track B: G2.1 Reach/H4 Lifts & Kill Volumes"]
    W0 --> W1C["Wave 1 Track C: G4.1 Decode H1/H3/Reach/H4 jmad + skin indices"]
    W0 --> W1D["Wave 1 Track D: G2.2 H3/Reach/H4 MP Object Props & Filters"]
    W0 --> W1E["Wave 1 Track E: G5.1 rmgl/rmhg + G5.5 H3/Reach --remaster"]

    W1A & W1B & W1C & W1D & W1E --> G1["Gate 1: Merge + UE5 Cook + Judge Audit + Screen-2 Verification"]

    G1 --> W2A["Wave 2 Track A: G1.4 Clusters / Portals / Sound Envs / Weather"]
    G1 --> W2B["Wave 2 Track B: G3.1-G3.3 G3.5 G6.1 Props/Mach/Decor/Audio"]
    G1 --> W2C["Wave 2 Track C: G4.2 UE5 SkeletalMesh/AnimSequence + anims.lua"]
    G1 --> W2D["Wave 2 Track D: G7.1 6-Engine blam-sim 60 Hz Determinism"]
    G1 --> W2E["Wave 2 Track E: G5.2-G5.4 G6.2 Dual-VMF/H4 mat /H3 Opts/Niagara"]

    W2A & W2B & W2C & W2D & W2E --> G2["Gate 2: Merge + UE5 Cook + Census + Judge Audit + Screen-2"]

    G2 --> W3A["Wave 3 Track A: G1.2 Multi-BSP Zone Sets + G1.5 Pathfinding Import"]
    G2 --> W3C["Wave 3 Track C: G3.4 G4.3 Auto Vehicle/Weapon/jmad Synthesizer"]
    G2 --> W3D["Wave 3 Track D: G2.3-G2.5 G7.2 Cross-Game .hsc + AI + Cutscenes + Sync"]

    W3A & W3C & W3D --> G3["Gate 3: Merge + Integration + Judge Audit + Campaign/MP Live Test"]
    G3 --> W4["Wave 4: Full 151-Map Census + 8-Map Live Matrix Sign-Off"]
```

### Gate Verification Protocol (Required at Every Wave Boundary)

Every wave merge (`Gate 1`, `Gate 2`, `Gate 3`, `Wave 4`) must pass **all six** checks before opening the next wave:

1. **Rust Test Suite**:
   `cargo test -p blam-cache -p blam-sbsp -p blam-jmad -p blam-hsc -p blam-sim -p blam-cli` (`0` failures).
2. **Python Level Pipeline Suites & Shell Check**:
   All `tools/level/test_*.py` suites checked individually with strict exit codes, plus both Git Bash and WSL `bash -n tools/level/convert_ce_map.sh`.
3. **All-MCC Census Regression Check (`Wave 2+`)**:
   `mjolnir cache census <MCC_DIR> --json` — must maintain `0` unsupported bitmaps across `285,756+` submaps and show strictly non-increasing fallback shader counts.
4. **Clean-Room & Privacy Scan**:
   Full diff & added-file scan (`0` personal paths or forbidden external tool references).
5. **Independent Judge Audit**:
   Fresh `ConverterProofJudge` subagent reviews the full merged wave diff against binary proofs and live outputs -> `VERDICT: PASS`.
6. **Live Screen-2 Verification Matrix (`screen=secondary`, `no_focus: true`, clean `quit`)**:
   - **Baseline Regression Pair**: `BGL` (H1 hub) & `ZAN` (H2 hub) -> zero visual regressions.
   - **Remaster Targets**: `BLG` (H1 MCC), `RVW` (H3 MCC Valhalla), `SWD` (Reach MCC Sword Base), `LCK` (H2 MCC Lockout).
   - **Gen 4 Coverage**: `z11_valhalla.map` (H4 MCC) & `ca_lockout.map` (H2A MP).

---

## 6. Master Check-Off Progress Ledger

| Status | ID | Gap Summary | Wave | Track | Commit | Proof |
| :---: | :--- | :--- | :---: | :---: | :---: | :--- |
| `[x]` | `G1.1` | Auto-split oversized 32-bit `large_collision_bsp` (`>65k` nodes) | 1 | A | `0f680c68`, `932fb415`, `f3923830` | Gate 1 PASS (`blam-sbsp` `73/73`, `blam-cli` `82 passed / 1 ignored`); Wave 4 live `cex_beaver_creek.map` (`163,848`-node Reach BSP) `bvr.sbsp` (`82,737,757` bytes, `53` instances / `421,246` surfaces, `14` breakable panes in `4` sheets, `walks exactly`, `blam-sbsp` `80+6+3`) |
| `[x]` | `G1.2` | Multi-BSP & zone-set streaming for Campaign / BTB | 3 | A | `5d1e482c`, `63bf691c`, `27630b9a`, `9ebf34d1` | Gate 3 PASS (`blam-sbsp` `88/88`, `test_zonesets.lua` ok, `ConverterProofJudge` PASS); Wave 4 live Screen-2 `lua_errors=0` across all 8 maps |
| `[x]` | `G1.3` | Exact surface physics/ladder materials & `breakable_surfaces` | 1 | A | `0f680c68`, `932fb415`, `f3923830` | Gate 1 PASS (`blam-sbsp` `73/73` + examples check, `blam-cli` `82 passed / 1 ignored`, CU4 aliases & breakable pack); Wave 4 `cex_beaver_creek` `14` breakable panes in `4` sheets + `93` collision materials |
| `[x]` | `G1.4` | BSP clusters, portals, `sound_environments` & `weather_polyhedra` | 2 | A | `d37ec82e`, `d57b07b8` | Gate 2 PASS (`blam-sbsp` + examples, `test_clusters.lua` ok, UE5 cook, `ConverterProofJudge` PASS); Wave 4 live `V4H` cluster switch (`0 -> 4`, `reverb=interior`) |
| `[x]` | `G1.5` | Original BSP `pathfinding_data` import into navmesh | 3 | A | `5d1e482c`, `63bf691c`, `27630b9a` | Gate 3 PASS (`blam-sbsp` `88/88` import + fallback, `level_navmesh` `3/3`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.1` | Reach, H4 & H2A grav lifts, soft ceilings & kill/safe volumes | 1 | B | `561a6ce9`, `c9f445f9`, `932fb415` | Gate 1 PASS (`reach_mcc_reader` `5/5`, `gen4_h4_h2a_reader` `6/6`, `test_kill_floor` Lua `ok`, `test_dual_path_ue5` `13/13`); Wave 4 `V4H` (`4` staged pushing phantom lifts / `8` sim-loaded, `19` staged trigger volumes [`14` kill, `2` safe] / `20` sim total incl. `map_world_bounds`, `2` soft ceilings) & `L2A` (`1` staged lift / `2` sim-loaded, `9` staged trigger volumes [`8` kill, `1` safe] / `10` sim total, `1` soft ceiling) |
| `[x]` | `G2.2` | H3 / Reach / H4 `multiplayer_object_properties` & mode filters | 1 | D | `55d369a7`, `62baed02` | Gate 1 PASS (`mp_object_properties` `5/5`, `ir_and_regression` `10/10`); Wave 4 live `V4H` (`480` MP filters, `325` starts) & `L2A` (`331` MP filters, `183` starts) |
| `[x]` | `G2.3` | H1 MCC, H2, Reach & H4 `.hsc` extraction & cross-game translation | 3 | D | `f9493c14`, `63bf691c` | Gate 3 PASS (`blam-hsc` `99/99`, `wave3_scripts_ai_cinematics` `4/4` live MCC, `mjolnir compile --translate`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.4` | Campaign AI squads, zones, areas, `character` & `point_sets` | 3 | D | `f9493c14`, `63bf691c` | Gate 3 PASS (`wave3_scripts_ai_cinematics` `4/4` live MCC across H1/H2/H3/Reach/H4, `blam-sim` `175/175`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.5` | Cutscene camera points, recorded animations & cinematic lighting | 3 | D | `f9493c14`, `63bf691c`, `27630b9a` | Gate 3 PASS (`wave3_scripts_ai_cinematics` `4/4`, `test_cinematics.lua` ok, `ConverterProofJudge` PASS); Wave 4 live `lua_errors=0` across all 8 maps |
| `[x]` | `G3.1` | Automated H3/Reach/H4/H2A physics props & breakable states | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS); Wave 4 live `V4H` (`35` destructible crates) & `L2A` (`80` destructible crates) verified in `blam-sim` & Screen 2 |
| `[x]` | `G3.2` | Reach, H4 & H2A `mach`/`ctrl`/`device_groups` moving machines | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS); Wave 4 live Screen-2 `8/8` matrix PASS |
| `[x]` | `G3.3` | Reach, H4 & H2A `dctr` decorators -> UE5 baked foliage / PCG | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` `15 decor spawned / 54 baked`; `z11_valhalla` staged `26,488` decorators) |
| `[x]` | `G3.4` | Automated custom `vehi`/`weap`/`bipd`/`eqip`/`proj` synthesizer | 3 | C | `62c8cf74`, `63bf691c`, `27630b9a` | Gate 3 PASS (`newtag --spec-json` `2/2`, `h3::model` rig/markers `3/3`, `test_auto_object_pack.py` `5/5` across 5 classes, `ConverterProofJudge` PASS) |
| `[x]` | `G3.5` | Scenery damage states, permutations & attached light/FX markers | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS); Wave 4 live Screen-2 `8/8` matrix PASS |
| `[x]` | `G4.1` | Decode H1 `antr`, Reach/H4/H2A `jmad` & H2/H3 node skin maps | 1 | C | `b2ed4567`, `62baed02`, `932fb415` | Gate 1 PASS (`anim_codecs` `8/8` live H1/H2/H3/Reach/H4/H2A, H2/H3/Reach/Gen4 `animation_graphs` & skin flags; UE5 `SkeletalMesh` cook in `G4.2`) |
| `[x]` | `G4.2` | UE5 `SkeletalMesh` + `AnimSequence` import & `anims.lua` playback | 2 | C | `2e01b0a0`, `d57b07b8` | Gate 2 PASS (`test_import_skinned_anims` `8/8`, `test_anims.lua` ok, UE5 cook ok, `ConverterProofJudge` PASS, Screen-2 `lua_errors=0`) |
| `[x]` | `G4.3` | Automated `blam-jmad` retargeting bridge to CU4 `jmad` payloads | 3 | C | `62c8cf74`, `63bf691c` | Gate 3 PASS (`blam-jmad` `46/46` incl. `wave3_retarget` `2/2`, `mjolnir jmad retarget` `2/2`, `ConverterProofJudge` PASS) |
| `[x]` | `G5.1` | Reach `rmgl` glass/refraction & `rmhg` hologram full channels | 1 | E | `0f4fe435`, `62baed02`, `c9f445f9`, `932fb415` | Gate 1 PASS (`ce_material_spec` `2/2`, `test_dual_path_ue5` `13/13`, `ir_and_regression` `10/10`, `M_CE_ReachGlass`); Wave 4 live `SWD` Screen-2 glass walkways verified |
| `[x]` | `G5.2` | H4 & H2A `mat `/`mats` full channels + lightmap UV transforms | 2 | E | `bf0007d3`, `d57b07b8`, `99942587`, `aa49a0a6` | Gate 2 PASS (`wave2_shaders_vfx` `5/5` + `3/3`, census `0` unhandled); Wave 4 live Screen-2 `V4H` (`159` Lumen cells) & `L2A` (`42` Lumen cells) (`0` Lua errors; `mat ` splat-channel heuristic noted pending `mats` binding decode) |
| `[x]` | `G5.3` | Reach/Gen 4 Dual-VMF HLSL decode & `atgf`/`fogg`/`cfxs`/`skya` | 2 | E | `bf0007d3`, `d57b07b8` | Gate 2 PASS (`wave2_shaders_vfx` `5/5`, `0` HLSL/cook errs, `0` `soft_fade`/`SceneDepth`, `ConverterProofJudge` PASS) |
| `[x]` | `G5.4` | Remaining H3 (`4,644`) & H2 (`34`) specialized shader options | 2 | E | `bf0007d3`, `d57b07b8` | Gate 2 PASS (all-MCC `151`-map census `0` failed, H3=`21` & H2=`9` template keys remaining, `cook.ps1` `0` errs, `ConverterProofJudge` PASS) |
| `[x]` | `G5.5` | Multi-game `--remaster` 4-layer terrain splat & Reach/H4 tuning | 1 | E | `0f4fe435`, `9af73388` | Gate 1 PASS (`test_remaster_auto` `14/14`, `test_dual_path_ue5` `30/30`); Wave 4 live Screen-2 `BLG` remaster + `BLG -> LCK -> RVW -> SWD` transition `lua_errors=0` |
| `[x]` | `G6.1` | H1 MCC, Reach, H4 & H2A audio extraction & cluster reverb | 2 | B | `3cffe1d0`, `d57b07b8`, `027690d7`, `99942587` | Gate 2 PASS (`h1_mcc_reader` `5/5`, `wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS); Wave 4 `build_ce_sounds.py` & `gen_ce_level.py` metadata-only manifest fix (`Saved_build_ce_sounds.log`: `0` errors on `V4H`/`L2A`) |
| `[x]` | `G6.2` | Parametric UE5 Niagara templates (`effe`/`prt3`/`beam`/`cntl`/`ltvl`) | 2 | E | `bf0007d3`, `d57b07b8`, `027690d7`, `cc3c4250` | Gate 2 PASS (`test_wave2_shaders_vfx` `3/3`, `test_niagara_fx.lua` ok, `ConverterProofJudge` PASS, Screen-2 `0` Lua errors) |
| `[x]` | `G7.1` | Extend `mjolnir sim load-staging` across all 6 MCC engines | 2 | D | `f7d57a6b`, `d57b07b8` | Gate 2 PASS (`blam-sim` `160`, `blam-cli` `91+1+2`); Wave 4 live `V4H` (`484` objs, `390,766` surf, `sha256: 879d047b...`) & `L2A` (`335` objs, `492,176` surf, `sha256: 0cf231b7...`) `60`-tick `determinism_verified: true` |
| `[x]` | `G7.2` | Live runtime state sync bridge (`blam-sim` <-> Campaign Evolved) | 3 | D | `f9493c14`, `63bf691c`, `9ebf34d1` | Gate 3 PASS + Wave 4 live `BP_MeteoritePawn_C` `sim-sync` (`BLG` `actors=1`, `V4H` `actors=1`) & `mjolnir sim sync-bridge` (`V4H`, `484` sim actors, `968` cmds, `10` ticks) |

### Wave 4 Sign-Off Verification Summary

- **151-Map All-MCC Census (`mjolnir cache census`)**: `163` `.map` files seen (`12` shared resource maps skipped, `0` unreadable, `0` unidentified), `151` playable maps audited across `halo1` (`19`), `halo2` (`26`), `halo2a` (`10`), `halo3` (`27`), `halo4` (`27`), and `haloreach` (`42`); `285,756 / 298,082` bitmap submap descriptors inspected (`12,326` uninspected external/resource submaps: H2A=`2,084`, H3=`500`, H4=`5,512`, Reach=`4,230`), `0` failed maps, `0` unsupported bitmap formats; `approximated_or_unhandled_shaders`: `halo1=0`, `halo2=9`, `halo2a=0`, `halo3=21`, `halo4=0`, `haloreach=0`.
- **Gen 4 End-to-End UE5 Conversions & 60 Hz Determinism**:
  - `V4H` (`halo4/maps/z11_valhalla.map`): Staged (`390,766` surfaces, `484` sim objects), `159` adaptive Lumen cells (`2,933,147` tris), `Saved_build_ce_sounds.log` `0` errors (`99942587`), `player starting locations` capped `325 -> 256` (`aa49a0a6`, keeping all `325` multiplayer `player_spawn` scenery markers), `sim load-staging --ticks 60 --verify-determinism` passed (`determinism_verified: true`, digest `879d047b2b1076c75554cd1ce67643cbe8ecb7a9091e5fbf17514262b08cf5dc`).
  - `L2A` (`groundhog/maps/ca_lockout.map`): Staged (`492,176` surfaces, `335` sim objects), `42` adaptive Lumen cells (`2,048,577` tris), `0` sound import errors, `sim load-staging --ticks 60 --verify-determinism` passed (`determinism_verified: true`, digest `0cf231b7522162e307cd8ba827c37ebc828f993d79ec94d1ae69017e5972eaa5`).
- **Oversized 32-bit Reach BSP Proof (`cex_beaver_creek.map`)**: Staged `163,848` `bsp3d_nodes` / `419,771` total surfaces (`46,178` BSP + `373,593` scenery). After fixing `convert_own_with` intermediate MOPP deferral (`f3923830`), `mjolnir level collision --own-bsp --bsp-index 0` built `bvr.sbsp` (`82,737,757` bytes, `53` instanced pieces holding `421,246` surfaces, `14` breakable panes in `4` sheets, `walks exactly`).
- **Live Screen-2 Matrix (`screen=secondary` -> `\\.\DISPLAY11`, `1280x720`, `lua_errors=0`, clean `quit`)**:
  - `BGL` (H1 hub) & `ZAN` (H2 hub): Baseline regressions clear (grass, cliffs, Warthog, Plasma Pistol on `BGL`; concrete arches, sand, cliffs, Plasma Rifle on `ZAN`).
  - `BLG` (H1 MCC `--remaster`): Full UE5 Landscape sand, Nanite/tessellated cliffs, PCG grass, translucent red base emblem, Lumen lighting intact + live `sim-sync` (`BP_MeteoritePawn_C`, `actors=1`).
  - `LCK` (H2 MCC): Cross-map `Land.groundMids` stale-UObject crash fixed (`9af73388`); `BLG -> LCK` transition clean with UE5 Lumen interior lighting.
  - `RVW` (H3 MCC) & `SWD` (Reach MCC): Clean live render (granite cliffs/grass/stream on `RVW`; translucent glass walkways and Lumen interior on `SWD`, with flat grey barrier panel placeholder and rainbow-striped atrium floor pads noted).
  - `V4H` (H4 MCC) & `L2A` (H2A MP): Both hosted cleanly in Campaign Evolved (`159` and `42` Lumen cells loaded, `lua_errors=0`, `V4H` cluster switch `0 -> 4`), plus live `BP_MeteoritePawn_C` `sim-sync` (`actors=1` at `(75.44, 80.20, 2.63)` wu) and `mjolnir sim sync-bridge` (`484` sim actors, `968` commands, `10` ticks). Observed Wave 4 caveats (fixed in Wave 5 below): Gen 4 surface splat control masks (`V4H` bright RGB terrain, `L2A` red/green patterned walls) and `V4H` editor spawn-pad marker statues.

### Wave 5 Visual & Placement Parity Fixes

- **Gen 4 Material Role Classification & Terrain Splatting (`crates/blam-cache/src/h4/{material.rs,stage.rs}`)**:
  - Added `is_default_standin_path`, `is_blend_or_control_path` (classifies `blend`/`_blnd`/`splat`/`control`/`_combo`/`_ctrl`/`_orm`/`_mask`/`_ao`/`default_rainbow`/`_c`/`_c1`/`_c2`/`_s` as `Control` before `Albedo` while preserving real diffuse-specular maps such as `storm_ghost_specular_diff`), and `is_shader_param_token` (filters non-parameter string IDs from `mats + 0x34`).
  - Multi-layer Gen 4 terrain (`srf_layered_*`, `srf_pbr_ca_terrain*`) now emits `h3_terrain` (`M_CE_EnvironmentTerrain`) with paired per-layer diffuse + normal maps and `uv_scale_offset` transforms (e.g. `valhalla_terrain` 3-layer dirt/sand/grass-rock, `mp_valhalla_terrian_left`/`right`, and `ca_lockout_sky_terrain_mountain01` using synthesized 2-layer `*__g4splat2.png`).
  - `srf_pbr_frost` (`L2A` `*_wallblend`) now binds primary metal diffuse + paired normal rather than stealing blend control masks; `simple_invis`/`invisible` emit invisible `schi` (`blend=3`, `chicago_stages=[]`), and `L2A` skybox fog/cloud cards emit translucent `schi`.
- **Editor-Only Marker Filtering & Gen 4/Reach Pickup Support (`h4/stage.rs`, `reach/stage.rs`, `tools/level/gen_ce_level.py`, `defs/level/h3-tag-map.json`)**:
  - `is_editor_only_marker_model` (H4/H2A) and `is_reach_editor_only_marker_model` (Reach) omit visual `"model"` meshes on Forge/MP spawn statues, ordnance markers, cameras, hill beacons, `nut_blockers`, gametype goal objects, and `spawn_flags & 4` mode-only placeholders while keeping all `player_starts`, `lifts`, `mp_filter`, and `blam-sim` entries intact.
  - `reach/stage.rs` blocks rasterizer LUTs (`rasterizer\diffusetable`, `direction_lut`, `diffuse_power`, `dither_pattern`) from `base_map`, routes `m20_oni_screen_changing` (`rmhg`) through `reach_hologram`, synthesizes translucent `reach_glass_tint_*.png` for stand-in glass (`gray_50_percent`/`alpha_grey50`), and maps Reach `blend_mode` (`1->3`, `2->1`, `4->2`).
  - `tools/level/gen_ce_level.py` now places `kind in ("netgame_equipment", "weapon", "equipment")` (filtering `spawn_flags & 4` mode-only drops) using `mp_filter.game_modes`, and `defs/level/h3-tag-map.json` adds Gen 4 (`storm_*`, `h2a_*`) and Reach (`dmr`, `energy_sword`, `concussion_rifle`, `needle_rifle`, `plasma_repeater`, `focus_rifle`, `grenade_launcher`, `plasma_launcher`) weapon/vehicle/equipment mappings.
- **Wave 5 Verification Metrics**:
  - `cargo test -p blam-cache -p blam-cli -p blam-sim` (incl. `112/112` `blam-cache --lib`) + Python unit suites (`test_netgame_items`, `test_dual_path_ue5`, `test_remaster_auto`, `test_wave2_shaders_vfx`, `test_ce_material_spec`: `68/68` `OK`).
  - `V4H` (`z11_valhalla.map`): `98` mats (`3` `h3_terrain`, `0` blend-as-albedo), `325` starts, `4` lifts, `0` editor-marker models, `7` vehicles (`2` Warthog, `2` Ghost, `2` Banshee, `1` Shade), `159` Lumen cells; `sim` SHA-256 `879d047b2b1076c75554cd1ce67643cbe8ecb7a9091e5fbf17514262b08cf5dc` (`determinism_verified: true`).
  - `L2A` (`ca_lockout.map`): `219` mats (`1` `h3_terrain` w/ `__g4splat2.png`, `17` translucent sky/fog cards, `0` blend-as-albedo), `183` starts, `1` lift, `15` weapons, `16` grenades, `0` editor-marker models, `42` Lumen cells; `sim` SHA-256 `0cf231b7522162e307cd8ba827c37ebc828f993d79ec94d1ae69017e5972eaa5` (`determinism_verified: true`).
  - `SWD` (`20_sword_slayer.map`): `185` mats (`0` rasterizer LUT bases, `rmhg` hologram + `M_CE_ReachGlass` synthesized glass tint), `115` starts, `13` weapons (`dmr` x3, `energy_sword` x3, `concussion_rifle` x3, `plasma_rifle` x2, `plasma_pistol` x1, `needler` x1), `4` frag grenades, `0` `nut_blockers` models, `16` Lumen cells; `sim` SHA-256 `e0ba01655e3839e25e8292464e1551339df9364830e63c814682483033522aee` (`determinism_verified: true`).
  - **Live Screen-2 Verification (`screen=secondary`, `1280x720`, `lua_errors=0`, clean `quit`)**: `V4H` (natural grass/dirt/sand blended valley, rocky arches, pine trees, zero neon splats/statues), `L2A` (clean Forerunner metal panels/frost trims, zero red/green stripes or blocker walls, storm sky, weapon pickups present), `SWD` (glowing translucent cyan ONI hologram screens, clean floor grates without rainbow LUT stripes, zero `nut_blockers` box), and `BLG` (remaster sand, tessellated cliffs, grass, and transparent base emblem intact).

### Wave 6 Sign-Off (Deep-Parity Closure)

Wave 6 closed all five remaining deep-parity backlog items on branch `work/converter_audit_batch6`:

- **Gen 4 Wwise `.pck`/`.bnk` Native Audio Decode & `lsnd` Resolution (`h4/sound.rs`, `h4/stage.rs`, `tools/level/gen_ce_level.py`)**:
  - `inspect_lsnd` resolves child `snd!` TagRefs (`0x04..=0x2C`, step 4); `parse_bnk_hirc_and_media` walks `BKHD`/`DIDX`/`DATA`/`HIRC` Event -> Play Action -> Sound/Container hierarchies; `decode_wem_to_wav` natively decodes Wwise `.wem` `0x0001`/`0xFFFE`/`0x0003` PCM/float and `0x0011`/`0x0002` ADPCM streams into 16-bit PCM WAVs and prunes un-decoded `.files` so UE5 `build_ce_sounds.py` completes with zero missing-file errors (`L2A`: `4326` sounds, `277` soundbanks, `241` `.pck` banks matched, `4` WAVs decoded, `690` `0xFFFF` Wwise Vorbis skipped; `V4H`: `4822` sounds, `278` `.pck` banks matched, `9` WAVs decoded, `906` `0xFFFF` Wwise Vorbis skipped).
  - Updated `ambient_sounds()` in `tools/level/gen_ce_level.py` to handle both string `lsnd` tracks (`h4`) and dict tracks (`h2`/`h3`/`reach`).
- **Gen 4 Non-Metallic Terrain & `srf_pbr_frost` Overlay Blending (`h4/material.rs`, `h4/stage.rs`, `ce_material_spec.py`, `build_ce_materials.py`)**:
  - Forced `Gen4Metallic = 0.0` / matte roughness and suppressed `Gen4Control` splat blendmaps on terrain/sky/natural materials (fixing `L2A`'s black reflective mountain horizon ridges).
  - Added shared-sampler `Gen4FrostOverlay` (`Gen4FrostMask`, `Gen4FrostAlbedo`, `Gen4FrostNormal`, `Gen4FrostTiling`, `Gen4FrostMaskDiv`) in `M_CE_Environment` (`L2A`: `62` frosted `wallblend` materials rendered cleanly without whiteout).
- **Halo 2 & Halo 3 Shader Parity Closure (`h2/render.rs`, `h3/shader.rs`, `census.rs`, `ce_material_spec.py`, `build_ce_materials.py`)**:
  - Wired all `9` remaining Halo 2 templates (`emblem_flag`, `active_camo_opaque`, `scope`, `plasma_mask_offset`, `plasma_shield`, `plasma_shield_change_color`, `overshield`, `meter_active_camo`, `waypoint_emblem`) and Halo 3 `chameleon*`, `organism`, `rmhg:albedo=detail_blend`, `rmhg:overlay=multiply_and_additive_detail`, `rmsh:lit_alpha_blend_hard_cut`, plus `12` non-base opaque scroll constants.
  - Updated MCC census (`mjolnir cache census`): `halo2` reports **`0` unhandled/approximated shaders** across 26 maps (`1777` shaders); `halo3` reports **`1` distinct (`19` instances of `rmhg:soft_fade=on` only)** across 27 maps (`27230` shaders).
- **Native 343-Fork Niagara VFX Container & Runtime Cap (`crates/blam-cli/src/ue.rs`, `tools/ue/build_niagara_vfx.py`, `tools/ue/install_cook.sh`, `tools/level/vfx_niagara_map.py`, `tools/level/gen_ce_level.py`, `mods/MJOLNIRLevelLoader/Scripts/niagara_fx.lua`)**:
  - Updated `mjolnir ue clone` to skip `open_export` when `--field` is empty so all 7 shipped donor `NiagaraSystem`s clone cleanly from `pakchunk0-Windows.utoc` into `/Game/MJOLNIR/VFX/NS_CE_{Waterfall,Steam,Sparks,TeleporterBeam,EnergyRibbon,LensFlare,Explosion}` in `pakchunk984-MJOLNIRVFX_P.{utoc,ucas,pak}`.
  - Added colocated deduplication, `filter_unplaced=True` origin `[0,0,0]` catalog pruning, and `MAX_EMITTERS_PER_MAP=48` cap across staging and Lua runtime (`test_niagara_fx.lua` passes).
- **Multi-Map Gen 4 `--remaster` Presets (`tools/level/remaster_auto.py`, `tools/level/test_remaster_auto.py`)**:
  - Added curated biome/remaster presets (`GEN4_ALPINE_SCENARIOS`, `GEN4_DESERT_SCENARIOS`, `GEN4_COASTAL_SCENARIOS`, `INDOOR_SCENARIOS`) covering Halo 4 (`halo4/maps/*.map`) and H2A (`groundhog/maps/*.map`) MP maps on disk and fixed `M_CE_EnvironmentTerrain` parent detection.
- **Wave 6 Verification Metrics**:
  - `cargo test --release -p blam-cache -p blam-cli -p blam-sim` (`114/114` lib unit tests + all integration crates passed, `0` failures); Python unit suites (`70/70` + `22/22` `OK`); `lua tools/tests/test_niagara_fx.lua` (`ok`); `cook.ps1` (`0` shader compiler errors).
  - Live Screen-2 (`1280x720`, `lua_errors=0`, `0` missing `/Game/MJOLNIR/VFX/NS_CE_*` log entries, clean `quit`): `L2A` (natural matte mountain horizon + frosted walls), `V4H` (natural terrain/rocks/sky + 9 WAVs), `BLG` (remaster sand/cliffs/rocks/decals intact).

### Wave 7 Final Sign-Off (Wwise Vorbis, Gen 4 Water/Skybox/VFX & 6-Era Verification)

Wave 7 closed the remaining audio/visual/runtime polish items on branch `work/converter_audit_batch6`:

- **Gen 4 Wwise Vorbis (`0xFFFF`) Decoding & Bounds Hardening (`crates/blam-cache/Cargo.toml`, `h4/sound.rs`, `h4/stage.rs`)**:
  - Added pure-Rust `ww2ogg` (`0.1`, embedded `aoTuV` + standard codebooks) and `lewton` (`0.10`) to decode `0xFFFF` Wwise Vorbis `.wem` streams -> Ogg -> 16-bit PCM WAV alongside `0x0001`/`0xFFFE`/`0x0003`/`0x0011`/`0x0002`, with checked HIRC Action bounds (`checked_mul`/`checked_add`), 64 MiB + file metadata size pre-check in `read_pck_slice_from_file`, and cached open `.pck` file handles.
  - Verified both live unit test (`optional_live_gen4_mcc_decodes_wwise_vorbis_pck_streams`) and full map conversion: **`V4H`** (`256` WAVs decoded, `0` Wwise Vorbis skipped, `256` UE5 `SoundWave`s imported) and **`L2A`** (`256` WAVs decoded, `0` Wwise Vorbis skipped, `256` UE5 `SoundWave`s imported).
- **Gen 4 Water (`V4H`) & Additive Skybox Cloud Cards (`L2A`) (`h4/stage.rs`, `tools/level/ce_material_spec.py`, `tools/level/test_ce_material_spec.py`)**:
  - Synthesizes a seamless 128x128 tangent-space normal map (`__gen4_water_ripple.png`) for Gen 4 `swat` water lacking bump maps, populates rich `h3_water` + `h3_scrolls` (`u: [1.0, rate], v: [1.0, rate]`), and falls back to `T_CE_WhiteCube` with sky-tinted `ReflTint` + `SunDir`/`SkyTint` defaults so `V4H` water surfaces route cleanly through `M_CE_H3Water` with shoreline foam and ripples.
  - Detects flat opaque alpha (`alpha >= 250`) on dark Gen 4 skybox cards (`fogpod_dark`, `cloudscroll`) via `png_alpha_is_flat` and promotes them to Additive blending (`framebuffer_blend_function = 3` / `M_CE_TransparentAddTwoSided`), eliminating `L2A`'s opaque black upper-left sky corner.
- **World-Placed Niagara VFX Emitters & UE4SS `FName` Fix (`h4/stage.rs`, `mods/MJOLNIRLevelLoader/Scripts/niagara_fx.lua`, `main.lua`, `tools/tests/test_niagara_fx.lua`)**:
  - Emits world-placed `vfx_descriptors` (`"world_placed": true`) from Gen 4 placed attachment blocks (`effe`/`prt3`/`beam`/`cntl`/`ltvl`) and iconic props (`man_cannon` -> `NS_CE_TeleporterBeam`, `fw_power_core`/`fusion_coil` -> `NS_CE_Sparks`, `waterfall` -> `NS_CE_Waterfall`): **`V4H`** staged `40` world-placed descriptors (`32` spawned, `0` skipped live), **`L2A`** staged `30` world-placed descriptors (`25` spawned, `0` skipped live).
  - Fixed UE4SS crash (`0x70` access violation in `SetVariableFloat` because `type(FName) ~= "function"` on UE4SS's callable userdata/table) using `pcall(FName, name)` + `IsValid()` / `pcall` guards around `SpawnSystemAtLocation` (`test_niagara_fx.lua` updated with callable-table `_G.FName` coverage).
- **Wave 7 Final Verification Metrics**:
  - Full 6-game MCC census (`mjolnir cache census`): **`163` file(s) seen, `12` resource-only skipped, `0` unreadable, `0` unidentified**; **`UNSUPPORTED BITMAPS: 0` (`100%` of inspected)** across all `151` playable maps (`halo1`: `19`, `halo2`: `26`, `halo2a`: `10`, `halo3`: `27`, `halo4`: `27`, `haloreach`: `42`), with only `1` approximated shader variant (`19` instances of `rmhg:soft_fade=on` in `halo3`).
  - Release Rust tests (`cargo test --release -p blam-cache -p blam-cli -p blam-sim`): **`439` passed, `0` failed, `1` pre-existing ignored** across 28 test suites (`blam-cache` `115` lib + `55` integration, `blam-cli` `91` + `3`, `blam-sim` `128` + `47`).
  - Python 5-module `tools/level` suite (`test_netgame_items`, `test_dual_path_ue5`, `test_remaster_auto`, `test_wave2_shaders_vfx`, `test_ce_material_spec`): **`72` passed (`OK`)**; `lua tools/tests/test_niagara_fx.lua`: **`ok`**.
  - Live Screen-2 (`1280x720`, `lua_errors=0`, `0` missing `/Game/MJOLNIR/VFX/NS_CE_*` logs, clean `quit`) across **all 6 eras**: `V4H` (Halo 4 Valhalla + river/lake + `32` Niagara emitters), `L2A` (H2A Lockout + additive mist skybox + `25` Niagara emitters), `SWD` (Reach Sword Base + `7` Niagara emitters), `ZBR` (Halo 3 Last Resort), `LCK` (Halo 2 Lockout), and `BLG` (Halo 1 Blood Gulch `--remaster`).

### Wave 8 Polish Sign-Off (Static World VFX, Prioritized Ambient Audio, Ocean Water, Exposure & Reach Gloss)

Wave 8 polished the final visual, audio, and gameplay details across `V4H`, `L2A`, `SWD`, and `BLG`:

- **Static-Only World VFX & Reach Placement (`crates/blam-cache/src/h4/stage.rs`, `reach/stage.rs`)**:
  - Added `is_static_world_vfx_socket` restricting static world VFX extraction to `scen|mach|bloc` and filtering dynamic vehicle/weapon sockets (`fx\running\`, `overheated`, `boost`, `headlight`, `muzzle`, `damage`, `death`, `impact`, `firing`, `brake`). `V4H` dropped from `119` emitters (eliminating beach vehicle-boost trails) to `13` clean world-placed man-cannon/objective emitters (`13` spawned, `0` skipped live).
  - Updated `reach/stage.rs` `build_placements` to emit world-placed VFX descriptors (`"world_placed": true`), pruning `SWD` from `897` unplaced origin-clustered emitters down to `1` clean world-placed grav-lift beam (`1` spawned, `0` skipped live).
- **Prioritized Ambient & Emitter Audio (`crates/blam-cache/src/h4/sound.rs`)**:
  - Scans all `0..=STRIDE_BSP_SOUND_PALETTE - 16` offsets for `LSND`, adds fallback selection for main outdoor/upper ambience (`amb_*ext_main`/`_ac_ext` and H2A `ambiance` loops) when cluster palettes lack explicit entries, and orders decoded WAV budget (`MAX_WAVS_PER_MAP = 256`) across 4 priority tiers (`emitters`/`background`/`background_zones` -> `amb_`/`environments`/`ambiance` -> remaining `loops` -> general `sounds`). Verified `V4H` (`sounds.background: 1` `amb_valhalla_ac_ext_main`) and `L2A` (`sounds.emitters: 18` `ca_loc_fx_power_core_lp_start`, etc.) both decode `256` WAVs with audible world audio.
- **Gen 4 Ocean Water (`WaveAmplitude` + `M_CE_Ocean` Opt-In), Sky Rim & Lighting/Weapons/Sculpture Polish (`tools/level/gen_ce_level.py`, `merge_ce_scene.py`, `ce_material_spec.py`, `mods/MJOLNIRLevelLoader/Scripts/main.lua`)**:
  - Fixed `apply_flux_water_hints` to emit dimensionless `M_CE_Ocean` `WaveAmplitude` (`0.15..0.55`), enabled `M_CE_Ocean` opt-in in `main.lua` (`ceWaterSlots`/`oceanSpec`/`waveAmplitude`) for horizontal `M_CE_H3Water` river/lake sheets while keeping waterfall slots on `M_CE_H3Water`, and added H4 `initial_drop_point` symmetric multiplayer weapon synthesis (`32` weapons on `V4H`).
  - Added single hemispherical sky dome horizon drop in `merge_ce_scene.py`, `stage_ir.lighting.atmosphere_ext` exposure/sky-leak lift (`L2A` `exposure_bias: 0.0`, `sky_leak: 0.45`, `below: [0.32, 0.36, 0.42]`; `SWD` `exposure_bias: -0.2`, `sky_leak: 0.40`), and glossy high-specular `h3_lighting` metallic/coat boost in `ce_material_spec.py` (`atrium_sculpture_child` `SurfaceMetal[0] = 0.45`, `Surface[0] = 0.75`).
  - Live Screen-2 (`1280x720`, `lua_errors=0`, `0` running game processes) verified cleanly across `V4H` (`V4H_wave8.png`, `V4H_wave8_river.png`), `L2A` (`L2A_wave8.png`, `L2A_wave8_exterior.png`), `SWD` (`SWD_wave8.png`), and `BLG` (`BLG_wave8.png`).

### Honest Remaining Architectural Exclusions

With Wwise Vorbis (`0xFFFF`) decoding resolved in Wave 7, only **one** intentional architectural boundary remains:
1. **`rmhg:soft_fade=on` (`SceneDepth` crash guard)**: Intentionally left un-wired (`1` distinct key / `19` instances in Halo 3 census) because `SceneDepth` on translucent masters crashes the 343-fork Campaign Evolved runtime on load.
