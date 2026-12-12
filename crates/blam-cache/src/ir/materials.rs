//! Typed Dual-Path Material IR: lossless classic Halo shader projection +
//! opt-in UE5 PBR / Lumen / Fluid Flux material hints.

use serde::{Deserialize, Serialize};

/// Normalized material archetype across all Halo generations (H1 through H4/H2A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialClass {
    Environment,
    Model,
    Terrain,
    TransparentChicago,
    TransparentExtended,
    Glass,
    Water,
    Waterfall,
    Plasma,
    Hologram,
    Decal,
    Foliage,
    LightVolume,
    Particle,
    Unknown(String),
}

impl MaterialClass {
    /// Classify a legacy staging `shader_class` + summary markers into a typed class.
    pub fn classify(
        legacy_class: &str,
        shader_flags: u32,
        has_terrain: bool,
        has_plasma: bool,
        has_holo: bool,
        has_glass: bool,
        is_foliage_hint: bool,
        is_waterfall_hint: bool,
    ) -> Self {
        if has_terrain {
            return Self::Terrain;
        }
        if has_holo {
            return Self::Hologram;
        }
        if has_glass {
            return Self::Glass;
        }
        if has_plasma {
            return Self::Plasma;
        }
        if is_waterfall_hint {
            return Self::Waterfall;
        }
        match legacy_class {
            "senv" | "shad" if is_foliage_hint => Self::Foliage,
            "senv" | "shad" => Self::Environment,
            "soso" | "smet" => Self::Model,
            "sgla" => Self::Glass,
            "swat" => Self::Water,
            "rmcs" => Self::Waterfall,
            "spla" => Self::Plasma,
            "ltvl" => Self::LightVolume,
            "h3prt" => Self::Particle,
            "scex" => Self::TransparentExtended,
            "schi" | "sotr" => {
                if shader_flags & 2 != 0 {
                    Self::Decal
                } else {
                    Self::TransparentChicago
                }
            }
            other => Self::Unknown(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AlphaMode {
    Opaque,
    Mask,
    Blend,
}

impl AlphaMode {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "MASK" => Self::Mask,
            "BLEND" => Self::Blend,
            _ => Self::Opaque,
        }
    }
}

/// Reference to a staged texture file (under `textures/`) and its UV parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureRef {
    pub file: String,
    pub scale: [f32; 2],
    #[serde(default)]
    pub offset: [f32; 2],
    pub aspect: f32,
    #[serde(default)]
    pub is_srgb: bool,
    #[serde(default)]
    pub has_faded_mips: bool,
}

impl TextureRef {
    pub fn simple(file: impl Into<String>, scale: f32) -> Self {
        let s = if scale.is_finite() && scale != 0.0 { scale } else { 1.0 };
        Self {
            file: file.into(),
            scale: [s, s],
            offset: [0.0, 0.0],
            aspect: 1.0,
            is_srgb: true,
            has_faded_mips: false,
        }
    }
}

/// One layer in a multi-layer terrain shader (H1/H2 2–3 layer detail blend or
/// H3/Reach/H4 4-layer RGBA-blended `rmtr`/`rmla` terrain).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainLayerIr {
    pub index: u8,
    pub active: bool,
    pub base: Option<TextureRef>,
    pub detail: Option<TextureRef>,
    /// Per-layer normal/bump map (preserved for M3 per-layer UE5 terrain normals).
    pub bump: Option<TextureRef>,
    /// Per-layer detail normal/bump map (preserved for M3 high-frequency detail normals).
    pub detail_bump: Option<TextureRef>,
    pub specular: bool,
    pub mean_weight: Option<f32>,
}

/// Multi-layer blended terrain descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainBlendIr {
    pub blend_map: Option<String>,
    pub global_tint: [f32; 3],
    pub weightiest_layer: Option<u8>,
    pub mean_colour: Option<[f32; 3]>,
    pub layers: Vec<TerrainLayerIr>,
}

/// Classic environment primary/secondary/micro detail map stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailStackIr {
    pub function: u8,
    pub primary: Option<TextureRef>,
    pub secondary: Option<TextureRef>,
    pub micro: Option<TextureRef>,
    pub micro_function: u8,
}

/// Self-illumination / emissive parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SelfIllumIr {
    pub map: Option<String>,
    pub map_scale: f32,
    pub additive: bool,
    pub hdr_color: [f32; 3],
    pub three_channel: bool,
    pub moving_detail: Option<String>,
}

/// Cubemap reflection configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReflectionIr {
    pub cube_faces: Vec<String>,
    pub reflection_type: u8,
    pub perp_brightness: f32,
    pub para_brightness: f32,
    pub lit_by_lightmap: bool,
    pub h3_cube_scale: Option<f32>,
}

/// Halo 3 / Reach analytical + area specular model (`two_lobe_phong`,
/// `cook_torrance*`, `single_lobe_phong`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct H3TwoLobePhongIr {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f32>,
    pub normal_power: f32,
    pub glancing_power: f32,
    pub normal_tint: [f32; 3],
    pub glancing_tint: [f32; 3],
    pub fresnel_steepness: f32,
    pub tint_blend: f32,
    pub anti_shadow: f32,
    pub analytical: f32,
    pub area: f32,
    pub coefficient: f32,
    pub no_mask: bool,
}

/// Height-map parallax offset configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParallaxIr {
    pub map: String,
    pub scale: f32,
    pub xform: [f32; 4],
}

/// Classic water shader parameters (`swat` / `water_pool` / `rmw`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaterClassicIr {
    pub reflection_faces: Vec<String>,
    pub ripple_map: Option<String>,
    pub wave_height_wu: f32,
    pub perp_brightness: f32,
    pub para_brightness: f32,
}

/// Reach / Halo 4 glass (`rmgl`) or hologram (`rmhg`) surface parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReachGlassHoloIr {
    pub kind: String,
    pub tint: [f32; 4],
    pub refraction_scale: f32,
    pub fresnel_power: f32,
    pub scanline_speed: f32,
    pub emissive_intensity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_map: Option<String>,
}

/// Gen 4 (`mat `/`mats`) unified PBR material constants and texture bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gen4MaterialIr {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albedo_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_map: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_map: Option<String>,
    #[serde(default)]
    pub metallic: f32,
    #[serde(default)]
    pub roughness: f32,
    #[serde(default)]
    pub emissive_intensity: f32,
    #[serde(default)]
    pub uv_scroll: [f32; 2],
    #[serde(default)]
    pub lightmap_uv_scale_offset: [f32; 4],
}

/// Lossless projection of classic CE / H2 / H3 shader semantics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassicShaderProjection {
    pub legacy_class: String,
    pub shader_flags: u32,
    pub framebuffer_blend: Option<u8>,
    pub base_map: Option<String>,
    pub base_map_has_alpha: bool,
    pub fogged: bool,
    pub bump: Option<TextureRef>,
    pub detail: Option<DetailStackIr>,
    pub terrain: Option<TerrainBlendIr>,
    pub self_illum: Option<SelfIllumIr>,
    pub reflection: Option<ReflectionIr>,
    pub h3_lighting: Option<H3TwoLobePhongIr>,
    pub parallax: Option<ParallaxIr>,
    pub water: Option<WaterClassicIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach_glass_holo: Option<ReachGlassHoloIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gen4_material: Option<Gen4MaterialIr>,
    #[serde(default)]
    pub dual_vmf: bool,
    pub specular_brightness: f32,
    pub extra_shiny: bool,
    pub is_h3_glow: bool,
    pub has_plasma: bool,
    pub has_holo: bool,
    pub has_scroll_animation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ue5BlendMode {
    Opaque,
    Masked,
    Translucent,
    Additive,
    Modulate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LumenSurfacePolicy {
    DefaultLit,
    TwoSidedFoliage,
    EmissiveCard,
    ExcludeFromSurfaceCache,
}

/// Opt-in Fluid Flux water upgrade hints derived from classic water shaders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaterFluxSpec {
    pub enabled: bool,
    pub wave_height_m: f32,
    pub ripple_map: Option<String>,
    pub reflection_faces: Vec<String>,
    pub recommended_master: String,
}

/// Opt-in UE5 PBR / Lumen / Fluid Flux material hints derived from the classic shader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ue5PbrHints {
    pub recommended_master: String,
    pub blend_mode: Ue5BlendMode,
    pub two_sided: bool,
    pub base_color_map: Option<String>,
    pub normal_map: Option<String>,
    pub roughness_estimate: f32,
    pub metallic_estimate: f32,
    pub specular_level: f32,
    pub emissive_map: Option<String>,
    pub emissive_hdr_scale: f32,
    pub lumen_policy: LumenSurfacePolicy,
    pub supports_per_layer_terrain_normal: bool,
    pub water_flux: Option<WaterFluxSpec>,
}

/// Complete dual-path material record inside `stage_ir.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialIr {
    pub key: String,
    pub tag_path: String,
    pub class: MaterialClass,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub classic: ClassicShaderProjection,
    pub pbr: Ue5PbrHints,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightmap_uv_xform: Option<[f32; 4]>,
}

/// Clamp a float to `[lo, hi]`, substituting `default` when `v` is non-finite.
fn clamp_finite(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        default
    }
}

/// Convert a Blinn-Phong specular exponent to an approximate GGX perceptual roughness.
///
/// Uses the standard Beckmann/GGX equivalence `alpha = sqrt(2 / (power + 2))`
/// clamped to `[0.04, 1.0]`.
pub fn roughness_from_phong_power(power: f32) -> f32 {
    if !power.is_finite() || power <= 0.0 {
        return 0.85;
    }
    clamp_finite((2.0 / (power + 2.0)).sqrt(), 0.04, 1.0, 0.85)
}

/// Deterministically derive opt-in UE5 PBR, Lumen, and Fluid Flux hints from a
/// classic shader projection.
pub fn derive_pbr_hints(
    class: &MaterialClass,
    alpha_mode: AlphaMode,
    double_sided: bool,
    classic: &ClassicShaderProjection,
) -> Ue5PbrHints {
    let blend_mode = match (alpha_mode, classic.framebuffer_blend) {
        (AlphaMode::Opaque, _) => Ue5BlendMode::Opaque,
        (AlphaMode::Mask, _) => Ue5BlendMode::Masked,
        (AlphaMode::Blend, Some(3 | 7)) => Ue5BlendMode::Additive,
        (AlphaMode::Blend, Some(1 | 2)) => Ue5BlendMode::Modulate,
        (AlphaMode::Blend, _) => Ue5BlendMode::Translucent,
    };

    let roughness_estimate = if let Some(ref h3l) = classic.h3_lighting {
        if let Some(r) = h3l.roughness {
            clamp_finite(r, 0.05, 1.0, 0.5)
        } else {
            roughness_from_phong_power(h3l.normal_power)
        }
    } else {
        match class {
            MaterialClass::Glass | MaterialClass::Water => 0.08,
            MaterialClass::Terrain => 0.82,
            MaterialClass::Foliage => 0.72,
            MaterialClass::Plasma | MaterialClass::Hologram | MaterialClass::LightVolume | MaterialClass::Particle => 0.5,
            _ if classic.extra_shiny => 0.25,
            _ if classic.reflection.is_some() => 0.35,
            _ if classic.specular_brightness.is_finite() && classic.specular_brightness > 0.05 => 0.45,
            _ => 0.78,
        }
    };

    let metallic_estimate = if let Some(ref h3l) = classic.h3_lighting {
        clamp_finite(h3l.tint_blend, 0.0, 1.0, 0.0)
    } else if matches!(class, MaterialClass::Glass | MaterialClass::Water | MaterialClass::Terrain | MaterialClass::Foliage) {
        0.0
    } else if let Some(ref refl) = classic.reflection {
        let perp = clamp_finite(refl.perp_brightness, 0.0, 10.0, 0.0);
        let para = clamp_finite(refl.para_brightness, 0.0, 10.0, 0.0);
        clamp_finite(perp.max(para) * 0.65, 0.0, 0.9, 0.0)
    } else {
        0.0
    };

    let specular_level = if let Some(ref h3l) = classic.h3_lighting {
        clamp_finite(h3l.coefficient * 0.5, 0.05, 1.0, 0.5)
    } else if classic.specular_brightness.is_finite() && classic.specular_brightness > 0.0 {
        clamp_finite(classic.specular_brightness * 0.5, 0.05, 1.0, 0.5)
    } else {
        0.5
    };

    let (emissive_map, emissive_hdr_scale) = match &classic.self_illum {
        Some(si) if si.map.is_some() => {
            let peak = si
                .hdr_color
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0f32, f32::max);
            (si.map.clone(), if peak > 0.0 { peak } else { 1.0 })
        }
        _ if classic.is_h3_glow || matches!(class, MaterialClass::Plasma | MaterialClass::Hologram | MaterialClass::LightVolume) => {
            (classic.base_map.clone(), 1.5)
        }
        _ => (None, 0.0),
    };

    let lumen_policy = match class {
        MaterialClass::Foliage => LumenSurfacePolicy::TwoSidedFoliage,
        MaterialClass::Plasma | MaterialClass::Hologram | MaterialClass::LightVolume | MaterialClass::Particle => {
            LumenSurfacePolicy::EmissiveCard
        }
        MaterialClass::Glass | MaterialClass::Water | MaterialClass::Waterfall | MaterialClass::Decal => {
            LumenSurfacePolicy::ExcludeFromSurfaceCache
        }
        _ if blend_mode == Ue5BlendMode::Translucent || blend_mode == Ue5BlendMode::Additive => {
            LumenSurfacePolicy::ExcludeFromSurfaceCache
        }
        _ => LumenSurfacePolicy::DefaultLit,
    };

    let recommended_master = match class {
        MaterialClass::Terrain => "/Game/MJOLNIR/CETrial/M_CE_LandscapePBR",
        MaterialClass::Water => "/Game/MJOLNIR/Water/M_CE_Ocean",
        MaterialClass::Glass => {
            if classic.reach_glass_holo.is_some() {
                "/Game/MJOLNIR/CE/M_CE_ReachGlass"
            } else {
                "/Game/MJOLNIR/CE/M_CE_Glass"
            }
        }
        MaterialClass::Plasma => "/Game/MJOLNIR/CE/M_CE_H3Plasma",
        MaterialClass::Hologram => "/Game/MJOLNIR/CE/M_CE_H3Holo",
        MaterialClass::LightVolume => "/Game/MJOLNIR/CE/M_CE_LightVolume",
        MaterialClass::Particle => "/Game/MJOLNIR/CE/M_CE_H3Particle",
        MaterialClass::Model => "/Game/MJOLNIR/CETrial/M_CE_PropLit",
        MaterialClass::Environment | MaterialClass::Foliage => "/Game/MJOLNIR/CETrial/M_CE_GroundPBR",
        _ => "/Game/MJOLNIR/CE/M_CE_TransparentAlpha",
    }
    .to_string();

    let supports_per_layer_terrain_normal = classic
        .terrain
        .as_ref()
        .is_some_and(|t| t.layers.iter().filter(|l| l.active && l.bump.is_some()).count() >= 2);

    let water_flux = classic.water.as_ref().map(|w| {
        let wave_m = w.wave_height_wu * 3.048;
        let wave_height_m = if wave_m.is_finite() && wave_m >= 0.0 { wave_m } else { 0.0 };
        WaterFluxSpec {
            enabled: true,
            wave_height_m,
            ripple_map: w.ripple_map.clone(),
            reflection_faces: w.reflection_faces.clone(),
            recommended_master: "/Game/MJOLNIR/Water/M_CE_Ocean".to_string(),
        }
    });

    Ue5PbrHints {
        recommended_master,
        blend_mode,
        two_sided: double_sided || matches!(class, MaterialClass::Foliage),
        base_color_map: classic.base_map.clone(),
        normal_map: classic.bump.as_ref().map(|b| b.file.clone()),
        roughness_estimate,
        metallic_estimate,
        specular_level,
        emissive_map,
        emissive_hdr_scale,
        lumen_policy,
        supports_per_layer_terrain_normal,
        water_flux,
    }
}
