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
| **Bitmap Decoding** | **100.00%** across all 6 MCC titles (`285,756 / 285,756` inspected submaps, `0` unsupported formats, `151` audited `.map` files / `163` files total). |
| **Native Staging (`blam-cache`)** | All 6 MCC engines (`h1`, `h2`, `h3`, `reach`, `h4` covering H4 + H2A MP) stage into unified `stage_ir.json`, `placement.json`, and collision/render geometry. |
| **Single-BSP MP Baking (`blam-cli`, `blam-sbsp`)** | Automated `convert_ce_map.sh` builds 16-bit collision BSP + Havok MOPP, `RENDER_MODE=ue5` Lumen cells + shadow shells, `mjolnir level bake`, and registration containers. |
| **Stage 1 -> Stage 2 `--remaster` Bridge** | `tools/level/remaster_auto.py` + `upgrade_ce_map.py --auto` chain UE5 Landscape PBR, Nanite tessellated cliffs, cooked cladding, scenery swaps + rebuilt Havok collision, baked foliage/PCG, volumetric clouds, and haze in one command without breaking hub maps. |
| **Halo 2 / Halo 3 Dynamic Content** | `h2_machines.py` / `h2_door_machines.py` (turning wheels/gears/doors), `h2/props.rs` (physics props), H2/H3 grav lifts (`phantom.rs` + `lifts.lua`), H2/H3 `lsnd` ambient soundscapes, and `mjolnir sim load-staging` 60 Hz deterministic BVH verification. |
| **Live Screen-2 Visual Parity** | Verified live on `\\.\DISPLAY2` (`1600x900`) for `BGL` (H1 hub), `BLG` (H1 MCC `--remaster`), `ZAN` (H2 hub), `LCK` (H2 MCC), `RVW` (H3 MCC), and `SWD` (Reach MCC). |

---

## 2. Per-Game Parity Matrix

| Subsystem | H1 MCC | H2 MCC | H3 MCC | Reach MCC | H4 MCC | H2A MP |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Bitmaps (`bitm`) | Complete | Complete | Complete | Complete | Complete | Complete |
| Render Geometry & Normals | Complete | Complete | Complete | Complete | Complete | Complete |
| Collision (`sbsp`) Single-BSP | Complete | Complete | Complete | Complete (Gate 1 `G1.1`) | Complete (Gate 1 `G1.1`) | Complete (Gate 1 `G1.1`) |
| Multi-BSP & Zone Sets (`G1.2`) | Missing | Missing | Missing | Missing | Missing | Missing |
| Surface Physics / Breakables (`G1.3`) | Gate 1 (aliases/pack) | Gate 1 (aliases/pack) | Gate 1 (aliases/pack) | Gate 1 (aliases/pack) | Gate 1 (aliases/pack) | Gate 1 (aliases/pack) |
| Clusters / Portals / Weather (`G1.4`) | Partial | Partial | Missing | Missing | Missing | Missing |
| Original Pathfinding Import (`G1.5`) | Missing | Missing | Missing | Missing | Missing | Missing |
| Grav Lifts & Kill Volumes (`G2.1`) | N/A | Complete | Complete | Gate 1 (wired; live Gate 2) | Gate 1 (wired; live Gate 2) | Gate 1 (wired; live Gate 2) |
| MP Object Properties / Filters (`G2.2`) | Partial | Partial | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) |
| `.hsc` Script Translation (`G2.3`) | Partial | Missing | Decompile only | Missing | Missing | Missing |
| Campaign AI Squads & Zones (`G2.4`) | Missing | Missing | Missing | Missing | Missing | Missing |
| Cutscenes & Cameras (`G2.5`) | Missing | Missing | Missing | Missing | Missing | Missing |
| Physics Props / Breakables (`G3.1`) | N/A | Complete | Missing | Missing | Missing | Missing |
| Machines & Doors (`G3.2`) | Complete | Complete | Complete | Missing | Missing | Missing |
| Decorators -> Foliage/PCG (`G3.3`) | N/A | Complete | Complete | Missing | Missing | Missing |
| Custom `vehi`/`weap`/`bipd` (`G3.4`) | Manual | Substitute | Substitute | Substitute | Substitute | Substitute |
| `jmad`/`antr` Tag Decode (`G4.1`) | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) | Complete (Gate 1) |
| UE5 `SkeletalMesh` & `AnimSequence` (`G4.2`) | Missing | Missing | Missing | Missing | Missing | Missing |
| Shaders & Lightmaps (`G5.1`–`G5.4`) | Complete | Near-complete (`34`) | Deep (`4,644` opts) | Partial (`rmgl`/`rmhg` Gate 1; VMF `G5.3`) | Partial (`mat `, VMF) | Partial (`mat `, VMF) |
| UE5 `--remaster` Tuning (`G5.5`) | Verified | Verified | Gate 1 (4-layer splat; live Gate 2) | Gate 1 (tuning wired; live Gate 2) | Gate 1 (tuning wired; live Gate 2) | Gate 1 (tuning wired; live Gate 2) |
| Audio (`snd!`/`lsnd`/`snde`) (`G6.1`) | Missing | Complete | Complete | Missing | Missing | Missing |
| Niagara Particle VFX (`G6.2`) | Partial | Partial | Metadata only | Missing | Missing | Missing |
| `blam-sim` Coverage (`G7.1`–`G7.2`) | Offline 60 Hz | Offline 60 Hz | Offline 60 Hz | Missing | Missing | Missing |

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
6. **Live Screen-2 Verification Matrix (`\\.\DISPLAY2`, `no_focus: true`, clean `quit`)**:
   - **Baseline Regression Pair**: `BGL` (H1 hub) & `ZAN` (H2 hub) -> zero visual regressions.
   - **Remaster Targets**: `BLG` (H1 MCC), `RVW` (H3 MCC Valhalla), `SWD` (Reach MCC Sword Base), `LCK` (H2 MCC Lockout).
   - **Gen 4 Coverage**: `z11_valhalla.map` (H4 MCC) & `ca_lockout.map` (H2A MP).

---

## 6. Master Check-Off Progress Ledger

| Status | ID | Gap Summary | Wave | Track | Commit | Proof |
| :---: | :--- | :--- | :---: | :---: | :---: | :--- |
| `[x]` | `G1.1` | Auto-split oversized 32-bit `large_collision_bsp` (`>65k` nodes) | 1 | A | `0f680c68`, `932fb415` | Gate 1 PASS (`blam-sbsp` `73/73`, `blam-cli` `82 passed / 1 ignored` + live `cex_beaver_creek` `163,848`-node split/pack `1/1`; live Screen-2 bake in Wave 4) |
| `[x]` | `G1.2` | Multi-BSP & zone-set streaming for Campaign / BTB | 3 | A | `5d1e482c`, `63bf691c`, `27630b9a` | Gate 3 PASS (`blam-sbsp` `88/88`, `test_zonesets.lua` ok, `ConverterProofJudge` PASS, Screen-2 `BLG` `lua_errors=0`; live multi-BSP switch Wave 4) |
| `[x]` | `G1.3` | Exact surface physics/ladder materials & `breakable_surfaces` | 1 | A | `0f680c68`, `932fb415` | Gate 1 PASS (`blam-sbsp` `73/73` + examples check, `blam-cli` `82 passed / 1 ignored`, CU4 aliases & breakable pack; in-game shatter check Gate 2) |
| `[x]` | `G1.4` | BSP clusters, portals, `sound_environments` & `weather_polyhedra` | 2 | A | `d37ec82e`, `d57b07b8` | Gate 2 PASS (`blam-sbsp` + examples, `test_clusters.lua` ok, UE5 cook, `ConverterProofJudge` PASS, Screen-2 `BLG` `lua_errors=0`) |
| `[x]` | `G1.5` | Original BSP `pathfinding_data` import into navmesh | 3 | A | `5d1e482c`, `63bf691c`, `27630b9a` | Gate 3 PASS (`blam-sbsp` `88/88` import + fallback, `level_navmesh` `3/3`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.1` | Reach, H4 & H2A grav lifts, soft ceilings & kill/safe volumes | 1 | B | `561a6ce9`, `c9f445f9`, `932fb415` | Gate 1 PASS (`reach_mcc_reader` `5/5`, `gen4_h4_h2a_reader` `6/6`, `test_kill_floor` Lua `ok`, `test_dual_path_ue5` `13/13`; live Screen-2 lift impulse Gate 2) |
| `[x]` | `G2.2` | H3 / Reach / H4 `multiplayer_object_properties` & mode filters | 1 | D | `55d369a7`, `62baed02` | Gate 1 PASS (`mp_object_properties` `5/5`, `ir_and_regression` `10/10`, teleporter & mode-filter validation across H3/Reach/Gen4) |
| `[x]` | `G2.3` | H1 MCC, H2, Reach & H4 `.hsc` extraction & cross-game translation | 3 | D | `f9493c14`, `63bf691c` | Gate 3 PASS (`blam-hsc` `99/99`, `wave3_scripts_ai_cinematics` `4/4` live MCC, `mjolnir compile --translate`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.4` | Campaign AI squads, zones, areas, `character` & `point_sets` | 3 | D | `f9493c14`, `63bf691c` | Gate 3 PASS (`wave3_scripts_ai_cinematics` `4/4` live MCC across H1/H2/H3/Reach/H4, `blam-sim` `175/175`, `ConverterProofJudge` PASS) |
| `[x]` | `G2.5` | Cutscene camera points, recorded animations & cinematic lighting | 3 | D | `f9493c14`, `63bf691c`, `27630b9a` | Gate 3 PASS (`wave3_scripts_ai_cinematics` `4/4`, `test_cinematics.lua` ok, `ConverterProofJudge` PASS, Screen-2 `BLG` `lua_errors=0`; scripted camera shot Wave 4) |
| `[x]` | `G3.1` | Automated H3/Reach/H4/H2A physics props & breakable states | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` clean; multi-map runtime in Wave 4 matrix) |
| `[x]` | `G3.2` | Reach, H4 & H2A `mach`/`ctrl`/`device_groups` moving machines | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` clean; multi-map runtime in Wave 4 matrix) |
| `[x]` | `G3.3` | Reach, H4 & H2A `dctr` decorators -> UE5 baked foliage / PCG | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` `15 decor spawned / 54 baked`) |
| `[x]` | `G3.4` | Automated custom `vehi`/`weap`/`bipd`/`eqip`/`proj` synthesizer | 3 | C | `62c8cf74`, `63bf691c`, `27630b9a` | Gate 3 PASS (`newtag --spec-json` `2/2`, `h3::model` rig/markers `3/3`, `test_auto_object_pack.py` `5/5` across 5 classes, `ConverterProofJudge` PASS; live spawn Wave 4) |
| `[x]` | `G3.5` | Scenery damage states, permutations & attached light/FX markers | 2 | B | `3cffe1d0`, `d57b07b8` | Gate 2 PASS (`wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` clean; multi-map runtime in Wave 4 matrix) |
| `[x]` | `G4.1` | Decode H1 `antr`, Reach/H4/H2A `jmad` & H2/H3 node skin maps | 1 | C | `b2ed4567`, `62baed02`, `932fb415` | Gate 1 PASS (`anim_codecs` `8/8` live H1/H2/H3/Reach/H4/H2A, H2/H3/Reach/Gen4 `animation_graphs` & skin flags; UE5 `SkeletalMesh` cook in `G4.2`) |
| `[x]` | `G4.2` | UE5 `SkeletalMesh` + `AnimSequence` import & `anims.lua` playback | 2 | C | `2e01b0a0`, `d57b07b8` | Gate 2 PASS (`test_import_skinned_anims` `8/8`, `test_anims.lua` ok, UE5 cook ok, `ConverterProofJudge` PASS, Screen-2 `BLG` `lua_errors=0`) |
| `[x]` | `G4.3` | Automated `blam-jmad` retargeting bridge to CU4 `jmad` payloads | 3 | C | `62c8cf74`, `63bf691c` | Gate 3 PASS (`blam-jmad` `46/46` incl. `wave3_retarget` `2/2`, `mjolnir jmad retarget` `2/2`, `ConverterProofJudge` PASS) |
| `[x]` | `G5.1` | Reach `rmgl` glass/refraction & `rmhg` hologram full channels | 1 | E | `0f4fe435`, `62baed02`, `c9f445f9`, `932fb415` | Gate 1 PASS (`ce_material_spec` `2/2`, `test_dual_path_ue5` `13/13`, `ir_and_regression` `10/10`, `M_CE_ReachGlass` + fallback; UE5 cook & Screen-2 `SWD` Gate 2) |
| `[x]` | `G5.2` | H4 & H2A `mat `/`mats` full channels + lightmap UV transforms | 2 | E | `bf0007d3`, `d57b07b8` | Gate 2 PASS (`wave2_shaders_vfx` `5/5` + `3/3`, UE5 default+trial compile & `cook.ps1` `0` errs, census H4/H2A `0` unhandled; `z11_valhalla`/`ca_lockout` in Wave 4 matrix) |
| `[x]` | `G5.3` | Reach/Gen 4 Dual-VMF HLSL decode & `atgf`/`fogg`/`cfxs`/`skya` | 2 | E | `bf0007d3`, `d57b07b8` | Gate 2 PASS (`wave2_shaders_vfx` `5/5`, `0` HLSL/cook errs, `0` `soft_fade`/`SceneDepth`, `ConverterProofJudge` PASS) |
| `[x]` | `G5.4` | Remaining H3 (`4,644`) & H2 (`34`) specialized shader options | 2 | E | `bf0007d3`, `d57b07b8` | Gate 2 PASS (all-MCC `151`-map census `0` failed, H3=`21` & H2=`9` template keys remaining, `cook.ps1` `0` errs, `ConverterProofJudge` PASS) |
| `[x]` | `G5.5` | Multi-game `--remaster` 4-layer terrain splat & Reach/H4 tuning | 1 | E | `0f4fe435` | Gate 1 PASS (`test_remaster_auto` `14/14`, `test_dual_path_ue5` `13/13`; live Screen-2 `RVW` & `SWD` remaster Gate 2) |
| `[x]` | `G6.1` | H1 MCC, Reach, H4 & H2A audio extraction & cluster reverb | 2 | B | `3cffe1d0`, `d57b07b8`, `027690d7` | Gate 2 PASS (`h1_mcc_reader` `5/5`, `wave2_objects_audio` `7/7`, `ConverterProofJudge` PASS, Screen-2 `BLG` `lua_errors=0`) |
| `[x]` | `G6.2` | Parametric UE5 Niagara templates (`effe`/`prt3`/`beam`/`cntl`/`ltvl`) | 2 | E | `bf0007d3`, `d57b07b8`, `027690d7`, `cc3c4250` | Gate 2 PASS (`test_wave2_shaders_vfx` `3/3`, `test_niagara_fx.lua` ok, `ConverterProofJudge` PASS, Screen-2 `BLG` `17 placed / 0 failed`) |
| `[x]` | `G7.1` | Extend `mjolnir sim load-staging` across all 6 MCC engines | 2 | D | `f7d57a6b`, `d57b07b8` | Gate 2 PASS (`blam-sim` `160`, `blam-cli` `83` + `sim_six_engines` `1`, `ConverterProofJudge` PASS) |
| `[x]` | `G7.2` | Live runtime state sync bridge (`blam-sim` <-> Campaign Evolved) | 3 | D | `f9493c14`, `63bf691c` | Gate 3 PASS (`blam-sim` `175/175`, `wave3_live_sync` `2/2`, `test_sim_sync.mjs` `3/3`, `ConverterProofJudge` PASS, Screen-2 `BLG` `sim-sync` valid JSON; multi-actor parity matrix Wave 4) |
