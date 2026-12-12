//! Gen 4 unified material (`mat `), material shader (`mats`), and lightmap
//! atlas (`rmla`) inspector shared by Halo 4 MCC and H2A MP (`groundhog`).
//!
//! Gen 4 replaces Halo 3 / Reach's per-surface `rmsh`/`rmtr`/`rmw ` classes with
//! unified `mat ` tags referencing a `mats` shader at `+0x00` and a postprocess
//! block at `+0x1C` (`+0x00` texture bindings stride `0x18` with `bitm` tagref
//! at `+0x00`, `+0x0C` float4 constants, `+0x18` int/bool constants).

use std::collections::{BTreeSet, HashSet};

use crate::h2::Group;
use crate::ir::{roughness_from_phong_power, Gen4MaterialIr};

use super::cache::{f32_at, i16_at, u32_at, CacheFile};

/// Per-material cap on texture bindings so crafted blocks cannot explode memory.
const MAX_MATERIAL_TEXTURES: usize = 128;

/// Per-material cap on float4 constants.
const MAX_MATERIAL_FLOAT_CONSTANTS: usize = 256;

/// Per-material cap on scalar constants.
const MAX_MATERIAL_SCALARS: usize = 256;

/// Per-material cap on animation scroll entries.
const MAX_MATERIAL_ANIMS: usize = 64;

/// Aggregate cap on texture + constant entries scanned across `inspect_materials`.
const MAX_TOTAL_MATERIAL_ENTRIES: usize = 200_000;

/// One `bitm` texture binding inside a Gen 4 `mat ` postprocess block.
#[derive(Debug, Clone)]
pub struct MaterialTexture {
    pub bitmap_datum: u32,
    pub bitmap_path: String,
}

/// Parsed summary of a single Gen 4 `mat ` tag.
#[derive(Debug, Clone)]
pub struct MaterialInfo {
    pub datum: u32,
    pub path: String,
    pub material_shader: Option<String>,
    pub textures: Vec<MaterialTexture>,
    pub float_constants: Vec<[f32; 4]>,
    pub int_constant_count: usize,
    /// Render blend enum at `mat + 0x3C` (`0` = opaque, `1` = additive, `2` = multiply, `3` = alpha blend).
    pub alpha_blend_mode: u8,
}

fn read_alpha_blend_mode(map: &CacheFile, root: usize) -> u8 {
    root.checked_add(0x3C)
        .and_then(|o| map.data.get(o).copied())
        .unwrap_or(0)
}

/// Aggregate material inventory across a Gen 4 cache.
#[derive(Debug, Clone, Default)]
pub struct MaterialInventory {
    pub mat_count: usize,
    pub mats_count: usize,
    pub rmla_count: usize,
    pub unique_shaders_referenced: usize,
    pub total_texture_bindings: usize,
}

/// Parse one Gen 4 `mat ` tag by datum.
pub fn parse_material(map: &CacheFile, datum: u32) -> Option<MaterialInfo> {
    let entry = map.entry(datum)?;
    if entry.group != Group::new(b"mat ") {
        return None;
    }
    let root = entry.offset?;
    let material_shader = map
        .tagref(root)
        .filter(|&(g, _)| g == Group::new(b"mats"))
        .map(|(_, d)| map.tag_name(d).to_string())
        .filter(|s| !s.is_empty());

    let mut textures = Vec::new();
    let mut float_constants = Vec::new();
    let mut int_constant_count = 0usize;

    if let Some((post_cnt, post_off)) = map.block_checked(root + 0x1C, 0x24) {
        if post_cnt > 0 {
            if let Some((tex_cnt, tex_off)) = map.block_checked(post_off, 0x18) {
                let capped = tex_cnt.min(MAX_MATERIAL_TEXTURES);
                textures.reserve(capped);
                for i in 0..capped {
                    if let Some((grp, bd)) = map.tagref(tex_off + i * 0x18) {
                        if grp == Group::new(b"bitm") {
                            textures.push(MaterialTexture {
                                bitmap_datum: bd,
                                bitmap_path: map.tag_name(bd).to_string(),
                            });
                        }
                    }
                }
            }
            if let Some((fc_cnt, fc_off)) = map.block_checked(post_off + 0x0C, 0x10) {
                let capped = fc_cnt.min(MAX_MATERIAL_FLOAT_CONSTANTS);
                float_constants.reserve(capped);
                for i in 0..capped {
                    let e = fc_off + i * 0x10;
                    float_constants.push([
                        f32_at(&map.data, e).unwrap_or(0.0),
                        f32_at(&map.data, e + 4).unwrap_or(0.0),
                        f32_at(&map.data, e + 8).unwrap_or(0.0),
                        f32_at(&map.data, e + 12).unwrap_or(0.0),
                    ]);
                }
            }
            if let Some((ic_cnt, _)) = map.block_checked(post_off + 0x18, 4) {
                int_constant_count = ic_cnt;
            }
        }
    }

    Some(MaterialInfo {
        datum,
        path: entry.name.clone(),
        material_shader,
        textures,
        float_constants,
        int_constant_count,
        alpha_blend_mode: read_alpha_blend_mode(map, root),
    })
}

/// Summarize all `mat `, `mats`, and `rmla` tags in `map`.
///
/// Deduplicates aliased `mat ` root offsets and enforces an aggregate scan cap
/// so crafted caches with aliased tag blocks cannot cause quadratic CPU/memory churn.
pub fn inspect_materials(map: &CacheFile) -> MaterialInventory {
    let mut inv = MaterialInventory {
        mat_count: map.tags_of(Group::new(b"mat ")).count(),
        mats_count: map.tags_of(Group::new(b"mats")).count(),
        rmla_count: map.tags_of(Group::new(b"rmla")).count(),
        ..Default::default()
    };
    let mut shaders = BTreeSet::new();
    let mut seen_roots = HashSet::new();
    let mut seen_posts = HashSet::new();
    let mut scanned_entries = 0usize;

    for t in map.tags_of(Group::new(b"mat ")) {
        let Some(root) = t.offset else { continue };
        if !seen_roots.insert(root) {
            continue;
        }
        if let Some((grp, d)) = map.tagref(root) {
            if grp == Group::new(b"mats") {
                let s = map.tag_name(d);
                if !s.is_empty() {
                    shaders.insert(s.to_string());
                }
            }
        }
        if let Some((post_cnt, post_off)) = map.block_checked(root + 0x1C, 0x24) {
            if post_cnt > 0 && seen_posts.insert(post_off) {
                if let Some((tex_cnt, tex_off)) = map.block_checked(post_off, 0x18) {
                    let capped = tex_cnt.min(MAX_MATERIAL_TEXTURES);
                    let remaining = MAX_TOTAL_MATERIAL_ENTRIES.saturating_sub(scanned_entries);
                    let take = capped.min(remaining);
                    for i in 0..take {
                        if let Some((grp, _)) = map.tagref(tex_off + i * 0x18) {
                            if grp == Group::new(b"bitm") {
                                inv.total_texture_bindings =
                                    inv.total_texture_bindings.saturating_add(1);
                            }
                        }
                    }
                    scanned_entries = scanned_entries.saturating_add(take);
                    if scanned_entries >= MAX_TOTAL_MATERIAL_ENTRIES {
                        break;
                    }
                }
            }
        }
    }
    inv.unique_shaders_referenced = shaders.len();
    inv
}

/// Typed semantic role for a Gen 4 `mat ` texture slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gen4MaterialRole {
    Albedo,
    Normal,
    Control,
    Detail,
    Emissive,
    Cube,
    Palette,
    Other,
}

/// Texture binding with resolved Gen 4 role and UV transform.
#[derive(Debug, Clone)]
pub struct TypedMaterialTexture {
    pub bitmap_datum: u32,
    pub bitmap_path: String,
    pub role: Gen4MaterialRole,
    pub parameter_name: Option<String>,
    pub xform_index: usize,
    pub uv_scale_offset: [f32; 4],
}

/// Typed Gen 4 material descriptor extracted from `mat ` + `mats`.
#[derive(Debug, Clone)]
pub struct Gen4MaterialDetail {
    pub datum: u32,
    pub path: String,
    pub shader_path: Option<String>,
    pub shader_param_names: Vec<String>,
    pub bindings: Vec<TypedMaterialTexture>,
    pub scalar_constants: Vec<f32>,
    pub uv_scroll: [f32; 2],
    pub lightmap_uv_scale_offset: [f32; 4],
    pub alpha_blend_mode: u8,
}

fn clean_f32(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn clean_uv_xform(v: [f32; 4]) -> [f32; 4] {
    let sx = clean_f32(v[0], 1.0);
    let sy = clean_f32(v[1], 1.0);
    let ox = clean_f32(v[2], 0.0);
    let oy = clean_f32(v[3], 0.0);
    [
        if sx.abs() < 1e-6 { 1.0 } else { sx },
        if sy.abs() < 1e-6 { 1.0 } else { sy },
        ox,
        oy,
    ]
}

/// Return `true` when `low` is a placeholder/default bitmap path rather than a authored texture.
pub(crate) fn is_default_standin_path(low: &str) -> bool {
    low.contains("default_")
        || low.ends_with("default")
        || low.contains("color_white")
        || low.contains("alpha_white")
        || low.contains("gray_50_percent")
        || low.contains("default_rainbow")
}

/// Return `true` when `low` is a blend, control, combo, ORM, or roughness/metallic mask bitmap.
/// Checks `_specular_diff` carefully so diffuse maps like `storm_ghost_specular_diff` still count
/// as albedo when no explicit blend/control/combo/mask token is present.
pub(crate) fn is_blend_or_control_path(low: &str) -> bool {
    if low.contains("blend")
        || low.contains("_blnd")
        || low.contains("splat")
        || low.contains("control")
        || low.contains("_combo")
        || low.contains("_ctrl")
        || low.contains("_orm")
        || low.contains("_mask")
        || low.contains("_ao")
        || low.contains("default_rainbow")
        || low.ends_with("_c")
        || low.ends_with("_c1")
        || low.ends_with("_c2")
        || low.ends_with("_s")
    {
        return true;
    }
    let has_diff_suffix = low.ends_with("_diff") || low.ends_with("_albedo") || low.ends_with("_d");
    !has_diff_suffix && (low.contains("_spec") || low.contains("_rough") || low.contains("_metal"))
}

fn classify_role(param_name: Option<&str>, bitmap_path: &str) -> Gen4MaterialRole {
    let p = param_name.unwrap_or("").to_ascii_lowercase();
    let b = bitmap_path.to_ascii_lowercase();

    match p.as_str() {
        "wave_slope_array" => return Gen4MaterialRole::Normal,
        "wave_displacement_array" | "overlay_map" | "overlay_detail_map" | "iridescence_lut"
        | "alpha_map" => return Gen4MaterialRole::Other,
        "watercolor_texture" | "frost_albedo" | "snow_albedo" => return Gen4MaterialRole::Albedo,
        "blend_map" | "spec_map" | "control_map" | "control_map_2" | "frost_control"
        | "tint_map" | "mask_map" => return Gen4MaterialRole::Control,
        "frost_normal" | "snow_normal" | "detail_normal_map" => return Gen4MaterialRole::Normal,
        "self_illum_map" | "emissive_map" => return Gen4MaterialRole::Emissive,
        "environment_map" if b.contains("cube") || b.contains("env_map") || is_default_standin_path(&b) => {
            return Gen4MaterialRole::Cube;
        }
        _ => {}
    }

    for src in [p.as_str(), b.as_str()] {
        if src.is_empty() {
            continue;
        }
        if src.contains("cube") || src.contains("env_map") {
            return Gen4MaterialRole::Cube;
        }
        if src.contains("palette") {
            return Gen4MaterialRole::Palette;
        }
        if src.contains("emissive")
            || src.contains("illum")
            || src.contains("selfillum")
            || src.contains("glow")
            || src.ends_with("_e")
            || src.ends_with("_e_diff")
        {
            return Gen4MaterialRole::Emissive;
        }
        if src.contains("normal")
            || src.contains("bump")
            || src.contains("slope_water")
            || src.ends_with("_n")
            || src.ends_with("_norm")
            || src.ends_with("_nmp")
        {
            return Gen4MaterialRole::Normal;
        }
        if is_blend_or_control_path(src) {
            return Gen4MaterialRole::Control;
        }
        if src.contains("detail") || src.contains("micro") {
            return Gen4MaterialRole::Detail;
        }
        if src.contains("albedo")
            || src.contains("diffuse")
            || src.contains("color")
            || src.ends_with("_d")
            || src.ends_with("_diff")
        {
            return Gen4MaterialRole::Albedo;
        }
    }
    Gen4MaterialRole::Other
}

/// Deterministic compiled texture-slot names per Gen 4 `mats` shader family.
/// Retail MCC Gen 4 `mats` tags strip authoring parameter name tables (`+0x04..+0x18`),
/// while `+0x34` stores the 38 vertex-type entry points.
pub fn mats_slot_names(shader_path: &str) -> &'static [&'static str] {
    let low = shader_path.to_ascii_lowercase();
    let leaf = low.rsplit(['\\', '/']).next().unwrap_or("");
    if low.contains("\\water\\") || leaf == "water" || leaf.starts_with("srf_water") {
        return &[
            "wave_displacement_array",
            "wave_slope_array",
            "environment_map",
            "watercolor_texture",
            "foam_texture",
        ];
    }
    match leaf {
        "srf_pbr_frost" => &[
            "blend_map",
            "environment_map",
            "albedo_map",
            "normal_map",
            "control_map",
            "frost_albedo",
            "frost_normal",
            "frost_control",
            "snow_albedo",
            "snow_normal",
        ],
        "srf_pbr_covenant" => &[
            "albedo_map",
            "normal_map",
            "control_map",
            "control_map_2",
            "iridescence_lut",
            "detail_normal_map",
            "environment_map",
        ],
        "srf_pbr_spartan" => &[
            "albedo_map",
            "normal_map",
            "control_map",
            "environment_map",
            "detail_map",
        ],
        "srf_pbr_visor" => &[
            "spec_map",
            "normal_map",
            "control_map",
            "tint_map",
            "detail_normal_map",
            "environment_map",
        ],
        "srf_pbr_ddo" => &[
            "albedo_map",
            "normal_map",
            "spec_map",
            "mask_map",
            "environment_map",
        ],
        l if l == "srf_pbr" || l == "srf_pbr_forerunner" || l.starts_with("srf_pbr_lockout_flood") => &[
            "albedo_map",
            "normal_map",
            "control_map",
            "environment_map",
        ],
        l if l.starts_with("srf_blinn_reflection_detail")
            || l == "srf_blinn_twotone_detail_reflection" =>
        {
            &[
                "albedo_map",
                "normal_map",
                "spec_map",
                "control_map",
                "environment_map",
                "detail_map",
                "detail_normal_map",
            ]
        }
        l if l == "srf_blinn_reflection" || l.starts_with("srf_blinn_reflection_selfillum") => &[
            "albedo_map",
            "normal_map",
            "spec_map",
            "control_map",
            "environment_map",
            "detail_normal_map",
        ],
        l if l == "srf_blinn_detail" || l == "srf_blinn_detail_vertalpha" => &[
            "albedo_map",
            "normal_map",
            "spec_map",
            "detail_map",
            "detail_normal_map",
        ],
        "srf_blinn_selfillum" => &[
            "albedo_map",
            "normal_map",
            "spec_map",
            "emissive_map",
            "detail_normal_map",
        ],
        "srf_blinn" | "srf_blinn_clip" | "srf_foliage_clip" | "srf_phong_clip" => {
            &["albedo_map", "normal_map", "control_map"]
        }
        l if l.starts_with("srf_glass")
            || l.starts_with("srf_ca_glass")
            || l.starts_with("srf_pbr_glass") =>
        {
            &[
                "albedo_map",
                "normal_map",
                "control_map",
                "environment_map",
                "detail_map",
            ]
        }
        l if l.starts_with("srf_ca_shield") || l.starts_with("srf_energy") => {
            &["albedo_map", "overlay_map", "mask_map", "alpha_map"]
        }
        l if l.starts_with("srf_char_blinn_reflection") => &[
            "albedo_map",
            "normal_map",
            "control_map",
            "environment_map",
            "detail_normal_map",
        ],
        "srf_char_blinn" => &["albedo_map", "normal_map", "control_map"],
        "srf_ca_blinn_diffspec_reflection" => &[
            "albedo_map",
            "normal_map",
            "control_map",
            "environment_map",
            "detail_normal_map",
        ],
        "srf_ca_hologram" => &[
            "self_illum_map",
            "overlay_map",
            "overlay_detail_map",
            "mask_map",
            "alpha_map",
        ],
        l if l.starts_with("srf_constant") => &["albedo_map", "emissive_map"],
        l if (l == "base" || l == "base_tint") && low.contains("decals") => &["albedo_map"],
        _ => &[],
    }
}

/// Return `pixel_map_index` from Gen 4 `Lbsp + 0xC8` (`stride 0x24`, `i16 @ +0x00`)
/// for instanced BSP geometry (`>= 0` selects the pixel lightmap atlas slice).
pub fn lbsp_instance_pixel_map_index(
    map: &CacheFile,
    lbsp_datum: Option<u32>,
    instance_index: usize,
) -> Option<i16> {
    let datum = lbsp_datum?;
    let entry = map.entry(datum)?;
    let root = entry.offset?;
    let (cnt, off) = map.block_checked(root + 0xC8, 0x24)?;
    if instance_index >= cnt {
        return None;
    }
    i16_at(&map.data, off + instance_index * 0x24)
}

/// Extract lightmap UV chart `[u_scale, v_scale, u_offset, v_offset]` for an
/// instanced BSP mesh from Gen 4 `Lbsp + 0xC8` when valid, defaulting to identity.
pub fn extract_lightmap_uv_scale_offset(
    map: &CacheFile,
    lbsp_datum: Option<u32>,
    instance_index: usize,
) -> [f32; 4] {
    let identity = [1.0, 1.0, 0.0, 0.0];
    let Some(datum) = lbsp_datum else {
        return identity;
    };
    let Some(entry) = map.entry(datum) else {
        return identity;
    };
    let Some(root) = entry.offset else {
        return identity;
    };
    let Some((cnt, off)) = map.block_checked(root + 0xC8, 0x24) else {
        return identity;
    };
    if instance_index >= cnt {
        return identity;
    }
    let e = off + instance_index * 0x24;
    let pixel_idx = i16_at(&map.data, e).unwrap_or(-1);
    if pixel_idx < 0 {
        return identity;
    }
    let u_s = map.data.get(e + 0x06..e + 0x08).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
    let v_s = map.data.get(e + 0x08..e + 0x0A).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
    // Reject lightmap resolution enums stored at `+0x06` (`0x0100..0x1000`)
    // and sentinel `0xFFFF` in `+0x08`.
    if (1..u16::MAX).contains(&u_s)
        && !matches!(u_s, 0x0100 | 0x0200 | 0x0400 | 0x0600 | 0x0700 | 0x0800 | 0x1000)
        && (1..u16::MAX).contains(&v_s)
    {
        let su = f32::from(u_s) / 65535.0;
        let sv = f32::from(v_s) / 65535.0;
        let ou = f32::from(
            map.data.get(e + 0x0A..e + 0x0C).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0),
        ) / 65535.0;
        let ov = f32::from(
            map.data.get(e + 0x0C..e + 0x0E).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0),
        ) / 65535.0;
        if (0.01..=1.0).contains(&su)
            && (0.01..=1.0).contains(&sv)
            && ou + su <= 1.001
            && ov + sv <= 1.001
        {
            return [su, sv, ou, ov];
        }
    }
    identity
}

/// Parse detailed typed Gen 4 material roles, constants, UV scrolls, and shader
/// parameter names from a `mat ` tag.
pub fn parse_gen4_material_detail(
    map: &CacheFile,
    datum: u32,
    lightmap_uv_scale_offset: [f32; 4],
) -> Option<Gen4MaterialDetail> {
    let entry = map.entry(datum)?;
    if entry.group != Group::new(b"mat ") {
        return None;
    }
    let root = entry.offset?;

    let (_mats_datum, shader_path) = match map.tagref(root) {
        Some((g, d)) if g == Group::new(b"mats") => {
            let name = map.tag_name(d).to_string();
            (Some(d), (!name.is_empty()).then_some(name))
        }
        _ => (None, None),
    };
    let shader_param_names: Vec<String> = shader_path
        .as_deref()
        .map(|p| mats_slot_names(p).iter().map(|s| (*s).to_string()).collect())
        .unwrap_or_default();
    let is_water_shader = shader_path
        .as_deref()
        .map(|s| s.to_ascii_lowercase())
        .is_some_and(|s| s.contains("\\water\\") || s.ends_with("\\water") || s.contains("srf_water"));

    let mut float_constants = Vec::new();
    let mut scalar_constants = Vec::new();
    let mut bindings = Vec::new();
    let mut uv_scroll = [0.0f32, 0.0f32];

    if let Some((post_cnt, post_off)) = map.block_checked(root + 0x1C, 0x24) {
        if post_cnt > 0 {
            if let Some((fc_cnt, fc_off)) = map.block_checked(post_off + 0x0C, 0x10) {
                let capped = fc_cnt.min(MAX_MATERIAL_FLOAT_CONSTANTS);
                float_constants.reserve(capped);
                for i in 0..capped {
                    let e = fc_off + i * 0x10;
                    float_constants.push(clean_uv_xform([
                        f32_at(&map.data, e).unwrap_or(1.0),
                        f32_at(&map.data, e + 4).unwrap_or(1.0),
                        f32_at(&map.data, e + 8).unwrap_or(0.0),
                        f32_at(&map.data, e + 12).unwrap_or(0.0),
                    ]));
                }
            }

            if let Some((sc_cnt, sc_off)) = map.block_checked(post_off + 0x18, 4) {
                let capped = sc_cnt.min(MAX_MATERIAL_SCALARS);
                scalar_constants.reserve(capped);
                for i in 0..capped {
                    let raw = u32_at(&map.data, sc_off + i * 4).unwrap_or(0);
                    let f = f32::from_bits(raw);
                    let val = if f.is_finite() && f.abs() <= 10_000.0 && (raw >= 0x3800_0000 || raw == 0)
                    {
                        f
                    } else {
                        raw as f32
                    };
                    scalar_constants.push(val);
                }
            }

            if let Some((tex_cnt, tex_off)) = map.block_checked(post_off, 0x18) {
                let capped = tex_cnt.min(MAX_MATERIAL_TEXTURES);
                bindings.reserve(capped);
                for i in 0..capped {
                    let e = tex_off + i * 0x18;
                    let Some((grp, bd)) = map.tagref(e) else {
                        continue;
                    };
                    if grp != Group::new(b"bitm") {
                        continue;
                    }
                    let bitmap_path = map.tag_name(bd).to_string();
                    let sampler_flag = map.data.get(e + 0x10).copied().unwrap_or(0);
                    let xform_index = map.data.get(e + 0x13).copied().map(usize::from).unwrap_or(i);
                    let uv_scale_offset = float_constants
                        .get(xform_index)
                        .copied()
                        .or_else(|| float_constants.get(i).copied())
                        .unwrap_or([1.0, 1.0, 0.0, 0.0]);
                    let param_name = shader_param_names.get(i).cloned();
                    let role = if sampler_flag == 17 {
                        Gen4MaterialRole::Cube
                    } else {
                        classify_role(param_name.as_deref(), &bitmap_path)
                    };
                    bindings.push(TypedMaterialTexture {
                        bitmap_datum: bd,
                        bitmap_path,
                        role,
                        parameter_name: param_name,
                        xform_index,
                        uv_scale_offset,
                    });
                }
            }

            if !is_water_shader {
                if let Some((anim_cnt, anim_off)) = map.block_checked(post_off + 0x24, 0x0C) {
                    let capped = anim_cnt.min(MAX_MATERIAL_ANIMS);
                    for i in 0..capped {
                        let e = anim_off + i * 0x0C;
                        let u = clean_f32(f32_at(&map.data, e).unwrap_or(0.0), 0.0);
                        let v = clean_f32(f32_at(&map.data, e + 4).unwrap_or(0.0), 0.0);
                        if ((u.abs() > 1e-4 && u.abs() <= 4.0) || (v.abs() > 1e-4 && v.abs() <= 4.0))
                            && u.abs() <= 4.0
                            && v.abs() <= 4.0
                        {
                            uv_scroll = [u, v];
                            break;
                        }
                    }
                }
            }
        }
    }

    Some(Gen4MaterialDetail {
        datum,
        path: entry.name.clone(),
        shader_path,
        shader_param_names,
        bindings,
        scalar_constants,
        uv_scroll,
        lightmap_uv_scale_offset: clean_uv_xform(lightmap_uv_scale_offset),
        alpha_blend_mode: read_alpha_blend_mode(map, root),
    })
}

fn pick_role_path(bindings: &[TypedMaterialTexture], role: Gen4MaterialRole) -> Option<String> {
    let primary = bindings.iter().find(|b| {
        b.role == role
            && !b.bitmap_path.is_empty()
            && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
    });
    if role == Gen4MaterialRole::Emissive {
        return primary.map(|b| b.bitmap_path.clone());
    }
    primary
        .or_else(|| {
            bindings
                .iter()
                .find(|b| b.role == role && !b.bitmap_path.is_empty())
        })
        .map(|b| b.bitmap_path.clone())
}

fn pick_control_path(bindings: &[TypedMaterialTexture]) -> Option<String> {
    let valid = |b: &&TypedMaterialTexture| {
        if b.role != Gen4MaterialRole::Control || b.bitmap_path.is_empty() {
            return false;
        }
        let low = b.bitmap_path.to_ascii_lowercase();
        !is_default_standin_path(&low) && !is_terrain_splat_blend(&low)
    };
    bindings
        .iter()
        .find(|b| {
            valid(b) && {
                let low = b.bitmap_path.to_ascii_lowercase();
                low.contains("_control") || low.contains("_combo")
            }
        })
        .or_else(|| bindings.iter().find(valid))
        .map(|b| b.bitmap_path.clone())
}

fn is_non_metallic_surface(shader_low: &str, path_low: &str) -> bool {
    shader_low.contains("srf_layered_")
        || shader_low.contains("srf_pbr_ca_terrain")
        || shader_low.contains("terrain")
        || [
            "terrain", "rock", "boulder", "stone", "pebble", "gravel", "soil", "snow", "sand",
            "grass", "dirt", "mud", "mountain", "cliff", "foliage", "tree", "leaf", "leaves",
            "pine", "bush", "shrub", "moss", "wood", "log", "bark", "brick", "concrete", "plaster",
            "stucco", "sky_terrain", "ice",
        ]
        .iter()
        .any(|tok| path_low.contains(tok))
}

/// Extract `(emissive_rgb, calibrated_intensity)` from Gen 4 `selfillum` / `emissive`
/// scalar constants (where `sc[4..7]` hold the emissive RGB and `sc[7]` holds the boost).
pub fn extract_self_illum_color_and_intensity(detail: &Gen4MaterialDetail) -> Option<([f32; 3], f32)> {
    let shader_low = detail.shader_path.as_deref().unwrap_or("").to_ascii_lowercase();
    let path_low = detail.path.to_ascii_lowercase();
    let has_emissive_tex = detail.bindings.iter().any(|b| {
        b.role == Gen4MaterialRole::Emissive
            && !b.bitmap_path.is_empty()
            && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
    });
    let is_illum = has_emissive_tex
        || shader_low.contains("selfillum")
        || shader_low.contains("illum")
        || shader_low.contains("emissive")
        || path_low.contains("light");
    if !is_illum {
        return None;
    }
    let sc = &detail.scalar_constants;
    if sc.len() >= 8
        && sc[4..7].iter().all(|v| v.is_finite() && (0.0..=1.5).contains(v))
        && sc[4..7].iter().copied().fold(0.0f32, f32::max) > 0.05
        && sc[7].is_finite()
        && sc[7] > 1.0
    {
        let inten = (sc[7].sqrt() * 0.42).clamp(3.5, 9.0);
        return Some(([sc[4], sc[5], sc[6]], inten));
    }
    if has_emissive_tex {
        return Some(([1.0, 1.0, 1.0], 3.0));
    }
    let fallback_inten = sc
        .iter()
        .copied()
        .find(|&v| v.is_finite() && v > 0.0 && v <= 100.0)
        .unwrap_or(1.0);
    Some(([1.0, 1.0, 1.0], fallback_inten))
}

/// Extract sRGB-encoded `[r, g, b]` albedo tint from a Gen 4 `mat ` tag's
/// linear `albedo_color` scalar constants so `M_CE_Environment` (`MaterialColor`)
/// reproduces `_black` / `_gray` / `_dark` and rock/foliage tints across Halo 4
/// and H2A MP maps.
pub fn extract_albedo_tint(detail: &Gen4MaterialDetail) -> Option<[f32; 3]> {
    let shader_leaf = detail
        .shader_path
        .as_deref()
        .unwrap_or("")
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if shader_leaf.is_empty()
        || shader_leaf.contains("srf_layered_")
        || shader_leaf.contains("srf_pbr_ca_terrain")
        || shader_leaf.contains("srf_constant")
        || shader_leaf.contains("srf_ca_skybox")
        || shader_leaf.contains("srf_ca_color_warp")
        || shader_leaf.contains("srf_ca_shield")
        || shader_leaf.contains("glass")
        || shader_leaf.contains("water")
        || shader_leaf.contains("ice_up")
    {
        return None;
    }

    let sc = &detail.scalar_constants;
    let rgb = if shader_leaf == "srf_blinn_detail"
        || shader_leaf == "srf_blinn_detail_vertalpha"
        || shader_leaf.starts_with("srf_blinn_reflection_detail")
        || shader_leaf == "srf_pbr_frost"
    {
        let slice = sc.get(1..4)?;
        [slice[0], slice[1], slice[2]]
    } else if shader_leaf == "srf_blinn"
        || shader_leaf == "srf_blinn_clip"
        || shader_leaf == "srf_blinn_reflection"
        || shader_leaf.starts_with("srf_blinn_reflection_selfillum")
        || shader_leaf == "srf_foliage_clip"
        || shader_leaf == "srf_phong_clip"
        || shader_leaf == "srf_pbr"
        || shader_leaf == "srf_pbr_forerunner"
        || shader_leaf.starts_with("srf_pbr_lockout_flood")
    {
        let slice = sc.get(0..3)?;
        [slice[0], slice[1], slice[2]]
    } else {
        return None;
    };

    if !rgb.iter().all(|v| v.is_finite() && (0.02..=1.25).contains(v)) {
        return None;
    }
    if rgb.iter().all(|&v| v >= 0.98) {
        return None;
    }
    Some(rgb.map(|c| c.clamp(0.02, 1.0).powf(1.0 / 2.2)))
}

fn is_terrain_splat_blend(path_low: &str) -> bool {
    path_low.contains("blendmap")
        || path_low.ends_with("_blend")
        || path_low.contains("_blend_")
        || path_low.contains("_blnd")
        || path_low.contains("splat")
}

/// Convert a Gen 4 `mat ` tag into [`Gen4MaterialIr`] with typed texture roles,
/// metallic/roughness/emissive factors, UV scroll, and lightmap UV chart transform.
pub fn parse_gen4_material_ir(
    map: &CacheFile,
    datum: u32,
    lightmap_uv_scale_offset: [f32; 4],
) -> Option<Gen4MaterialIr> {
    let detail = parse_gen4_material_detail(map, datum, lightmap_uv_scale_offset)?;
    let shader_low = detail.shader_path.as_deref().unwrap_or("").to_ascii_lowercase();
    let path_low = detail.path.to_ascii_lowercase();

    let non_standin_albedo = detail
        .bindings
        .iter()
        .find(|b| {
            b.role == Gen4MaterialRole::Albedo
                && !b.bitmap_path.is_empty()
                && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
        })
        .map(|b| b.bitmap_path.clone());
    let non_standin_other = detail
        .bindings
        .iter()
        .find(|b| {
            b.role == Gen4MaterialRole::Other
                && !b.bitmap_path.is_empty()
                && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
        })
        .map(|b| b.bitmap_path.clone());
    let albedo_map = non_standin_albedo
        .or(non_standin_other)
        .or_else(|| pick_role_path(&detail.bindings, Gen4MaterialRole::Albedo))
        .or_else(|| pick_role_path(&detail.bindings, Gen4MaterialRole::Other));
    let albedo_low = albedo_map.as_deref().unwrap_or("").to_ascii_lowercase();
    let non_metallic =
        is_non_metallic_surface(&shader_low, &path_low) || is_non_metallic_surface(&shader_low, &albedo_low);
    let normal_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Normal);
    let control_map = if non_metallic && shader_low.contains("blinn") {
        None
    } else {
        pick_control_path(&detail.bindings)
    };
    let detail_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Detail);
    let emissive_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Emissive);

    let mut metallic = if non_metallic {
        0.0f32
    } else if shader_low.contains("metal")
        || shader_low.contains("forerunner")
        || path_low.contains("metal")
        || path_low.contains("forerunner")
    {
        if shader_low.contains("blinn") {
            0.55f32
        } else {
            0.75f32
        }
    } else if shader_low.contains("pbr") {
        0.35f32
    } else {
        0.0f32
    };

    let mut roughness = if non_metallic {
        0.90f32
    } else if shader_low.contains("constant") {
        0.9f32
    } else if shader_low.contains("blinn") {
        let power = detail
            .scalar_constants
            .iter()
            .copied()
            .find(|&v| v > 2.0 && v <= 128.0)
            .unwrap_or(20.0);
        roughness_from_phong_power(power).max(0.38)
    } else {
        0.55f32
    };

    if shader_low.contains("pbr") && !non_metallic {
        if let Some(&s0) = detail.scalar_constants.iter().find(|&&v| (0.04..=1.0).contains(&v)) {
            roughness = s0;
        }
        if detail.scalar_constants.len() >= 2 {
            let s1 = detail.scalar_constants[1];
            if (0.0..=1.0).contains(&s1) {
                metallic = s1;
            }
        }
    }

    let emissive_intensity = extract_self_illum_color_and_intensity(&detail)
        .map_or(0.0, |(_, inten)| inten);

    Some(Gen4MaterialIr {
        shader_path: detail.shader_path,
        albedo_map,
        normal_map,
        control_map,
        detail_map,
        emissive_map,
        metallic: metallic.clamp(0.0, 1.0),
        roughness: roughness.clamp(0.04, 1.0),
        emissive_intensity: emissive_intensity.max(0.0),
        uv_scroll: detail.uv_scroll,
        lightmap_uv_scale_offset: detail.lightmap_uv_scale_offset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_role_rejects_blend_and_control_masks_from_albedo() {
        assert_eq!(
            classify_role(None, "environments\\shared\\skies\\mp_valhalla\\bitmaps\\terrian_control_left_diff"),
            Gen4MaterialRole::Control
        );
        assert_eq!(
            classify_role(None, "levels\\multi\\z11_valhalla\\bitmaps\\valhalla_blnd"),
            Gen4MaterialRole::Control
        );
        assert_eq!(
            classify_role(None, "levels\\sway\\ca_lockout\\textures\\ca_lockout_terrain_brtower_blend"),
            Gen4MaterialRole::Control
        );
        assert_eq!(
            classify_role(None, "levels\\sway\\ca_lockout\\textures\\ca_lockout_forerunner_tile_combo"),
            Gen4MaterialRole::Control
        );
        assert_eq!(
            classify_role(None, "levels\\sway\\ca_lockout\\textures\\ca_lockout_forerunner_tile_diff"),
            Gen4MaterialRole::Albedo
        );
        assert_eq!(
            classify_role(None, "objects\\vehicles\\covenant\\storm_ghost\\bitmaps\\storm_ghost_specular_diff"),
            Gen4MaterialRole::Albedo
        );
        assert!(is_non_metallic_surface(
            "shaders\\material_shaders\\materials\\srf_pbr_ca_terrain_2uv_2layers_ray",
            "levels\\sway\\ca_lockout\\materials\\ca_lockout_sky_terrain_mountain01"
        ));
        assert!(!is_non_metallic_surface(
            "shaders\\material_shaders\\materials\\srf_pbr_frost",
            "levels\\sway\\ca_lockout\\materials\\ca_lockout_br_tower_forerunner_tile_wallblend"
        ));
        assert!(is_terrain_splat_blend(
            "levels\\sway\\ca_lockout\\textures\\ca_lockout_sky_terrain01_blendmap"
        ));
        assert!(!is_terrain_splat_blend(
            "levels\\sway\\ca_lockout\\textures\\ca_lockout_forerunner_tile_combo"
        ));
        assert!(is_non_metallic_surface(
            "shaders\\material_shaders\\materials\\srf_blinn_detail",
            "levels\\multi\\z11_valhalla\\materials\\valhalla_boulder_ab"
        ));
        assert!(is_non_metallic_surface(
            "shaders\\material_shaders\\materials\\srf_blinn",
            "environments\\shared\\decorators\\valhalla\\pine_far\\pine_diff"
        ));
    }

    #[test]
    fn self_illum_scalar_extraction_reads_cyan_color_without_mirror_roughness() {
        let detail = Gen4MaterialDetail {
            datum: 1,
            path: "levels\\multi\\z11_valhalla\\materials\\valhalla_forerunner_floaters".into(),
            shader_path: Some("shaders\\material_shaders\\materials\\srf_blinn_reflection_selfillum".into()),
            shader_param_names: vec![],
            bindings: vec![],
            scalar_constants: vec![0.094, 0.094, 0.094, 1.0, 0.094, 0.797, 1.0, 500.0],
            uv_scroll: [0.0, 0.0],
            lightmap_uv_scale_offset: [1.0, 1.0, 0.0, 0.0],
            alpha_blend_mode: 0,
        };
        let (rgb, inten) = extract_self_illum_color_and_intensity(&detail).expect("cyan selfillum");
        assert!((rgb[0] - 0.094).abs() < 1e-4 && (rgb[1] - 0.797).abs() < 1e-4 && (rgb[2] - 1.0).abs() < 1e-4);
        assert!((3.5..=9.0).contains(&inten), "inten={inten}");
    }

    #[test]
    fn extract_albedo_tint_handles_blinn_pbr_and_skips_splats_and_white() {
        let mk = |shader: &str, scalars: Vec<f32>| Gen4MaterialDetail {
            datum: 1,
            path: "levels\\test\\mat".into(),
            shader_path: Some(format!("shaders\\material_shaders\\materials\\{shader}")),
            shader_param_names: vec![],
            bindings: vec![],
            scalar_constants: scalars,
            uv_scroll: [0.0, 0.0],
            lightmap_uv_scale_offset: [1.0, 1.0, 0.0, 0.0],
            alpha_blend_mode: 0,
        };

        let blk = extract_albedo_tint(&mk(
            "srf_blinn_reflection_detail_uv2",
            vec![1.0, 0.2845, 0.2845, 0.2845, 1.0],
        ))
        .expect("_black tint");
        assert!((blk[0] - 0.2845f32.powf(1.0 / 2.2)).abs() < 1e-4);

        let rock = extract_albedo_tint(&mk(
            "srf_blinn_detail",
            vec![0.0, 0.3686, 0.3636, 0.3204, 1.0],
        ))
        .expect("rock tint");
        assert!(rock[0] > rock[2]);

        let floater = extract_albedo_tint(&mk(
            "srf_blinn_reflection_selfillum",
            vec![0.0939, 0.0939, 0.0939, 1.0, 0.0939, 0.7969, 1.0, 500.0],
        ))
        .expect("floaters tint");
        assert!(floater[0] < 0.4);

        let frost_dark = extract_albedo_tint(&mk(
            "srf_pbr_frost",
            vec![10.0, 0.1139, 0.1139, 0.1139, 1.0],
        ))
        .expect("frost dark tint");
        assert!((frost_dark[0] - 0.1139f32.powf(1.0 / 2.2)).abs() < 1e-4);

        let pbr_fr = extract_albedo_tint(&mk(
            "srf_pbr_forerunner",
            vec![0.133, 0.133, 0.133, 0.0, 1.0],
        ))
        .expect("pbr_forerunner dark tint");
        assert!((pbr_fr[0] - 0.133f32.powf(1.0 / 2.2)).abs() < 1e-4);

        assert!(extract_albedo_tint(&mk("srf_pbr_forerunner", vec![1.0, 1.0, 1.0])).is_none());
        assert!(extract_albedo_tint(&mk("srf_layered_two_detail_specmap_vertcolor", vec![0.5; 6])).is_none());
        assert!(extract_albedo_tint(&mk("srf_constant", vec![0.2, 0.4, 0.8])).is_none());
    }

    #[test]
    fn mats_slot_names_and_slope_water_classification() {
        assert_eq!(
            mats_slot_names("shaders\\material_shaders\\materials\\water\\water"),
            &["wave_displacement_array", "wave_slope_array", "environment_map", "watercolor_texture", "foam_texture"]
        );
        assert_eq!(
            mats_slot_names("shaders\\material_shaders\\materials\\srf_pbr_forerunner"),
            &["albedo_map", "normal_map", "control_map", "environment_map"]
        );
        assert_eq!(
            mats_slot_names("shaders\\material_shaders\\materials\\srf_pbr_frost").len(),
            10
        );
        assert_eq!(
            mats_slot_names("shaders\\material_shaders\\materials\\srf_blinn_reflection_detail_uv2").len(),
            7
        );
        assert_eq!(
            classify_role(Some("wave_slope_array"), "rasterizer\\water\\wave_test7\\wave_test7_slope_water"),
            Gen4MaterialRole::Normal
        );
        assert_eq!(
            classify_role(None, "rasterizer\\water\\wave_test7\\wave_test7_slope_water"),
            Gen4MaterialRole::Normal
        );
        assert_eq!(
            classify_role(Some("wave_displacement_array"), "rasterizer\\water\\wave_test7\\wave_test7_displ_water"),
            Gen4MaterialRole::Other
        );
    }

    #[test]
    fn optional_live_gen4_mats_slots_cube_flag_and_lbsp_instance_idx() {
        let p = std::path::Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo4\maps\z11_valhalla.map",
        );
        if !p.exists() {
            return;
        }
        let cache = CacheFile::open(p).expect("open z11_valhalla");
        let river = cache
            .tags_of(Group::new(b"mat "))
            .find(|t| t.name.ends_with("valhalla_water_river"))
            .expect("valhalla_water_river");
        let det = parse_gen4_material_detail(&cache, river.datum, [1.0, 1.0, 0.0, 0.0]).expect("river detail");
        assert_eq!(det.uv_scroll, [0.0, 0.0], "water shader function block must not leak bogus scroll");
        assert_eq!(det.bindings[1].parameter_name.as_deref(), Some("wave_slope_array"));
        assert_eq!(det.bindings[1].role, Gen4MaterialRole::Normal);
        assert_eq!(det.bindings[2].role, Gen4MaterialRole::Cube);
        assert_eq!(det.bindings[3].parameter_name.as_deref(), Some("watercolor_texture"));

        let lbsp = cache
            .tags_of(Group::new(b"Lbsp"))
            .find(|t| t.name.contains("z11_valhalla_bsp01"))
            .map(|t| t.datum);
        assert_eq!(lbsp_instance_pixel_map_index(&cache, lbsp, 0), Some(0));
        assert_eq!(lbsp_instance_pixel_map_index(&cache, lbsp, 4), Some(-1));
        assert_eq!(extract_lightmap_uv_scale_offset(&cache, lbsp, 2), [1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn mats_slot_names_covers_glass_shield_and_selfillum() {
        assert!(mats_slot_names("srf_glass_two_sided").contains(&"environment_map"));
        assert!(mats_slot_names("srf_pbr_glass").contains(&"detail_map"));
        assert!(mats_slot_names("srf_ca_shield").contains(&"overlay_map"));
        assert!(mats_slot_names("srf_blinn_selfillum").contains(&"emissive_map"));
    }

    #[test]
    fn optional_live_gen4_valhalla_mat_alpha_blend_modes() {
        let p = std::path::Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo4\maps\z11_valhalla.map",
        );
        if !p.exists() {
            return;
        }
        let cache = CacheFile::open(p).expect("open z11_valhalla");
        let decal = cache
            .tags_of(Group::new(b"mat "))
            .find(|t| t.name.ends_with("valhalla_crash_decal_01"))
            .expect("valhalla_crash_decal_01");
        let dinfo = parse_material(&cache, decal.datum).expect("decal info");
        assert_eq!(dinfo.alpha_blend_mode, 3, "Pelican crash decal must be AlphaBlend (3)");
        let ddet = parse_gen4_material_detail(&cache, decal.datum, [1.0, 1.0, 0.0, 0.0]).expect("decal detail");
        assert_eq!(ddet.alpha_blend_mode, 3);

        let terrain = cache
            .tags_of(Group::new(b"mat "))
            .find(|t| t.name.ends_with("valhalla_terrain"))
            .expect("valhalla_terrain");
        let tinfo = parse_material(&cache, terrain.datum).expect("terrain info");
        assert_eq!(tinfo.alpha_blend_mode, 0, "valhalla_terrain must be opaque (0)");
    }
}
