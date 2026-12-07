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

/// Cap on `mats` parameter metadata entries read per shader.
const MAX_MATS_PARAMS: usize = 128;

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

fn is_shader_param_token(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    if low.is_empty()
        || low.starts_with("megalo_")
        || low.starts_with("prop_")
        || low.starts_with("turn_")
        || low.starts_with("choice_")
        || low.starts_with("page_")
    {
        return false;
    }
    [
        "albedo", "diffuse", "base", "normal", "bump", "control", "spec", "rough", "metal",
        "mask", "detail", "emissive", "illum", "glow", "cube", "env", "blend", "tint", "scroll",
        "color", "tex", "map", "layer", "frost", "snow", "ice",
    ]
    .iter()
    .any(|tok| low.contains(tok))
}

fn classify_role(param_name: Option<&str>, bitmap_path: &str) -> Gen4MaterialRole {
    let p = param_name.unwrap_or("").to_ascii_lowercase();
    let b = bitmap_path.to_ascii_lowercase();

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

fn read_mats_param_names(map: &CacheFile, mats_datum: u32) -> Vec<String> {
    let Some(entry) = map.entry(mats_datum) else {
        return Vec::new();
    };
    if entry.group != Group::new(b"mats") {
        return Vec::new();
    }
    let Some(root) = entry.offset else {
        return Vec::new();
    };

    // Gen 4 `mats` may store parameter descriptor blocks at +0x34 (0x34-byte entries);
    // filter to shader-parameter tokens so non-parameter string IDs on retail caches never leak in.
    let mut names = Vec::new();
    if let Some((cnt, off)) = map.block_checked(root + 0x34, 0x34) {
        let take = cnt.min(MAX_MATS_PARAMS);
        for i in 0..take {
            if let Some(sid) = u32_at(&map.data, off + i * 0x34) {
                if let Some(s) = map.string_id(sid) {
                    if !s.is_empty() && s.is_ascii() && is_shader_param_token(&s) {
                        names.push(s);
                    }
                }
            }
        }
    }
    names
}

/// Extract lightmap UV chart `[u_scale, v_scale, u_offset, v_offset]` for an
/// instanced BSP mesh from Gen 4 `Lbsp` `+0xC8` when valid, defaulting to identity.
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
    // +0x00 pixel map idx, +0x02 vertex map idx, +0x06..+0x0E chart pack metadata
    let pixel_idx = i16_at(&map.data, e).unwrap_or(-1);
    if pixel_idx < 0 {
        return identity;
    }
    // Normalized sub-chart tile hint from +0x06..+0x0E when encoded as u16 UNORM [0..65535],
    // otherwise fall back to safe identity transform so atlas UVs stay valid.
    let u_s = map.data.get(e + 0x06..e + 0x08).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
    let v_s = map.data.get(e + 0x08..e + 0x0A).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0);
    if (1..u16::MAX).contains(&u_s) && (1..u16::MAX).contains(&v_s) {
        let su = f32::from(u_s) / 65535.0;
        let sv = f32::from(v_s) / 65535.0;
        let ou = f32::from(
            map.data.get(e + 0x0A..e + 0x0C).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0),
        ) / 65535.0;
        let ov = f32::from(
            map.data.get(e + 0x0C..e + 0x0E).map(|b| u16::from_le_bytes([b[0], b[1]])).unwrap_or(0),
        ) / 65535.0;
        if (0.01..=1.0).contains(&su) && (0.01..=1.0).contains(&sv) {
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

    let (mats_datum, shader_path) = match map.tagref(root) {
        Some((g, d)) if g == Group::new(b"mats") => {
            let name = map.tag_name(d).to_string();
            (Some(d), (!name.is_empty()).then_some(name))
        }
        _ => (None, None),
    };
    let shader_param_names = mats_datum
        .map(|d| read_mats_param_names(map, d))
        .unwrap_or_default();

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
                    let xform_index = map.data.get(e + 0x13).copied().map(usize::from).unwrap_or(i);
                    let uv_scale_offset = float_constants
                        .get(xform_index)
                        .copied()
                        .or_else(|| float_constants.get(i).copied())
                        .unwrap_or([1.0, 1.0, 0.0, 0.0]);
                    let param_name = shader_param_names.get(i).cloned();
                    let role = classify_role(param_name.as_deref(), &bitmap_path);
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

            if let Some((anim_cnt, anim_off)) = map.block_checked(post_off + 0x24, 0x0C) {
                let capped = anim_cnt.min(MAX_MATERIAL_ANIMS);
                for i in 0..capped {
                    let e = anim_off + i * 0x0C;
                    let u = clean_f32(f32_at(&map.data, e).unwrap_or(0.0), 0.0);
                    let v = clean_f32(f32_at(&map.data, e + 4).unwrap_or(0.0), 0.0);
                    if (u.abs() > 1e-4 && u.abs() <= 500.0) || (v.abs() > 1e-4 && v.abs() <= 500.0) {
                        uv_scroll = [u, v];
                        break;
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
    })
}

fn pick_role_path(bindings: &[TypedMaterialTexture], role: Gen4MaterialRole) -> Option<String> {
    bindings
        .iter()
        .find(|b| {
            b.role == role
                && !b.bitmap_path.is_empty()
                && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
        })
        .or_else(|| {
            bindings
                .iter()
                .find(|b| b.role == role && !b.bitmap_path.is_empty())
        })
        .map(|b| b.bitmap_path.clone())
}

fn is_non_metallic_surface(shader_low: &str, path_low: &str) -> bool {
    shader_low.contains("srf_layered_")
        || shader_low.contains("srf_pbr_ca_terrain")
        || shader_low.contains("terrain")
        || [
            "terrain", "rock", "snow", "sand", "grass", "dirt", "mud", "mountain", "cliff",
            "foliage", "tree", "leaf", "leaves", "bark", "sky_terrain", "ice",
        ]
        .iter()
        .any(|tok| path_low.contains(tok))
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
    let non_metallic = is_non_metallic_surface(&shader_low, &path_low);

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
    let normal_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Normal);
    let control_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Control)
        .filter(|p| !is_terrain_splat_blend(&p.to_ascii_lowercase()));
    let detail_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Detail);
    let emissive_map = pick_role_path(&detail.bindings, Gen4MaterialRole::Emissive);

    let mut metallic = if non_metallic {
        0.0f32
    } else if shader_low.contains("metal")
        || shader_low.contains("forerunner")
        || path_low.contains("metal")
        || path_low.contains("forerunner")
    {
        0.75f32
    } else if shader_low.contains("pbr") {
        0.35f32
    } else {
        0.0f32
    };

    let mut roughness = if non_metallic {
        0.82f32
    } else if shader_low.contains("constant") {
        0.9f32
    } else if shader_low.contains("blinn") {
        let power = detail
            .scalar_constants
            .iter()
            .copied()
            .find(|&v| v > 2.0 && v <= 512.0)
            .unwrap_or(24.0);
        roughness_from_phong_power(power)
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

    let emissive_intensity = if emissive_map.is_some()
        || shader_low.contains("illum")
        || shader_low.contains("emissive")
        || path_low.contains("light")
    {
        detail
            .scalar_constants
            .iter()
            .copied()
            .find(|&v| v > 0.0 && v <= 100.0)
            .unwrap_or(1.0)
    } else {
        0.0
    };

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
        assert!(!is_shader_param_token("megalo_timer_object_function_ones"));
        assert!(!is_shader_param_token("turn_left_45"));
        assert!(is_shader_param_token("albedo_map"));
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
    }
}
