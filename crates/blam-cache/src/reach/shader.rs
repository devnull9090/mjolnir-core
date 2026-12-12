//! MCC Halo: Reach render method (`rmsh`, `rmtr`, `rmw `, `rmgl`, `rmhg`, `rmfl`,
//! `rmd `, `rmcs`) shader, glass/hologram, and 4-layer terrain parameter extraction.
//!
//! Verified on live Reach maps (`20_sword_slayer.map`, `forge_halo.map`):
//! - `+0x00`: `rmdf` TagRef (16 B; categories @ `+0x10` stride `0x18`, options @ `+0x04` stride `0x1C`)
//! - `+0x20`: selected category option indices (`i16` each)
//! - `+0x38`: postprocess block (`rmt2` TagRef @ `+0x00`, textures @ `+0x10` stride `0x18`,
//!   real constants @ `+0x1C` stride `0x10`, routes @ `+0x50` stride `4`,
//!   animations @ `+0x5C` stride `0x24`, `blend_mode: u32` @ `+0x68`, `flags: u32` @ `+0x6C`)
//! - `rmt2`: `+0x48` constant parameter string IDs, `+0x6C` texture parameter string IDs.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::h2::cache::Group;
use crate::reach::cache::{f32_at, i16_at, u32_at};
use crate::reach::CacheFile;

/// Shader groups sharing Reach's render-method layout.
pub const RENDER_METHOD_GROUPS: [&[u8; 4]; 9] = [
    b"rmsh", b"rmtr", b"rmw ", b"rmgl", b"rmhg", b"rmfl", b"rmd ", b"rmcs", b"rmss",
];

#[derive(Debug, Clone, Serialize)]
pub struct ReachTextureBinding {
    pub parameter: String,
    pub bitmap_datum: u32,
    pub bitmap_path: String,
    pub xform_index: u8,
    pub xform: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachTerrainLayer {
    pub index: usize,
    pub base_map: Option<String>,
    pub detail_map: Option<String>,
    pub bump_map: Option<String>,
    pub detail_bump_map: Option<String>,
}

/// Structured Reach glass (`rmgl`) and hologram (`rmhg`) surface bindings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReachGlassHoloInfo {
    pub kind: String,
    pub blend_mode: u32,
    pub tint: [f32; 4],
    pub refraction_scale: f32,
    pub fresnel_power: f32,
    pub fresnel_steepness: f32,
    pub normal_specular_power: f32,
    pub env_specular_contribution: f32,
    pub opacity_fresnel_coefficient: f32,
    pub opacity_fresnel_bias: f32,
    pub scanline_speed: f32,
    pub scanline_scroll: [f32; 2],
    pub self_illum_scroll: [f32; 2],
    pub emissive_intensity: f32,
    pub overlay_intensity: f32,
    pub overlay_tint: [f32; 4],
    pub layer_depth: f32,
    pub layer_contrast: f32,
    pub layers_of_4: f32,
    pub depth_darken: f32,
    pub texcoord_aspect_ratio: f32,
    pub warp_amount: [f32; 2],
    pub edge_fade_power: f32,
    pub edge_fade_center_tint: [f32; 4],
    pub edge_fade_edge_tint: [f32; 4],
    pub base_map: Option<String>,
    pub detail_map: Option<String>,
    pub reflection_map: Option<String>,
    pub bump_map: Option<String>,
    pub bump_detail_map: Option<String>,
    pub self_illum_map: Option<String>,
    pub overlay_map: Option<String>,
    pub overlay_detail_map: Option<String>,
    pub mask_map: Option<String>,
    pub warp_map: Option<String>,
    pub noise_map_a: Option<String>,
    pub noise_map_b: Option<String>,
    pub base_xform: Option<[f32; 4]>,
    pub detail_xform: Option<[f32; 4]>,
    pub bump_xform: Option<[f32; 4]>,
    pub self_illum_xform: Option<[f32; 4]>,
    pub overlay_xform: Option<[f32; 4]>,
    pub overlay_detail_xform: Option<[f32; 4]>,
    pub mask_xform: Option<[f32; 4]>,
    pub warp_xform: Option<[f32; 4]>,
    pub noise_a_xform: Option<[f32; 4]>,
    pub noise_b_xform: Option<[f32; 4]>,
    pub self_illum_mode: Option<String>,
    pub overlay_mode: Option<String>,
    pub alpha_blend_source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachDualVmfMetadata {
    pub enabled: bool,
    pub basis_count: u8,
    pub postprocess_flags: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity_bitmap: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction_bitmap: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analytic_bitmap: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachShaderInfo {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub definition: Option<String>,
    pub template: Option<String>,
    pub blend_mode: u32,
    pub dual_vmf: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dual_vmf_metadata: Option<ReachDualVmfMetadata>,
    pub options: BTreeMap<String, String>,
    pub textures: Vec<ReachTextureBinding>,
    pub constants: BTreeMap<String, [f32; 4]>,
    pub scrolls: BTreeMap<String, [f32; 2]>,
    pub terrain_layers: Vec<ReachTerrainLayer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass_holo: Option<ReachGlassHoloInfo>,
}

pub fn is_render_method(group: Group) -> bool {
    RENDER_METHOD_GROUPS.iter().any(|g| group == Group::new(g))
}

fn is_default_standin(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    low.contains("default_bitmaps")
        || low.ends_with("gray_50_percent")
        || low.ends_with("default_detail")
        || low.ends_with("color_black_alpha_black")
}

/// Decode a Reach animation function block into `(repeats_per_second)`.
fn decode_slide_rate(period: f32, fn_bytes: &[u8]) -> Option<f32> {
    if !period.is_finite() || period <= 0.0 || fn_bytes.len() < 12 {
        return None;
    }
    let lo = f32_at(fn_bytes, 4)?;
    let hi = f32_at(fn_bytes, 8)?;
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let span = hi - lo;
    let (eff_period, repeats) = match *fn_bytes.first()? {
        0 => (period, span),
        3 => {
            if fn_bytes.len() < 0x34 {
                return None;
            }
            let wave = fn_bytes[0x20];
            if !matches!(wave, 6 | 7) {
                return None;
            }
            let freq = f32_at(fn_bytes, 0x24)?;
            let wlo = f32_at(fn_bytes, 0x2C)?;
            let whi = f32_at(fn_bytes, 0x30)?;
            if !freq.is_finite()
                || freq <= 0.0
                || !(0.0..=1.0).contains(&wlo)
                || !(0.0..=1.0).contains(&whi)
            {
                return None;
            }
            (period / freq, span * (whi - wlo))
        }
        _ => return None,
    };
    let rate = repeats / eff_period;
    (rate.is_finite() && rate.abs() > 1e-6).then_some(rate)
}

fn read_options(map: &CacheFile, root: usize, rmdf_off: Option<usize>) -> BTreeMap<String, String> {
    let mut cats: Vec<(String, Vec<String>)> = Vec::new();
    if let Some(d_off) = rmdf_off {
        let (cn, cat) = map.block(d_off.saturating_add(0x10), 0x18);
        for ci in 0..cn {
            let co = cat + ci * 0x18;
            let cname = u32_at(&map.data, co)
                .map(|sid| map.string(sid).to_string())
                .unwrap_or_default();
            let (on, oat) = map.block(co + 4, 0x1C);
            let mut olist = Vec::with_capacity(on);
            for oi in 0..on {
                let oname = u32_at(&map.data, oat + oi * 0x1C)
                    .map(|sid| map.string(sid).to_string())
                    .unwrap_or_default();
                olist.push(oname);
            }
            cats.push((cname, olist));
        }
    }
    let mut out = BTreeMap::new();
    let (opt_n, opt_at) = map.block(root.saturating_add(0x20), 2);
    for oi in 0..opt_n {
        let idx = i16_at(&map.data, opt_at + oi * 2).unwrap_or(-1);
        if let Some((cname, olist)) = cats.get(oi) {
            if cname.is_empty() {
                continue;
            }
            let val = usize::try_from(idx)
                .ok()
                .and_then(|u| olist.get(u))
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| idx.to_string());
            out.insert(cname.clone(), val);
        }
    }
    out
}

fn read_scrolls(
    map: &CacheFile,
    post_at: usize,
    const_names: &[String],
) -> BTreeMap<String, [f32; 2]> {
    let mut out: BTreeMap<String, [f32; 2]> = BTreeMap::new();
    let (an, aat) = map.block(post_at.saturating_add(0x5C), 0x24);
    let (rn, rat) = map.block(post_at.saturating_add(0x50), 4);
    if an == 0 || rn == 0 {
        return out;
    }

    let mut anims: Vec<(u32, f32)> = Vec::with_capacity(an);
    for ai in 0..an {
        let ao = aat + ai * 0x24;
        let kind = u32_at(&map.data, ao).unwrap_or(u32::MAX);
        let inp_sid = u32_at(&map.data, ao + 4).unwrap_or(0);
        let period = f32_at(&map.data, ao + 0x0C).unwrap_or(0.0);
        let fn_size = u32_at(&map.data, ao + 0x10).unwrap_or(0) as usize;
        let fn_ptr = u32_at(&map.data, ao + 0x1C).unwrap_or(0);
        // Only time-driven UV translation animations (empty input string ID, kind 5=U or 6=V).
        let rate = if matches!(kind, 5 | 6) && map.string(inp_sid).is_empty() && fn_size >= 12 {
            map.offset(fn_ptr)
                .and_then(|fat| map.data.get(fat..fat.saturating_add(fn_size)))
                .and_then(|bytes| decode_slide_rate(period, bytes))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        anims.push((kind, rate));
    }

    for ri in 0..rn {
        let ro = rat + ri * 4;
        let anim_idx = map.data.get(ro + 2).copied().unwrap_or(u8::MAX) as usize;
        let tgt = map.data.get(ro + 3).copied().unwrap_or(u8::MAX) as usize;
        let Some(&(kind, rate)) = anims.get(anim_idx) else {
            continue;
        };
        if rate.abs() <= 1e-6 {
            continue;
        }
        let Some(cname) = const_names.get(tgt).filter(|s| !s.is_empty()) else {
            continue;
        };
        let entry = out.entry(cname.clone()).or_insert([0.0, 0.0]);
        if kind == 5 && entry[0] == 0.0 {
            entry[0] = rate;
        } else if kind == 6 && entry[1] == 0.0 {
            entry[1] = rate;
        }
    }
    out
}

fn build_glass_holo(
    group: Group,
    blend_mode: u32,
    options: &BTreeMap<String, String>,
    textures: &[ReachTextureBinding],
    constants: &BTreeMap<String, [f32; 4]>,
    scrolls: &BTreeMap<String, [f32; 2]>,
) -> Option<ReachGlassHoloInfo> {
    let is_glass = group == Group::new(b"rmgl");
    let is_holo = group == Group::new(b"rmhg");
    if !is_glass && !is_holo {
        return None;
    }

    let tex_any_bind = |param: &str| -> Option<&ReachTextureBinding> {
        textures
            .iter()
            .find(|t| t.parameter == param && !t.bitmap_path.is_empty())
    };
    let tex_real_bind = |param: &str| -> Option<&ReachTextureBinding> {
        tex_any_bind(param).filter(|t| !is_default_standin(&t.bitmap_path))
    };
    let pick = |b: Option<&ReachTextureBinding>| -> (Option<String>, Option<[f32; 4]>) {
        match b {
            Some(t) => (Some(t.bitmap_path.clone()), Some(t.xform)),
            None => (None, None),
        }
    };
    let tex_any = |param: &str| -> Option<String> { tex_any_bind(param).map(|t| t.bitmap_path.clone()) };
    let k1 = |name: &str, default: f32| -> f32 {
        constants
            .get(name)
            .map(|c| clean_f(c[0]))
            .filter(|v| *v != 0.0 || constants.contains_key(name))
            .unwrap_or(default)
    };
    let k4 = |name: &str, default: [f32; 4]| -> [f32; 4] {
        constants.get(name).copied().unwrap_or(default)
    };

    let (base_map, base_xform) = pick(
        tex_real_bind("base_map")
            .or_else(|| tex_real_bind("albedo_map"))
            .or_else(|| (!is_holo).then(|| tex_any_bind("base_map")).flatten()),
    );
    let (detail_map, detail_xform) = pick(tex_real_bind("detail_map"));
    let reflection_map = tex_any("environment_map").or_else(|| tex_any("reflection_map"));
    let (bump_map, bump_xform) = pick(tex_real_bind("bump_map"));
    let bump_detail_map = tex_real_bind("bump_detail_map").map(|t| t.bitmap_path.clone());
    let (self_illum_map, self_illum_xform) = pick(
        tex_any_bind("self_illum_map").or_else(|| tex_any_bind("emissive_map")),
    );
    let (overlay_map, overlay_xform) = pick(tex_real_bind("overlay_map"));
    let (overlay_detail_map, overlay_detail_xform) = pick(tex_real_bind("overlay_detail_map"));
    let (mask_map, mask_xform) = pick(
        tex_real_bind("alpha_mask_map")
            .or_else(|| tex_real_bind("opacity_texture"))
            .or_else(|| tex_real_bind("overlay_multiply_map"))
            .or_else(|| tex_real_bind("mask_map")),
    );
    let (warp_map, warp_xform) = pick(tex_real_bind("warp_map"));
    let (noise_map_a, noise_a_xform) = pick(tex_any_bind("noise_map_a"));
    let (noise_map_b, noise_b_xform) = pick(tex_any_bind("noise_map_b"));

    let albedo_color = k4("albedo_color", [1.0, 1.0, 1.0, 1.0]);
    let self_illum_color = k4("self_illum_color", albedo_color);
    let emissive_intensity = clean_f(k1("self_illum_intensity", 1.0)).max(0.0);
    let overlay_intensity = clean_f(k1("overlay_intensity", 1.0)).max(0.0);
    let overlay_tint = k4("overlay_tint", [1.0, 1.0, 1.0, 1.0]);

    let bump_scale = constants
        .get("bump_map")
        .map(|c| clean_f(c[0]).abs())
        .unwrap_or(0.0);
    let refraction_scale = if is_glass {
        constants
            .get("refraction_scale")
            .map(|c| clean_f(c[0]).max(0.0))
            .unwrap_or_else(|| {
                if bump_map.is_some() || bump_detail_map.is_some() {
                    (bump_scale * 0.05).clamp(0.01, 0.25)
                } else {
                    0.02
                }
            })
    } else {
        0.0
    };

    let fresnel_steepness = clean_f(
        constants
            .get("opacity_fresnel_curve_steepness")
            .or_else(|| constants.get("fresnel_curve_steepness"))
            .map(|c| c[0])
            .unwrap_or(if is_glass { 3.0 } else { 1.0 }),
    )
    .max(0.0);
    let edge_fade_power = clean_f(k1("edge_fade_power", 0.0)).max(0.0);
    let fresnel_power = if is_glass {
        fresnel_steepness
    } else if edge_fade_power > 0.0 {
        edge_fade_power
    } else {
        1.0
    };

    let self_illum_scroll = scrolls.get("self_illum_map").copied().unwrap_or([0.0, 0.0]);
    let scanline_scroll = scrolls
        .get("overlay_map")
        .copied()
        .or_else(|| scrolls.get("overlay_detail_map").copied())
        .or_else(|| scrolls.get("detail_map").copied())
        .unwrap_or([0.0, 0.0]);
    let mut scanline_speed = scanline_scroll[0].hypot(scanline_scroll[1]);
    if scanline_speed <= 1e-6 {
        scanline_speed = self_illum_scroll[0].hypot(self_illum_scroll[1]);
    }
    if scanline_speed <= 1e-6 {
        scanline_speed = scrolls
            .values()
            .map(|s| s[0].hypot(s[1]))
            .fold(0.0f32, f32::max);
    }

    let tint = if is_glass {
        albedo_color
    } else {
        [
            self_illum_color[0],
            self_illum_color[1],
            self_illum_color[2],
            self_illum_color[3],
        ]
    };

    Some(ReachGlassHoloInfo {
        kind: if is_glass { "glass" } else { "hologram" }.to_string(),
        blend_mode,
        tint,
        refraction_scale,
        fresnel_power,
        fresnel_steepness,
        normal_specular_power: clean_f(k1("normal_specular_power", 10.0)).max(0.0),
        env_specular_contribution: clean_f(k1("environment_map_specular_contribution", 1.0)).max(0.0),
        opacity_fresnel_coefficient: clean_f(k1("opacity_fresnel_coefficient", 1.0)).max(0.0),
        opacity_fresnel_bias: clean_f(k1("opacity_fresnel_curve_bias", 0.0)),
        scanline_speed: clean_f(scanline_speed),
        scanline_scroll: [clean_f(scanline_scroll[0]), clean_f(scanline_scroll[1])],
        self_illum_scroll: [clean_f(self_illum_scroll[0]), clean_f(self_illum_scroll[1])],
        emissive_intensity,
        overlay_intensity,
        overlay_tint,
        layer_depth: clean_f(k1("layer_depth", 0.0)),
        layer_contrast: clean_f(k1("layer_contrast", 1.0)).max(0.0),
        layers_of_4: clean_f(k1("layers_of_4", 1.0)).clamp(1.0, 8.0),
        depth_darken: clean_f(k1("depth_darken", 1.0)),
        texcoord_aspect_ratio: clean_f(k1("texcoord_aspect_ratio", 1.0)),
        warp_amount: [clean_f(k1("warp_amount_x", 0.0)), clean_f(k1("warp_amount_y", 0.0))],
        edge_fade_power,
        edge_fade_center_tint: k4("edge_fade_center_tint", [1.0, 1.0, 1.0, 1.0]),
        edge_fade_edge_tint: k4("edge_fade_edge_tint", [0.0, 0.0, 0.0, 1.0]),
        base_map,
        detail_map,
        reflection_map,
        bump_map,
        bump_detail_map,
        self_illum_map,
        overlay_map,
        overlay_detail_map,
        mask_map,
        warp_map,
        noise_map_a,
        noise_map_b,
        base_xform,
        detail_xform,
        bump_xform,
        self_illum_xform,
        overlay_xform,
        overlay_detail_xform,
        mask_xform,
        warp_xform,
        noise_a_xform,
        noise_b_xform,
        self_illum_mode: options.get("self_illumination").cloned(),
        overlay_mode: options.get("overlay").cloned(),
        alpha_blend_source: options.get("alpha_blend_source").cloned(),
    })
}

/// Parse a Reach render-method shader (`rmsh`, `rmtr`, `rmw `, `rmgl`, `rmhg`, `rmfl`, `rmd `, `rmcs`).
/// Inspect `Lbsp` / `bitm` tags in a Reach cache to locate Dual-VMF lightmap atlases.
pub fn find_dual_vmf_atlases(map: &CacheFile) -> (Option<String>, Option<String>, Option<String>) {
    let mut intensity = None;
    let mut direction = None;
    let mut analytic = None;

    for t in map.tags.iter().filter(|t| t.group == Group::new(b"Lbsp")) {
        let Some(root) = t.offset else { continue };
        for off in [0x1Cusize, 0x2C, 0x3C, 0x4C, 0x5C] {
            if let Some((g, bd)) = map.tagref(root.saturating_add(off)) {
                if g == Group::new(b"bitm") {
                    let Some(name) = map.entry(bd).map(|e| e.name.as_str()) else {
                        continue;
                    };
                    let low = name.to_ascii_lowercase();
                    if low.contains("dualvmf") {
                        if low.contains("intensity") && intensity.is_none() {
                            intensity = Some(name.to_string());
                        } else if low.contains("direction") && direction.is_none() {
                            direction = Some(name.to_string());
                        } else if low.contains("analytic") && analytic.is_none() {
                            analytic = Some(name.to_string());
                        }
                    }
                }
            }
        }
        if intensity.is_some() && direction.is_some() {
            break;
        }
    }

    if intensity.is_none() || direction.is_none() {
        for t in map.tags.iter().filter(|t| t.group == Group::new(b"bitm")) {
            let low = t.name.to_ascii_lowercase();
            if !low.contains("dualvmf") {
                continue;
            }
            if low.contains("intensity") && intensity.is_none() {
                intensity = Some(t.name.clone());
            } else if low.contains("direction") && direction.is_none() {
                direction = Some(t.name.clone());
            } else if low.contains("analytic") && analytic.is_none() {
                analytic = Some(t.name.clone());
            }
        }
    }

    (intensity, direction, analytic)
}

/// Extract Dual-VMF flag and atlas metadata for a Reach render method shader.
pub fn extract_dual_vmf_metadata(
    map: &CacheFile,
    group: Group,
    tag_path: &str,
    postprocess_flags: u32,
    options: &BTreeMap<String, String>,
) -> ReachDualVmfMetadata {
    let (intensity_bitmap, direction_bitmap, analytic_bitmap) = find_dual_vmf_atlases(map);
    let has_atlases = intensity_bitmap.is_some() || direction_bitmap.is_some();
    let is_lightmapped_group = matches!(
        group.name().as_str(),
        "rmsh" | "rmtr" | "rmcs" | "rmd" | "rmw"
    );
    let low_path = tag_path.to_ascii_lowercase();
    let is_sky = low_path.contains("\\sky") || low_path.contains("/sky");
    let unlit = options
        .get("self_illumination")
        .or_else(|| options.get("material_model"))
        .is_some_and(|v| v == "constant" || v == "none");
    let enabled = !is_sky && (has_atlases && is_lightmapped_group && !unlit || (postprocess_flags & 0x1) != 0);

    ReachDualVmfMetadata {
        enabled,
        basis_count: if enabled { 2 } else { 0 },
        postprocess_flags,
        intensity_bitmap,
        direction_bitmap,
        analytic_bitmap,
    }
}

pub fn read_shader(map: &CacheFile, datum: u32) -> Option<ReachShaderInfo> {
    let entry = map.entry(datum)?;
    if !is_render_method(entry.group) {
        return None;
    }
    let root = entry.offset?;

    let rmdf_entry = map.tagref(root).and_then(|(_, d)| map.entry(d));
    let definition = rmdf_entry.map(|e| e.name.clone());
    let options = read_options(map, root, rmdf_entry.and_then(|e| e.offset));

    let (post_n, post_at) = map.block(root.saturating_add(0x38), 0x84);
    let mut template = None;
    let mut blend_mode = 0u32;
    let mut post_flags = 0u32;
    let mut textures = Vec::new();
    let mut constants = BTreeMap::new();
    let mut scrolls = BTreeMap::new();

    if post_n > 0 {
        blend_mode = u32_at(&map.data, post_at.saturating_add(0x68)).unwrap_or(0);
        post_flags = u32_at(&map.data, post_at.saturating_add(0x6C)).unwrap_or(0);
        let rmt2_datum = map.tagref(post_at).map(|(_, d)| d);
        let rmt2_entry = rmt2_datum.and_then(|d| map.entry(d));
        template = rmt2_entry.map(|e| e.name.clone());

        let mut tex_names: Vec<String> = Vec::new();
        let mut const_names: Vec<String> = Vec::new();
        if let Some(rmt2_off) = rmt2_entry.and_then(|e| e.offset) {
            let (cn, cat) = map.block(rmt2_off.saturating_add(0x48), 4);
            for i in 0..cn {
                let sid = u32_at(&map.data, cat + i * 4).unwrap_or(0);
                const_names.push(map.string(sid).to_string());
            }
            let (tn, tat) = map.block(rmt2_off.saturating_add(0x6C), 4);
            for i in 0..tn {
                let sid = u32_at(&map.data, tat + i * 4).unwrap_or(0);
                tex_names.push(map.string(sid).to_string());
            }
        }

        // Read float4 real constants (`post + 0x1C`, stride 16).
        let (rn, rat) = map.block(post_at.saturating_add(0x1C), 16);
        let mut raw_consts = Vec::with_capacity(rn);
        for i in 0..rn {
            let o = rat + i * 16;
            let v = [
                clean_f(f32_at(&map.data, o).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 4).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 8).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 12).unwrap_or(0.0)),
            ];
            raw_consts.push(v);
            let cname = const_names
                .get(i)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("const_{i}"));
            constants.insert(cname, v);
        }

        // Read texture bindings (`post + 0x10`, stride `0x18`: bitm TagRef @ +0x00, xform_index u8 @ +0x15).
        let (bn, bat) = map.block(post_at.saturating_add(0x10), 0x18);
        for i in 0..bn {
            let o = bat + i * 0x18;
            let Some((_, b_datum)) = map.tagref(o) else {
                continue;
            };
            let b_path = map
                .entry(b_datum)
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let xform_index = map.data.get(o + 0x15).copied().unwrap_or(u8::MAX);
            let xform = raw_consts
                .get(usize::from(xform_index))
                .copied()
                .unwrap_or([1.0, 1.0, 0.0, 0.0]);
            let param = tex_names
                .get(i)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("tex_{i}"));
            textures.push(ReachTextureBinding {
                parameter: param,
                bitmap_datum: b_datum,
                bitmap_path: b_path,
                xform_index,
                xform,
            });
        }

        scrolls = read_scrolls(map, post_at, &const_names);
    }

    // For `rmtr` terrain shaders, collect the 4 blended layers (including per-layer bump & detail_bump).
    let mut terrain_layers = Vec::new();
    if entry.group == Group::new(b"rmtr") {
        let find_tex = |name: &str| {
            textures
                .iter()
                .find(|t| t.parameter == name && !t.bitmap_path.is_empty())
                .map(|t| t.bitmap_path.clone())
        };
        for layer_idx in 0..4 {
            let base_map = find_tex(&format!("base_map_m_{layer_idx}"));
            let detail_map = find_tex(&format!("detail_map_m_{layer_idx}"));
            let bump_map = find_tex(&format!("bump_map_m_{layer_idx}"));
            let detail_bump_map = find_tex(&format!("detail_bump_m_{layer_idx}"))
                .or_else(|| find_tex(&format!("bump_detail_map_m_{layer_idx}")));
            if base_map.is_some() || detail_map.is_some() || bump_map.is_some() || detail_bump_map.is_some() {
                terrain_layers.push(ReachTerrainLayer {
                    index: layer_idx,
                    base_map,
                    detail_map,
                    bump_map,
                    detail_bump_map,
                });
            }
        }
    }

    let glass_holo = build_glass_holo(
        entry.group,
        blend_mode,
        &options,
        &textures,
        &constants,
        &scrolls,
    );
    let dual_vmf_meta = extract_dual_vmf_metadata(map, entry.group, &entry.name, post_flags, &options);
    let dual_vmf = dual_vmf_meta.enabled;

    Some(ReachShaderInfo {
        datum,
        group: entry.group.name(),
        tag_path: entry.name.clone(),
        definition,
        template,
        blend_mode,
        dual_vmf,
        dual_vmf_metadata: Some(dual_vmf_meta),
        options,
        textures,
        constants,
        scrolls,
        terrain_layers,
        glass_holo,
    })
}

fn clean_f(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn write_u16(b: &mut [u8], o: usize, v: u16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn write_i16(b: &mut [u8], o: usize, v: i16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u64(b: &mut [u8], o: usize, v: u64) {
        b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn write_f32(b: &mut [u8], o: usize, v: f32) {
        write_u32(b, o, v.to_bits());
    }

    #[test]
    fn decode_slide_rate_identity_and_periodic() {
        let mut id = [0u8; 16];
        id[0] = 0;
        write_f32(&mut id, 4, 0.0);
        write_f32(&mut id, 8, 1.0);
        let r = decode_slide_rate(3.0, &id).expect("identity slide");
        assert!((r - 1.0 / 3.0).abs() < 1e-6);

        let mut per = [0u8; 0x34];
        per[0] = 3;
        write_f32(&mut per, 4, 0.0);
        write_f32(&mut per, 8, 1.0);
        per[0x20] = 6;
        write_f32(&mut per, 0x24, 5.0);
        write_f32(&mut per, 0x2C, 1.0);
        write_f32(&mut per, 0x30, 0.0);
        let r2 = decode_slide_rate(10.0, &per).expect("periodic reverse slide");
        assert!((r2 - (-0.5)).abs() < 1e-6);
    }

    #[test]
    fn synthetic_reach_rmgl_and_rmhg_extract_glass_holo_info() {
        let debug_off: usize = crate::reach::cache::HEADER_SIZE;
        let debug_sz: usize = 0x1000;
        let res_off: usize = debug_off + debug_sz;
        let res_sz: usize = 0x1000;
        let tag_off: usize = res_off + res_sz;
        let tag_sz: usize = 0x4000;
        let total = tag_off + tag_sz;
        let mut img = vec![0u8; total];

        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let ptr_for = |foff: usize| -> u32 { ((pbase + (foff - tag_off) as u64) >> 2) as u32 };
        let va_for = |foff: usize| -> u64 { vbase + (foff - tag_off) as u64 };

        img[0..4].copy_from_slice(b"daeh");
        write_u32(&mut img, 0x04, 13);
        write_u32(&mut img, 0x08, total as u32);
        img[0x0C] = 6;
        write_u64(&mut img, 0x2E0, vbase);
        write_u64(&mut img, 0x2E8, va_for(tag_off));
        write_u32(&mut img, 0x4DC, debug_off as u32);
        write_u32(&mut img, 0x4E0, debug_sz as u32);
        write_u32(&mut img, 0x4E4, res_off as u32);
        write_u32(&mut img, 0x4E8, res_sz as u32);
        write_u32(&mut img, 0x4EC, tag_off as u32);
        write_u32(&mut img, 0x4F0, tag_sz as u32);

        // String IDs (set 0 only)
        let strings = [
            "",
            "albedo_color",
            "fresnel_curve_steepness",
            "environment_map_specular_contribution",
            "base_map",
            "detail_map",
            "environment_map",
            "bump_map",
            "self_illum_color",
            "self_illum_intensity",
            "overlay_map",
            "overlay_tint",
            "overlay_intensity",
            "alpha_mask_map",
            "self_illum_map",
            "self_illumination",
            "multilayer_additive",
            "overlay",
            "additive_detail",
        ];
        let sid_buf_off = debug_off;
        let sid_idx_off = debug_off + 0x400;
        let sets_off = debug_off + 0x600;
        let mut sc = 0usize;
        for (i, s) in strings.iter().enumerate() {
            write_u32(&mut img, sid_idx_off + i * 4, sc as u32);
            img[sid_buf_off + sc..sid_buf_off + sc + s.len()].copy_from_slice(s.as_bytes());
            sc += s.len() + 1;
        }
        write_u32(&mut img, sets_off, strings.len() as u32);
        write_u32(&mut img, 0x30, strings.len() as u32);
        write_u32(&mut img, 0x34, sid_buf_off as u32);
        write_u32(&mut img, 0x3C, sid_idx_off as u32);
        write_u32(&mut img, 0x40, 1);
        write_u32(&mut img, 0x44, sets_off as u32);

        let tag_names = [
            "shaders\\glass",
            "shaders\\glass_templates\\_0",
            "levels\\m20\\glass_rail",
            "shaders\\halogram",
            "shaders\\halogram_templates\\_0",
            "levels\\m20\\atrium_holo",
            "levels\\m20\\bitmaps\\glass_dif",
            "levels\\m20\\bitmaps\\glass_det",
            "levels\\m20\\bitmaps\\glass_bump",
            "levels\\m20\\bitmaps\\atrium_cube",
            "levels\\m20\\bitmaps\\holo_illum",
            "levels\\m20\\bitmaps\\scanline",
            "levels\\m20\\bitmaps\\holo_mask",
        ];
        let name_buf_off = debug_off + 0x800;
        let name_idx_off = debug_off + 0xC00;
        let mut nc = 0usize;
        for (i, n) in tag_names.iter().enumerate() {
            write_u32(&mut img, name_idx_off + i * 4, nc as u32);
            img[name_buf_off + nc..name_buf_off + nc + n.len()].copy_from_slice(n.as_bytes());
            nc += n.len() + 1;
        }
        write_u32(&mut img, 0x20, tag_names.len() as u32);
        write_u32(&mut img, 0x24, name_buf_off as u32);
        write_u32(&mut img, 0x28, nc as u32);
        write_u32(&mut img, 0x2C, name_idx_off as u32);

        // Groups: 0=rmdf, 1=rmt2, 2=rmgl, 3=rmhg, 4=bitm
        let groups: [&[u8; 4]; 5] = [b"rmdf", b"rmt2", b"rmgl", b"rmhg", b"bitm"];
        let grp_off = tag_off + 0x100;
        for (i, g) in groups.iter().enumerate() {
            let mut rev = **g;
            rev.reverse();
            img[grp_off + i * 16..grp_off + i * 16 + 4].copy_from_slice(&rev);
        }

        let inst_off = tag_off + 0x200;
        let mut cur = tag_off + 0x400;
        let mut alloc = |sz: usize| -> usize {
            let o = cur;
            cur = (cur + sz + 15) & !15;
            o
        };

        let rmdf_glass = alloc(0x40);
        let rmt2_glass = alloc(0x80);
        let rmgl_off = alloc(0x60);
        let rmdf_holo = alloc(0x40);
        let rmt2_holo = alloc(0x80);
        let rmhg_off = alloc(0x60);
        let dummy_bitm = alloc(0x20);

        let tag_specs = [
            (0usize, rmdf_glass),
            (1, rmt2_glass),
            (2, rmgl_off),
            (0, rmdf_holo),
            (1, rmt2_holo),
            (3, rmhg_off),
            (4, dummy_bitm),
            (4, dummy_bitm),
            (4, dummy_bitm),
            (4, dummy_bitm),
            (4, dummy_bitm),
            (4, dummy_bitm),
            (4, dummy_bitm),
        ];
        for (i, &(gi, toff)) in tag_specs.iter().enumerate() {
            let e = inst_off + i * 8;
            write_u16(&mut img, e, gi as u16);
            write_u16(&mut img, e + 2, 1);
            write_u32(&mut img, e + 4, ptr_for(toff));
        }

        // Index header
        write_u32(&mut img, tag_off, groups.len() as u32);
        write_u64(&mut img, tag_off + 0x08, va_for(grp_off));
        write_u32(&mut img, tag_off + 0x10, tag_specs.len() as u32);
        write_u64(&mut img, tag_off + 0x18, va_for(inst_off));
        img[tag_off + 0x48..tag_off + 0x4C].copy_from_slice(b"sgat");

        let datum_of = |i: usize| -> u32 { (1u32 << 16) | (i as u32) };
        let write_tagref = |buf: &mut [u8], o: usize, grp: &[u8; 4], idx: usize| {
            let mut rev = *grp;
            rev.reverse();
            buf[o..o + 4].copy_from_slice(&rev);
            write_u32(buf, o + 12, datum_of(idx));
        };

        // Build rmt2_glass: consts [1, 2, 3, 4], texs [4, 5, 6, 7]
        let g_cnames = alloc(16);
        for (i, sid) in [1u32, 2, 3, 4].iter().enumerate() {
            write_u32(&mut img, g_cnames + i * 4, *sid);
        }
        let g_tnames = alloc(16);
        for (i, sid) in [4u32, 5, 6, 7].iter().enumerate() {
            write_u32(&mut img, g_tnames + i * 4, *sid);
        }
        write_u32(&mut img, rmt2_glass + 0x48, 4);
        write_u32(&mut img, rmt2_glass + 0x4C, ptr_for(g_cnames));
        write_u32(&mut img, rmt2_glass + 0x6C, 4);
        write_u32(&mut img, rmt2_glass + 0x70, ptr_for(g_tnames));

        // Build rmgl postprocess
        let g_post = alloc(0x84);
        let g_consts = alloc(4 * 16);
        let g_texs = alloc(4 * 0x18);
        write_tagref(&mut img, rmgl_off, b"rmdf", 0);
        write_u32(&mut img, rmgl_off + 0x38, 1);
        write_u32(&mut img, rmgl_off + 0x3C, ptr_for(g_post));
        write_tagref(&mut img, g_post, b"rmt2", 1);
        write_u32(&mut img, g_post + 0x68, 3); // alpha_blend
        // consts: albedo_color, fresnel_curve_steepness, env_specular_contribution, base_map xform
        for (i, v) in [
            [0.2, 0.4, 0.3, 1.5f32],
            [4.5, 4.5, 4.5, 4.5],
            [2.0, 2.0, 2.0, 2.0],
            [6.0, 6.0, 0.0, 0.0],
        ]
        .iter()
        .enumerate()
        {
            for k in 0..4 {
                write_f32(&mut img, g_consts + i * 16 + k * 4, v[k]);
            }
        }
        write_u32(&mut img, g_post + 0x1C, 4);
        write_u32(&mut img, g_post + 0x20, ptr_for(g_consts));
        for (i, bidx) in [6usize, 7, 9, 8].iter().enumerate() {
            write_tagref(&mut img, g_texs + i * 0x18, b"bitm", *bidx);
            img[g_texs + i * 0x18 + 0x15] = if i == 0 { 3 } else { 255 };
        }
        write_u32(&mut img, g_post + 0x10, 4);
        write_u32(&mut img, g_post + 0x14, ptr_for(g_texs));

        // Build rmdf_holo with 2 categories: self_illumination(15)->multilayer_additive(16), overlay(17)->additive_detail(18)
        let h_cats = alloc(2 * 0x18);
        let h_opts0 = alloc(0x1C);
        let h_opts1 = alloc(0x1C);
        write_u32(&mut img, h_opts0, 16);
        write_u32(&mut img, h_opts1, 18);
        write_u32(&mut img, h_cats, 15);
        write_u32(&mut img, h_cats + 4, 1);
        write_u32(&mut img, h_cats + 8, ptr_for(h_opts0));
        write_u32(&mut img, h_cats + 0x18, 17);
        write_u32(&mut img, h_cats + 0x1C, 1);
        write_u32(&mut img, h_cats + 0x20, ptr_for(h_opts1));
        write_u32(&mut img, rmdf_holo + 0x10, 2);
        write_u32(&mut img, rmdf_holo + 0x14, ptr_for(h_cats));

        // Build rmt2_holo: consts [8, 9, 10, 11, 12], texs [14, 10, 13]
        let h_cnames = alloc(20);
        for (i, sid) in [8u32, 9, 10, 11, 12].iter().enumerate() {
            write_u32(&mut img, h_cnames + i * 4, *sid);
        }
        let h_tnames = alloc(12);
        for (i, sid) in [14u32, 10, 13].iter().enumerate() {
            write_u32(&mut img, h_tnames + i * 4, *sid);
        }
        write_u32(&mut img, rmt2_holo + 0x48, 5);
        write_u32(&mut img, rmt2_holo + 0x4C, ptr_for(h_cnames));
        write_u32(&mut img, rmt2_holo + 0x6C, 3);
        write_u32(&mut img, rmt2_holo + 0x70, ptr_for(h_tnames));

        // Build rmhg postprocess + scanline animation
        let h_opt_sel = alloc(4);
        write_i16(&mut img, h_opt_sel, 0);
        write_i16(&mut img, h_opt_sel + 2, 0);
        write_tagref(&mut img, rmhg_off, b"rmdf", 3);
        write_u32(&mut img, rmhg_off + 0x20, 2);
        write_u32(&mut img, rmhg_off + 0x24, ptr_for(h_opt_sel));

        let h_post = alloc(0x84);
        let h_consts = alloc(5 * 16);
        let h_texs = alloc(3 * 0x18);
        let h_routes = alloc(4);
        let h_anims = alloc(0x24);
        let h_fn = alloc(16);
        write_u32(&mut img, rmhg_off + 0x38, 1);
        write_u32(&mut img, rmhg_off + 0x3C, ptr_for(h_post));
        write_tagref(&mut img, h_post, b"rmt2", 4);
        write_u32(&mut img, h_post + 0x68, 1); // additive
        for (i, v) in [
            [0.1, 0.5, 1.0, 1.0f32],
            [8.0, 8.0, 8.0, 8.0],
            [2.0, 2.0, 0.0, 0.0],
            [0.2, 0.6, 0.9, 1.0],
            [0.5, 0.5, 0.5, 0.5],
        ]
        .iter()
        .enumerate()
        {
            for k in 0..4 {
                write_f32(&mut img, h_consts + i * 16 + k * 4, v[k]);
            }
        }
        write_u32(&mut img, h_post + 0x1C, 5);
        write_u32(&mut img, h_post + 0x20, ptr_for(h_consts));
        for (i, bidx) in [10usize, 11, 12].iter().enumerate() {
            write_tagref(&mut img, h_texs + i * 0x18, b"bitm", *bidx);
            img[h_texs + i * 0x18 + 0x15] = if i == 1 { 2 } else { 255 };
        }
        write_u32(&mut img, h_post + 0x10, 3);
        write_u32(&mut img, h_post + 0x14, ptr_for(h_texs));

        // Animation: V scroll (kind=6) on overlay_map (const index 2), period=4.0, identity 0..1 -> 0.25 repeats/sec
        write_u32(&mut img, h_fn, 0);
        write_f32(&mut img, h_fn + 4, 0.0);
        write_f32(&mut img, h_fn + 8, 1.0);
        write_u32(&mut img, h_anims, 6);
        write_f32(&mut img, h_anims + 0x0C, 4.0);
        write_u32(&mut img, h_anims + 0x10, 16);
        write_u32(&mut img, h_anims + 0x1C, ptr_for(h_fn));
        img[h_routes + 2] = 0; // anim 0
        img[h_routes + 3] = 2; // overlay_map constant
        write_u32(&mut img, h_post + 0x50, 1);
        write_u32(&mut img, h_post + 0x54, ptr_for(h_routes));
        write_u32(&mut img, h_post + 0x5C, 1);
        write_u32(&mut img, h_post + 0x60, ptr_for(h_anims));

        let cache = CacheFile::from_image(PathBuf::from("synth.map"), img).expect("open synth");

        let gl = read_shader(&cache, datum_of(2)).expect("read rmgl");
        let gh_gl = gl.glass_holo.expect("rmgl glass_holo");
        assert_eq!(gh_gl.kind, "glass");
        assert_eq!(gh_gl.blend_mode, 3);
        assert!((gh_gl.fresnel_power - 4.5).abs() < 1e-5);
        assert!((gh_gl.env_specular_contribution - 2.0).abs() < 1e-5);
        assert!(gh_gl.refraction_scale > 0.0);
        assert_eq!(gh_gl.base_map.as_deref(), Some("levels\\m20\\bitmaps\\glass_dif"));
        assert_eq!(gh_gl.detail_map.as_deref(), Some("levels\\m20\\bitmaps\\glass_det"));
        assert_eq!(gh_gl.reflection_map.as_deref(), Some("levels\\m20\\bitmaps\\atrium_cube"));
        assert_eq!(gh_gl.bump_map.as_deref(), Some("levels\\m20\\bitmaps\\glass_bump"));
        assert!(gh_gl.base_xform.is_some());
        assert!(gh_gl.detail_xform.is_some());
        assert!(gh_gl.bump_xform.is_some());

        let hg = read_shader(&cache, datum_of(5)).expect("read rmhg");
        let gh_hg = hg.glass_holo.expect("rmhg glass_holo");
        assert_eq!(gh_hg.kind, "hologram");
        assert_eq!(gh_hg.blend_mode, 1);
        assert_eq!(gh_hg.self_illum_mode.as_deref(), Some("multilayer_additive"));
        assert_eq!(gh_hg.overlay_mode.as_deref(), Some("additive_detail"));
        assert!((gh_hg.emissive_intensity - 8.0).abs() < 1e-5);
        assert!((gh_hg.scanline_speed - 0.25).abs() < 1e-5);
        assert!((gh_hg.scanline_scroll[1] - 0.25).abs() < 1e-5);
        assert_eq!(gh_hg.self_illum_map.as_deref(), Some("levels\\m20\\bitmaps\\holo_illum"));
        assert_eq!(gh_hg.overlay_map.as_deref(), Some("levels\\m20\\bitmaps\\scanline"));
        assert_eq!(gh_hg.mask_map.as_deref(), Some("levels\\m20\\bitmaps\\holo_mask"));
        assert!(gh_hg.self_illum_xform.is_some());
        assert!(gh_hg.overlay_xform.is_some());
        assert!(gh_hg.mask_xform.is_some());

        // Trimmed group names `"rmw"` and `"rmd"` are recognized by `extract_dual_vmf_metadata`.
        let opts = BTreeMap::new();
        let rmw_vmf = extract_dual_vmf_metadata(
            &cache,
            Group::new(b"rmw "),
            "levels\\m20\\shaders\\water\\fountain",
            1,
            &opts,
        );
        assert!(rmw_vmf.enabled);
        let rmd_vmf = extract_dual_vmf_metadata(
            &cache,
            Group::new(b"rmd "),
            "levels\\m20\\shaders\\decal_a",
            1,
            &opts,
        );
        assert!(rmd_vmf.enabled);
    }

    #[test]
    fn optional_live_sword_base_rmgl_and_rmhg_bindings() {
        let mcc_root = std::env::var_os("MCC_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("ProgramFiles(x86)").map(|pf| {
                    PathBuf::from(pf)
                        .join("Steam")
                        .join("steamapps")
                        .join("common")
                        .join("Halo The Master Chief Collection")
                })
            });
        let Some(p) = mcc_root
            .map(|r| r.join("haloreach/maps/20_sword_slayer.map"))
            .filter(|p| p.is_file())
        else {
            return;
        };
        let cache = CacheFile::open(&p).expect("open 20_sword_slayer");
        let glass_tags: Vec<_> = cache
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"rmgl") && t.offset.is_some())
            .collect();
        assert!(!glass_tags.is_empty());
        for t in &glass_tags {
            let sh = read_shader(&cache, t.datum).expect("parse rmgl");
            let gh = sh.glass_holo.expect("glass_holo");
            assert_eq!(gh.kind, "glass");
            assert!(gh.fresnel_power >= 1.0);
            assert!(gh.base_map.is_some());
            assert!(gh.reflection_map.is_some());
        }
        let tech_bank = cache
            .tags
            .iter()
            .find(|t| t.group == Group::new(b"rmhg") && t.name.ends_with("fx_m20_oni_tech_bank_a"))
            .expect("find fx_m20_oni_tech_bank_a");
        let sh = read_shader(&cache, tech_bank.datum).expect("parse rmhg");
        let gh = sh.glass_holo.expect("holo glass_holo");
        assert_eq!(gh.kind, "hologram");
        assert!((gh.emissive_intensity - 40.0).abs() < 1e-3);
        assert!((gh.scanline_speed - (1.0 / 3.0)).abs() < 1e-3);
        assert!(gh.overlay_map.is_some());
        assert!(gh.self_illum_map.is_some());
    }

    #[test]
    fn rmss_sky_group_is_recognized_render_method() {
        assert!(is_render_method(Group::new(b"rmss")));
        assert!(RENDER_METHOD_GROUPS.contains(&b"rmss"));
    }
}
