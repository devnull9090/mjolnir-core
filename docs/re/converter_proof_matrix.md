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

*(Batches 2–5 will append Ghidra DLL RVAs, DXBC shader bytecode disassembly proofs, and verified before/after coverage deltas below.)*
