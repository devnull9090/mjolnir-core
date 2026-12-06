# Clean-Room Converter Binary Proof & Coverage Matrix

This document records the binary-proven clean-room verification of the MJOLNIR Halo-to-UE5 conversion pipeline across all six Halo: The Master Chief Collection (MCC) engines (`halo1.dll`, `halo2.dll`, `halo3.dll`, `haloreach.dll`, `halo4.dll`, `groundhog.dll`) and shipped `.map` cache files (including embedded compiled DXBC `pixl`/`vtsh`/`glps`/`glvs` shader bytecode).

Every formula, struct offset, shader option, texture format, light model, animation codec, and staging contract tracked here is verified strictly against MCC binary disassembly (Ghidra) or shipped `.map` bytecode/tags — never from third-party source or decompilations.

---

## 1. All-MCC Baseline Census (Batch 1)

Measured directly across a complete Steam MCC installation (`mjolnir cache census <MCC_DIR>`) covering **163 `.map` files** (**151** audited cache files — 150 playable maps plus Halo 2 `shared.map` — and **12** resource-only/menu containers skipped; **0 unreadable**, **0 unidentified**, **0 failed**):

| Game Engine | Maps Audited | Failed | `bitm` Tags | Total Submaps | Inspected Submaps | Uninspected Submaps | Unsupported Formats (of Inspected) | Primary Shader Groups | Approximated / Fallback Shaders | Staging Status (Baseline) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- | ---: | :--- |
| **Halo 1 MCC** (`halo1.dll`) | 19 | 0 | 8,460 | 13,911 | 13,911 | 0 | **0 (100.00%)** | `soso` 1,983 · `schi` 598 · `senv` 300 · `sgla` 117 · `smet` 76 · `spla` 19 · `swat` 5 · `scex` 3 | Audit in Batch 3 | Full stage + UE5 Lumen |
| **Halo 2 MCC** (`halo2.dll`, incl. `shared.map`) | 26 | 0 | 3,309 | 6,858 | 6,858 | 0 | **0 (100.00%)** | `shad` 1,777 · `stem` 320 | 96 instances (36 fallback `stem`s) | Full stage + UE5 Lumen |
| **Halo 3 MCC** (`halo3.dll`) | 27 | 0 | 60,706 | 66,822 | 66,322 | 500 | **0 (100.00%)** | `rmsh` 25,942 · `rmhg` 727 · `rmd` 449 · `rmtr` 91 · `rmfl` 13 · `rmw` 5 · `rmcs` 3 | 25,051 option/scroll/alpha-cut hits (45 distinct) | Full stage + UE5 Lumen |
| **Halo: Reach MCC** (`haloreach.dll`) | 42 | 0 | 82,215 | 94,203 | 89,973 | 4,230 | 2,741 (96.95%) | `rmsh` 35,638 · `rmhg` 2,959 · `rmtr` 746 · `rmd` 617 · `rmcs` 176 · `rmw` 86 · `rmfl` 71 · `rmgl` 66 | Audit in Batch 5 | Inspect-only (Batch 5 target) |
| **Halo 4 MCC** (`halo4.dll`) | 27 | 0 | 67,699 | 86,496 | 80,984 | 5,512 | 612 (99.24%) | `mat` 25,841 · `mats` 7,754 · `rmla` 801 | Audit in Batch 5 | Inspect-only (Batch 5 target) |
| **Halo 2A MP** (`groundhog.dll`) | 10 | 0 | 22,832 | 29,792 | 27,708 | 2,084 | 137 (99.51%) | `mat` 6,825 · `mats` 2,940 · `rmla` 1,424 | Audit in Batch 5 | Inspect-only (Batch 5 target) |
| **Total MCC** | **151** | **0** | **245,221** | **298,082** | **285,756** | **12,326** | **3,490 (98.78%)** | All 6 engine families | Tracked below | H1/H2/H3 full; Reach/H4/H2A Batch 5 |

> Note on **Uninspected Submaps**: In Halo 3 (500), Reach (4,230), Halo 4 (5,512), and Halo 2A MP (2,084), some `bitm` submaps carry a null hardware resource handle or empty `zone` control struct (e.g., external/unused images whose pixels are not stored in that map). They are counted separately from inspected submaps so format coverage percentages reflect only submaps with a verified descriptor.

### 1.1 Unsupported Bitmap Formats (Baseline — Target: 0 of Inspected Across All 6 Games)

- **Halo 1, Halo 2, Halo 3**: **0 unsupported formats among all 87,091 inspected submaps** (`13,911 + 6,858 + 66,322 = 87,091`, 100.00% of inspected; 0 Halo 3 3D textures).
- **Halo: Reach (2,741 unsupported across 8 DXGI formats)**:
  - `DXGI_FORMAT_R8G8_SNORM (51)`: 1,686
  - `DXGI_FORMAT_R8G8B8A8_SNORM (31)`: 634
  - `DXGI_FORMAT_R16G16B16A16_UNORM (11)`: 158
  - `DXGI_FORMAT_R8G8_UNORM (49)`: 156
  - `DXGI_FORMAT_R16G16B16A16_SNORM (13)`: 42
  - `DXGI_FORMAT_R16G16B16A16_FLOAT (10)`: 42
  - `DXGI_FORMAT_B4G4R4A4_UNORM (115)`: 22
  - `DXGI_FORMAT_R32G32B32A32_FLOAT (2)`: 1
  - *(Sum: `1,686 + 634 + 158 + 156 + 42 + 42 + 22 + 1 = 2,741`)*
- **Halo 4 (612) & Halo 2A MP (137) — Combined 749 unsupported across 10 DXGI formats**:
  - `DXGI_FORMAT_R16G16B16A16_UNORM (11)`: 244 (184 H4 + 60 H2A)
  - `DXGI_FORMAT_B5G6R5_UNORM (85)`: 222 (196 H4 + 26 H2A)
  - `DXGI_FORMAT_R16G16B16A16_FLOAT (10)`: 101 (81 H4 + 20 H2A)
  - `DXGI_FORMAT_R32G32B32A32_FLOAT (2)`: 65 (55 H4 + 10 H2A)
  - `DXGI_FORMAT_R16G16B16A16_SNORM (13)`: 37 (27 H4 + 10 H2A)
  - `DXGI_FORMAT_R16_FLOAT (54)`: 37 (27 H4 + 10 H2A)
  - `DXGI_FORMAT_B4G4R4A4_UNORM (115)`: 28 (28 H4 + 0 H2A)
  - `DXGI_FORMAT_R16G16_UNORM (35)`: 13 (13 H4 + 0 H2A)
  - `DXGI_FORMAT_R10G10B10A2_UNORM (24)`: 1 (1 H4 + 0 H2A)
  - `DXGI_FORMAT_R16_UNORM (56)`: 1 (0 H4 + 1 H2A)
  - *(Sum: H4 `184+196+81+55+27+27+28+13+1+0 = 612`; H2A `60+26+20+10+10+10+0+0+0+1 = 137`; Combined `749`; Grand Total `2,741 + 749 = 3,490`)*

### 1.2 Ranked Shader Approximations & Fallbacks (Baseline)

#### Halo 3 Approximated Options, Scrolls & Alpha-Cut Modes (27 Maps — 25,051 Total Hits Across 45 Distinct Keys)
| Count | Shader Option / Gap | Target Batch |
| ---: | :--- | :--- |
| 14,391 | `rmsh:material_model=cook_torrance` (9,552), `cook_torrance_pbr_maps` (3,306), `cook_torrance_custom_cube` (1,431), `cook_torrance_rim_fresnel` (102) | Batch 2 |
| 7,028 | Change-color albedos: `rmsh:four_change_color` (6,210), `rmsh:two_change_color` (764), `rmd:change_color` (54) | Batch 2 |
| 1,074 | `rmsh:lit_alpha_blend_hard_cut` (blend mode 3 lit shaders currently hard-cut at 0.5) | Batch 2 |
| 740 | `rmsh:parallax=simple` (605) & `interpolated` (135) | Batch 2 |
| 583 | Multi-detail / blended albedos: `rmsh:two_detail` (383), `rmsh:detail_blend` (158), `rmsh:three_detail_blend` (21), `rmhg:detail_blend` (21) | Batch 2 |
| 526 | Non-base opaque UV scroll: `rmsh` (`bump_map` 127, `height_map` 119, `detail_map` 109, `self_illum_map` 33, `alpha_test_map` 32, `detail_map2` 14, `noise_map_b` 14, `bump_detail_map` 12, `noise_map_a` 8, `color_mask_map` 1), `rmw` (`foam_texture_detail` 10, `foam_texture` 9, `wave_slope_array` 6, `wave_displacement_array` 3), `rmhg` (`overlay_map` 16), `rmtr` (`bump_map_m_2` 6, `bump_map_m_3` 2, `self_illum_detail_map_m_1` 2, `detail_bump_m_0` 1, `detail_bump_m_1` 1, `detail_bump_m_2` 1) | Batch 2 |
| 356 | `rmsh:material_model=single_lobe_phong` | Batch 2 |
| 332 | `rmhg` overlays & soft fade: `additive_detail` (233), `additive` (46), `multiply` (32), `soft_fade=on` (19), `multiply_and_additive_detail` (2) | Batch 2 |
| 21 | Remaining rare options: `rmsh:chameleon_albedo_masked` (8), `chameleon` (7), `organism` (5), `chameleon_masked` (1) | Batch 2 |

*(Total across all 45 distinct keys: `14,391 + 7,028 + 1,074 + 740 + 583 + 526 + 356 + 332 + 21 = 25,051`.)*

#### Halo 2 Fallback `stem` Templates (26 Maps Including `shared.map` — 96 Total Instances Across 36 Distinct Templates)
- **World / Environment / Effect Templates (42 instances across 14 templates)**: `prt_simple` (9), `particle_alpha_test` (6), `plasma_mask_offset` (6), `prt_scarab` (5), `water_edge_blend` (3), `plasma_light_gel` (2), `prt_simple_lm_emissive` (2), `tex_env_3_channel_illum` (2), `water_static` (2), `ocean_static` (1), `ocean_static_opaque_blend` (1), `roadsign_glass_newmombasa` (1), `particle_plasma` (1), `render_layer_disabled` (1).
- **Shared Character / Shield / HUD Widget Templates (`shared.map`, 54 instances across 22 templates)**: `plasma_shield` (8), `meter_active_camo` (4), `overshield` (4), `plasma_shield_change_color` (4), `widget_legacy_meter` (4), `widget_simple_flash` (4), `active_camo_opaque` (3), `dashlight_generic` (3), `text_flash` (3), `waypoint_emblem` (3), `emblem_overlay_simple` (2), `widget_gradient_flash` (2), `ammo_meter` (1), `emblem_flag` (1), `player_training` (1), `scope` (1), `shield_test` (1), `waypoint_arrow` (1), `waypoint_arrow_meter` (1), `waypoint_icon_meter` (1), `widget_meter_custom` (1), `widget_simple_custom` (1).
- *(Sum: `42 + 54 = 96` instances across `14 + 22 = 36` distinct templates. Target: **0 fallback templates** in Batch 3.)*

### 1.3 Subsystem Tag Inventory Across All 151 Audited Maps

| Subsystem Tag | Halo 1 | Halo 2 (incl. `shared`) | Halo 3 | Halo: Reach | Halo 4 | Halo 2A MP |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `sbsp` (BSPs) | (per `scnr`) | 26 | 27 | 173 | 55 | 13 |
| `sky` / `skya` / `atgf` | 18 / — / — | 26 / — / — | — / 27 / — | — / 26 / 41 | — / — / 26 | — / — / 9 |
| `fog` / `fogg` / `fpch` / `cfxs` | 6 / — / — / — | 11 / — / 5 / — | — / — / — / 55 | — / 104 / — / 146 | — / 45 / — / 108 | — / 9 / — / 40 |
| `ligh` (dynamic lights) | 723 | 174 | 2,633 | 6,137 | 2,354 | 689 |
| `effe` / `prt3` / `ltvl` | 6,671 / — / — | 691 / 220 / — | 21,529 / 15,132 / 998 | 23,436 / 20,419 / 1,941 | 31,391 / 25,259 / 1,771 | 11,297 / 8,026 / 453 |
| `beam` / `cntl` / `lens` | — / — / 526 | — / — / 100 | 192 / 590 / 1,307 | 267 / 1,194 / 2,156 | — / — / 3,673 | — / — / 1,132 |
| `deca` / `decs` / `dctr` | 677 / — / — | 182 / — / — | — / 4,884 / 167 | — / 6,030 / 589 | — / 7,776 / 98 | — / 2,360 / 18 |
| `antr` / `jmad` (animations) | 410 / — | — / 120 | — / 2,586 | — / 6,432 | — / 2,604 | — / 948 |
| `mach` / `ctrl` (devices) | 5 / 2 | 35 / 7 | 33 / 10 | 207 / 103 | 269 / 149 | 200 / 215 |
| `lsnd` / `snd!` / `sbnk` | 340 / 6,364 / — | 443 / 2,841 / — | 4,524 / 59,706 / — | 8,400 / 132,883 / — | 7,149 / 134,556 / 7,469 | 2,873 / 43,181 / 2,769 |

---

## 2. Binary Proof Ledger (Populated Across Batches 2–5)

### 2.1 Batch 1: Pipeline Infrastructure & Zero-Decompression Census
- `crates/blam-cache/src/census.rs`: Direct binary header/tag/control-struct census over all 6 MCC cache formats (`h1`, `h2` including `shared.map`, `h3`, `reach`, `h4`). Reads uncompressed `zone` resource control blocks via `h3::Cache::resource_control` and `reach::Cache::resource_control` (matching `h4::Cache::resource_meta`) without inflating DEFLATE texture pages, reports `bitmap_submaps_uninspected` and `unreadable_files` transparently, and uses panic-free `checked_add` + `.get()` slicing in `h3::CacheFile::control()`.
- `unreal/MJOLNIRMaterials/Scripts/build_ce_cliffs.py`: Added `MJ_CLIFF_MESHES_FILE` (`utf-8-sig` BOM-safe) response-file loader to avoid Windows' 32 KB environment-variable cap on maps with hundreds of UE5 Lumen cells, plus `prune_stale_lumen_meshes()` to delete orphaned cells when re-gridding.
- `unreal/MJOLNIRMaterials/Scripts/build_ce_level.py`: Cleans up stale `/Game/MJOLNIR/Maps/<CODE>/Generated/SM_<CODE>_Lumen_*` and `SM_<CODE>_ShadowShell` meshes (and updates/removes `PAL_MJOLNIR_<CODE>_Meshes`) when rebuilding a map in `classic` mode, preventing UE5 meshes from leaking into classic cooks.
- `tools/level/convert_ce_map.sh`: Automated one-command `RENDER_MODE=ue5` Lumen cell generation (`structure_chunks.py`), watertight shadow shell (`shadow_shell.py`), `StaticMesh` import (`build_ce_cliffs.py` with uppercased `code_upper`, explicit `MJ_CLIFF_MESHES=""`, and `Saved_build_ce_cliffs.log` `"MJOLNIR cliffs: built"` gate), `StaticMesh` cook (`cook.ps1 -Classes "Material,MaterialInstanceConstant,StaticMesh"`), and guarded `--lumen-cells`/`--shadow-shell` strictly under `RENDER_MODE=ue5` + `CE_COOK=1`.

### 2.2 Batch 2: Halo 3 (`halo3.dll` Ghidra + Shipped DXBC `pixl`) Binary Proof & Coverage Delta

#### Before vs. After Census (All 27 Shipped Halo 3 MCC Maps)
- **Approximated / unhandled option & scroll hits**: **25,051 -> 4,644** (**-20,407**, **81.46% reduction**; 45 -> 23 distinct keys). Every unflagged option/scroll is wired end-to-end across Rust staging, `ce_material_spec.py`, and `build_ce_materials.py`.
- **Remaining 4,644 honestly tracked items** (sum: `3,306 + 1,074 + 102 + 99 + 21 + 21 + 19 + 2 = 4,644`):
  - `rmsh:material_model=cook_torrance_pbr_maps`: 3,306 (mean `material_texture.g`/`.r` & `spec_tint_map` extracted accurately, kept flagged while per-texel map sampling is not yet in `M_CE_Environment*`).
  - `rmsh:lit_alpha_blend_hard_cut`: 1,074 (flagged with `h3_lit_alpha_blend: true` while awaiting a dedicated lit translucent BSP master).
  - `rmsh:material_model=cook_torrance_rim_fresnel`: 102 (`rim_fresnel` parameters emitted in metadata, kept flagged until evaluated in `M_CE_Environment*` HLSL).
  - Unwired non-primary opaque scroll tracks: 99 (`rmsh:alpha_test_map` 32, `rmhg:overlay_map` 16, `rmsh:noise_map_b` 14, `bump_detail_map` 12, `noise_map_a` 8, `color_mask_map` 1; `rmtr` terrain bump/detail scrolls 13; `rmw:wave_displacement_array` 3).
  - `rmhg:albedo=detail_blend`: 21 (kept flagged; not implemented on `chicago()` transparent path).
  - Rare material models / albedos: 21 (`chameleon_albedo_masked` 8, `chameleon` 7, `organism` 5, `chameleon_masked` 1).
  - `rmhg:soft_fade=on`: 19 (`h3_soft_fade` tag metadata emitted, kept flagged because `SceneDepth` sampling on `M_CE_Transparent*` crashes the UE fork on load).
  - `rmhg:overlay=multiply_and_additive_detail`: 2 (kept flagged; needs dual-stage multiply + additive detail).

#### Binary Proof Table (`halo3.dll` RVAs & Shipped DXBC `ps_5_0` Disassembly)

| Subsystem / Feature | Binary Proof Source (`halo3.dll` RVA or Shipped DXBC `pixl`) | Verified Formula / Layout | Implemented In |
| :--- | :--- | :--- | :--- |
| **`pixl` DXBC Tag Layout** | Shipped `.map` `pixl` tags (`riverworld.map`, `guardian.map`, `construct.map`, `snowbound.map`) | `pixl + 0x04` entry points; `pixl + 0x14` compiled shaders (stride `0x90`), PC HLSL 10.1 `ps_5_0` `data_ref` at `+0x14`, Durango `ps_5_0` at `+0x28` with intact `cbuffer ParametersPS` & `UserParameterTexture_*` symbols | Clean-room DXBC proof harness |
| **Cook-Torrance & Single-Lobe Phong** | DXBC `shaders\shader_templates\_0_1_0_1_1_2_0_0_0_0_0_0_0` (`cook_torrance`), `_0_2_0_1_10_2_0_0_1_0_0_0_0` (`cook_torrance_pbr_maps`), `_0_1_0_1_14_2_0_0_0_0_0_0_0` (`cook_torrance_rim_fresnel`), `_0_1_0_1_7_2_0_0_0_0_0_0_0` (`single_lobe_phong`) | `m = max(roughness, 0.05)`; exact roughness-to-Phong-power `0.27291 * m^(-2.1973)` (`log; mul -2.1973; exp; mul 0.27291`); `F0 = min(lerp(fresnel_color, albedo, albedo_blend), 0.999)` dielectric Fresnel + Beckmann NDF + Torrance-Sparrow G (`H3CookTorrance` Fresnel tint `lerp(lerp(fresnel_color, albL, blend), 1, fr) * spec_tint`); `cook_torrance_pbr_maps`: `material_texture.g` = roughness (`t1.yxzw`), `material_texture.r` = specular weight (`diffuse = 1 - r` when `use_material_texture`), `spec_tint_map.rgb` = tint | `crates/blam-cache/src/h3/shader.rs` (`cook_torrance_phong_power`, `h3_lighting`, `reflection`), `h3/stage.rs`, `ir/materials.rs`, `ir/legacy.rs`, `tools/level/ce_material_spec.py`, `build_ce_materials.py` |
| **Multi-Detail & Change-Color Albedos** | DXBC `shaders\shader_templates\_7_0_0_0_3_0_0_3_0_0_0_0_0` (`two_detail`), `_1_1_0_0_0_0_0_0_0_0_0_0_0` (`detail_blend`), `_5_1_0_0_0_0_0_0_0_0_0_0_0` (`three_detail_blend`), `_3_2_0_1_1_2_0_0_0_0_0_0_0` (`two_change_color`), `_4_1_0_1_1_0_0_0_0_1_0_0_0` (`four_change_color`) | `two_detail`: `base * d1 * d2 * 21.112095` (`(2^2.2)^2`); `detail_blend`: `base * lerp(detail_map, detail_map2, base.a) * 4.594790` (matches CE `shader_type=1` with `secondary=detail_map`, `primary=detail_map2`); `three_detail_blend`: `w1 = saturate(2*a)`, `w2 = saturate(2*a - 1)` in linear light; change-color: `prod_i lerp(1.0, change_color[i], cc_mask[i])` baked with collision-free 64-bit hash and unified alpha cut | `crates/blam-cache/src/h3/shader.rs` (`surface`, `decal`, `bake_three_detail_blend`, `bake_change_color`, `change_color_hash`, `build_change_color`) |
| **Parallax (`simple` & `interpolated`)** | DXBC `shaders\shader_templates\_0_2_0_1_1_2_0_0_1_0_0_0_0` (`simple`, `t2.xzyw`/`t0.xzwy`) & `_0_1_1_1_1_2_0_0_2_0_0_0_0` (`interpolated`) | Reads **`height_map.g` (green channel)**, NOT `.r`: `uv_h = v2 * hx.xy + hx.zw`, `h0 = (tex(uv_h).g - 0.5) * height_scale`; `simple`: 1-step `uv_h + h0 * E.xy`; `interpolated`: 2-step secant/linear root-finder across `ray1 = E.z * h0`, `d0 = h0 - ray1`, `d1 = h1 - ray1`, `denom = h0 + ray1 - h1`, divided by `ParallaxXform.xy` back to base `UV` space | `crates/blam-cache/src/h3/shader.rs` (base-scale normalized `xform`), `tools/level/ce_material_spec.py`, `unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py` (opaque `M_CE_Environment*` + fixed `.g` on `M_CE_Transparent*`) |
| **Opaque Non-Base UV Scrolls** | `rmsh`/`rmhg`/`rmw`/`rmtr` animated parameter block (`kind` 5=U, 6=V) | Extracted into `h3_scrolls` and wired to `H3DetailScroll` (`Primary`/`Secondary`/`Micro`, handling `detail_blend` slot swap), `H3BumpScroll` (`bump_map`, `self_illum_map`), `ParallaxUAnim`/`ParallaxVAnim` (`height_map`), and `M_CE_H3Water` (`WaveScroll`/`FoamScroll` with zeroed un-animated axes) | `crates/blam-cache/src/h3/shader.rs` (`collect_h3_scrolls`), `ir/materials.rs`, `tools/level/ce_material_spec.py`, `build_ce_materials.py` |
| **`rmhg` Overlays & Soft Depth-Fade** | DXBC `shaders\halogram_templates\_0_5_1_0_0_1_1_0_0` (`additive`), `_0_9_0_0_0_2_0_0_0` (`additive_detail`), `_2_3_1_0_0_3_0_0_0` (`multiply`), `_1_4_1_0_0_0_0_0_1` (`soft_fade=on`) | `additive` / `additive_detail` (`overlay_map * overlay_detail_map * 4.59479`) / `multiply` wired into `chicago()` and `M_CE_H3Plasma` (`OverlayMode`); `soft_fade=on` metadata emitted (`h3_soft_fade`), `SceneDepth` intentionally withheld from shared `M_CE_Transparent*` masters due to fork crash | `crates/blam-cache/src/h3/shader.rs` (`chicago`, `plasma`), `tools/level/ce_material_spec.py`, `build_ce_materials.py` (`H3_PLASMA_CODE`) |
| **Halo 3 `rmw` Water Shader** | DXBC `shaders\water_templates\_0_1_1_1_1_0_1_3` | Unit-normalized `wave_slope_array` normal map scaled once by `SlopeParams`; **Schlick Fresnel exponent = `2.5`** (`FresnelParams.w`, not `5.0`); reflection horizon clamp `R.z = abs(R.z)`; Beer-Lambert absorption + camera-distance `refraction_extinct_distance` (`saturate(1 - view_dist / extinct_dist)`); `saturate(N.z) * water_diffuse` diffuse fill | `crates/blam-cache/src/h3/shader.rs` (`water`), `tools/level/ce_material_spec.py`, `build_ce_materials.py` (`H3_WATER_REFLECT_CODE`, `H3_WATER_CODE`) |
| **Dominant Light & SH Probes** | `halo3.dll` `0x18022aad8` (`FUN_18022aad8`), `0x180298b50` (`FUN_180298b50`); `sLdT + 0x28` verified on `riverworld.map` (143 probes) & `guardian.map` (76 probes) | Dominant direction `(-(R3*0.212656 + G3*0.715158 + B3*0.0721856), -(R1*...), +(R2*...))`; `sLdT + 0x28` (`0x50`-byte stride): `+0x00 u32 unique_id` (matches `scnr` placement `+0x38`), `+0x08 3×f16 dominant_dir`, `+0x10 3×f16 dominant_intensity`, `+0x18 27×f16 Order-3 SH (9R, 9G, 9B)` | `crates/blam-cache/src/h3/lighting.rs` (`decode_f16`, `SceneryProbe`, `scenery_probes`), `crates/blam-cache/src/h3/scenario.rs` (`h3_probe`) |
| **Atmosphere (`skya`), Tone Curve & Grading** | `halo3.dll` `0x1801c4b6c`–`0x1801c5888`, `0x18029a7d4`, `0x18024d698`, `0x18027e4ac`–`0x18027e8f8`, `DAT_1808ad06c = 1.0`; DXBC `rasterizer\shaders\final_composite`, `rasterizer\shaders\gamma_correct` | `skya` (`scnr + 0x680`, datum `+0x68C`, settings `+0x34` stride `0xA4`): CIE xyY sun color + `(cos(yaw)*sin(pitch), sin(yaw)*sin(pitch), cos(pitch))`; cubic tone curve `k = 1.4938016 / white_point`, `y = 1.5*u - 0.5*u^3` (clamped at `u = 1.0`), `16³` LUT (`y * 0.9375 + 0.03125`), `pow(y, 1/2.4)` (`0x3ed55555`) | Verified against existing `h3/scenario.rs` (`h3_camera`, `h3_atmospheres`) & `gen_ce_level.py` |
| **Object Attachments & Frustum Lights** | `halo3.dll` `0x18034a0e4`, `0x18034ad18` | Object `+0xBC` attachments block (`0x20` stride) dispatching `ligh`, `lens`, `beam`, `cntl`, `effe`; static `ligh` expanded to `mach`/`ctrl`; all marker instances + orientations emitted for `lens`/`beam`/`cntl`; frustum `ligh` (`type == 1`) mapped to `spot_light` with `h3.far` range fallback | `crates/blam-cache/src/h3/scenario.rs` (`h3_attachments`, `mach`/`ctrl` `lights`), `crates/blam-cache/src/ir/legacy.rs` (`spot_light`) |

### 2.3 Batch 3: Halo 1 (`halo1.dll`) & Halo 2 (`halo2.dll` + Shipped `spas` DXBC) Binary Proof & Coverage Delta

#### Before vs. After Census (All 26 Shipped Halo 2 MCC Maps incl. `shared.map`, and All 19 Shipped Halo 1 MCC Maps)
- **Halo 2 fallback `stem` templates (`h2_fallback_template`)**: **96 -> 0** (**-100.00%**, all **36** previously unmapped templates across all 26 maps incl. `shared.map` explicitly mapped from shipped `stem` remap tables and `spas` `ps_5_0` DXBC bytecode; `Template.fallback` cleanly distinguishes unknown catch-all templates from genuinely 0-bitmap 2D HUD widget templates).
- **Halo 2 total approximated / unhandled shaders**: **96 -> 34** (**-64.58%**, 0 unknown fallbacks + **34** honestly tracked `h2_approximated_template` entries across 9 dynamic character/weapon/HUD runtime-state templates: `plasma_shield` 8, `plasma_mask_offset` 6, `meter_active_camo` 4, `overshield` 4, `plasma_shield_change_color` 4, `active_camo_opaque` 3, `waypoint_emblem` 3, `emblem_flag` 1, `scope` 1 — every one wired cleanly to its real bitmaps without silently dropping textures, while kept flagged until runtime state inputs exist). All **100%** of BSP/world-geometry and static-prop templates (`prt_simple`, `prt_scarab`, `prt_simple_lm_emissive`, `tex_env_3_channel_illum`, `ocean_static`, `ocean_static_opaque_blend`, `water_static`, `water_edge_blend`, `roadsign_glass_newmombasa`, `particle_alpha_test`, `particle_plasma`, `plasma_light_gel`, `emblem_overlay_simple`, `render_layer_disabled`) are genuinely wired end-to-end.
- **Halo 1 MCC shader & subsystem coverage**: All 19 shipped Halo 1 MCC maps (`0` unsupported bitmaps across `13,911` submaps; `senv` 300, `soso` 1,983, `schi` 598, `scex` 3, `sotr` 384, `sgla` 117, `swat` 5, `spla` 19, `smet` 76 all wired with full tag parameters, plus scenario decals, weather palette/polyhedra, `mach`/`ctrl`/`lifi`/`ssce` placements, and `mod2` marker-resolved `ligh`/`lsnd` attachments).

#### Binary Proof Table (`halo1.dll` / `halo2.dll` RVAs & Shipped DXBC `ps_5_0` Disassembly)

| Subsystem / Feature | Binary Proof Source (`halo1.dll` / `halo2.dll` RVA or Shipped DXBC) | Verified Formula / Layout | Implemented In |
| :--- | :--- | :--- | :--- |
| **Halo 2 36 Previously Fallback `stem` Templates** | Shipped MCC Halo 2 `stem` remap tables (`stem + 0x58 -> +0x20`) & `spas` `ps_5_0` DXBC across all 26 maps (incl. `shared.map`) | `ocean_static`/`ocean_static_opaque_blend`/`water_static` DXBC: `t0=wave_bump`, `t1=refl`, `t2=base`, `t3=fresnel` + `dp3_sat(V,N)^8` sparkle (`flags & 2` emits `M_CE_WaterBackground` when `base_map` is present); `roadsign_glass_newmombasa` DXBC (`headlong.map` `scenarios\objects\solo\earthcity\shaders\signage_glass`): `t0=env cube` (`earthcity_sky`), `t1=mask` (`glass_smudged_specular`), `t2=self_illum*cb0[3]` (omitted on `sgla` like `one_alpha_env_illum`), `t3=base*cb0[2]`, `pixel[0]=[0.310, 0.471, 0.490]` env tint -> `sgla`; `tex_env_3_channel_illum` remap table (`triplicate.map`): `0x0->0` base, `0x1->2` env, `0x2->1` detail, `0x0->3` self_illum, `0x83/0x84/0x85 -> pc8/pc9/pc10` glow channels, `vc0` detail / `vc1` base / `vc7` self_illum (`self_illum_map_scale` divides by `base_scale[0]` only when `tpl.tiling` explicitly binds `"self_illum"`, preserving `1.0` for `tex_bump_*illum*`); `particle_plasma` DXBC: exact 3-band `plasma_alpha` formula without mask; `plasma_light_gel` DXBC: `t2.rgb * band(t0.b, t1.r)`; `particle_alphatest` DXBC: `discard_z a^2`; `prt_simple`/`prt_scarab`/`prt_simple_lm_emissive` verified on `turf.map`, `zanzibar.map`, `containment.map`, `triplicate.map`; 9 dynamic runtime-state templates honestly flagged via `Template.approximated` | `crates/blam-cache/src/h2/render.rs` (`Template.fallback`, `Template.approximated`, `self_illum_map_scale`, `template()`, `shader_summary()`), `crates/blam-cache/src/census.rs` |
| **Halo 2 Linear Env Reflection** | DXBC `shaders\shader_passes\lightmap\lightmap_tex_env` (lines 91–115) | Linear `ndv` blend (`c * lerp(para, perp, ndv)`, NOT CE's `ndv^2` + `lerp(c^8, c, ...)`). DXBC lines 91–101 evaluate `dp3(lm_raw, 0.752941)` **before** doubling diffuse (`add r1, r1, r1`); because `h2/render.rs` pre-doubles staged lightmaps (`LIGHTMAP_GAIN = 2.0`), `build_ce_materials.py` applies `0.752941 / 2.0 = 0.376471` under opt-in `H2LinearRefl` (default `0.0`, classic Halo 1 untouched) | `crates/blam-cache/src/h2/render.rs` (`env_reflection` -> `h2_linear_refl`), `tools/level/ce_material_spec.py` (`H2LinearRefl`), `unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py` |
| **Halo 2 Object Marker Sounds & Lights** | `halo2.dll` `0x1806b4a60` (object looping sound pool `DAT_1815a3e40`, `0x400 × 0x20`), `0x1806b3460` (`object_looping_sound_attach`); live `zanzibar.map` `mode + 0x58` (`marker_groups`, stride `0x0C`, instances stride `0x24`), `obje + 0x94` (`ligh`/`lsnd` attachments), `ligh` (`+0x04` type, `+0x18..+0x20` radius, `+0x28` fov, `+0x2C/+0x30` falloff/cutoff, `+0x64..+0x70` diffuse RGB, `+0x70..+0x78` brightness) | All marker instances resolved to world coordinates for `lsnd` emitters (`zanzibar` `big_wheel` `blade_1..3` placed at real blade coordinates) and static `ligh` attachments (`hinge_spot` `type == 2` -> `spot_light` Lumen hints) | `crates/blam-cache/src/h2/stage.rs` (`marker_local_positions`, `object_lights`), `crates/blam-cache/src/h2/sound.rs` (`object_scaled`), `crates/blam-cache/src/ir/legacy.rs` |
| **Halo 1 Shaders (`senv`/`soso`/`sgla`/`spla`/`schi`/`sotr`)** | `halo1.dll` `0x180b1183c` (classic Blam! shader loader); live MCC H1 maps (`bloodgulch.map`, `boardingaction.map`, `chillout.map`, `damnation.map`, `sidewinder.map`) | `senv`: `diffuse_flags +0x84`, `material_color +0x10C`, `u/v` scroll `+0x150..+0x168`, 3-channel self-illum (stride `0x3C`: `+0x19C` primary, `+0x1D8` secondary, `+0x214` plasma -> `+0x250` `si_scale`), specular perp/para `+0x2A8/+0x2B4`, `lightmap_brightness_scale +0x2D4`, bitmap dims for rescale; `soso`: `change_color_source +0x4C`, `self_illum +0x70..+0x90`, `detail_function +0xD4`, `detail_mask +0xD6`, `detail_map_v_scale +0xEC`, `u/v/rot` anims `+0xFC..+0x134`, reflection falloff/cutoff/tints `+0x13C..+0x164`; `sgla`: `background_tint_map +0x60/+0x64` (`null` when absent so clear glass never triggers black `M_CE_GlassTint`), `diffuse_detail_map +0x168/+0x16C`; `spla`: perp/para `+0x60..+0x80`, primary `+0xC0..+0xD4`, secondary `+0x108..+0x11C`; `schi`/`sotr`: `first_map_type +0x2A` cubemap slot 0, rotation anims, map flags (with `is_generic` flag remapping on `sotr` -> `chicago` fallback), and native embedded `sotr` 7-stage combiner block (`+0x60`, stride `0x70`) consumed directly by `ce_material_spec.py:generic_from_tag` | `crates/blam-cache/src/h1/shader.rs`, `tools/level/ce_material_spec.py` (`generic_from_tag`, `_apply_generic_combiner`, `chicago`) |
| **Halo 1 Decals, Weather, Devices, Lights & Sound Scenery** | `halo1.dll` `0x180bd9328` (`decals_initialize`, `0x2000 × 0x38` at `DAT_1829e0800`), `0x180bfbc30` (`rasterizer_decals_flush`), `0x180bbdde8` (`weather_particles_initialize`), `0x180bbee98` (`weather_update`); live MCC H1 maps (`bloodgulch`, `boardingaction`, `damnation`, `gephyrophobia`, `wizard`, `timberland`) | `scnr` decals (`+0x3A8`/`+0x3B4` -> `deca` sort layer `+0x04`, radius `+0x18..+0x1C`, **`framebuffer_blend_function +0xC4`** where `1`=multiply/`2`=double_multiply baked to alpha and `3/6/7`=add, bitmap `+0xD8`); `sbsp` weather palette (`+436`, stride `240`) & polyhedra (`+448`, stride `32`) -> `fog.json.weather`; `scnr` `mach` (`+0x294`, `0x40`), `ctrl` (`+0x2AC`, `0x40`), `lifi` (`+0x2C4`, `0x58`), `ssce` (`+0x2DC`, `0x28`, top-level `sound` matching `ce_sounds.py`); `obje +0x140` (`0x48` stride) `ligh`/`lsnd` attachments (`ligh` radiosity intensity `+0xD4` / dynamic flag `flags & 1` so flare-only beacons emit `intensity: 0.0`) resolved via `mod2 +0xAC` markers & `+0xB8` nodes using conjugated quaternions `q* = (-x,-y,-z,w)` (verified `0.000000` max error vs `0.527669` un-conjugated against `cyborg.mod2` stored inverse transforms) | `crates/blam-cache/src/h1/stage.rs`, `crates/blam-cache/src/h1/shader.rs` (`stage_decal`), `tools/level/ce_material_spec.py`, `tools/level/gen_ce_level.py` |

*(Batches 4–5 will append `jmad`/`.hsc` and Reach/Halo 4/H2A MP proofs and deltas below.)*
