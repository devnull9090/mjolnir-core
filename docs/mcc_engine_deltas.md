# MCC Multi-Game Engine Deltas & UE5 Conversion Architecture

| Field | Value |
|---|---|
| **Scope** | All 7 Master Chief Collection titles (Halo 1, Halo 2, Halo 3, Halo 3: ODST, Halo: Reach, Halo 4, Halo 2: Anniversary MP) plus classic Halo 1 PC/CE and Halo 2 builds |
| **Crates** | `crates/blam-cache` (`detect`, `h1`, `h2`, `h3`, `reach`, `h4`, `ir`), `crates/blam-sim`, `crates/blam-cli` (`mjolnir cache`, `mjolnir sim`) |
| **Pipeline** | `tools/level/convert_ce_map.sh`, `ce_material_spec.py`, `merge_ce_scene.py`, `gen_ce_level.py`, `upgrade_ce_map.py`, `unreal/MJOLNIRMaterials/Scripts/` |
| **Target Engine** | Halo: Campaign Evolved (UE5 renderer + Reach-descended Blam simulation DLL) |
| **Status** | M1–M5 shipped — native readers across all 6 MCC titles (H1/H2/H3/Reach/H4/H2A MP), full native stagers for H1/H2/H3 MCC, dual-path UE5 fidelity (`--render-mode ue5`, 4-layer terrain normals, PBR/Lumen/PCG/Flux), and `mjolnir sim load-staging` deterministic `SimulationWorld` bridge |

## Overview

The Master Chief Collection ships seven distinct generations of the Blam engine
on PC, every one writing cache version `13` into its `.map` header while using
different virtual memory models, compression schemes, tag tables, shader
pipelines, lightmap encodings, atmosphere systems, and audio containers. The
conversion pipeline in `tools/level/` converts maps from multiple Halo titles
into playable Halo: Campaign Evolved levels by routing each game through a
common staging directory.

Adding new titles (native Halo 1 MCC, Halo: Reach, Halo 4, Halo 2: Anniversary
MP) or deepening UE5 visual fidelity (blended terrain normals, PBR materials,
Lumen GI, offline PCG foliage/decorators, Fluid Flux water, skeletal
animations) without breaking already-working Halo 1, Halo 2, and Halo 3
conversions requires two things:

1. **Exact engine delta tables** measured directly on shipped MCC binaries and
   cache files so each title's container, addressing, and tag semantics are
   explicit rather than guessed.
2. **A typed dual-path Intermediate Representation (`stage_ir.json`)** in
   `crates/blam-cache/src/ir/` that preserves the faithful classic look by
   default while carrying structured opt-in hints for UE5 PBR, Lumen, PCG, and
   Fluid Flux upgrades—paired with a cross-game validator (`mjolnir cache
   validate`) that catches schema drift before it breaks another game.

Every claim below carries the repository's evidence labels: **data** (measured
directly on shipped MCC binaries or cache files), **traced** (read from
disassembled engine code in existing articles), **live** (observed in game), or
**inferred** (deduced from adjacent verified builds).

---

## 1. Unified MCC Game DLL Plugin ABI

All six installed MCC PC game modules expose the identical three-export host
plugin boundary `[data]`:

- `CreateGameEngine`
- `CreateDataAccess`
- `SetLibrarySettings`

The host loads each title's DLL on demand through those three exports; any
additional exports are middleware runtimes linked inside that specific title's
module:

| Game folder | DLL | Total exports | Non-ABI exports | Companion asset / resource files `[data]` |
|---|---|---:|---|---|
| `halo1` | `halo1.dll` | 21 | 18 Scaleform GFx (`Scaleform::*`) | `maps/bitmaps.map` (185 MB), FMOD `.fsb`, Saber `prebuild/paks/*.s3dpak` & `.ipak` (Anniversary visuals), `.sdc` shader cache |
| `halo2` | `halo2.dll` | 5 | 2 error helpers (`apGpfSetExceptionInfo`, `apShowErrorDllCall`) | `h2_maps_win64_dx11/shared.map`, `textures.dat`, DX11 `.sdc` shader cache, `.bin` game variants |
| `halo3` | `halo3.dll` | 3 | none | `maps/shared.map` (936 MB), FMOD `fmod/pc/*.fsb`, `.mvar` map variants, `.mapinfo` |
| `halo3odst` | `halo3odst.dll` | — | — | Shares Gen 3A cache/resource layout with `halo3` `[inferred]` |
| `haloreach` | `haloreach.dll` | 3 | none | `maps/shared.map` (364 MB), `maps/campaign.map` (447 MB), FMOD `fmod/pc/*.fsb`, `.mvar`, `.mapinfo` |
| `halo4` | `halo4.dll` | 223 | 220 Wwise `AK::*` runtime exports | `maps/shared.map` (571 MB), `maps/campaign.map` (293 MB), Wwise `sound/pc/*.pck`, `.mvar`, `.mapinfo` |
| `groundhog` (H2A MP) | `groundhog.dll` | 223 | 220 Wwise `AK::*` runtime exports (identical set to `halo4.dll`) | Wwise `sound/pc/*.pck`, `.mvar`, `.mapinfo`, self-contained per-map resource pages |

**Key architectural fact `[data]`:** Halo 2: Anniversary multiplayer
(`groundhog`) is **not** a Halo 2 (Gen 2) derivative. Its DLL exports, cache
header offsets, tag group table (`261` groups), `mat`/`mats`/`rmla` shader
stack, Wwise `.pck`/`sbnk` audio system, and split `hsdt`/`hscn` HaloScript
containers are identical to Halo 4 (Gen 4).

---

## 2. Cache Header, Addressing & Tag Index Deltas

Every Halo `.map` starts with `head` (`daeh` little-endian) at `+0x00`, a
32-bit version at `+0x04`, recorded file size at `+0x08`, and ends its header
with `foot` (`toof`) four bytes before `header_size` `[data]`. In MCC, every
title writes version `13` and places its game index in the low byte of `+0x0C`.

### Header layout across all 9 supported profiles

| Profile | Version | `0x0C` | Header size | Body | Build string | Map name | Scenario path | Virtual base | Index header | Section masks / table | Index header size & `tags` magic |
|---|---:|---|---:|---|---|---|---|---|---|---|---|
| **Halo 1 Classic** (Xbox/PC/CE) | 5 / 7 / 609 | `0` | `0x800` | Uncompressed | `0x40` | `0x20` | none | fixed `0x40440000` (PC/CE) | file off `@ 0x10` | none (flat meta) | `0x28` B (`sgat @ +0x24`) `[data]` |
| **Halo 1 MCC** | 13 | `0x000` | `0x800` | Uncompressed | `0x40` (`01.03.43.0000`) | `0x20` | none | fixed **`0x50000000`** `[data]` | file off `@ 0x10` | none (flat meta) | `0x28` B (`sgat @ +0x24`) `[data]` |
| **Halo 2 Classic** (Xbox/Vista) | 8 | `0` | `0x800` | Uncompressed | `0x120` | `0x20` | none | meta off `@ 0x10` | meta off `@ 0x10` | flat tag/raw blocks | `0x20` B (`sgat @ +0x1C`) `[inferred]` |
| **Halo 2 MCC** | 13 | `0x201` | `0x380` | **zlib chunks** (`0x308..0x318`: size `@ 0x308`, table `@ 0x310`, count `@ 0x314`) | `0x90` | `0xB0` | `0xD0` | mask `@ 0x2D0` | meta off `@ 0x10` | flat tag/raw blocks (`0x2D4`, `0x2F0`) | `0x20` B (`sgat @ +0x1C`) `[data]` |
| **Halo 3 MCC** | 13 | `0x202` | `0x4000` | Uncompressed | `0xA0` | `0xC0` | `0xE0` | `u64 @ 0x2E0` | `u64 VA @ 0x2E8` | `0x4CC` masks / `0x4DC` sections | `0x48` B (`sgat @ +0x44`) `[data]` |
| **Halo 3: ODST MCC** | 13 | `0x205` | `0x4000` | Uncompressed | `0xA0` | `0xC0` | `0xE0` | `u64 @ 0x2E0` | `u64 VA @ 0x2E8` | `0x4CC` masks / `0x4DC` sections | `0x48` B (`sgat @ +0x44`) `[inferred]` |
| **Halo: Reach MCC** | 13 | `0x206` | `0xA000` | Uncompressed | `0xA0` | `0xC0` | `0xE0` | `u64 @ 0x2E0` | `u64 VA @ 0x2E8` | `0x4CC` masks / `0x4DC` sections | **`0x4C` B (`sgat @ +0x48`)** `[data]` |
| **Halo 4 MCC** | 13 | `0x203` | `0x1E000` | Uncompressed | `0x98` | `0xB8` | `0xD8` | `u64 @ 0x2D8` | `u64 VA @ 0x2E0` | `0x4C4` masks / `0x4D4` sections | **`0x4C` B (`sgat @ +0x48`)** `[data]` |
| **H2A MP MCC (`groundhog`)** | 13 | `0x204` | `0x1E000` | Uncompressed | `0x98` | `0xB8` | `0xD8` | `u64 @ 0x2D8` | `u64 VA @ 0x2E0` | `0x4C4` masks / `0x4D4` sections | **`0x4C` B (`sgat @ +0x48`)** `[data]` |

### Five critical addressing and layout facts verified on live `.map` binaries `[data]`

1. **Why retail Halo 1 MCC fails in `halo2ue`:** On retail MCC `bloodgulch.map`
   (`idx_off = 0x88FC8C`, `meta_sz = 0x5C0228`, `2,425` tags across `59`
   groups), the first word of the tag index (`tag_array_va`) is `0x50000028`,
   yielding a virtual base of **`0x50000000`** instead of Halo 1 PC/CE's
   `0x40440000`. A native `blam-cache` Gen 1 reader resolves this automatically
   by computing `virtual_base = tag_array_va - 0x28`.
2. **Halo 3 and Halo: Reach share identical header field offsets:** Despite
   Reach expanding its header from `0x4000` to `0xA000`, every field offset
   (`0x20..0x44` debug tables, `0xA0`/`0xC0`/`0xE0` strings, `0x2E0`/`0x2E8`
   base & index VA, `0x300` partitions, `0x4CC`/`0x4DC` section masks & table)
   matches Halo 3 byte-for-byte. Only the tag index header grows by 4 bytes
   (`0x48` → `0x4C`, shifting the `sgat` sentinel from `+0x44` to `+0x48`).
3. **Halo 4 and H2A MP share identical header field offsets:** Both use a
   `0x1E000`-byte header with every field from `build_string` onward shifted by
   `-0x08` relative to Halo 3 / Reach (`0x98`/`0xB8`/`0xD8`, `0x2D8`/`0x2E0`,
   `0x4C4`/`0x4D4`), `0x4C`-byte index header (`sgat @ +0x48`), and `261` tag
   groups.
4. **Compressed tag pointers in Gen 3 and Gen 4:** Inside tag bodies, block
   pointers and data references are 32-bit values storing shifted addresses
   (`pointer_base = 0x1_8000_0000 - tag_section_size` in Reach, Halo 4, and H2A
   MP `[data]`). Decoding computes
   `file_offset = ((ptr as u64) << 2) - pointer_base + tag_section_file_offset`.
   By contrast, Halo: Campaign Evolved's runtime simulation (`HaloSimulation_tag_release.dll`)
   decodes 32-bit offsets through a 16-segment pre-biased table
   `g_tag_segments[x >> 28] + x * 4` ([engine_level_and_tags.md](engine_level_and_tags.md) `[traced]`).
5. **Gen 3B (Reach) and Gen 4 (Halo 4 / H2A MP) resource & tag layout deltas `[data]`:**
   - **Reach `play`/`zone` & `bitm`:** `play` segments at `+0x3C` (stride `0x10`,
     2-tier primary/secondary), `zone` resources at `+0x64`, `zone` control blob
     at `+0x154`, `bitm` submaps at `+0x7C` (stride `0x38`), hardware handles at
     `+0xA8` (stride `8`), and `bitmap_texture_interop_resource` data fixup at
     `+0x0C` with `dxgi_format` at `+0x34`.
   - **Gen 4 `play`/`zone` 3-tier streaming:** Gen 4 expands `play` segments at
     `+0x30` to stride **`0x18`** (`offsets: [u32; 3] @ +0x00`, `pages: [u16; 3] @ +0x0C`)
     for **3 streaming tiers** (`Primary` low-res shared page `0x4000_0000`,
     `Secondary` mid-res `0x8000_0000`, `Tertiary` top-mip `0x6000_0000`).
     `zone` resources sit at `+0x58` (stride `0x44`, control-offset table at
     `+0x38`, control blob at `+0x154`), and `bitmap_texture_interop_resource`
     (`0x5C` B) places `width/height` at `+0x3C` and `dxgi_format` at `+0x4C`.
   - **Gen 4 `mat ` & `scnr` placement delta:** Unified `mat ` tags bind `mats`
     at `+0x00` and a postprocess block at `+0x1C` (`+0x00` `0x18`-byte `bitm`
     bindings, `+0x0C` float4 constants). `scnr` object palettes (`+0x15C..+0x240`)
     use bare 16-byte tagrefs; `sbsp` entries (`+0xA4`) have stride `0x150` with
     bounds at `sbsp + 0x10C`; placement structs grow by **`+4` bytes** from
     Halo 4 (`0x17C` scenery, `0x180` vehicles, `0x170` weapons) to H2A MP
     (`0x180` scenery, `0x184` vehicles, `0x174` weapons).

### Live tag-table census on installed MCC maps `[data]`

| Map | Profile | Tag groups | Total tags | Notable shader / world / script tag counts |
|---|---|---:|---:|---|
| `halo1/maps/bloodgulch.map` | Halo 1 MCC | 59 | 2,425 | `soso`: 117, `schi`: 29, `sotr`: 26, `mod2`: 70, `antr`: 22, `deca`: 38, `bitm`: 462, `snd!`: 333 |
| `halo3/maps/guardian.map` | Halo 3 MCC | 183 | 10,403 | `rmsh`: 890, `rmtr`: 6, `rmhg`: 41, `rmd `: 11, `rmt2`: 348, `Lbsp`: 1, `skya`: 1, `cfxs`: 2, `dctr`: 4, `decs`: 161, `ltvl`: 29, `jmad`: 92 |
| `haloreach/maps/20_sword_slayer.map` | Reach MCC | 235 | 10,462 | `rmsh`: 712, `rmtr`: 9, `rmhg`: 82, `rmgl`: 3, `rmfl`: 1, `rmw `: 1, `rmbl`: 96, `rmss`: 7, `sbsp`: 3, `Lbsp`: 3, `atgf`: 1, `fogg`: 1, `ssao`: 1, `jmad`: 87 |
| `haloreach/maps/forge_halo.map` | Reach MCC | 235 | 15,238 | `rmsh`: 1,046, `rmtr`: 39, `rmhg`: 95, `rmw `: 4, `rmfl`: 5, `rmgl`: 1, `rmcs`: 2, `sbsp`: 2, `Lbsp`: 2, `mode`: 599, `coll`: 560, `jmad`: 136 |
| `halo4/maps/z11_valhalla.map` | Halo 4 MCC | 261 | 18,727 | **`mat `**: 903, **`mats`**: 290, **`rmla`**: 5, `rmbl`: 128, `Lbsp`: 2, `atgf`: 1, `fogg`: 1, `ssao`: 1, `dctr`: 8, `decs`: 320, `sbnk`: 278, `hsdt`: 2, `hscn`: 1, `hsc*`: 24 |
| `groundhog/maps/ca_ascension.map` | H2A MP MCC | 261 | 17,466 | **`mat `**: 605, **`mats`**: 294, **`rmla`**: 139, `rmbl`: 129, `Lbsp`: 1, `atgf`: 1, `fogg`: 1, `ssao`: 1, `dctr`: 3, `decs`: 236, `sbnk`: 277, `hsdt`: 2, `hscn`: 1, `hsc*`: 23 |

---

## 3. Subsystem Tag Deltas & Dual-Path UE5 Mapping

Each Blam generation evolved its rendering and world tags substantially. The
tables below map each subsystem across generations to both the **Classic
Faithful** UE5 path (default, reproducing original look) and the **UE5
Enhanced** path (opt-in PBR, Lumen GI, offline PCG, and Fluid Flux water).

### 3.1 Shaders, Materials & Blended Terrain

| Generation | Native shader tags | Parameter discovery | Blended terrain | Classic UE5 master | Opt-in UE5 PBR / Enhanced target |
|---|---|---|---|---|---|
| **Gen 1 (H1)** | `senv`, `soso`, `schi`, `scex`, `sgla`, `swat`, `spla`, `smet`, `sotr` | Fixed struct fields per shader class | `senv` primary + secondary detail blended by base alpha, plus micro detail | `M_CE_Environment*`, `M_CE_Transparent*`, `M_CE_Glass*`, `M_CE_Water*` | `M_CE_GroundPBR` / `M_CE_PropLit` / `M_CE_CliffPBR` with roughness derived from specular/gloss & normal scale |
| **Gen 2 (H2)** | Unified `shad` + `141` `stem` templates | **Names stripped in MCC** — positional bitmap/constant slots per template name (`crates/blam-cache/src/h2/render.rs`) | `tex_detail_blend` / `tex_bump_detail_blend*` (2–3 details via base alpha) | `M_CE_Environment*`, `M_H2_PlasmaAlpha`, `M_H2_Billboard`, `M_CE_Transparent*` | Same PBR master family + per-template bump/specular/emissive extraction |
| **Gen 3A (H3 / ODST)** | `rmsh`, `rmtr`, `rmhg`, `rmw `, `rmd `, `rmfl`, `rmcs`, `rmt2`, `rmdf`, `rmop` | Named parameters preserved via `rmdf`/`rmt2` | `rmtr`: 4 RGBA-weighted materials (`base_map_m_0..3`, `detail_map_m_0..3`, `bump_map_m_0..3`, per-layer specular) | `M_CE_Environment*`, **`M_CE_EnvironmentTerrain`**, `M_CE_H3Plasma`, `M_CE_H3Holo`, `M_CE_LightVolume`, `M_CE_H3Particle` | `M_CE_EnvironmentTerrain` 4-layer per-layer bump & detail bump blending (`Bump0..3`, `TERRAIN_BUMP_CODE`) + opt-in PBR metallic/roughness derived from Cook-Torrance/two-lobe Phong |
| **Gen 3B (Reach)** | All Gen 3A + `rmgl` (glass), `rmss` (screen), `rmbl` (black) | Named parameters (`rmdf`/`rmt2`) | `rmtr` 4-layer terrain (up to 39 per map on `forge_halo`) | Same Gen 3 masters + `M_CE_Glass*` for `rmgl` | Same PBR terrain & prop masters; `rmss` screen shaders → emissive dynamic material |
| **Gen 4 (H4 / H2A)** | Unified **`mat `** + **`mats`** (material shader) + **`rmla`** (layered material) | Compiled material shader (`mats`) parameter tables + `rmla` layer stacks | `rmla` / `mat ` layered terrain (`139 rmla` on Zenith) | Project `mat `/`rmla` onto `M_CE_Environment*` / `M_CE_EnvironmentTerrain` | Direct PBR mapping (`mat ` parameters already carry albedo, normal, roughness/specular, metallic/fresnel, emissive) |

### 3.2 Textures & Bitmaps (`bitm`)

- **Linear vs. sRGB color space `[data]`:** Halo 3/Reach tag bitmap curve `3`
  (`CURVE_LINEAR`) stores linear light; color parameters (`base_map*`,
  non-bump `detail_map*`) must be sRGB-encoded when fed into sRGB UE5 samplers,
  and detail maps carry a `2^2.2` neutral-point shift (`0.218` linear ≈ `0.5`
  sRGB) so neutral detail does not darken surfaces to 20%.
- **Pre-faded detail mip chains `[data]`:** Gen 1–3 detail and detail-bump
  bitmaps (`FADED_USAGES = [3, 4]` in Halo 3) fade lower mips toward neutral
  grey (`0.5`) so high-frequency repeats do not turn into noisy grids at a
  distance. Staging writes a `.dds` mip-chain sidecar beside the `.png` so UE5
  imports the original mip pyramid verbatim.
- **Cubemap face ordering `[data]`:** MCC Halo 2 and Halo 3 store faces in
  `(+X, +Y, -X, -Y, +Z, -Z)` order; UE5 `TextureCube` / D3D DDS expects
  `(+X, -X, +Y, -Y, +Z, -Z)` (indices `[0, 2, 1, 3, 4, 5]`).
- **Compression formats:** BC1/BC2/BC3 (DXT1/3/5), BC5/DXN (tangent-space
  two-channel normals reconstructing `z = sqrt(max(0, 1 - x^2 - y^2))`), plus
  BC6H/BC7 and R8G8 signed wave-slope arrays in Gen 3/4.

### 3.3 Lighting, Sky, Atmosphere, Fog & Lumen

| Aspect | Gen 1 (H1) | Gen 2 (H2) | Gen 3A (H3 / ODST) | Gen 3B (Reach) | Gen 4 (H4 / H2A) |
|---|---|---|---|---|---|
| **Baked lightmaps** | Raw CE pages (`light_scale = 256`) | `ltmp` half-scale (`LIGHTMAP_GAIN = 2.0`) + vertex-lit instances | `sLdT`/`Lbsp` 2nd-order SH (`h3_lightmap_0`, `h3_dominant_0`, `h3_intensity_0`, `h3_vertex_*`, binary `.probes`), shoulder exposure `0.6` | `sLdT`/`Lbsp` multi-BSP SH lightmaps + per-vertex instances | `sLdT`/`Lbsp` directional lightmaps + light probes |
| **Sky & atmosphere** | `sky ` backdrop dome (camera-locked) + `fog ` planes (`indoor_fog`/`outdoor_fog`) | `sky ` model + `fpch` planar fog + cluster bounds | World-scale sky model (`world_scale = 1.0`, 200-sample `SkyLight` SH probe) + `skya` + `cfxs` camera exposure | World-scale sky + `skya` + `atgf` (atmosphere globals) + `fogg` + `cfxs` + `ssao` | World-scale sky + `atgf` + `fogg` + `cfxs` + `ssao` |
| **Classic UE5 path** | Direct lightmap pages + CE fog params | Doubled lightmaps + planar fog volumes | 6-page SH/dominant/intensity + `.probes` + H3 exposure/haze params | Same SH lightmap + atmosphere/haze masters | Directional lightmap + exposure/haze masters |
| **Opt-in Lumen path** | Derive `DirectionalLight` + `SkyLight` cubemap + `lumen_cells` / `shadow_shell` (`upgrade_ce_map.py`) | Same + cluster bounds → `lumen_cells` | Reuse `skya` sun, `SkyLight` 200-sample dome / averaged level cube, and `cfxs` exposure as UE5 Lumen + `PostProcessVolume` | Same + `atgf` scattering & `ssao` directly to UE5 `SkyAtmosphere` + `ExponentialHeightFog` | Same + native PBR surface cache material responses |

### 3.4 Water, Decorators/PCG, Decals, Animations, Audio & Scripts

| Subsystem | Gen 1 | Gen 2 | Gen 3A/3B | Gen 4 | Classic UE5 Path | Opt-in UE5 Enhanced Path |
|---|---|---|---|---|---|---|
| **Water** | `swat` animated ripples + reflection cube | `water_pool*` / `waves` | `rmw ` (wave slope array + vertex displacement `wave_height`) + `rmcs` waterfalls | `mat ` water shaders | `M_CE_Water*` / `swat` | Fluid Flux (`mjolnir-flux-v2` / `M_CE_Ocean`) seeded from `WaterFluxSpec` (bounds, wave height, scroll velocity, tint) |
| **Decorators / Foliage** | Scenery / `senv` | `DECR` (models + decal quads/sprite cards) | `dctr` clustered decorator sets + `rmfl` foliage | `dctr` + `mat ` foliage | Static merged meshes + `M_H2_Billboard` cards | Offline Editor PCG (`MjolnirPCGLibrary::generate_points` → provenance-locked HISM / Landscape Grass) via `PcgScatterHint` |
| **Decals** | `deca` / `schi` bit 1 | Flat yaw/pitch quads in `placement.json["decals"]` | `decs` + `rmd ` projected decals (`left`, `up`, `cull_angle`, `clamp_angle`, `same_material_only`) | `decs` + `mat ` decals | Baked/projected mesh quads (`h3decal`) | Native UE5 `UDecalComponent` (deferred normal/roughness/albedo blend) |
| **Animations & Devices** | `antr` + `mod2` nodes, `mach`/`ctrl` | `jmad` + `mode` skeletons, `h2_door`/`h2_motion` with `anchor: "rest"`, `device_groups` | `jmad` (codecs `0..=9`), `h2_door`/`h2_motion` with `anchor: "rest"`, `h3_device_groups` | `jmad` + `mode` skeletons | Rigid/rest-pose + `h2_door` motion curves | `M_CE_*_Skinned` masters + `blam-jmad` / `blam-sim` skeleton pose evaluation ([engine_animation.md](engine_animation.md)) |
| **Collision** | `sbsp` collision BSP + `coll` (`ce_pc_v7`) | `sbsp` 16-bit tables widened to `ce_pc_v7` + baked instances + `coll`/`phmo` | `sbsp` collision resource widened + baked instances + `coll`-only | Same Gen 3 resource model | Single `ce_pc_v7` BSP `.bin` + 29 `GAME_MATERIALS` | Identical — simulation requires `ce_pc_v7` collision BSP |
| **Audio** | ADPCM / Ogg (`snd!`) | Opus / ADPCM (`snd!`) | FMOD FSB5 (`snd!`) | Wwise `.pck` + `sbnk` (`snd!`) | `sounds_out/sounds.json` → runtime mixer | Direct Wwise bank/event mapping for Gen 4 (`sbnk`) |
| **Scripts** | Inline `scnr` HaloScript | Inline `scnr` HaloScript | Inline `scnr` HaloScript | Split `hsdt` + `hscn` + `hsc*` | Ignored or manually ported | `blam-hsc` → `blam-sim` `HsVm` (`mjolnir sim`) |

---

## 4. Known Legacy Staging Divergences

Auditing the existing Halo 1 (`halo2ue`), Halo 2 (`h2::stage`), and Halo 3
(`h3::stage`) staging contracts revealed seven concrete points where per-game
assumptions leaked into untyped JSON files `[data]`:

1. **`manifest.json` shape drift:** Halo 1 omits `"source"`; Halo 3 hardcodes
   `"models": []` and `"map_type": "Multiplayer"`, and `h3/stage.rs` writes
   top-level `placement.json` array lengths (`entries`, `player_starts`, ...)
   into `placements.counts` instead of per-entry-kind counts as Halo 2 does.
2. **Three incompatible fog/atmosphere schemas:** Halo 1 `fog.json` stores
   `planes[].clusters` as an integer count plus `indoor_fog`/`weather`; Halo 2
   `fog.json` nests `clusters`, `cluster_bounds`, and `leaf_clusters` inside
   `planes[]`; Halo 3 writes no `fog.json` and instead embeds
   `h3_atmosphere`/`h3_atmospheres`/`h3_camera` inside the sky entry of
   `placement.json`.
3. **Three incompatible lightmap/exposure encodings:** Halo 1 raw pages
   (`light_scale = 256`), Halo 2 doubled pages (`LIGHTMAP_GAIN = 2.0`), and
   Halo 3 six-page SH/dominant/intensity + binary `.probes` + shoulder
   constants (`EXPOSURE = 0.6`, `PAGE_HEADROOM = 0.8660254`,
   `INTENSITY_HEADROOM = 4.0`, master `H3_LIGHT_SCALE = 256.0` vs. Unreal sun
   `H3_UNREAL_LIGHT_SCALE = 16.0`).
4. **Three incompatible decal pipelines:** Halo 1 `schi` flag bit 1, Halo 2
   flat yaw/pitch quads, and Halo 3 projected decals synthesized during
   `merge_ce_scene.py`.
5. **Overloaded vertex attributes & in-place staging mutations:** `TEXCOORD_2` /
   `TEXCOORD_3` multiplex billboard UVs and Halo 3 per-vertex RGB light via a
   magic sentinel (`uv3.y == 2.0`); `_INCIDENT` is reused for shade direction;
   `merge_ce_scene.py` and `ce_material_spec.py` mutate `staging/textures/` in
   place.
6. **Game-prefixed key leakage:** Halo 3 reuses `h2_material`, `h2_device`,
   `h2_motion`, and `h2_door` (with Halo 2's `anchor: "rest"`) while adding `h3_device_groups`,
   and `h3_sounds`; Halo 1 uses `kind: "machine"` + `JOINTS_0` +
   `starting_equipment.json` sidecar vs. Halo 2/3 `kind: "scenery"` + `_NODE` +
   inline `starting_equipment`.
7. **Audio & collision schema mismatches:** `sounds.json` uses numeric `u8`
   compression codes in Halo 1/2 vs. `"fsb5_vorbis"` strings in Halo 3; Halo 1
   uses numeric `material_type` while Halo 2/3 resolve global material names
   onto the 29 `GAME_MATERIALS`.

---

## 5. Typed Dual-Path IR & Cross-Game Guardrails

To eliminate silent regressions without breaking a single existing `tools/level/`
script, `crates/blam-cache/src/ir/` introduces a versioned, strongly typed
intermediate representation (`stage_ir.json`, schema version `1`) written
alongside the existing legacy staging files:

- **`ir::games`**: Defines `EngineProfile` across all 9 cache variants
  (`Halo1Classic`, `Halo1Mcc`, `Halo2Classic`, `Halo2Mcc`, `Halo3Mcc`,
  `Halo3OdstMcc`, `HaloReachMcc`, `Halo4Mcc`, `Halo2AnniversaryMcc`), complete
  with verified `HeaderLayoutSpec` byte offsets and a `GameCapabilities` matrix
  (shader family, lightmap encoding, atmosphere/fog family,
  water/decorator/decal/audio/script support, and current staging readiness).
- **`ir::materials`**: Defines dual-path `MaterialIr`:
  - `classic: ClassicShaderProjection` — lossless representation of CE/H2/H3
    classic shaders (including 4-layer `TerrainLayerIr` with **per-layer bump
    and detail bump** slots consumed by `ce_material_spec.py` /
    `build_ce_materials.py`, two-lobe Phong
    `H3TwoLobePhongIr`, parallax, plasma, hologram, glass, water, decal, and UV
    scroll animations).
  - `pbr: Ue5PbrHints` — deterministic, opt-in UE5 PBR/Lumen/Fluid Flux hints
    derived from each shader's physical parameters (roughness from Cook-Torrance
    or Phong power `sqrt(2 / (p + 2))`, metallic/specular/emissive HDR scale,
    blend mode, Lumen surface cache policy, and `WaterFluxSpec`).
- **`ir::scene`**: Unifies BSP/model inventory, lighting/exposure/probes,
  Lumen bridge hints, fog/atmosphere, decorators (`PcgScatterHint`), decals
  (`DecalSummaryIr`: billboard quads vs. projected surfaces),
  placements/devices/rigs, and audio.
- **`ir::legacy`**: Losslessly builds a `StagedLevelIr` from any H1 (`halo2ue`),
  H2 (`h2::stage`), or H3 (`h3::stage`) staging directory, and emits
  `stage_ir.json` automatically during `mjolnir cache stage` without changing
  any byte of `manifest.json`, `materials.json`, or `placement.json`.
- **`ir::validate`**: Enforces cross-game invariants on both `StagedLevelIr`
  and legacy staging directories (`CoordinateContract`, finite world bounds,
  valid `GAME_MATERIALS`, existing referenced textures/glTFs/collision files,
  PBR parameter ranges, terrain layer weights, and game-specific rules).

### CLI commands

```bash
# Inspect any MCC/classic .map header + GameCapabilities (including live Reach/H4/H2A tag/material/script summaries), or a staged directory's stage_ir.json
mjolnir cache inspect path/to/map_or_staging [--json]

# List tags from any of the 6 MCC titles (Halo 1, Halo 2, Halo 3, Reach, Halo 4, H2A MP) or Halo 1 Classic
mjolnir cache tags path/to/map.map [--group mat] [--all]

# Stage an MCC Halo 1, Halo 2, or Halo 3 map (emits legacy staging files + typed stage_ir.json)
mjolnir cache stage path/to/map.map --out path/to/staging

# Validate a staging directory (legacy files + stage_ir.json) as a regression gate
mjolnir cache validate path/to/staging [--strict] [--json]

# Load a staged map (stage_ir.json + placement.json + bsp/collision_*.bin) into blam-sim::SimulationWorld
mjolnir sim load-staging path/to/staging --ticks 60 --verify-determinism [--json]
```

### Non-negotiable rules for adding or upgrading any game stager

1. **Zero legacy breakage:** Existing `manifest.json`, `materials.json`,
   `placement.json`, `fog.json`, and `bsp/` outputs for Halo 1, Halo 2, and
   Halo 3 must continue passing `mjolnir cache validate --strict`.
2. **Coordinate contract is invariant:** Halo world units (`1 wu = 3.048 m`),
   glTF meters `+Y` up `(x, z, -y) * 3.048`, Unreal cm `(x, -y, z) * 304.8`,
   `yaw_ue_deg = -degrees(yaw_halo)`.
3. **All collision materials resolve to the 29 shipped `GAME_MATERIALS`:**
   Never emit unmapped game-specific material names into `collision_0.json`.
4. **Dual-path separation:** Classic faithful parameters stay lossless in
   `classic`; UE5 PBR, Lumen, PCG, and Fluid Flux upgrades live in explicit
   opt-in structures (`pbr`, `lumen`, `pcg`, `water_flux`) gated by
   `RenderTargetMode`.
5. **No silent loss of per-layer shader data:** Terrain layers retain per-layer
   base, detail, bump, detail-bump, UV scales, and specular flags in the IR
   even when the classic fallback master only binds one bump map.

---

## 6. Implementation Status (M1–M5)

| Milestone | Status | Key shipped deliverables |
|---|---|---|
| **M1 — Foundation & Safety Net** | **Shipped** | `docs/mcc_engine_deltas.md`, `crates/blam-cache/src/ir/`, non-breaking `stage_ir.json` emission from H1/H2/H3, cross-game validator & regression tests, `mjolnir cache inspect` / `validate`. |
| **M2 — Gen 1 MCC & Gen 3B Reach** | **Shipped** | Native Halo 1 MCC reader & full stager (`crates/blam-cache/src/h1/`, `0x50000000` virtual base, `P8_BUMP`, cubemaps, all 9 shader classes, `bitmaps.map`, `collision_0.{bin,json}`, `stage_ir.json`) and native Halo: Reach MCC reader (`crates/blam-cache/src/reach/`, `0x4C` `sgat`, bounded DEFLATE `play`/`zone`, DXGI BC1–BC5/uncompressed decoder, `rmsh`/`rmtr`/`rmgl` shaders, multi-BSP `scnr`). |
| **M3 — Deep UE5 Dual-Path Fidelity** | **Shipped** | 4-layer blended terrain normal maps (`h3/shader.rs` per-layer `bump`/`detail_bump`/`mean_weight`, `ce_material_spec.py` `Bump0..3`/`TerrainHasBump`, `build_ce_materials.py` `TERRAIN_BUMP_CODE`), enriched IR (`PhysicsHintIr`, `LumenLightHintIr`, `AnimationClipHintIr`), opt-in `--render-mode {classic,ue5}` / `--pbr` / `--lumen` / `--pcg-out` / `--flux-water`, `halo1_mcc` routing in `convert_ce_map.sh`/`gen_ce_level.py`, and `LevelFile` opaque dual-path fields. |
| **M4 — Gen 4 (Halo 4 & H2A MP)** | **Shipped** | Shared `crates/blam-cache/src/h4/` reader for Halo 4 (`0x203`) and H2A MP `groundhog` (`0x204`): `0x1E000` header, `0x4C` `sgat`, lazy 3-tier DEFLATE `play`/`zone` streaming, DXGI decoder (including `R8G8_SNORM` normal-Z), unified `mat `/`mats`/`rmla` material inspector, Wwise `sbnk` & split `hsdt`/`hscn` inventories, game-aware `+4` B H2A placement stride, and native CLI `tags`/`inspect` across all 6 MCC titles. |
| **M5 — Scenario → `blam-sim` Bridge** | **Shipped** | `mjolnir sim load-staging <dir>` loading `stage_ir.json`, `placement.json`, and `bsp/collision_*.bin` (triangulated into `CollisionWorld` BVH) into `blam-sim::SimulationWorld` with BVH spawn-grounding checks, priority CU4 entity spawning, 60 Hz `RecordingHost` stepping, and bit-identical SHA-256 determinism verification (`--verify-determinism`). |

---

## History

- **2026-12-05 (M1–M5):** Initial multi-game reference authored from live probes
  of all six installed MCC game DLLs and `.map` caches, followed by native
  Halo 1 MCC stager, 4-layer terrain normals + opt-in UE5 dual-path PBR/Lumen/
  PCG/Flux upgrades, native Halo: Reach MCC reader, shared Gen 4 (Halo 4 & H2A
  MP) reader, and the `mjolnir sim load-staging` deterministic `SimulationWorld`
  bridge.
