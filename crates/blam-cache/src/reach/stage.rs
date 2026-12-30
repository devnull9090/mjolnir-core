//! Stage an MCC Halo: Reach map for the conversion pipeline: collision (`ce_pc_v7`),
//! BSP render geometry (`bsp/bsp_0.gltf`), dual-VMF lightmap preview atlas + flat page,
//! decoded DXGI textures (`textures/*.png`), `materials.json` (incl. 4-layer `rmtr`
//! terrain & `rmw ` water), placed object/sky models (`models/*.gltf`),
//! `placement.json`, `manifest.json` (`"source": "haloreach_mcc"`), and typed
//! `stage_ir.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::bitmap::{write_png, Image};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::h2::render::{normalize_skin, to_gltf, Gltf, Prim, WU_TO_M};
use crate::h2::stage::{game_material, sanitize, write_json, Summary};
use crate::reach::bitmap;
use crate::reach::cache::{f32_at, i16_at};
use crate::reach::collision::{self, BspCollision};
use crate::reach::geometry::{self, BspGeometry, Mesh};
use crate::reach::phantom;
use crate::reach::scenario;
use crate::reach::shader::{self, ReachShaderInfo};
use crate::reach::{Cache, Group};
use crate::Error;

const FLAT_PAGE: &str = "reach_flat_light.png";
const FLAT_LIGHT: u8 = 176;
const PAGE_FLAT: usize = 0;
const PAGE_ATLAS: usize = 1;

fn clean_unit(v: f32, default: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { default }
}

fn clean_nonneg(v: f32, default: f32) -> f32 {
    if v.is_finite() && v >= 0.0 { v } else { default }
}

fn is_rasterizer_lut_path(low: &str) -> bool {
    low.starts_with("rasterizer\\")
        || low.starts_with("rasterizer/")
        || low.contains("diffusetable")
        || low.contains("direction_lut")
        || low.contains("diffuse_power")
        || low.contains("dither_pattern")
}

fn is_reach_standin_base(low: &str) -> bool {
    low.contains("gray_50_percent")
        || low.contains("alpha_grey50")
        || low.contains("default_detail")
        || low.contains("color_white")
        || low.contains("alpha_white")
        || low.contains("default_diff")
}

fn is_reach_editor_only_marker_model(kind: &str, asset_low: &str) -> bool {
    if kind == "sky" {
        return false;
    }
    let norm = asset_low.replace('/', "\\");
    [
        "objects\\multi\\spawning\\",
        "objects\\multi\\ordnance\\",
        "objects\\multi\\generic\\mp_cinematic",
        "objects\\multi\\models\\mp_hill_beacon\\",
        "objects\\multi\\nut_blockers\\",
    ]
    .iter()
    .any(|prefix| norm.contains(prefix))
        || norm.contains("respawn_point")
        || norm.contains("initial_spawn_point")
        || norm.contains("_invisible")
}

struct StagedMaterial {
    key: String,
    class: &'static str,
    alpha_mode: &'static str,
    double_sided: bool,
    base: Option<String>,
    base_scale: [f32; 2],
    summary: Value,
}

#[derive(Default)]
struct TextureBank {
    done: BTreeMap<(u32, usize), Option<String>>,
    cubes: BTreeMap<u32, Option<[String; 6]>>,
    ripples: BTreeMap<u32, Option<String>>,
    names: BTreeMap<String, u32>,
}

impl TextureBank {
    fn unique_stem(&mut self, cache: &Cache, datum: u32, suffix: &str) -> Option<String> {
        let path = cache.map.entry(datum)?.name.clone();
        let mut stem = sanitize(&path);
        if stem.is_empty() {
            stem = format!("bitm_{datum:08x}");
        }
        if !suffix.is_empty() {
            stem = format!("{stem}{suffix}");
        }
        if let Some(&other) = self.names.get(&stem) {
            if other != datum {
                stem = format!("{stem}_{datum:08x}");
            }
        }
        self.names.insert(stem.clone(), datum);
        Some(stem)
    }

    fn stage(&mut self, cache: &mut Cache, dir: &Path, datum: u32, submap: usize) -> Option<String> {
        if let Some(existing) = self.done.get(&(datum, submap)) {
            return existing.clone();
        }
        let suffix = if submap > 0 { format!("_{submap}") } else { String::new() };
        let Some(stem) = self.unique_stem(cache, datum, &suffix) else {
            self.done.insert((datum, submap), None);
            return None;
        };
        let filename = format!("{stem}.png");
        let res = match bitmap::decode_top_mip(cache, datum, submap) {
            Ok((_desc, img)) => match write_png(&dir.join("textures").join(&filename), &img) {
                Ok(()) => Some(filename),
                Err(_) => None,
            },
            Err(_) => None,
        };
        self.done.insert((datum, submap), res.clone());
        res
    }

    fn stage_cubemap(&mut self, cache: &mut Cache, dir: &Path, datum: u32) -> Option<[String; 6]> {
        if let Some(existing) = self.cubes.get(&datum) {
            return existing.clone();
        }
        let Some(stem) = self.unique_stem(cache, datum, "_cube") else {
            self.cubes.insert(datum, None);
            return None;
        };
        let res = match bitmap::decode_top_mip_cubemap(cache, datum, 0) {
            Ok((_desc, faces)) => {
                let tex_dir = dir.join("textures");
                let mut names: Vec<String> = Vec::with_capacity(6);
                let mut ok = true;
                for (i, face) in faces.iter().enumerate() {
                    let fname = format!("{stem}_{i}.png");
                    if write_png(&tex_dir.join(&fname), face).is_err() {
                        ok = false;
                        break;
                    }
                    names.push(fname);
                }
                if ok {
                    names.try_into().ok()
                } else {
                    None
                }
            }
            Err(_) => None,
        };
        self.cubes.insert(datum, res.clone());
        res
    }

    fn stage_water_ripple(&mut self, cache: &mut Cache, dir: &Path, datum: u32) -> Option<String> {
        if let Some(existing) = self.ripples.get(&datum) {
            return existing.clone();
        }
        let Some(stem) = self.unique_stem(cache, datum, "__ripple") else {
            self.ripples.insert(datum, None);
            return None;
        };
        let filename = format!("{stem}.png");
        let res = match bitmap::decode_top_mip(cache, datum, 0) {
            Ok((_desc, mut img)) => {
                // Convert `wave_slope_array` R/G mean-centered slope into a normalized tangent-space
                // normal map (`h3/shader.rs:1744-1755`) so `M_CE_H3Water` can apply `SlopeParams`.
                let n = (img.rgba.len() / 4).max(1) as f32;
                let mean = |k: usize| {
                    img.rgba
                        .iter()
                        .skip(k)
                        .step_by(4)
                        .map(|&v| v as f32)
                        .sum::<f32>()
                        / n
                        / 255.0
                };
                let (mx, my) = (mean(0), mean(1));
                for p in img.rgba.chunks_exact_mut(4) {
                    let (sx, sy) = (
                        (p[0] as f32 / 255.0 - mx) * 2.0,
                        (p[1] as f32 / 255.0 - my) * 2.0,
                    );
                    let nvec = [-sx, -sy, 1.0];
                    let len = (nvec[0] * nvec[0] + nvec[1] * nvec[1] + 1.0).sqrt();
                    for k in 0..3 {
                        p[k] = ((nvec[k] / len * 0.5 + 0.5) * 255.0).round() as u8;
                    }
                    p[3] = 255;
                }
                match write_png(&dir.join("textures").join(&filename), &img) {
                    Ok(()) => Some(filename),
                    Err(_) => None,
                }
            }
            Err(_) => None,
        };
        self.ripples.insert(datum, res.clone());
        res
    }
}

#[derive(Default)]
struct ShaderTable {
    by_datum: BTreeMap<Option<u32>, usize>,
    list: Vec<StagedMaterial>,
    keys: BTreeMap<String, Option<u32>>,
    tex: TextureBank,
}

impl ShaderTable {
    fn unique_key(&mut self, datum: Option<u32>, raw_path: &str) -> String {
        let mut key = sanitize(raw_path);
        if key.is_empty() {
            key = match datum {
                Some(d) => format!("reach_shader_{d:08x}"),
                None => "reach_untextured".to_string(),
            };
        }
        if let Some(&prev) = self.keys.get(&key) {
            if prev != datum {
                if let Some(d) = datum {
                    key = format!("{key}_{d:08x}");
                }
            }
        }
        self.keys.insert(key.clone(), datum);
        key
    }

    fn resolve(&mut self, cache: &mut Cache, dir: &Path, datum: Option<u32>) -> usize {
        if let Some(&idx) = self.by_datum.get(&datum) {
            return idx;
        }
        let mat = match datum.and_then(|d| shader::read_shader(&cache.map, d)) {
            Some(info) => self.build_material(cache, dir, &info),
            None => {
                let path = datum
                    .and_then(|d| cache.map.entry(d))
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                let key = self.unique_key(datum, &path);
                StagedMaterial {
                    key,
                    class: "shad",
                    alpha_mode: "OPAQUE",
                    double_sided: false,
                    base: None,
                    base_scale: [1.0, 1.0],
                    summary: json!({
                        "tag_path": path,
                        "shader_class": "shad",
                        "base_map": Value::Null,
                        "detail": {},
                        "fogged": true,
                    }),
                }
            }
        };
        let idx = self.list.len();
        self.list.push(mat);
        self.by_datum.insert(datum, idx);
        idx
    }

    fn build_material(
        &mut self,
        cache: &mut Cache,
        dir: &Path,
        info: &ReachShaderInfo,
    ) -> StagedMaterial {
        let key = self.unique_key(Some(info.datum), &info.tag_path);
        let group = info.group.as_str();
        let path_low = info.tag_path.to_ascii_lowercase();
        let tpl_low = info.template.as_deref().unwrap_or("").to_ascii_lowercase();

        let find_tex = |names: &[&str]| -> Option<(u32, [f32; 4])> {
            for &n in names {
                if let Some(t) = info.textures.iter().find(|t| t.parameter == n) {
                    return Some((t.bitmap_datum, t.xform));
                }
            }
            None
        };

        let mut base = None;
        let mut base_scale = [1.0f32, 1.0];
        if group != "rmtr" {
            if let Some((bd, xf)) = find_tex(&[
                "base_map",
                "albedo_map",
                "diffuse_map",
                "albedo_texture",
                "color_map",
            ])
            .filter(|&(bd, _)| {
                cache
                    .map
                    .entry(bd)
                    .map(|e| !is_rasterizer_lut_path(&e.name.to_ascii_lowercase()))
                    .unwrap_or(true)
            })
            .or_else(|| {
                info.textures
                    .iter()
                    .find(|t| {
                        let p = t.parameter.to_ascii_lowercase();
                        let b = t.bitmap_path.to_ascii_lowercase();
                        !p.contains("bump")
                            && !p.contains("normal")
                            && !p.contains("cube")
                            && !p.contains("env")
                            && !b.contains("bump")
                            && !b.contains("normal")
                            && !b.contains("cube")
                            && !b.contains("envmap")
                            && !b.contains("illum")
                            && !is_rasterizer_lut_path(&b)
                    })
                    .or_else(|| {
                        info.textures.iter().find(|t| {
                            let b = t.bitmap_path.to_ascii_lowercase();
                            !b.contains("bump")
                                && !b.contains("normal")
                                && !b.contains("cube")
                                && !is_rasterizer_lut_path(&b)
                        })
                    })
                    .map(|t| (t.bitmap_datum, t.xform))
            }) {
                base = self.tex.stage(cache, dir, bd, 0);
                if xf[0].is_finite() && xf[0] != 0.0 && xf[1].is_finite() && xf[1] != 0.0 {
                    base_scale = [xf[0], xf[1]];
                }
            }
        }

        // Reach stand-in glass (`oni_glass_tinted_blue`, `table_top_glass`, `m20_glass_desk_a_glass`) often
        // binds opaque `gray_50_percent` (alpha=255) on a translucent blend shader; synthesize a translucent
        // tinted glass texture so barriers and tabletops render as glass rather than opaque grey slabs.
        let is_reach_glass_surface = group == "rmgl"
            || ((group == "rmsh" || group == "rmd")
                && (path_low.contains("glass") || tpl_low.contains("glass"))
                && info.blend_mode != 0);
        if is_reach_glass_surface
            && base
                .as_deref()
                .is_none_or(|b| is_reach_standin_base(&b.to_ascii_lowercase()))
        {
            let ac = info
                .constants
                .get("albedo_color")
                .copied()
                .unwrap_or([0.42, 0.58, 0.72, 0.28]);
            let rgb = [
                clean_unit(ac[0], 0.42).clamp(0.15, 0.95),
                clean_unit(ac[1], 0.58).clamp(0.15, 0.95),
                clean_unit(ac[2], 0.72).clamp(0.15, 0.95),
            ];
            let alpha_f = if ac[3].is_finite() && ac[3] > 0.02 && ac[3] < 0.95 {
                ac[3].clamp(0.18, 0.45)
            } else {
                0.28
            };
            let px = [
                (rgb[0] * 255.0 + 0.5) as u8,
                (rgb[1] * 255.0 + 0.5) as u8,
                (rgb[2] * 255.0 + 0.5) as u8,
                (alpha_f * 255.0 + 0.5) as u8,
            ];
            let glass_png = format!("reach_glass_tint_{key}.png");
            let img = Image {
                width: 4,
                height: 4,
                rgba: px.repeat(16),
            };
            if write_png(&dir.join("textures").join(&glass_png), &img).is_ok() {
                base = Some(glass_png);
            }
        }

        let is_invis = path_low.contains("simple_invis")
            || path_low.ends_with("\\invisible")
            || path_low.ends_with("/invisible");
        if is_invis {
            base = None;
        }

        let mut summary = json!({
            "tag_path": info.tag_path,
            "shader_class": "shad",
            "reach_group": group,
            "base_map": base,
            "detail": {},
            "fogged": true,
        });
        if let Some(ref tpl) = info.template {
            summary["template"] = json!(tpl);
        }
        if info.dual_vmf {
            summary["dual_vmf"] = json!(true);
        }
        if let Some(ref dvmf) = info.dual_vmf_metadata {
            summary["dual_vmf_metadata"] = json!(dvmf);
        }

        if let Some(ref gh) = info.glass_holo {
            let mut stage_gh_tex = |path: &Option<String>| -> Option<String> {
                let p = path.as_deref()?;
                let binding = info.textures.iter().find(|t| t.bitmap_path == p)?;
                self.tex.stage(cache, dir, binding.bitmap_datum, 0)
            };
            let gh_base = stage_gh_tex(&gh.base_map);
            let gh_detail = stage_gh_tex(&gh.detail_map);
            let gh_refl = stage_gh_tex(&gh.reflection_map);
            let gh_bump = stage_gh_tex(&gh.bump_map);
            let gh_bump_detail = stage_gh_tex(&gh.bump_detail_map);
            let gh_si = stage_gh_tex(&gh.self_illum_map);
            let gh_ov = stage_gh_tex(&gh.overlay_map);
            let gh_ov_det = stage_gh_tex(&gh.overlay_detail_map);
            let gh_mask = stage_gh_tex(&gh.mask_map);
            let gh_warp = stage_gh_tex(&gh.warp_map);
            let gh_na = stage_gh_tex(&gh.noise_map_a);
            let gh_nb = stage_gh_tex(&gh.noise_map_b);
            let mut gh_val = json!({
                "kind": gh.kind,
                "blend_mode": gh.blend_mode,
                "tint": gh.tint,
                "refraction_scale": gh.refraction_scale,
                "fresnel_power": gh.fresnel_power,
                "fresnel_steepness": gh.fresnel_steepness,
                "normal_specular_power": gh.normal_specular_power,
                "env_specular_contribution": gh.env_specular_contribution,
                "opacity_fresnel_coefficient": gh.opacity_fresnel_coefficient,
                "opacity_fresnel_bias": gh.opacity_fresnel_bias,
                "scanline_speed": gh.scanline_speed,
                "scanline_scroll": gh.scanline_scroll,
                "self_illum_scroll": gh.self_illum_scroll,
                "emissive_intensity": gh.emissive_intensity,
                "overlay_intensity": gh.overlay_intensity,
                "overlay_tint": gh.overlay_tint,
                "layer_depth": gh.layer_depth,
                "layer_contrast": gh.layer_contrast,
                "layers_of_4": gh.layers_of_4,
                "depth_darken": gh.depth_darken,
                "texcoord_aspect_ratio": gh.texcoord_aspect_ratio,
                "warp_amount": gh.warp_amount,
                "edge_fade_power": gh.edge_fade_power,
                "edge_fade_center_tint": gh.edge_fade_center_tint,
                "edge_fade_edge_tint": gh.edge_fade_edge_tint,
                "base_map": gh_base.or_else(|| {
                    base.as_ref()
                        .filter(|b| b.starts_with("reach_glass_tint_"))
                        .cloned()
                }),
                "detail_map": gh_detail,
                "reflection_map": gh_refl,
                "bump_map": gh_bump,
                "bump_detail_map": gh_bump_detail,
                "self_illum_map": gh_si,
                "overlay_map": gh_ov,
                "overlay_detail_map": gh_ov_det,
                "mask_map": gh_mask,
                "warp_map": gh_warp,
                "noise_map_a": gh_na,
                "noise_map_b": gh_nb,
                "self_illum_mode": gh.self_illum_mode,
                "overlay_mode": gh.overlay_mode,
                "alpha_blend_source": gh.alpha_blend_source,
            });
            if let Some(obj) = gh_val.as_object_mut() {
                for (k, xf) in [
                    ("base_xform", gh.base_xform),
                    ("detail_xform", gh.detail_xform),
                    ("bump_xform", gh.bump_xform),
                    ("self_illum_xform", gh.self_illum_xform),
                    ("overlay_xform", gh.overlay_xform),
                    ("overlay_detail_xform", gh.overlay_detail_xform),
                    ("mask_xform", gh.mask_xform),
                    ("warp_xform", gh.warp_xform),
                    ("noise_a_xform", gh.noise_a_xform),
                    ("noise_b_xform", gh.noise_b_xform),
                ] {
                    if let Some(v) = xf {
                        obj.insert(k.to_string(), json!(v));
                    }
                }
            }
            summary["reach_glass_holo"] = gh_val;
        }

        // Stage 6-face environment cubemap (`environment_map` / `reflection_map`) for glass, shaders, and holograms.
        if group == "rmgl" || group == "rmsh" || group == "rmhg" {
            if let Some((cd, _)) = find_tex(&["environment_map", "reflection_map"]) {
                if let Some(faces) = self.tex.stage_cubemap(cache, dir, cd) {
                    let env_contrib = info
                        .constants
                        .get("environment_map_specular_contribution")
                        .map(|c| clean_nonneg(c[0], 0.55))
                        .unwrap_or(0.55);
                    summary["reflection"] = json!({
                        "cube_map": faces,
                        "perp_brightness": (env_contrib * 0.25).clamp(0.05, 1.0),
                        "para_brightness": env_contrib.clamp(0.15, 1.0),
                    });
                }
            }
        }

        if is_reach_glass_surface && summary.get("reach_glass_holo").is_none() {
            let ac = info
                .constants
                .get("albedo_color")
                .copied()
                .unwrap_or([0.55, 0.72, 0.85, 0.35]);
            summary["reach_glass_holo"] = json!({
                "kind": "glass",
                "base_map": base,
                "tint": [
                    clean_unit(ac[0], 0.55),
                    clean_unit(ac[1], 0.72),
                    clean_unit(ac[2], 0.85),
                    if ac[3].is_finite() && ac[3] > 0.02 { ac[3].clamp(0.05, 1.0) } else { 0.35 },
                ],
            });
        }

        // Mesh `uv0` already has `base_scale` baked; normalize material texture scales by `base_scale`
        // so `ce_material_spec.py` does not square UV tiling.
        summary["base_uv_baked"] = json!(true);
        summary["base_uv_scale"] = json!(base_scale);
        let bsx = if base_scale[0].abs() > 1e-6 { base_scale[0] } else { 1.0 };
        let bsy = if base_scale[1].abs() > 1e-6 { base_scale[1] } else { 1.0 };

        // Bump / normal map (non-terrain).
        if group != "rmtr" {
            if let Some((bd, xf)) = find_tex(&["bump_map", "normal_map"]) {
                if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                    let raw_scale = if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 };
                    summary["bump"] = json!({"map": png, "scale": raw_scale / bsx});
                }
            }
            if let Some((bd, xf)) = find_tex(&["detail_map", "detail_map2"]) {
                if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                    let sx = if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 } / bsx;
                    let sy = if xf[1].is_finite() && xf[1] != 0.0 { xf[1] } else { xf[0] } / bsy;
                    let aspect = if sx.abs() > 1e-6 { (sy / sx).abs() } else { 1.0 };
                    summary["detail"] = json!({
                        "primary": png,
                        "primary_scale": sx,
                        "primary_aspect": aspect,
                    });
                }
            }
        }

        // Self-illumination (aligned with `ir/legacy.rs` & `ce_material_spec.py`: `on_color`).
        if let Some((bd, xf)) = find_tex(&["self_illum_map", "emissive_map"]) {
            if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                let raw_si_scale = if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 };
                let intensity = info
                    .constants
                    .get("self_illum_intensity")
                    .map(|c| clean_nonneg(c[0], 1.0))
                    .unwrap_or(1.0);
                let color = info
                    .constants
                    .get("self_illum_color")
                    .map(|c| [
                        clean_nonneg(c[0], 1.0) * intensity,
                        clean_nonneg(c[1], 1.0) * intensity,
                        clean_nonneg(c[2], 1.0) * intensity,
                    ])
                    .unwrap_or([intensity, intensity, intensity]);
                summary["self_illum"] = json!({
                    "map": png,
                    "map_scale": raw_si_scale / bsx,
                    "additive": true,
                    "on_color": color,
                    "off_color": [0.0, 0.0, 0.0],
                });
            }
        }

        // Roughness hint wired into `h3_lighting` so `ir/legacy.rs` & PBR hints read it cleanly.
        if let Some(rough) = info.constants.get("roughness") {
            let r = clean_unit(rough[0], 0.5);
            let m = r.max(0.05);
            let power = (0.27291 * m.powf(-2.1973)).clamp(1.0, 4096.0);
            summary["h3_lighting"] = json!({
                "roughness": r,
                "normal_power": power,
                "glancing_power": power,
                "normal_tint": [1.0, 1.0, 1.0],
                "glancing_tint": [1.0, 1.0, 1.0],
                "fresnel_steepness": 5.0,
                "tint_blend": 0.0,
                "anti_shadow": 0.0,
                "analytical": 0.5,
                "area": 0.05,
                "coefficient": 0.5,
                "no_mask": false,
            });
        }

        // 4-layer terrain (`rmtr`): aligned with `h3_terrain` (`base_map = blend_map`,
        // `on: true` per active layer) so both `stage_ir.json` and `ce_material_spec.py`
        // emit `M_CE_EnvironmentTerrain` and validate every layer PNG.
        if group == "rmtr" {
            let blend_png = find_tex(&["blend_map"]).and_then(|(bd, _)| self.tex.stage(cache, dir, bd, 0));
            let mut layers = Vec::with_capacity(4);
            let mut any_layer = false;
            let mut first_base = None;
            for li in 0..4usize {
                let stage_p = |this: &mut Self, cache: &mut Cache, param: &str| -> Option<(String, [f32; 4])> {
                    let t = info.textures.iter().find(|t| t.parameter == param)?;
                    let png = this.tex.stage(cache, dir, t.bitmap_datum, 0)?;
                    Some((png, t.xform))
                };
                let b_tex = stage_p(self, cache, &format!("base_map_m_{li}"));
                let d_tex = stage_p(self, cache, &format!("detail_map_m_{li}"));
                let n_tex = stage_p(self, cache, &format!("bump_map_m_{li}"));
                let dn_tex = stage_p(self, cache, &format!("detail_bump_m_{li}"))
                    .or_else(|| stage_p(self, cache, &format!("bump_detail_map_m_{li}")));
                let active = b_tex.is_some() || d_tex.is_some() || n_tex.is_some() || dn_tex.is_some();
                if active {
                    any_layer = true;
                }
                let mut lobj = json!({"index": li, "on": active});
                if let Some((f, xf)) = b_tex {
                    if first_base.is_none() {
                        first_base = Some(f.clone());
                    }
                    lobj["base"] = json!(f);
                    lobj["base_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = d_tex {
                    lobj["detail"] = json!(f);
                    lobj["detail_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = n_tex {
                    lobj["bump"] = json!(f);
                    lobj["bump_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = dn_tex {
                    lobj["detail_bump"] = json!(f);
                    lobj["detail_bump_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                layers.push(lobj);
            }
            base = blend_png.clone().or(first_base);
            summary["base_map"] = json!(base);
            if any_layer {
                summary["h3_terrain"] = json!({
                    "blend_map": blend_png,
                    "layers": layers,
                    "tint": [1.0, 1.0, 1.0],
                });
            }
        }

        // Classify CE shader_class, alpha_mode, double_sided matching `ce_material_spec.py`:
        // - Water -> `"swat"` (`M_CE_H3Water` via `h3_water` + `water.h3_wave_height`)
        // - Glass / hologram / decal / curtain -> `"schi"` (`M_CE_TransparentAlphaTwoSided` via `shader_flags: 4`)
        // - Masked foliage/grates -> `"shad"` with `alpha_mode: "MASK"`, `double_sided: true` (`AlphaFromBase`)
        // - Opaque -> `"shad"` (`M_CE_Environment`)
        let (class, alpha_mode, double_sided) = if is_invis {
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(3);
            summary["shader_flags"] = json!(4u32);
            summary["chicago_stages"] = json!([]);
            ("schi", "BLEND", true)
        } else if group == "rmw" {
            let one = |name: &str, default: f32| -> f32 {
                info.constants
                    .get(name)
                    .map(|c| c[0])
                    .filter(|v| v.is_finite())
                    .unwrap_or(default)
            };
            let env_faces = find_tex(&["environment_map", "reflection_map"])
                .and_then(|(bd, _)| self.tex.stage_cubemap(cache, dir, bd));
            if let Some(ref faces) = env_faces {
                summary["reflection"] = json!({"cube_map": faces});
            }
            let wave_slope = info.textures.iter().find(|t| t.parameter == "wave_slope_array");
            let wave_disp = info
                .textures
                .iter()
                .find(|t| t.parameter == "wave_displacement_array");
            let ripple = wave_slope
                .or(wave_disp)
                .map(|t| t.bitmap_datum)
                .and_then(|bd| self.tex.stage_water_ripple(cache, dir, bd));
            let wc_tex_b = info
                .textures
                .iter()
                .find(|t| t.parameter == "watercolor_texture");
            let wc_tex = wc_tex_b.and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));
            let gs_tex = find_tex(&["global_shape_texture"])
                .and_then(|(bd, _)| self.tex.stage(cache, dir, bd, 0));
            let foam_b = info.textures.iter().find(|t| t.parameter == "foam_texture");
            let foam_tex = foam_b.and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));
            let foam_det_b = info
                .textures
                .iter()
                .find(|t| t.parameter == "foam_texture_detail");
            let foam_det_tex = foam_det_b.and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));

            let nonzero_rgb =
                |c: &[f32; 4]| c[0].abs() > 1e-5 || c[1].abs() > 1e-5 || c[2].abs() > 1e-5;
            let wc_pure_opt =
                info.options.get("watercolor").map(|s| s.as_str()) == Some("pure");
            let color = if wc_pure_opt || wc_tex.is_none() {
                info.constants
                    .get("water_color_pure")
                    .filter(|c| nonzero_rgb(c))
                    .or_else(|| info.constants.get("water_diffuse").filter(|c| nonzero_rgb(c)))
            } else {
                info.constants
                    .get("water_diffuse")
                    .filter(|c| nonzero_rgb(c))
                    .or_else(|| info.constants.get("water_color_pure").filter(|c| nonzero_rgb(c)))
            }
            .map(|c| {
                [
                    clean_unit(c[0], 0.06),
                    clean_unit(c[1], 0.11),
                    clean_unit(c[2], 0.14),
                ]
            })
            .unwrap_or([0.06, 0.11, 0.14]);

            let slope_def = one("slope_scaler", 0.5).max(0.01);
            let slope_range = [
                one("slope_range_x", slope_def),
                one("slope_range_y", slope_def),
            ];
            let wave_slope_scale = wave_slope
                .map(|t| [t.xform[0].abs().max(0.25), t.xform[1].abs().max(0.25)])
                .unwrap_or([2.0, 2.0]);
            let disp_tiling = wave_disp
                .map(|t| (t.xform[0] * t.xform[1]).abs())
                .unwrap_or(1.0);
            let raw_wh = one("wave_height", 0.01) + one("wave_height_aux", 0.0);
            let wave_height = if disp_tiling > 1e-4 && one("displacement_range_z", 0.0) > 0.0 {
                one("displacement_range_z", 0.0) * raw_wh / disp_tiling.sqrt()
            } else {
                raw_wh.max(0.02)
            };
            let bankalpha_depth = info
                .constants
                .get("bankalpha_infuence_depth")
                .or_else(|| info.constants.get("bankalpha_influence_depth"))
                .map(|c| c[0])
                .filter(|v| v.is_finite())
                .unwrap_or(0.22);
            let raw_foam_pow = one("foam_pow", 2.0);
            let foam_pow = if raw_foam_pow <= 1e-4 {
                2.0
            } else {
                raw_foam_pow.max(0.5)
            };
            let foam_height = info
                .constants
                .get("foam_height")
                .or_else(|| info.constants.get("foam_cut"))
                .map(|c| c[0])
                .filter(|v| v.is_finite())
                .unwrap_or(0.5);
            let mut h3_scrolls = serde_json::Map::new();
            for key_name in [
                "wave_slope_array",
                "wave_displacement_array",
                "foam_texture",
                "foam_texture_detail",
            ] {
                if let Some(&[du, dv]) = info.scrolls.get(key_name) {
                    if du.is_finite() && dv.is_finite() {
                        h3_scrolls.insert(
                            key_name.to_string(),
                            json!({"u": [1.0, du], "v": [1.0, dv]}),
                        );
                    }
                }
            }
            summary["shader_class"] = json!("swat");
            summary["h3_wave_height"] = json!(wave_height);
            summary["water"] = json!({"flags": 0, "h3_wave_height": wave_height});
            summary["h3_water"] = json!({
                "water_diffuse": color,
                "watercolor_coefficient": one("watercolor_coefficient", 1.0),
                "watercolor_texture": wc_tex,
                "watercolor_scale": wc_tex_b.map(|t| [t.xform[0], t.xform[1]]).unwrap_or([1.0, 1.0]),
                "global_shape_texture": gs_tex,
                "foam_texture": foam_tex,
                "foam_scale": foam_b.map(|t| [t.xform[0].abs().max(0.25), t.xform[1].abs().max(0.25)]).unwrap_or([2.0, 1.0]),
                "foam_texture_detail": foam_det_tex,
                "foam_detail_scale": foam_det_b.map(|t| [t.xform[0].abs().max(0.25), t.xform[1].abs().max(0.25)]).unwrap_or([3.0, 1.5]),
                "foam_height": foam_height,
                "foam_pow": foam_pow,
                "water_murkiness": one("water_murkiness", 3.0),
                "bankalpha_depth": bankalpha_depth,
                "fresnel_coefficient": one("fresnel_coefficient", 0.1),
                "fresnel_exponent": 2.5,
                "reflection_coefficient": one("reflection_coefficient", 0.5),
                "sunspot_cut": one("sunspot_cut", 0.05),
                "shadow_intensity_mark": one("shadow_intensity_mark", 0.0),
                "refraction_texcoord_shift": one("refraction_texcoord_shift", 0.03),
                "refraction_extinct_distance": info.constants.get("refraction_extinct_distance").map(|c| c[0]),
                "slope_range": slope_range,
                "detail_slope_scale": [
                    one("detail_slope_scale_x", 10.0),
                    one("detail_slope_scale_y", 3.0),
                    one("detail_slope_scale_z", 3.0),
                ],
                "detail_slope_steepness": one("detail_slope_steepness", 0.5),
                "wave_slope_scale": wave_slope_scale,
                "ripple_map": ripple,
                "options": {
                    "waveshape": info.options.get("waveshape"),
                    "watercolor": info.options.get("watercolor"),
                    "reflection": info.options.get("reflection"),
                    "refraction": info.options.get("refraction"),
                    "bankalpha": info.options.get("bankalpha"),
                    "global_shape": info.options.get("global_shape"),
                    "foam": info.options.get("foam"),
                },
            });
            summary["tag"] = json!({
                "flags": 1,
                "reflection_map": env_faces.as_ref().map(|f| json!({"faces": f})),
                "ripple_map_files": {"0": {"file": ripple}},
            });
            if !h3_scrolls.is_empty() {
                summary["h3_scrolls"] = Value::Object(h3_scrolls);
            }
            ("swat", "BLEND", true)
        } else if group == "rmgl"
            || group == "rmhg"
            || group == "rmcs"
            || group == "rmd"
            || path_low.contains("glass")
            || (group == "rmsh"
                && info.blend_mode != 0
                && info.options.get("alpha_test").is_none_or(|v| v == "none")
                && find_tex(&["alpha_test_map"]).is_none())
        {
            let ce_blend = match info.blend_mode {
                1 => 3u32, // additive
                2 => 1u32, // multiply
                4 => 2u32, // double multiply
                _ => 0u32, // alpha
            };
            let sflags = if group == "rmd" { 6u32 } else { 4u32 };
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(ce_blend);
            summary["shader_flags"] = json!(sflags); // two-sided bit (+ decal bit 2 for rmd)
            summary["chicago_stages"] = if let Some(ref b) = base {
                json!([{"map": b, "u_scale": 1.0, "v_scale": 1.0}])
            } else {
                json!([])
            };
            ("schi", "BLEND", true)
        } else if group == "rmfl"
            || info.options.get("alpha_test").is_some_and(|v| v != "none")
            || find_tex(&["alpha_test_map"]).is_some()
            || path_low.contains("foliage")
            || path_low.contains("alpha_test")
            || tpl_low.contains("alpha_test")
        {
            summary["shader_class"] = json!("shad");
            summary["base_map_has_alpha"] = json!(true);
            ("shad", "MASK", true)
        } else {
            summary["shader_class"] = json!("shad");
            ("shad", "OPAQUE", false)
        };

        StagedMaterial {
            key,
            class,
            alpha_mode,
            double_sided,
            base,
            base_scale,
            summary,
        }
    }
}

fn stage_collision(
    cache: &mut Cache,
    bsp_idx: usize,
    sbsp_datum: u32,
    sbsp_path: &str,
    dir: &Path,
    summary: &mut Summary,
) -> Result<(BspCollision, Value), Error> {
    let col = match collision::read(cache, sbsp_datum) {
        Ok(c) => c,
        Err(e) if bsp_idx > 0 => {
            summary.notes.push(format!(
                "Reach BSP {bsp_idx} ({sbsp_path}) has no world collision ({e}); staged render-only"
            ));
            let b = |k: usize| {
                cache
                    .map
                    .entry(sbsp_datum)
                    .and_then(|en| en.offset)
                    .and_then(|so| f32_at(&cache.map.data, so + 0xF0 + k * 4))
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0)
            };
            BspCollision {
                world_bounds: ([b(0), b(2), b(4)], [b(1), b(3), b(5)]),
                materials: collision::materials(cache, sbsp_datum),
                ..Default::default()
            }
        }
        Err(e) => return Err(e),
    };
    summary.bsp_surfaces += col.bsp_surfaces;
    summary.instances += col.instances;
    summary.instance_surfaces += col.instance_surfaces;
    summary.notes.extend(col.notes.iter().cloned());

    let materials: Vec<Value> = col
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (game, _) = game_material(&m.global_material);
            json!({
                "index": i,
                "shader_class": m.shader_group,
                "shader_path": m.shader_path,
                "datum": u32::MAX,
                "material_type": Value::Null,
                "game_material": game,
                "h2_material": m.global_material,
            })
        })
        .collect();
    let bin_name = format!("collision_{bsp_idx}.bin");
    let json_name = format!("collision_{bsp_idx}.json");
    let bin_path = dir.join("bsp").join(&bin_name);
    std::fs::write(&bin_path, col.collision.to_bin()).map_err(|e| Error::Io(bin_path, e))?;
    let (lo, hi) = col.collision.bounds().unwrap_or(col.world_bounds);
    let counts: serde_json::Map<String, Value> = ARRAY_ORDER
        .iter()
        .zip(col.collision.counts())
        .map(|(n, c)| (n.to_string(), json!(c)))
        .collect();
    let sizes: serde_json::Map<String, Value> = ARRAY_ORDER
        .iter()
        .zip(CE_SIZES)
        .map(|(n, s)| (n.to_string(), json!(s)))
        .collect();
    let bounds = json!({"min": lo, "max": hi});
    let doc = json!({
        "layout": "ce_pc_v7",
        "source_layout": "haloreach_mcc",
        "coordinate_space": "halo_wu",
        "tag_path": sbsp_path,
        "bsp_index": bsp_idx,
        "bin": format!("bsp/{bin_name}"),
        "array_order": ARRAY_ORDER,
        "counts": counts,
        "element_sizes": sizes,
        "world_bounds": bounds,
        "child_encoding": {"none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000"},
        "plane_encoding": {"flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"]},
        "surface_flag_bits": {"two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8},
        "materials": materials,
        "scenery_surfaces": {
            "objects": col.instances,
            "surfaces": col.instance_surfaces,
            "note": "Halo: Reach instanced geometry baked to world space after the BSP's own surfaces",
        },
    });
    write_json(&dir.join("bsp").join(&json_name), &doc)?;

    let info = json!({
        "collision": format!("bsp/{json_name}"),
        "collision_bin": format!("bsp/{bin_name}"),
        "collision_layout": "ce_pc_v7",
        "world_bounds": bounds,
        "collision_counts": doc["counts"],
        "collision_materials": crate::h2::stage::summary_materials(&doc),
    });
    Ok((col, info))
}

fn write_flat_lightmap(dir: &Path) -> Result<(), Error> {
    let img = Image {
        width: 4,
        height: 4,
        rgba: vec![FLAT_LIGHT, FLAT_LIGHT, FLAT_LIGHT, 255].repeat(16),
    };
    write_png(&dir.join("textures").join(FLAT_PAGE), &img)
}

/// Preview-decode Reach's `Lbsp + 0x2C` dual-VMF pixel intensity bitmap (`DXGI 77 = BC3`)
/// into `textures/reach_lightmap_0.png`.
///
/// NOTE: Applies a preview RGB×alpha envelope lift (`0.35 + a * 1.85`) pending exact
/// Reach Dual-VMF HLSL pixel-shader disassembly (disclosed in staging `notes`).
fn stage_lightmap_atlas(
    cache: &mut Cache,
    bsp_idx: usize,
    lbsp_datum: Option<u32>,
    dir: &Path,
) -> Option<(String, Option<String>)> {
    let atlas_page = format!("reach_lightmap_{bsp_idx}.png");
    let atlas_dir_page = format!("reach_lightmap_{bsp_idx}_dir.png");
    let lo = lbsp_datum.and_then(|d| cache.map.entry(d)?.offset)?;
    let mut intensity_bd: Option<u32> = None;
    let mut direction_bd: Option<u32> = None;
    let mut fallback_bd: Option<u32> = None;
    for off in [0x1Cusize, 0x2C, 0x3C, 0x4C, 0x5C] {
        let Some((grp, bd)) = cache.map.tagref(lo + off) else {
            continue;
        };
        if grp != Group::new(b"bitm") {
            continue;
        }
        if off == 0x2C && fallback_bd.is_none() {
            fallback_bd = Some(bd);
        }
        let low = cache
            .map
            .entry(bd)
            .map_or_else(String::new, |e| e.name.to_ascii_lowercase());
        if low.contains("intensity") && intensity_bd.is_none() {
            intensity_bd = Some(bd);
        } else if low.contains("direction") && direction_bd.is_none() {
            direction_bd = Some(bd);
        }
    }
    let int_bd = intensity_bd.or(fallback_bd)?;
    let (_desc, mut img) = bitmap::decode_top_mip(cache, int_bd, 0).ok()?;
    for px in img.rgba.chunks_exact_mut(4) {
        let a = f32::from(px[3]) / 255.0;
        let gain = 0.35 + a * 1.85;
        for c in 0..3 {
            let v = (f32::from(px[c]) / 255.0 * gain).clamp(0.0, 1.0);
            px[c] = (v * 255.0 + 0.5) as u8;
        }
        // Preserve `px[3]` so `M_CE_Environment` Dual-VMF receives authentic `vmfSplit = Lightmap.a`.
    }
    write_png(&dir.join("textures").join(&atlas_page), &img).ok()?;
    let dir_page = direction_bd.and_then(|dbd| {
        let (_dd, dir_img) = bitmap::decode_top_mip(cache, dbd, 0).ok()?;
        write_png(&dir.join("textures").join(&atlas_dir_page), &dir_img).ok()?;
        // Only emit as `dual_vmf_direction_texture` when the decoded BC5 channel carries
        // positive-Z Cartesian tangent vectors (`mean_b > 150` on lit texels); Reach DXGI 83
        // BC5_UNORM stores unit XY / spherical pairs (`p50_b == 128`) rather than `+Z`.
        let mut lit_count = 0usize;
        let mut sum_b = 0.0f64;
        for (px, dpx) in img.rgba.chunks_exact(4).zip(dir_img.rgba.chunks_exact(4)) {
            if px[0].max(px[1]).max(px[2]) > 8 {
                lit_count += 1;
                sum_b += f64::from(dpx[2]);
            }
        }
        (lit_count > 0 && (sum_b / lit_count as f64) > 150.0).then_some(atlas_dir_page.clone())
    });
    Some((atlas_page, dir_page))
}

pub(crate) fn transform_determinant(scale: f32, axes: [[f32; 3]; 3]) -> f32 {
    let cx = [
        axes[1][1] * axes[2][2] - axes[1][2] * axes[2][1],
        axes[1][2] * axes[2][0] - axes[1][0] * axes[2][2],
        axes[1][0] * axes[2][1] - axes[1][1] * axes[2][0],
    ];
    let det3 = axes[0][0] * cx[0] + axes[0][1] * cx[1] + axes[0][2] * cx[2];
    scale * det3
}

pub(crate) fn append_mesh_to_prim(
    mesh: &Mesh,
    part_idx: usize,
    transform: Option<(f32, [[f32; 3]; 3], [f32; 3])>,
    uv_scale: [f32; 2],
    has_atlas: bool,
    prim: &mut Prim,
    joint_count: usize,
) {
    append_mesh_to_prim_lm_opt(mesh, part_idx, transform, uv_scale, has_atlas, None, prim, joint_count, false);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_mesh_to_prim_with_node(
    mesh: &Mesh,
    part_idx: usize,
    transform: Option<(f32, [[f32; 3]; 3], [f32; 3])>,
    uv_scale: [f32; 2],
    has_atlas: bool,
    prim: &mut Prim,
    joint_count: usize,
    emit_node: bool,
) {
    append_mesh_to_prim_lm_opt(mesh, part_idx, transform, uv_scale, has_atlas, None, prim, joint_count, emit_node);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_mesh_to_prim_lm(
    mesh: &Mesh,
    part_idx: usize,
    transform: Option<(f32, [[f32; 3]; 3], [f32; 3])>,
    uv_scale: [f32; 2],
    has_atlas: bool,
    lm_uv_xform: Option<[f32; 4]>,
    prim: &mut Prim,
    joint_count: usize,
) {
    append_mesh_to_prim_lm_opt(mesh, part_idx, transform, uv_scale, has_atlas, lm_uv_xform, prim, joint_count, false);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_mesh_to_prim_lm_opt(
    mesh: &Mesh,
    part_idx: usize,
    transform: Option<(f32, [[f32; 3]; 3], [f32; 3])>,
    uv_scale: [f32; 2],
    has_atlas: bool,
    lm_uv_xform: Option<[f32; 4]>,
    prim: &mut Prim,
    joint_count: usize,
    emit_node: bool,
) {
    let part = &mesh.parts[part_idx];
    let tris = mesh.triangles(part);
    if tris.is_empty() {
        return;
    }
    let mirrored = transform.is_some_and(|(s, axes, _)| transform_determinant(s, axes) < 0.0);
    let rigid_joint = if mesh.node != 255 { mesh.node } else { 0 };
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    for raw_tri in tris {
        let tri = if mirrored {
            [raw_tri[0], raw_tri[2], raw_tri[1]]
        } else {
            raw_tri
        };
        for vi in tri {
            let out_i = *remap.entry(vi).or_insert_with(|| {
                let v = &mesh.vertices[vi as usize];
                let (pos, nrm, tan, bin) = if let Some((s, axes, origin)) = transform {
                    let xf_v = |p: [f32; 3]| -> [f32; 3] {
                        std::array::from_fn(|k| {
                            origin[k] + s * (p[0] * axes[0][k] + p[1] * axes[1][k] + p[2] * axes[2][k])
                        })
                    };
                    let sign_s = if s < 0.0 { -1.0 } else { 1.0 };
                    let sign_det = if mirrored { -1.0 } else { 1.0 };
                    let cross3 = |a: [f32; 3], b: [f32; 3]| [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    // Normal transforms by inverse-transpose A^-T = cof(M) / (s * det(M)),
                    // whose unit direction is sign(s * det(M)) * normalize(cof(M) * n).
                    let cof = [
                        cross3(axes[1], axes[2]),
                        cross3(axes[2], axes[0]),
                        cross3(axes[0], axes[1]),
                    ];
                    let xf_dir = |basis: [[f32; 3]; 3], sign: f32, d: [f32; 3]| -> [f32; 3] {
                        let r: [f32; 3] = std::array::from_fn(|k| {
                            sign * (d[0] * basis[0][k] + d[1] * basis[1][k] + d[2] * basis[2][k])
                        });
                        let l = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
                        if l < 1e-6 { [0.0, 0.0, 1.0] } else { [r[0] / l, r[1] / l, r[2] / l] }
                    };
                    (
                        xf_v(v.position),
                        xf_dir(cof, sign_det, v.normal),
                        xf_dir(axes, sign_s, v.tangent),
                        xf_dir(axes, sign_s, v.binormal),
                    )
                } else {
                    (v.position, v.normal, v.tangent, v.binormal)
                };
                let gpos = to_gltf(pos).map(|c| c * WU_TO_M);
                let gnrm = to_gltf(nrm);
                let gtan = to_gltf(tan);
                let gbin = to_gltf(bin);
                let cx = [
                    gnrm[1] * gtan[2] - gnrm[2] * gtan[1],
                    gnrm[2] * gtan[0] - gnrm[0] * gtan[2],
                    gnrm[0] * gtan[1] - gnrm[1] * gtan[0],
                ];
                let sign = if cx[0] * gbin[0] + cx[1] * gbin[1] + cx[2] * gbin[2] < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                let raw_lm = if has_atlas {
                    mesh.lightmap_uv.get(vi as usize).copied().unwrap_or([0.5, 0.5])
                } else {
                    [0.5, 0.5]
                };
                let lm = if let (true, Some([su, sv, ou, ov])) = (has_atlas, lm_uv_xform) {
                    [raw_lm[0] * su + ou, raw_lm[1] * sv + ov]
                } else {
                    raw_lm
                };
                let idx = prim.positions.len() as u32;
                prim.positions.push(gpos);
                prim.normals.push(gnrm);
                prim.tangents.push([gtan[0], gtan[1], gtan[2], sign]);
                prim.uv0.push([v.uv[0] * uv_scale[0], v.uv[1] * uv_scale[1]]);
                prim.uv1.push(lm);
                prim.incident.push([0.0, 0.0, 0.0]);
                if emit_node {
                    let node = mesh
                        .skin
                        .get(vi as usize)
                        .map(|(j, w)| {
                            let best = (0..4).max_by_key(|&k| w[k]).unwrap_or(0);
                            j[best]
                        })
                        .unwrap_or(rigid_joint);
                    prim.node.push([f32::from(node)]);
                }
                // For skinned models, EVERY primitive must carry JOINTS_0/WEIGHTS_0;
                // rigid submeshes bind cleanly to their rigid node joint.
                if joint_count > 0 {
                    let (j, w) = if !mesh.skin.is_empty() {
                        mesh.skin.get(vi as usize).copied().unwrap_or(([rigid_joint, 0, 0, 0], [255, 0, 0, 0]))
                    } else {
                        ([rigid_joint, 0, 0, 0], [255, 0, 0, 0])
                    };
                    let (nj, nw) = normalize_skin(j, w, joint_count);
                    prim.joints.push(nj);
                    prim.weights.push(nw);
                }
                idx
            });
            prim.indices.push(out_i);
        }
    }
}

fn stage_render_bsp(
    cache: &mut Cache,
    bsp_idx: usize,
    bsp: &BspGeometry,
    lbsp_datum: Option<u32>,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Result<Value, Error> {
    if bsp_idx == 0 {
        write_flat_lightmap(dir)?;
    }
    let atlas_info = stage_lightmap_atlas(cache, bsp_idx, lbsp_datum, dir);
    let atlas = atlas_info.as_ref().map(|(p, _)| p.clone());
    let atlas_dir = atlas_info.as_ref().and_then(|(_, d)| d.clone());
    let mut lightmap_pages = vec![FLAT_PAGE.to_string()];
    if let Some(ref a) = atlas {
        lightmap_pages.push(a.clone());
        let dir_msg = atlas_dir
            .as_deref()
            .map_or_else(String::new, |d| format!(" + tangent-space direction textures/{d}"));
        notes.push(format!(
            "Reach dual-VMF lightmap staged as textures/{a} (alpha lobe-split preserved){dir_msg}"
        ));
    }

    let mat_indices: Vec<usize> = bsp
        .materials
        .iter()
        .map(|&d| shaders.resolve(cache, dir, d))
        .collect();
    let fallback_mat = shaders.resolve(cache, dir, None);

    let mut groups: BTreeMap<(usize, usize), Prim> = BTreeMap::new();

    // 1. Clusters.
    for &mi in &bsp.clusters {
        let Some(mesh) = bsp.meshes.get(mi) else { continue };
        let use_atlas = atlas.is_some() && mesh.lightmap_uv.len() == mesh.vertices.len() && !mesh.lightmap_uv.is_empty();
        let page = if use_atlas { PAGE_ATLAS } else { PAGE_FLAT };
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = shaders.list[sidx].base_scale;
            let prim = groups.entry((sidx, page)).or_default();
            append_mesh_to_prim(mesh, pi, None, scale, use_atlas, prim, 0);
        }
    }

    // 2. Instanced geometry (flat lightmap page; shared instances lack per-instance atlas charts).
    for inst in &bsp.instances {
        let Some(mesh) = bsp.meshes.get(inst.mesh) else { continue };
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = shaders.list[sidx].base_scale;
            let prim = groups.entry((sidx, PAGE_FLAT)).or_default();
            append_mesh_to_prim(
                mesh,
                pi,
                Some((inst.scale, inst.axes, inst.origin)),
                scale,
                false,
                prim,
                0,
            );
        }
    }

    let mut gltf = Gltf::default();
    let mut prims = Vec::new();
    let mut total_tris = 0usize;
    let mut total_verts = 0usize;
    for ((sidx, page), prim) in groups {
        if prim.indices.is_empty() {
            continue;
        }
        total_tris += prim.indices.len() / 3;
        total_verts += prim.positions.len();
        let sh = &shaders.list[sidx];
        let name = format!("{}__lm{}", sh.key, page);
        let mut halo_meta = json!({
            "tag_path": sh.summary["tag_path"],
            "shader_class": sh.class,
            "material": sh.key,
            "lightmap_index": page,
            "lightmap_texture": lightmap_pages[page],
        });
        if page == PAGE_ATLAS {
            if let Some(ref dir_tex) = atlas_dir {
                halo_meta["dual_vmf_direction_texture"] = json!(dir_tex);
            }
        }
        let extras = json!({ "halo": halo_meta });
        let m = gltf.material(&name, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        prims.push(gltf.primitive(&prim, m));
    }
    let stem = format!("bsp_{bsp_idx}");
    gltf.write(&dir.join("bsp"), &stem, prims)?;

    Ok(json!({
        "render_triangles": total_tris,
        "render_vertices": total_verts,
        "lightmap_pages": lightmap_pages,
        "clusters": bsp.clusters.len(),
        "instances": bsp.instances.len(),
    }))
}

fn resolve_object_mode(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let oo = cache.map.entry(obj_datum)?.offset?;
    // Reach objects reference `hlmt` at `+0x64` (100 B); `hlmt + 0x00` is `mode`.
    let (g, hlmt_d) = cache.map.tagref(oo + 0x64)?;
    if g != Group::new(b"hlmt") {
        return None;
    }
    let ho = cache.map.entry(hlmt_d)?.offset?;
    let (mg, mode_d) = cache.map.tagref(ho)?;
    (mg == Group::new(b"mode")).then_some(mode_d)
}

fn stage_one_model(
    cache: &mut Cache,
    mode_datum: u32,
    jmad_datum: Option<u32>,
    shaders: &mut ShaderTable,
    dir: &Path,
    cache_map: &mut BTreeMap<u32, Option<(String, bool, bool)>>,
    jmad_cache: &mut BTreeMap<u32, Option<(crate::anim::DecodedGraphSummary, bool)>>,
) -> Option<(String, bool, bool)> {
    if let Some(existing) = cache_map.get(&mode_datum) {
        return existing.clone();
    }
    let mode_path = cache.map.entry(mode_datum)?.name.clone();
    let model = match geometry::read_model(cache, mode_datum) {
        Ok(m) => m,
        Err(_) => {
            cache_map.insert(mode_datum, None);
            return None;
        }
    };
    let mat_indices: Vec<usize> = model
        .materials
        .iter()
        .map(|&d| shaders.resolve(cache, dir, d))
        .collect();
    let fallback_mat = shaders.resolve(cache, dir, None);

    let has_skinned_verts = model
        .default_meshes
        .iter()
        .any(|&mi| model.meshes.get(mi).is_some_and(|m| !m.skin.is_empty()));
    let has_rigid_nodes = model
        .default_meshes
        .iter()
        .any(|&mi| model.meshes.get(mi).is_some_and(|m| m.skin.is_empty() && m.node != 255));
    let mut gltf_clips = Vec::new();
    if let Some(jd) = jmad_datum {
        if let Some((sum, _)) = jmad_cache
            .entry(jd)
            .or_insert_with(|| {
                crate::anim::reach_jmad::decode_graph(cache, jd, &model.joints, 32)
                    .ok()
                    .map(|g| (g, false))
            })
        {
            gltf_clips = sum.gltf_clips();
            gltf_clips.truncate(8);
        }
    }
    let skinned = !model.joints.is_empty()
        && (has_skinned_verts || (!gltf_clips.is_empty() && has_rigid_nodes));
    let used_rigid_node_skin = skinned && has_rigid_nodes;
    let joint_count = if skinned { model.joints.len() } else { 0 };

    let mut groups: BTreeMap<usize, Prim> = BTreeMap::new();
    for &mi in &model.default_meshes {
        let Some(mesh) = model.meshes.get(mi) else { continue };
        // Always transform rigid (`mesh.skin.is_empty()`) submeshes into model bind pose,
        // even inside mixed skinned + rigid models.
        let node_xf = if mesh.skin.is_empty() && mesh.node != 255 {
            model.node_poses.get(usize::from(mesh.node)).map(|&(r, t)| {
                let axes = [
                    [r[0][0], r[1][0], r[2][0]],
                    [r[0][1], r[1][1], r[2][1]],
                    [r[0][2], r[1][2], r[2][2]],
                ];
                (1.0f32, axes, t)
            })
        } else {
            None
        };
        let emit_node = model.joints.len() > 1;
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = shaders.list[sidx].base_scale;
            let prim = groups.entry(sidx).or_default();
            append_mesh_to_prim_with_node(mesh, pi, node_xf, scale, false, prim, joint_count, emit_node);
        }
    }

    let mut gltf = Gltf::default();
    let mut prims = Vec::new();
    for (sidx, prim) in groups {
        if prim.indices.is_empty() {
            continue;
        }
        let sh = &shaders.list[sidx];
        let extras = json!({
            "halo": {
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "material": sh.key,
            }
        });
        let m = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        prims.push(gltf.primitive(&prim, m));
    }
    if prims.is_empty() {
        cache_map.insert(mode_datum, None);
        return None;
    }

    let stem = format!("{}_{mode_datum:08x}", sanitize(&mode_path));
    let write_res = if skinned {
        gltf.write_skinned(&dir.join("models"), &stem, prims, &model.joints, 1.0, &gltf_clips)
    } else {
        gltf.write(&dir.join("models"), &stem, prims)
    };
    let out = write_res
        .ok()
        .map(|()| (format!("models/{stem}.gltf"), skinned, used_rigid_node_skin));
    cache_map.insert(mode_datum, out.clone());
    out
}

fn resolve_object_hlmt(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let oo = cache.map.entry(obj_datum)?.offset?;
    let (g, hlmt_d) = cache.map.tagref(oo + 0x64)?;
    (g == Group::new(b"hlmt")).then_some(hlmt_d)
}

fn resolve_object_jmad(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let hlmt_d = resolve_object_hlmt(cache, obj_datum)?;
    let ho = cache.map.entry(hlmt_d)?.offset?;
    let (jg, jmad_d) = cache.map.tagref(ho + 0x20)?;
    (jg == Group::new(b"jmad")).then_some(jmad_d)
}

fn build_reach_sky_lights(atmo: Option<&crate::reach::atmosphere::ReachAtmosphereInfo>) -> Option<Value> {
    let info = atmo?;
    let dir = info.sun_direction?;
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len <= 1e-4 {
        return None;
    }
    let u = [dir[0] / len, dir[1] / len, dir[2] / len];
    let to_sun = if u[2] < 0.0 { [-u[0], -u[1], -u[2]] } else { u };
    let pitch = to_sun[2].clamp(0.05, 0.999).asin();
    let yaw = to_sun[1].atan2(to_sun[0]);
    let color = info.sun_color.unwrap_or([1.0, 0.96, 0.90]);
    Some(json!([{
        "color": color,
        "power": 1.6,
        "yaw": yaw,
        "pitch": pitch,
        "affects_exteriors": true,
        "diameter": 0.05,
    }]))
}

fn stage_reach_lens_flare(
    cache: &mut Cache,
    lens_path: &str,
    dir: &Path,
    shaders: &mut ShaderTable,
) -> Option<Value> {
    let lens_off = cache
        .map
        .tags
        .iter()
        .find(|t| t.group == Group::new(b"lens") && t.name == lens_path && t.offset.is_some())
        .and_then(|t| t.offset)?;
    let (grp, bd) = cache.map.tagref(lens_off + 0x24)?;
    if grp != Group::new(b"bitm") {
        return None;
    }
    let png = shaders.tex.stage(cache, dir, bd, 0)?;
    Some(json!({
        "tag_path": lens_path,
        "horizontal_scale": 1.0,
        "vertical_scale": 1.0,
        "reflections": [{
            "bitmap": png,
            "position": 0.0,
            "radius": [0.35, 0.35],
            "brightness": [1.0, 1.0],
            "tint_argb": [1.0, 1.0, 1.0, 1.0],
        }],
    }))
}

/// Write a static object collision JSON (`collision/<stem>.json`) from flat
/// object-space triangles when non-empty. Returns the relative path under `dir`.
pub(crate) fn stage_object_collision_file(asset: &str, tris: &[f32], dir: &Path) -> Option<String> {
    if tris.len() < 9 {
        return None;
    }
    let col_dir = dir.join("collision");
    std::fs::create_dir_all(&col_dir).ok()?;
    let rel = format!("collision/{}.json", sanitize(asset));
    let doc = json!({
        "tag_path": asset,
        "units": "halo_wu",
        "triangles": tris,
    });
    write_json(&dir.join(&rel), &doc).ok()?;
    Some(rel)
}

/// Synthesize a node-local CE collision BSP descriptor + binary from flat
/// `phmo` solid triangles and attach `door["collision"] = [{"node", "bsp"}]`
/// when `h2_door["collision"]` is absent or empty.
pub(crate) fn attach_door_collision_from_tris(
    asset: &str,
    source_layout: &str,
    tris: &[f32],
    door: &mut Value,
    dir: &Path,
) {
    if tris.len() < 9 || door.get("collision").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty()) {
        return;
    }
    let nodes = door.get("nodes").and_then(|v| v.as_array());
    let poses = door.get("poses").and_then(|v| v.as_array());
    let mut target_node = 0usize;
    if let (Some(nodes), Some(poses)) = (nodes, poses) {
        let mut best = None;
        for (ni, nd) in nodes.iter().enumerate() {
            let rt = nd.get("t").and_then(|v| v.as_array());
            let rr = nd.get("r").and_then(|v| v.as_array());
            let moved = poses.iter().any(|frame| {
                let Some(entry) = frame.as_array().and_then(|f| f.get(ni)).and_then(|e| e.as_array()) else {
                    return false;
                };
                let ft = entry.first().and_then(|v| v.as_array());
                let fr = entry.get(1).and_then(|v| v.as_array());
                let dt = match (rt, ft) {
                    (Some(a), Some(b)) if a.len() >= 3 && b.len() >= 3 => {
                        (0..3).any(|k| (a[k].as_f64().unwrap_or(0.0) - b[k].as_f64().unwrap_or(0.0)).abs() > 1e-4)
                    }
                    _ => false,
                };
                let dr = match (rr, fr) {
                    (Some(a), Some(b)) if a.len() >= 4 && b.len() >= 4 => {
                        let dot: f64 = (0..4)
                            .map(|k| a[k].as_f64().unwrap_or(0.0) * b[k].as_f64().unwrap_or(0.0))
                            .sum();
                        dot.abs() < 0.9999
                    }
                    _ => false,
                };
                dt || dr
            });
            if moved {
                best = Some(ni);
                break;
            }
        }
        if let Some(n) = best {
            target_node = n;
        }
    }
    // Compute world-space rest pose of `target_node` so object-space `phmo`
    // triangles transform cleanly into node-local space (`rest[target_node]^-1`),
    // matching `h2_door_machines.py`'s `rest[:3,:3] * local + rest[:3,3]`.
    let rest_pose = nodes.and_then(|ns| {
        let mut world: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::with_capacity(ns.len());
        let mul3 = |a: [[f32; 3]; 3], b: [[f32; 3]; 3]| -> [[f32; 3]; 3] {
            std::array::from_fn(|r| {
                std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])
            })
        };
        let mul3v = |a: [[f32; 3]; 3], v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|r| a[r][0] * v[0] + a[r][1] * v[1] + a[r][2] * v[2])
        };
        for nd in ns {
            let parent = nd.get("parent").and_then(|v| v.as_i64()).unwrap_or(-1);
            let t = nd.get("t").and_then(|v| v.as_array());
            let q = nd.get("r").and_then(|v| v.as_array());
            let tv = t
                .filter(|a| a.len() >= 3)
                .map_or([0.0; 3], |a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                    ]
                });
            let qv = q
                .filter(|a| a.len() >= 4)
                .map_or([0.0, 0.0, 0.0, 1.0], |a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                        a[3].as_f64().unwrap_or(1.0) as f32,
                    ]
                });
            let [x, y, z, w] = qv;
            let r_loc = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
                [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
                [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
            ];
            let pose = if parent >= 0 {
                world.get(parent as usize).map_or((r_loc, tv), |&(pr, pt)| {
                    let rt = mul3v(pr, tv);
                    (mul3(pr, r_loc), [pt[0] + rt[0], pt[1] + rt[1], pt[2] + rt[2]])
                })
            } else {
                (r_loc, tv)
            };
            world.push(pose);
        }
        world.get(target_node).copied()
    });
    let to_node_local = |p: [f32; 3]| -> [f32; 3] {
        match rest_pose {
            Some((r, t)) => {
                let d = [p[0] - t[0], p[1] - t[1], p[2] - t[2]];
                [
                    r[0][0] * d[0] + r[1][0] * d[1] + r[2][0] * d[2],
                    r[0][1] * d[0] + r[1][1] * d[1] + r[2][1] * d[2],
                    r[0][2] * d[0] + r[1][2] * d[1] + r[2][2] * d[2],
                ]
            }
            None => p,
        }
    };
    let mut col = crate::h2::collision::Collision::default();
    for chunk in tris.chunks_exact(9) {
        let pts = [
            to_node_local([chunk[0], chunk[1], chunk[2]]),
            to_node_local([chunk[3], chunk[4], chunk[5]]),
            to_node_local([chunk[6], chunk[7], chunk[8]]),
        ];
        col.push_standalone(&pts, crate::h2::collision::TWO_SIDED, 0);
    }
    if col.surfaces.is_empty() {
        return;
    }
    let col_dir = dir.join("collision");
    if std::fs::create_dir_all(&col_dir).is_err() {
        return;
    }
    let stem = format!("{}_door.node{target_node}", sanitize(asset));
    let bin_name = format!("{stem}.bin");
    let json_rel = format!("collision/{stem}.json");
    if std::fs::write(col_dir.join(&bin_name), col.to_bin()).is_err() {
        return;
    }
    let (lo, hi) = col.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let counts: serde_json::Map<String, Value> = crate::h2::collision::ARRAY_ORDER
        .iter()
        .zip(col.counts())
        .map(|(n, c)| (n.to_string(), json!(c)))
        .collect();
    let meta = json!({
        "layout": "ce_pc_v7",
        "source_layout": source_layout,
        "coordinate_space": "halo_wu_node_local",
        "tag_path": asset,
        "bin": bin_name,
        "array_order": crate::h2::collision::ARRAY_ORDER,
        "counts": counts,
        "world_bounds": {"min": lo, "max": hi},
        "node": target_node,
    });
    if write_json(&dir.join(&json_rel), &meta).is_ok() {
        door["collision"] = json!([{"node": target_node, "bsp": json_rel}]);
    }
}

fn build_placements(
    cache: &mut Cache,
    dir: &Path,
    shaders: &mut ShaderTable,
    world_bounds: ([f32; 3], [f32; 3]),
    atmo: Option<&crate::reach::atmosphere::ReachAtmosphereInfo>,
    notes: &mut Vec<String>,
) -> (Value, Vec<Value>, Vec<Value>) {
    let mut entries = Vec::new();
    let mut placed_vfx = Vec::new();
    let mut player_starts = Vec::new();
    let mut lifts = Vec::new();
    let mut model_cache: BTreeMap<u32, Option<(String, bool, bool)>> = BTreeMap::new();
    let mut lift_cache: BTreeMap<u32, Vec<Value>> = BTreeMap::new();
    let mut jmad_cache: BTreeMap<u32, Option<(crate::anim::DecodedGraphSummary, bool)>> = BTreeMap::new();
    let mut prop_cache: BTreeMap<u32, serde_json::Map<String, Value>> = BTreeMap::new();
    let mut dev_motion_cache: BTreeMap<u32, crate::reach::device::DeviceMotion> = BTreeMap::new();
    let mut dev_spec_cache: BTreeMap<u32, Option<crate::reach::device::DeviceTagSpec>> = BTreeMap::new();
    let mut coll_tris_cache: BTreeMap<u32, Vec<f32>> = BTreeMap::new();
    let mut coll_rel_cache: BTreeMap<u32, Option<String>> = BTreeMap::new();
    let mut model_meta_cache: BTreeMap<u32, Option<crate::reach::model::ModelSummary>> = BTreeMap::new();
    let (dev_placements, dev_groups) = crate::reach::device::devices(&cache.map);
    let mut has_sky_entry = false;

    let mp_summary = crate::mp_props::reach_mp_summary(&cache.map);
    let mut mp_by_loc: BTreeMap<(String, String, [i32; 3]), Value> = BTreeMap::new();
    for p in &mp_summary.placements {
        let key = (
            p.group.clone(),
            p.asset.clone(),
            p.pos.map(|v| (v * 100.0).round() as i32),
        );
        mp_by_loc.entry(key).or_insert_with(|| p.to_mp_filter_json());
    }

    // Build directional sun from decoded Reach `fogg`/`skya` when available;
    // fall back to a neutral daylight preview only when neither defines a sun.
    let decoded_sky_lights = build_reach_sky_lights(atmo);
    let has_decoded_sun = decoded_sky_lights.is_some();
    let sky_lights = decoded_sky_lights.unwrap_or_else(|| {
        json!([{
            "color": [1.0, 0.96, 0.90],
            "power": 1.6,
            "yaw": 0.75,
            "pitch": 0.65,
            "affects_exteriors": true,
            "diameter": 0.05,
        }])
    });

    if let Some(scnr_off) = cache.map.first(Group::new(b"scnr")).and_then(|t| t.offset) {
        // 1. Skies (`scnr + 0x088`, TagRef to sky `scen`).
        let (sky_c, sky_p) = cache.map.block(scnr_off + 0x088, 0x10);
        if sky_c > 0 {
            if let Some((_, sky_datum)) = cache.map.tagref(sky_p) {
                let sky_name = cache
                    .map
                    .entry(sky_datum)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                let staged = resolve_object_mode(cache, sky_datum).and_then(|md| {
                    stage_one_model(cache, md, None, shaders, dir, &mut model_cache, &mut jmad_cache)
                });
                let mut e = json!({
                    "kind": "sky",
                    "tag_class": "scen",
                    "asset": sky_name,
                    "pos": [0.0, 0.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "scale": 1.0,
                    "world_scale": 1.0,
                    "lights": sky_lights.clone(),
                });
                if let Some((rel, sk, _)) = staged {
                    e["model"] = json!(rel);
                    if sk {
                        e["skeletal"] = json!(true);
                    }
                }
                entries.push(e);
                has_sky_entry = true;
            }
        }

        // 2. Scenario object placement blocks (verified strides on live Reach maps).
        const BLOCKS: &[(&str, &str, usize, usize, usize)] = &[
            ("scenery", "scen", 0x0FC, 0xDC, 0x108),
            ("vehicle", "vehi", 0x12C, 0xD0, 0x138),
            ("equipment", "eqip", 0x144, 0xB4, 0x150),
            ("weapon", "weap", 0x15C, 0xD0, 0x168),
            ("machine", "mach", 0x180, 0xE4, 0x18C),
            ("control", "ctrl", 0x1B0, 0xDC, 0x1BC),
            ("crate", "bloc", 0x600, 0xD8, 0x60C),
        ];
        for &(kind, tc, list_off, stride, pal_off) in BLOCKS {
            let (pn, pat) = cache.map.block(scnr_off + pal_off, 0x20);
            let palette: Vec<Option<(u32, String)>> = (0..pn)
                .map(|i| {
                    let (_, d) = cache.map.tagref(pat + i * 0x20)?;
                    let name = cache.map.entry(d)?.name.clone();
                    Some((d, name))
                })
                .collect();
            let (n, at) = cache.map.block(scnr_off + list_off, stride);
            for i in 0..n {
                let e = at + i * stride;
                let Ok(pi) = usize::try_from(i16_at(&cache.map.data, e).unwrap_or(-1)) else {
                    continue;
                };
                let Some(Some((obj_datum, asset))) = palette.get(pi).cloned() else {
                    continue;
                };
                if asset.is_empty() {
                    continue;
                }
                let pos = [
                    f32_at(&cache.map.data, e + 0x08).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x0C).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x10).unwrap_or(0.0),
                ];
                let rot = [
                    f32_at(&cache.map.data, e + 0x14).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x18).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x1C).unwrap_or(0.0),
                ];
                if !pos.iter().all(|v| v.is_finite()) || !rot.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let raw_scale = f32_at(&cache.map.data, e + 0x20).unwrap_or(1.0);
                let scale = if raw_scale.is_finite() && raw_scale > 0.01 && raw_scale < 100.0 {
                    raw_scale
                } else {
                    1.0
                };

                let mp_key = (
                    tc.to_string(),
                    asset.clone(),
                    pos.map(|v| (v * 100.0).round() as i32),
                );
                let mp_f = mp_by_loc.get(&mp_key);

                // Reach MP maps place Megalo spawn points as scenery/crates.
                let low = asset.to_ascii_lowercase();
                if low.contains("respawn_point") || low.contains("initial_spawn_point") || low.contains("mp_spawn_point") {
                    let team = mp_f
                        .and_then(|v| v.get("team"))
                        .and_then(|v| v.as_i64())
                        .filter(|&t| t >= 0)
                        .unwrap_or(0);
                    let mut start = json!({
                        "pos": pos,
                        "facing": rot[0],
                        "team": team,
                        "team_index": team,
                        "source": asset,
                    });
                    if let Some(f) = mp_f {
                        start["mp_filter"] = f.clone();
                    }
                    player_starts.push(start);
                }

                let skip_visual_model = is_reach_editor_only_marker_model(kind, &low);
                let jmad_datum = (!skip_visual_model)
                    .then(|| resolve_object_jmad(cache, obj_datum))
                    .flatten();
                let staged = if skip_visual_model {
                    None
                } else {
                    resolve_object_mode(cache, obj_datum).and_then(|md| {
                        stage_one_model(cache, md, jmad_datum, shaders, dir, &mut model_cache, &mut jmad_cache)
                    })
                };
                let used_rigid = staged.as_ref().is_some_and(|m| m.2);
                let jmad_val = jmad_datum.and_then(|jd| {
                    let entry = jmad_cache
                        .entry(jd)
                        .or_insert_with(|| {
                            crate::anim::reach_jmad::decode_graph(cache, jd, &[], 32)
                                .ok()
                                .map(|g| (g, false))
                        });
                    if let Some((sum, rigid_acc)) = entry {
                        *rigid_acc |= used_rigid;
                        Some(sum.to_manifest_json_with_skin(*rigid_acc, false))
                    } else {
                        None
                    }
                });
                let pushes = lift_cache
                    .entry(obj_datum)
                    .or_insert_with(|| phantom::lifts(&cache.map, obj_datum));
                if !pushes.is_empty() {
                    lifts.push(json!({
                        "asset": asset,
                        "tag_class": tc,
                        "pos": pos,
                        "rot": rot,
                        "scale": scale,
                        "phantoms": pushes.clone(),
                    }));
                }
                let mut item = json!({
                    "kind": kind,
                    "tag_class": tc,
                    "asset": asset,
                    "pos": pos,
                    "rot": rot,
                    "scale": scale,
                });
                if let Some((rel, sk, _)) = staged {
                    item["model"] = json!(rel);
                    if sk {
                        item["skeletal"] = json!(true);
                    }
                }
                if let Some(ag) = jmad_val {
                    item["animation_graph"] = ag;
                }
                if let Some(mp_f) = mp_f {
                    item["mp_filter"] = mp_f.clone();
                }
                if matches!(tc, "scen" | "bloc") {
                    let props_map = prop_cache.entry(obj_datum).or_insert_with(|| {
                        cache
                            .map
                            .entry(obj_datum)
                            .map(|oe| crate::reach::props::extract_prop(cache, oe).to_h2_prop_json())
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default()
                    });
                    if let Some(obj) = item.as_object_mut() {
                        for (k, v) in props_map {
                            if !obj.contains_key(k) {
                                obj.insert(k.clone(), v.clone());
                            }
                        }
                    }
                }
                if matches!(tc, "scen" | "bloc" | "mach" | "ctrl") && !skip_visual_model {
                    let solid_rel = coll_rel_cache
                        .entry(obj_datum)
                        .or_insert_with(|| {
                            let tris = coll_tris_cache
                                .entry(obj_datum)
                                .or_insert_with(|| phantom::solid_triangles(&cache.map, obj_datum));
                            stage_object_collision_file(&asset, tris, dir)
                        })
                        .clone();
                    if let Some(rel) = solid_rel {
                        item["collision"] = json!(rel);
                    }
                }
                if matches!(tc, "mach" | "ctrl") {
                    if let Some(dp) = dev_placements.iter().find(|d| {
                        d.group == tc
                            && d.object_datum == obj_datum
                            && (d.pos[0] - pos[0]).abs() < 1e-3
                            && (d.pos[1] - pos[1]).abs() < 1e-3
                            && (d.pos[2] - pos[2]).abs() < 1e-3
                    }) {
                        if let Some(dobj) = dp.to_h2_device_json(&dev_groups).as_object() {
                            if let Some(obj) = item.as_object_mut() {
                                for (k, v) in dobj {
                                    obj.insert(k.clone(), v.clone());
                                }
                            }
                        }
                    }
                    let dspec = dev_spec_cache
                        .entry(obj_datum)
                        .or_insert_with(|| crate::reach::device::inspect_device_tag(&cache.map, obj_datum))
                        .as_ref();
                    if tc == "ctrl" {
                        if let Some(spec) = dspec {
                            let h2_dev = item.as_object_mut().and_then(|o| o.get_mut("h2_device")).and_then(|v| v.as_object_mut());
                            if let Some(h2_dev) = h2_dev {
                                h2_dev.insert("control_type".into(), json!(spec.control_type));
                                if let Some(ref ps) = spec.press_sound {
                                    h2_dev.insert("press_sound".into(), json!(ps));
                                }
                            }
                        }
                    }
                    if tc == "mach" {
                        let motion = dev_motion_cache.entry(obj_datum).or_insert_with(|| {
                            crate::reach::device::decode_machine_motion(cache, obj_datum)
                                .unwrap_or(crate::reach::device::DeviceMotion::Static)
                        });
                        match motion {
                            crate::reach::device::DeviceMotion::Gear(v) => item["h2_motion"] = v.clone(),
                            crate::reach::device::DeviceMotion::Door(v) => {
                                let mut door = v.clone();
                                let tris = coll_tris_cache
                                    .entry(obj_datum)
                                    .or_insert_with(|| phantom::solid_triangles(&cache.map, obj_datum));
                                attach_door_collision_from_tris(&asset, "haloreach_mcc", tris, &mut door, dir);
                                item["h2_door"] = door;
                            }
                            crate::reach::device::DeviceMotion::Static => {}
                        }
                    }
                }
                let mut emitted_socket_vfx = false;
                if let Some(hlmt_d) = resolve_object_hlmt(cache, obj_datum) {
                    let ms = model_meta_cache
                        .entry(obj_datum)
                        .or_insert_with(|| crate::reach::model::inspect_model(&cache.map, hlmt_d, Some(obj_datum)));
                    if let Some(ms) = ms {
                        let mut attached_lights: Vec<Value> = Vec::new();
                        for s in &ms.attached_sockets {
                            let xfs = crate::reach::model::resolve_marker_transforms(
                                &s.sockets,
                                &ms.node_poses,
                                scale,
                            );
                            if let Some(l) = s.light.as_ref() {
                                let cutoff = l.far.max(l.radius);
                                for (offset, direction) in xfs {
                                    attached_lights.push(json!({
                                        "tag_path": l.tag_path,
                                        "marker": s.marker,
                                        "offset": offset,
                                        "direction": direction,
                                        "color_rgb": l.color,
                                        "intensity": l.intensity,
                                        "radius": l.radius,
                                        "cutoff_distance": cutoff,
                                        "light_type": l.light_type,
                                        "fov_rad": l.outer_cone,
                                        "inner_cone_rad": l.inner_cone,
                                        "flags": l.flags,
                                    }));
                                }
                            } else if s.group == "lens" {
                                if let Some(flare) = stage_reach_lens_flare(cache, &s.tag_path, dir, shaders) {
                                    for (offset, _) in xfs {
                                        attached_lights.push(json!({
                                            "tag_path": s.tag_path,
                                            "marker": s.marker,
                                            "offset": offset,
                                            "color_rgb": [1.0, 1.0, 1.0],
                                            "intensity": 0.0,
                                            "radius": 0.0,
                                            "lens_flare": flare,
                                        }));
                                    }
                                }
                            }
                        }
                        if !attached_lights.is_empty() && item.get("lights").is_none() {
                            item["lights"] = json!(attached_lights);
                        }
                        for s in &ms.attached_sockets {
                            if matches!(s.group.as_str(), "effe" | "prt3" | "beam" | "cntl" | "ltvl")
                                && crate::h4::stage::is_static_world_vfx_socket(tc, &s.tag_path)
                            {
                                let template = crate::h4::effect::suggest_niagara_template(&s.group, &s.tag_path);
                                placed_vfx.push(json!({
                                    "id": format!("placed_{}_{}_{}", tc, placed_vfx.len(), sanitize(&s.tag_path)),
                                    "tag_class": s.group,
                                    "tag_path": s.tag_path,
                                    "source_name": s.tag_path,
                                    "suggested_niagara": template,
                                    "pos": pos,
                                    "rotation_deg": crate::h4::stage::halo_euler_to_ue_frotator(rot),
                                    "scale_hint": scale.clamp(0.25, 4.0),
                                    "world_placed": true,
                                }));
                                emitted_socket_vfx = true;
                            }
                        }
                    }
                }
                if !emitted_socket_vfx && matches!(tc, "scen" | "mach" | "bloc") {
                    let iconic_template = if low.contains("man_cannon")
                        || low.contains("mancannon")
                        || low.contains("grav_lift")
                        || low.contains("launchpad")
                    {
                        Some(("NS_CE_TeleporterBeam", 1.25f32))
                    } else if low.contains("fusion_coil")
                        || low.contains("power_core")
                        || low.contains("plasma_battery")
                        || low.contains("shield_door")
                    {
                        Some(("NS_CE_Sparks", 0.9f32))
                    } else if low.contains("waterfall") {
                        Some(("NS_CE_Waterfall", 1.25f32))
                    } else {
                        None
                    };
                    if let Some((template, hint)) = iconic_template {
                        placed_vfx.push(json!({
                            "id": format!("placed_{}_{}_{}", tc, placed_vfx.len(), sanitize(&asset)),
                            "tag_class": "effe",
                            "tag_path": asset,
                            "source_name": asset,
                            "suggested_niagara": template,
                            "pos": pos,
                            "rotation_deg": crate::h4::stage::halo_euler_to_ue_frotator(rot),
                            "scale_hint": (scale * hint).clamp(0.25, 4.0),
                            "world_placed": true,
                        }));
                    }
                }
                entries.push(item);
            }
        }
    }

    if !has_sky_entry {
        entries.push(json!({
            "kind": "sky",
            "tag_class": "scen",
            "asset": "",
            "pos": [0.0, 0.0, 0.0],
            "rot": [0.0, 0.0, 0.0],
            "scale": 1.0,
            "world_scale": 1.0,
            "lights": sky_lights,
        }));
    }

    if player_starts.is_empty() {
        let mid = [
            0.5 * (world_bounds.0[0] + world_bounds.1[0]),
            0.5 * (world_bounds.0[1] + world_bounds.1[1]),
            0.5 * (world_bounds.0[2] + world_bounds.1[2]),
        ];
        player_starts.push(json!({"pos": mid, "facing": 0.0, "team": 0, "team_index": 0}));
    }

    let staged_models = model_cache.values().filter(|v| v.is_some()).count();
    notes.push(format!("{staged_models} placed object and sky model(s) staged"));
    let atgf_cnt = cache.map.tags.iter().filter(|t| t.group == Group::new(b"atgf") && t.offset.is_some()).count();
    let fogg_cnt = cache.map.tags.iter().filter(|t| t.group == Group::new(b"fogg") && t.offset.is_some()).count();
    if has_decoded_sun {
        let src = atmo.and_then(|a| a.sun_source.as_deref()).unwrap_or("skya");
        notes.push(format!("sky sun extracted from Reach {src} ({atgf_cnt} atgf / {fogg_cnt} fogg tag(s) present)"));
    } else {
        notes.push(format!(
            "sky lighting uses a neutral daylight fallback (no valid Reach sun direction in {atgf_cnt} atgf / {fogg_cnt} fogg tag(s))"
        ));
    }

    let object_names = scenario::extract_object_names(&cache.map);
    let trigger_volumes = scenario::extract_trigger_volumes(&cache.map);
    let soft_ceilings = scenario::extract_soft_ceilings(&cache.map);

    if !lifts.is_empty() {
        notes.push(format!("{} pushing phantom lift(s) staged", lifts.len()));
    }
    if !trigger_volumes.is_empty() {
        let kill_cnt = trigger_volumes.iter().filter(|v| v.is_kill).count();
        let safe_cnt = trigger_volumes.iter().filter(|v| v.is_safe).count();
        notes.push(format!(
            "{} trigger volume(s) staged ({kill_cnt} kill, {safe_cnt} safe)",
            trigger_volumes.len()
        ));
    }
    if !soft_ceilings.is_empty() {
        notes.push(format!("{} soft ceiling(s) staged", soft_ceilings.len()));
    }

    let tv_json: Vec<Value> = trigger_volumes
        .into_iter()
        .map(|v| {
            json!({
                "name": v.name,
                "object_name": v.object_name,
                "node_name": v.node_name,
                "forward": v.forward,
                "up": v.up,
                "position": v.position,
                "extents": v.extents,
                "is_kill": v.is_kill,
                "is_safe": v.is_safe,
            })
        })
        .collect();
    let sc_json: Vec<Value> = soft_ceilings
        .into_iter()
        .map(|c| {
            json!({
                "name": c.name,
                "kind": c.kind,
                "plane_count": c.plane_count,
                "sddt": c.sddt,
                "planes": c.planes,
                "triangles": c.triangles,
            })
        })
        .collect();

    let netgame_flags = mp_summary.all_netgame_flags();
    if !mp_summary.filters.is_empty() || !mp_summary.teleporter_pairs.is_empty() {
        notes.push(format!(
            "{} Reach MP placement filter(s), {} teleporter pair(s) validated",
            mp_summary.filters.len(),
            mp_summary.teleporter_pairs.len()
        ));
    }
    notes.extend(mp_summary.warnings);
    let mut placement = json!({
        "units": "halo_wu",
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": netgame_flags,
        "decals": [],
        "lifts": lifts,
        "trigger_volumes": tv_json,
        "soft_ceilings": sc_json,
    });
    crate::locations::stage(&mut placement, crate::locations::reach(&cache.map), notes);
    if !object_names.is_empty() {
        placement["object_names"] = json!(object_names);
    }
    if !dev_groups.is_empty() {
        placement["device_groups"] = json!(dev_groups
            .iter()
            .map(|g| json!({
                "name": g.name,
                "initial_value": g.initial_value,
                "flags": g.flags,
            }))
            .collect::<Vec<_>>());
    }
    let graphs: Vec<Value> = jmad_cache
        .into_values()
        .flatten()
        .map(|(sum, used_rigid)| sum.to_manifest_json_with_skin(used_rigid, false))
        .collect();
    (placement, graphs, placed_vfx)
}

/// Match `Lbsp` to `sbsp_path` by tag name first, falling back to the first
/// populated `Lbsp` only when no name match exists.
fn find_lbsp(cache: &Cache, sbsp_path: &str) -> Option<u32> {
    cache
        .map
        .tags
        .iter()
        .find(|t| {
            t.group == Group::new(b"Lbsp")
                && t.offset.is_some()
                && t.name == sbsp_path
                && !cache.map.resources_of(t.datum).is_empty()
        })
        .or_else(|| {
            cache.map.tags.iter().find(|t| {
                t.group == Group::new(b"Lbsp")
                    && t.offset.is_some()
                    && !cache.map.resources_of(t.datum).is_empty()
            })
        })
        .map(|t| t.datum)
}

fn decorator_material_index(
    cache: &mut Cache,
    shaders: &mut ShaderTable,
    dir: &Path,
    set: &crate::reach::decorator::DecoratorSet,
    model_mat_datum: Option<u32>,
) -> usize {
    let set_tex = set
        .texture_datum
        .and_then(|td| shaders.tex.stage(cache, dir, td, 0));
    let model_tex = if set_tex.is_none() {
        model_mat_datum.and_then(|d| {
            let idx = shaders.resolve(cache, dir, Some(d));
            shaders.list[idx]
                .base
                .clone()
                .filter(|b| !is_reach_standin_base(&b.to_ascii_lowercase()))
        })
    } else {
        None
    };
    let chosen_base = set_tex.or(model_tex);
    let key = shaders.unique_key(None, &format!("{}__decorator", set.tag_path));
    let summary = json!({
        "tag_path": set.tag_path,
        "shader_class": "shad",
        "reach_group": "dctr",
        "base_map": chosen_base,
        "base_map_has_alpha": true,
        "detail": {},
        "fogged": true,
    });
    let mat_idx = shaders.list.len();
    shaders.list.push(StagedMaterial {
        key,
        class: "shad",
        alpha_mode: "MASK",
        double_sided: true,
        base: chosen_base,
        base_scale: [1.0, 1.0],
        summary,
    });
    mat_idx
}

/// Stage Reach decorator variant models and emit `entries` with `"basis"`.
fn stage_reach_decorators(
    cache: &mut Cache,
    sbsp_datum: u32,
    shaders: &mut ShaderTable,
    placement: &mut Value,
    dir: &Path,
    notes: &mut Vec<String>,
) {
    const MAX_PER_SET: usize = 1500;
    let Ok((dec_sets, decs)) = crate::reach::decorator::placements(cache, sbsp_datum) else {
        return;
    };
    if decs.is_empty() {
        return;
    }
    let mut existing = placement
        .get("decorators")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    existing.extend(decs.iter().map(|d| d.to_json()));
    existing.truncate(4096);
    placement["decorators"] = json!(existing);

    let mut set_variants: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut staged_models = 0usize;
    for set in &dec_sets {
        let Some(md) = set.model_datum else {
            continue;
        };
        let Ok(model) = geometry::read_model(cache, md) else {
            continue;
        };
        let mut parts_to_write: Vec<(usize, usize)> = Vec::new();
        for &mi in &model.default_meshes {
            let Some(mesh) = model.meshes.get(mi) else {
                continue;
            };
            if mesh.vertices.is_empty() || mesh.indices.is_empty() {
                continue;
            }
            for (pi, part) in mesh.parts.iter().enumerate() {
                if part.is_drawn() && part.count > 0 {
                    parts_to_write.push((mi, pi));
                }
            }
        }
        if parts_to_write.is_empty() {
            continue;
        }
        let stem_base = sanitize(&set.tag_path);
        let mut mat_cache: BTreeMap<Option<u32>, usize> = BTreeMap::new();
        let mut rels = Vec::with_capacity(parts_to_write.len());
        for (vi, (mi, pi)) in parts_to_write.into_iter().enumerate() {
            let mesh = &model.meshes[mi];
            let part = &mesh.parts[pi];
            let model_mat = usize::try_from(part.material)
                .ok()
                .and_then(|k| model.materials.get(k).copied().flatten());
            let sidx = *mat_cache
                .entry(model_mat)
                .or_insert_with(|| decorator_material_index(cache, shaders, dir, set, model_mat));
            let mut prim = Prim::default();
            append_mesh_to_prim(mesh, pi, None, shaders.list[sidx].base_scale, false, &mut prim, 0);
            if prim.indices.is_empty() {
                continue;
            }
            let sh = &shaders.list[sidx];
            let mut gltf = Gltf::default();
            let extras = json!({
                "halo": {
                    "tag_path": sh.summary["tag_path"],
                    "shader_class": sh.class,
                    "material": sh.key,
                }
            });
            let m = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
            let prims = vec![gltf.primitive(&prim, m)];
            let stem = format!("{stem_base}__decorator{vi}");
            if gltf.write(&dir.join("models"), &stem, prims).is_ok() {
                rels.push(format!("models/{stem}.gltf"));
                staged_models += 1;
            }
        }
        if !rels.is_empty() {
            set_variants.insert(set.index, rels);
        }
    }
    if set_variants.is_empty() {
        return;
    }
    let mut by_set: BTreeMap<usize, Vec<&crate::reach::decorator::DecoratorPlacement>> = BTreeMap::new();
    for p in &decs {
        by_set.entry(p.set).or_default().push(p);
    }
    let mut new_entries = Vec::new();
    for (set_idx, bucket) in by_set {
        let Some(variants) = set_variants.get(&set_idx) else {
            continue;
        };
        let len = bucket.len();
        let take = len.min(MAX_PER_SET);
        for k in 0..take {
            let idx = if len <= MAX_PER_SET { k } else { (k * len) / take };
            let p = bucket[idx];
            let v_idx = usize::from(p.variant) % variants.len();
            let rel = &variants[v_idx];
            let axes = [
                crate::reach::decorator::rotate_vec(p.rot, [1.0, 0.0, 0.0]),
                crate::reach::decorator::rotate_vec(p.rot, [0.0, 1.0, 0.0]),
                crate::reach::decorator::rotate_vec(p.rot, [0.0, 0.0, 1.0]),
            ];
            let scale = if p.scale.is_finite() && p.scale > 0.05 { p.scale } else { 1.0 };
            new_entries.push(json!({
                "kind": "scenery",
                "asset": format!("{}:{}", p.asset, v_idx),
                "tag_class": "dctr",
                "model": rel,
                "skeletal": false,
                "origin_offset": [0.0, 0.0, 0.0],
                "pos": p.pos,
                "rot": [0.0, 0.0, 0.0],
                "basis": axes,
                "scale": scale,
                "decorator": true,
                "light": [0.75, 0.75, 0.75],
            }));
        }
    }
    let placed_cnt = new_entries.len();
    if let Some(entries) = placement.get_mut("entries").and_then(|v| v.as_array_mut()) {
        entries.extend(new_entries);
    }
    notes.push(format!(
        "{} Reach decorator placement(s) extracted ({placed_cnt} staged across {staged_models} variant mesh(es))",
        decs.len()
    ));
}

/// Stage an MCC Halo: Reach map into `dir`.
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();

    // Collect all `sbsp` tags referenced by `scnr + 0x50` (stride `0xAC`), or first loaded `sbsp`.
    let mut sbsp_datums: Vec<u32> = cache
        .map
        .first(Group::new(b"scnr"))
        .and_then(|t| t.offset)
        .map(|so| {
            let (bn, bat) = cache.map.block(so + 0x50, 0xAC);
            (0..bn)
                .filter_map(|i| cache.map.tagref(bat + i * 0xAC).map(|(_, d)| d))
                .collect()
        })
        .unwrap_or_default();
    if sbsp_datums.is_empty() {
        if let Some(d) = cache
            .map
            .tags
            .iter()
            .find(|t| t.group == Group::new(b"sbsp") && t.offset.is_some())
            .map(|t| t.datum)
        {
            sbsp_datums.push(d);
        }
    }
    if sbsp_datums.is_empty() {
        return Err(Error::Format("Reach map has no structure BSP (`sbsp`)".into()));
    }

    let mut notes = Vec::new();
    let atmo_info = crate::reach::atmosphere::extract_atmosphere(&cache.map);
    let mut shaders = ShaderTable::default();
    let mut bsp_entries = Vec::with_capacity(sbsp_datums.len());
    let mut primary_bounds = ([0.0; 3], [0.0; 3]);
    let mut primary_lbsp: Option<u32> = None;
    let mut all_sbsp_datums = Vec::new();

    for (bsp_idx, &sbsp_datum) in sbsp_datums.iter().enumerate() {
        let sbsp_path = cache
            .map
            .entry(sbsp_datum)
            .map(|e| e.name.clone())
            .unwrap_or_default();
        let lbsp_datum = find_lbsp(cache, &sbsp_path);
        if bsp_idx == 0 {
            primary_lbsp = lbsp_datum;
        }
        let (col_bsp, col_info) =
            stage_collision(cache, bsp_idx, sbsp_datum, &sbsp_path, dir, &mut summary)?;
        if bsp_idx == 0 {
            primary_bounds = col_bsp.world_bounds;
        }
        let geom = geometry::read_bsp(cache, sbsp_datum, lbsp_datum)?;
        if !geom.notes.is_empty() {
            summary.notes.push(format!(
                "{} Reach mesh note(s) on BSP {bsp_idx} (first: {})",
                geom.notes.len(),
                geom.notes[0]
            ));
        }
        let render_info = stage_render_bsp(
            cache,
            bsp_idx,
            &geom,
            lbsp_datum,
            dir,
            &mut shaders,
            &mut notes,
        )?;
        let mut entry = json!({
            "index": bsp_idx,
            "tag_path": sbsp_path,
            "gltf": format!("bsp/bsp_{bsp_idx}.gltf"),
        });
        for (k, v) in render_info
            .as_object()
            .into_iter()
            .flatten()
            .chain(col_info.as_object().into_iter().flatten())
        {
            entry[k] = v.clone();
        }
        bsp_entries.push(entry);
        all_sbsp_datums.push(sbsp_datum);
    }
    let _ = primary_lbsp;

    let (mut placement, animation_graphs, mut placed_vfx) = build_placements(
        cache,
        dir,
        &mut shaders,
        primary_bounds,
        atmo_info.as_ref(),
        &mut notes,
    );
    for (bsp_idx, sbsp_datum) in all_sbsp_datums.into_iter().enumerate() {
        stage_reach_decorators(cache, sbsp_datum, &mut shaders, &mut placement, dir, &mut notes);
        if let Some(sbsp_off) = cache.map.entry(sbsp_datum).and_then(|e| e.offset) {
            let clusters_doc = scenario::extract_clusters_json(&cache.map, sbsp_off, bsp_idx);
            write_json(&dir.join(format!("bsp/clusters_{bsp_idx}.json")), &clusters_doc)?;
        }
    }
    if let Some(wx) = atmo_info.as_ref().and_then(|a| a.weather_effect.as_ref()) {
        placement["weather"] = json!([{
            "name": wx,
            "palette": [{"index": 0, "tag_path": wx, "name": wx}],
            "systems": [{"system": wx}],
        }]);
    }
    let sound_manifest = crate::reach::sound::extract_manifest(&cache.map);
    if !sound_manifest.sounds.is_empty()
        || !sound_manifest.emitters.is_empty()
        || !sound_manifest.sound_environments.is_empty()
        || !sound_manifest.loops.is_empty()
        || !sound_manifest.background_zones.is_empty()
    {
        let sounds_dir = dir.join("sounds_out");
        std::fs::create_dir_all(&sounds_dir).map_err(|e| Error::Io(sounds_dir.clone(), e))?;
        write_json(&sounds_dir.join("sounds.json"), &sound_manifest.to_sounds_json())?;
        notes.push(format!(
            "Reach audio extracted: {} sound(s), {} sound_environment(s), {} cluster zone(s)",
            sound_manifest.sounds.len(),
            sound_manifest.sound_environments.len(),
            sound_manifest.background_zones.len()
        ));
    }
    let placed_vfx_count = placed_vfx.len();
    let vfx_descs = crate::reach::effect::collect_vfx_descriptors(&cache.map);
    let vfx_hints = crate::reach::effect::collect_vfx_hints(&cache.map);
    if !placed_vfx.is_empty() || !vfx_descs.is_empty() {
        placed_vfx.extend(vfx_descs.into_iter().map(|d| json!(d)));
        placement["vfx_descriptors"] = json!(placed_vfx);
        notes.push(format!(
            "{} Reach VFX descriptor(s) collected ({} world-placed)",
            placement["vfx_descriptors"].as_array().map_or(0, Vec::len),
            placed_vfx_count
        ));
    }
    let atmosphere_ext = atmo_info.as_ref().map(|a| a.to_ir());
    if atmosphere_ext.is_some() {
        notes.push("Reach atmosphere parameters extracted from atgf/fogg/cfxs/skya".into());
    }
    summary.notes.extend(notes);

    for (kind, list) in placement.as_object().into_iter().flatten() {
        if let Some(a) = list.as_array() {
            summary.placements.insert(kind.clone(), a.len());
        }
    }
    write_json(&dir.join("placement.json"), &placement)?;

    let mut materials = serde_json::Map::new();
    for sh in &shaders.list {
        materials.entry(sh.key.clone()).or_insert_with(|| {
            json!({
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "alpha_mode": sh.alpha_mode,
                "double_sided": sh.double_sided,
                "base_map": sh.base,
                "shader": sh.summary,
            })
        });
    }
    write_json(&dir.join("materials.json"), &Value::Object(materials))?;

    let mut seen = BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));

    let (zone_sets, world_bounds) = crate::ir::legacy::build_zone_sets_and_world_bounds(
        &bsp_entries,
        scenario::extract_zone_sets(&cache.map, sbsp_datums.len()),
    );
    let counts: serde_json::Map<String, Value> = summary
        .placements
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": "haloreach_mcc",
        "game": "haloreach",
        "map_name": cache.map.name,
        "scenario": cache.map.scenario,
        "map_type": scenario::map_type_name(&cache.map),
        "units": "meters",
        "world_unit_meters": 3.048,
        "gltf_up_axis": "Y",
        "coordinate_contract": {
            "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
            "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
            "yaw_ue_deg": "-degrees(yaw_halo)",
            "halo_wu_to_blam_wu": "identity",
        },
        "world_bounds": world_bounds,
        "bsps": bsp_entries,
        "models": [],
        "animation_graphs": animation_graphs,
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
            "trigger_volumes": placement["trigger_volumes"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    let mut manifest = manifest;
    if let Some(ref atmo) = atmosphere_ext {
        manifest["atmosphere_ext"] = json!(atmo);
    }
    if !vfx_hints.is_empty() {
        manifest["vfx_emitters"] = json!(vfx_hints);
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    crate::ir::legacy::write_wave3_sidecars(
        dir,
        crate::reach::script::extract(&cache.map).as_ref(),
        crate::reach::scenario_ai::extract(&cache.map).as_ref(),
        crate::reach::cinematic::extract(&cache.map).as_ref(),
        Some(&zone_sets),
    )?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reach::geometry::{Part, Vertex};

    #[test]
    fn mixed_rigid_and_skinned_append_and_mirrored_winding_work() {
        let mesh = Mesh {
            vertices: vec![
                Vertex { position: [0.0, 0.0, 0.0], uv: [0.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [1.0, 0.0, 0.0], uv: [1.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [0.0, 1.0, 0.0], uv: [0.0, 1.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
            ],
            parts: vec![Part { material: 0, first: 0, count: 3, kind: 0 }],
            indices: vec![0, 1, 2],
            index_type: 3,
            node: 2,
            ..Mesh::default()
        };
        // Rigid mesh appended into a skinned model (joint_count=4) must still emit JOINTS_0/WEIGHTS_0 bound to joint 2!
        let mut prim = Prim::default();
        append_mesh_to_prim(&mesh, 0, None, [1.0, 1.0], false, &mut prim, 4);
        assert_eq!(prim.joints.len(), prim.positions.len());
        assert_eq!(prim.joints[0], [2, 0, 0, 0]);
        assert_eq!(prim.weights[0], [255, 0, 0, 0]);

        // 1. Negative scale with proper rotation (s=-1, M=I): winding flips, normal flips to -Z (glTF -Y), tangent flips to -X!
        let mut mprim = Prim::default();
        let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        append_mesh_to_prim(&mesh, 0, Some((-1.0, ident, [0.0; 3])), [1.0, 1.0], false, &mut mprim, 0);
        assert!((mprim.positions[1][0] - 0.0).abs() < 1e-4 && (mprim.positions[2][0] + WU_TO_M).abs() < 1e-4);
        assert!((mprim.normals[0][1] + 1.0).abs() < 1e-4);
        assert!((mprim.tangents[0][0] + 1.0).abs() < 1e-4);

        // 2. Reflected basis with positive scale (s=+1, M=diag(-1, 1, 1)): winding flips, Halo normal +Z stays +Z (glTF +Y), tangent flips to -X and w=-1!
        let mut rprim = Prim::default();
        let refl = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        append_mesh_to_prim(&mesh, 0, Some((1.0, refl, [0.0; 3])), [1.0, 1.0], false, &mut rprim, 0);
        assert!((rprim.positions[1][0] - 0.0).abs() < 1e-4 && (rprim.positions[2][0] + WU_TO_M).abs() < 1e-4);
        assert!((rprim.normals[0][1] - 1.0).abs() < 1e-4);
        assert!((rprim.tangents[0][0] + 1.0).abs() < 1e-4 && (rprim.tangents[0][3] + 1.0).abs() < 1e-4);

        // 3. Negative scale with reflected basis (s=-1, M=diag(-1, 1, 1) -> proper 180 deg X rotation, det=+1):
        // winding unchanged, Halo normal +Z -> -Z (glTF -Y), Halo tangent +X -> +X!
        let mut pprim = Prim::default();
        append_mesh_to_prim(&mesh, 0, Some((-1.0, refl, [0.0; 3])), [1.0, 1.0], false, &mut pprim, 0);
        assert!((pprim.positions[1][0] - WU_TO_M).abs() < 1e-4);
        assert!((pprim.normals[0][1] + 1.0).abs() < 1e-4);
        assert!((pprim.tangents[0][0] - 1.0).abs() < 1e-4 && (pprim.tangents[0][3] - 1.0).abs() < 1e-4);

        // clean_unit sanitizes NaN instead of propagating it!
        assert_eq!(clean_unit(f32::NAN, 0.5), 0.5);
    }

    #[test]
    fn build_placements_emits_lifts_trigger_volumes_and_soft_ceilings_into_ir() {
        use crate::reach::cache::{CacheFile, HEADER_SIZE};

        let put_i16 = |b: &mut [u8], o: usize, v: i16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let put_u64 = |b: &mut [u8], o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
        let put_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let put_block = |b: &mut [u8], at: usize, count: u32, ptr: u32| {
            put_u32(b, at, count);
            put_u32(b, at + 4, ptr);
        };
        let put_tagref = |b: &mut [u8], at: usize, grp: &[u8; 4], datum: u32| {
            put_u32(b, at, u32::from_be_bytes(*grp));
            put_u32(b, at + 12, datum);
        };

        let debug_off: usize = HEADER_SIZE;
        let debug_sz: usize = 0x1000;
        let tag_off: usize = debug_off + debug_sz;
        let tag_sz: usize = 0x5000;
        let mut buf = vec![0u8; tag_off + tag_sz];
        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

        buf[0..4].copy_from_slice(b"daeh");
        put_u32(&mut buf, 4, 13);
        buf[0x0C] = 6;
        buf[0xC0..0xCB].copy_from_slice(b"synth_stage");
        put_u64(&mut buf, 0x2E0, vbase);
        put_u32(&mut buf, 0x4DC, debug_off as u32);
        put_u32(&mut buf, 0x4E0, debug_sz as u32);
        put_u32(&mut buf, 0x4DC + 16, tag_off as u32);
        put_u32(&mut buf, 0x4E0 + 16, tag_sz as u32);

        let tn_buf = debug_off;
        let tn_idx = debug_off + 0x100;
        let names = [
            b"levels\\s\\s\0".as_slice(),
            b"levels\\s\\design\0",
            b"objects\\man_cannon\0",
            b"objects\\man_cannon_hlmt\0",
            b"objects\\man_cannon_phmo\0",
        ];
        let mut cur = 0usize;
        for (i, n) in names.iter().enumerate() {
            buf[tn_buf + cur..tn_buf + cur + n.len()].copy_from_slice(n);
            put_u32(&mut buf, tn_idx + i * 4, cur as u32);
            cur += n.len();
        }
        put_u32(&mut buf, 0x20, 5);
        put_u32(&mut buf, 0x24, tn_buf as u32);
        put_u32(&mut buf, 0x28, cur as u32);
        put_u32(&mut buf, 0x2C, tn_idx as u32);

        let sid_buf = debug_off + 0x200;
        let sid_idx = debug_off + 0x300;
        let sid_sets = debug_off + 0x380;
        let sids = [
            b"\0".as_slice(),
            b"kill_zone\0",
            b"upper_cap\0",
            b"obj_cannon\0",
        ];
        let mut scur = 0usize;
        for (i, s) in sids.iter().enumerate() {
            buf[sid_buf + scur..sid_buf + scur + s.len()].copy_from_slice(s);
            put_u32(&mut buf, sid_idx + i * 4, scur as u32);
            scur += s.len();
        }
        put_u32(&mut buf, sid_sets, sids.len() as u32);
        put_u32(&mut buf, 0x30, sids.len() as u32);
        put_u32(&mut buf, 0x34, sid_buf as u32);
        put_u32(&mut buf, 0x38, scur as u32);
        put_u32(&mut buf, 0x3C, sid_idx as u32);
        put_u32(&mut buf, 0x40, 1);
        put_u32(&mut buf, 0x44, sid_sets as u32);

        let ih_off = tag_off;
        let groups_off = tag_off + 0x100;
        let inst_off = tag_off + 0x200;
        let scnr_off = tag_off + 0x300;
        let sddt_off = tag_off + 0xA00;
        let bloc_off = tag_off + 0xB00;
        let hlmt_off = tag_off + 0xC00;
        let phmo_off = tag_off + 0xD00;
        let extra = tag_off + 0x1000;

        put_u32(&mut buf, ih_off, 5);
        put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
        put_u32(&mut buf, ih_off + 0x10, 5);
        put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
        buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");
        put_u64(&mut buf, 0x2E8, to_va(ih_off));

        for (i, (&g, o)) in [b"scnr", b"sddt", b"bloc", b"hlmt", b"phmo"]
            .iter()
            .zip([scnr_off, sddt_off, bloc_off, hlmt_off, phmo_off])
            .enumerate()
        {
            put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(*g));
            put_u16(&mut buf, inst_off + i * 8, i as u16);
            put_u16(&mut buf, inst_off + i * 8 + 2, 0x500 + i as u16);
            put_u32(&mut buf, inst_off + i * 8 + 4, to_ptr(o));
        }

        let sddt_datum = (0x501u32 << 16) | 1;
        let bloc_datum = (0x502u32 << 16) | 2;
        let hlmt_datum = (0x503u32 << 16) | 3;
        let phmo_datum = (0x504u32 << 16) | 4;

        // scnr: 1 sddt, 1 object_name, 1 crate placement, 1 kill trigger_volume
        let sdref_off = extra;
        let objn_off = extra + 0x40;
        let tv_off = extra + 0x100;
        let kill_off = extra + 0x200;
        let bpal_off = extra + 0x300;
        let bplc_off = extra + 0x400;
        let sc_off = extra + 0x600;
        let tri_off = extra + 0x700;
        let ptype_off = extra + 0x800;
        let pmat_off = extra + 0x900;
        let cap_off = extra + 0xA00;

        put_block(&mut buf, scnr_off + 0x05C, 1, to_ptr(sdref_off));
        put_tagref(&mut buf, sdref_off, b"sddt", sddt_datum);
        put_block(&mut buf, scnr_off + 0x0F0, 1, to_ptr(objn_off));
        put_u32(&mut buf, objn_off, 3);
        put_block(&mut buf, scnr_off + 0x280, 1, to_ptr(tv_off));
        put_u32(&mut buf, tv_off, 1);
        put_i16(&mut buf, tv_off + 0x04, -1);
        put_f32(&mut buf, tv_off + 0x10, 1.0);
        put_f32(&mut buf, tv_off + 0x24, 1.0);
        put_f32(&mut buf, tv_off + 0x34, 10.0);
        put_f32(&mut buf, tv_off + 0x38, 10.0);
        put_f32(&mut buf, tv_off + 0x3C, 4.0);
        put_block(&mut buf, scnr_off + 0x4C8, 1, to_ptr(kill_off));
        put_i16(&mut buf, kill_off, 0);
        put_block(&mut buf, scnr_off + 0x60C, 1, to_ptr(bpal_off));
        put_tagref(&mut buf, bpal_off, b"bloc", bloc_datum);
        put_block(&mut buf, scnr_off + 0x600, 1, to_ptr(bplc_off));
        put_i16(&mut buf, bplc_off, 0);
        put_f32(&mut buf, bplc_off + 0x08, 12.0);

        put_block(&mut buf, sddt_off + 0x40, 1, to_ptr(sc_off));
        put_u32(&mut buf, sc_off, 2);
        put_u16(&mut buf, sc_off + 0x04, 0);
        put_block(&mut buf, sc_off + 0x08, 1, to_ptr(tri_off));
        put_f32(&mut buf, tri_off + 8, -1.0);
        put_f32(&mut buf, tri_off + 12, 25.0);

        put_tagref(&mut buf, bloc_off + 0x64, b"hlmt", hlmt_datum);
        put_tagref(&mut buf, hlmt_off + 0x30, b"phmo", phmo_datum);
        put_block(&mut buf, phmo_off + 0x38, 1, to_ptr(ptype_off));
        put_u32(&mut buf, ptype_off, 1 << 2);
        put_f32(&mut buf, ptype_off + 0x34, 100.0);
        put_f32(&mut buf, ptype_off + 0x38, 15.0);
        put_block(&mut buf, phmo_off + 0x68, 1, to_ptr(pmat_off));
        put_i16(&mut buf, pmat_off + 0x0C, 0);
        put_block(&mut buf, phmo_off + 0x8C, 1, to_ptr(cap_off));
        put_i16(&mut buf, cap_off + 0x04, 0);
        put_f32(&mut buf, cap_off + 0x40, 2.0);
        put_f32(&mut buf, cap_off + 0x60 + 8, 3.0);

        let map = CacheFile::from_image("synth_stage".into(), buf).unwrap();
        let mut cache = Cache::from_map(map);
        let dir = std::env::temp_dir().join("blam_cache_reach_stage_placements_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("models")).unwrap();

        let mut shaders = ShaderTable::default();
        let mut notes = Vec::new();
        let (placement, _graphs, _placed_vfx) =
            build_placements(&mut cache, &dir, &mut shaders, ([-10.0; 3], [10.0; 3]), None, &mut notes);

        assert_eq!(placement["lifts"].as_array().unwrap().len(), 1);
        assert_eq!(placement["lifts"][0]["asset"], "objects\\man_cannon");
        assert_eq!(placement["lifts"][0]["tag_class"], "bloc");
        assert_eq!(placement["trigger_volumes"].as_array().unwrap().len(), 1);
        assert_eq!(placement["trigger_volumes"][0]["name"], "kill_zone");
        assert_eq!(placement["trigger_volumes"][0]["is_kill"], true);
        assert_eq!(placement["soft_ceilings"].as_array().unwrap().len(), 1);
        assert_eq!(placement["soft_ceilings"][0]["name"], "upper_cap");
        assert_eq!(placement["soft_ceilings"][0]["plane_count"], 1);
        assert_eq!(placement["object_names"], json!(["obj_cannon"]));

        write_json(&dir.join("placement.json"), &placement).unwrap();
        write_json(
            &dir.join("manifest.json"),
            &json!({
                "source": "haloreach_mcc",
                "game": "haloreach",
                "map_name": "synth_stage",
                "map_type": "Multiplayer",
                "bsps": [{"gltf": "bsp/bsp_0.gltf"}],
            }),
        )
        .unwrap();
        let ir = crate::ir::from_legacy_staging(&dir).unwrap();
        assert_eq!(ir.placements.lifts_count, 1);
        assert_eq!(ir.trigger_volumes.len(), 1);
        assert!(ir.trigger_volumes[0].is_kill);
        assert_eq!(ir.soft_ceilings.len(), 1);
        assert_eq!(ir.soft_ceilings[0].plane_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reach_filters_rasterizer_lut_and_synthesizes_translucent_standin_glass() {
        assert!(is_rasterizer_lut_path("rasterizer\\diffusetable"));
        assert!(is_rasterizer_lut_path("rasterizer\\direction_lut_1002"));
        assert!(!is_rasterizer_lut_path("levels\\solo\\m20\\bitmaps\\m20_security_light_blue_gradient_01_illum"));
        assert!(is_reach_standin_base("shaders_default_bitmaps_bitmaps_gray_50_percent.png"));

        let dir = std::env::temp_dir().join("blam_cache_reach_glass_lut_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("textures")).unwrap();

        let map_buf = vec![0u8; crate::reach::cache::HEADER_SIZE];
        let _ = map_buf;
        let lut_info = ReachShaderInfo {
            datum: 0x0001_0001,
            group: "rmsh".into(),
            tag_path: "levels\\solo\\m20\\shaders\\m20_interior_security_light_blue_grad".into(),
            definition: None,
            template: None,
            blend_mode: 0,
            dual_vmf: false,
            dual_vmf_metadata: None,
            options: BTreeMap::new(),
            textures: vec![
                crate::reach::shader::ReachTextureBinding {
                    parameter: "tex_0".into(),
                    bitmap_datum: 1,
                    bitmap_path: "rasterizer\\diffusetable".into(),
                    xform_index: 0,
                    xform: [1.0, 1.0, 0.0, 0.0],
                },
                crate::reach::shader::ReachTextureBinding {
                    parameter: "tex_1".into(),
                    bitmap_datum: 2,
                    bitmap_path: "levels\\solo\\m20\\bitmaps\\m20_security_light_blue_gradient_01_illum".into(),
                    xform_index: 1,
                    xform: [1.0, 1.0, 0.0, 0.0],
                },
            ],
            constants: BTreeMap::new(),
            scrolls: BTreeMap::new(),
            terrain_layers: Vec::new(),
            glass_holo: None,
        };
        let mut fake_cache = Cache::from_map(
            crate::reach::CacheFile::from_image(
                "synth_lut".into(),
                {
                    let mut b = vec![0u8; crate::reach::cache::HEADER_SIZE + 0x5000];
                    let debug_off = crate::reach::cache::HEADER_SIZE;
                    let res_off = debug_off + 0x1000;
                    let tag_off = res_off + 0x1000;
                    let tag_sz = 0x3000usize;
                    let vbase: u64 = 0x1_C000_0000;
                    b[0..4].copy_from_slice(b"daeh");
                    b[4..8].copy_from_slice(&13u32.to_le_bytes());
                    let tot = b.len() as u32;
                    b[8..12].copy_from_slice(&tot.to_le_bytes());
                    b[0x0C] = 6;
                    b[0x2E0..0x2E8].copy_from_slice(&vbase.to_le_bytes());
                    b[0x2E8..0x2F0].copy_from_slice(&vbase.to_le_bytes());
                    b[0x4DC..0x4E0].copy_from_slice(&(debug_off as u32).to_le_bytes());
                    b[0x4E0..0x4E4].copy_from_slice(&0x1000u32.to_le_bytes());
                    b[0x4E4..0x4E8].copy_from_slice(&(res_off as u32).to_le_bytes());
                    b[0x4E8..0x4EC].copy_from_slice(&0x1000u32.to_le_bytes());
                    b[0x4EC..0x4F0].copy_from_slice(&(tag_off as u32).to_le_bytes());
                    b[0x4F0..0x4F4].copy_from_slice(&(tag_sz as u32).to_le_bytes());
                    b[tag_off + 0x08..tag_off + 0x10].copy_from_slice(&(vbase + 0x100).to_le_bytes());
                    b[tag_off + 0x18..tag_off + 0x20].copy_from_slice(&(vbase + 0x200).to_le_bytes());
                    b[tag_off + 0x48..tag_off + 0x4C].copy_from_slice(b"sgat");
                    b
                },
            )
            .unwrap(),
        );
        let mut table = ShaderTable::default();
        let lut_staged = table.build_material(&mut fake_cache, &dir, &lut_info);
        assert!(lut_staged.base.is_none());

        let glass_info = ReachShaderInfo {
            datum: 0x0002_0002,
            group: "rmsh".into(),
            tag_path: "objects\\props\\human\\oni\\furniture\\workstation_short\\shaders\\oni_glass_tinted_blue".into(),
            definition: None,
            template: None,
            blend_mode: 3,
            dual_vmf: false,
            dual_vmf_metadata: None,
            options: BTreeMap::new(),
            textures: vec![],
            constants: BTreeMap::new(),
            scrolls: BTreeMap::new(),
            terrain_layers: Vec::new(),
            glass_holo: None,
        };
        let glass_staged = table.build_material(&mut fake_cache, &dir, &glass_info);
        let glass_png = glass_staged.base.as_ref().expect("synthesized glass png");
        assert!(glass_png.starts_with("reach_glass_tint_"));
        assert_eq!(glass_staged.alpha_mode, "BLEND");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_mesh_to_prim_lm_applies_lightmap_uv_chart_transform() {
        let mesh = Mesh {
            vertices: vec![
                Vertex { position: [0.0, 0.0, 0.0], uv: [0.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [1.0, 0.0, 0.0], uv: [1.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [0.0, 1.0, 0.0], uv: [0.0, 1.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
            ],
            lightmap_uv: vec![[0.2, 0.4], [0.8, 0.4], [0.2, 0.8]],
            parts: vec![Part { material: 0, first: 0, count: 3, kind: 0 }],
            indices: vec![0, 1, 2],
            index_type: 3,
            ..Mesh::default()
        };
        let mut prim = Prim::default();
        append_mesh_to_prim_lm(
            &mesh,
            0,
            None,
            [1.0, 1.0],
            true,
            Some([0.5, 0.25, 0.125, 0.375]),
            &mut prim,
            0,
        );
        assert!((prim.uv1[0][0] - (0.2 * 0.5 + 0.125)).abs() < 1e-5);
        assert!((prim.uv1[0][1] - (0.4 * 0.25 + 0.375)).abs() < 1e-5);
    }

    #[test]
    fn attach_door_collision_transforms_object_tris_into_node_local_space() {
        let dir = std::env::temp_dir().join(format!(
            "blam_reach_door_col_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let mut door = json!({
            "nodes": [
                {"name": "root", "parent": -1, "t": [0.0, 0.0, 0.0], "r": [0.0, 0.0, 0.0, 1.0]},
                {"name": "hinge", "parent": 0, "t": [10.0, 0.0, 0.0], "r": [0.0, 0.0, s, s]}
            ],
            "poses": [[
                [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
                [[12.0, 0.0, 0.0], [0.0, 0.0, s, s]]
            ]]
        });
        let tris = [10.0, 1.0, 2.0, 10.0, 2.0, 2.0, 11.0, 1.0, 2.0];
        attach_door_collision_from_tris("test\\door", "reach", &tris, &mut door, &dir);
        let entry = &door["collision"][0];
        assert_eq!(entry["node"], 1);
        let bsp_rel = entry["bsp"].as_str().expect("bsp rel path");
        let meta: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(bsp_rel)).unwrap()).unwrap();
        assert_eq!(meta["node"], 1);
        let min = meta["world_bounds"]["min"].as_array().unwrap();
        let max = meta["world_bounds"]["max"].as_array().unwrap();
        assert!((min[0].as_f64().unwrap() - 1.0).abs() < 1e-4);
        assert!((min[1].as_f64().unwrap() + 1.0).abs() < 1e-4);
        assert!((min[2].as_f64().unwrap() - 2.0).abs() < 1e-4);
        assert!((max[0].as_f64().unwrap() - 2.0).abs() < 1e-4);
        assert!((max[1].as_f64().unwrap() - 0.0).abs() < 1e-4);
        assert!((max[2].as_f64().unwrap() - 2.0).abs() < 1e-4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
