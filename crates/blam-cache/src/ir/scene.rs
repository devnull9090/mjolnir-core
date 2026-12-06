//! Scene-level typed IR structures: coordinate contract, BSPs, lighting/Lumen,
//! fog/atmosphere, decorators/PCG, decals, animations/devices, placements, and audio.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Canonical coordinate transform contract shared across every Halo title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinateContract {
    pub units: String,
    pub world_unit_meters: f64,
    pub gltf_up_axis: String,
    pub halo_wu_to_gltf_m: String,
    pub halo_wu_to_ue_cm: String,
    pub yaw_ue_deg: String,
    pub halo_wu_to_blam_wu: String,
}

impl CoordinateContract {
    pub const WORLD_UNIT_METERS: f64 = 3.048;

    pub fn canonical() -> Self {
        Self {
            units: "meters".to_string(),
            world_unit_meters: Self::WORLD_UNIT_METERS,
            gltf_up_axis: "Y".to_string(),
            halo_wu_to_gltf_m: "(x, z, -y) * 3.048".to_string(),
            halo_wu_to_ue_cm: "(x, -y, z) * 304.8".to_string(),
            yaw_ue_deg: "-degrees(yaw_halo)".to_string(),
            halo_wu_to_blam_wu: "identity".to_string(),
        }
    }
}

/// Axis-aligned bounding box in Halo world units (or staging coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldBounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// Staged structure BSP inventory entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BspIr {
    pub index: usize,
    pub tag_path: String,
    pub gltf: String,
    pub collision_bin: Option<String>,
    pub collision_json: Option<String>,
    pub collision_layout: Option<String>,
    pub collision_materials: Vec<String>,
    pub bsp_surfaces: usize,
    pub instance_surfaces: usize,
    pub world_bounds: Option<WorldBounds>,
    pub lightmap_pages: Vec<String>,
}

/// Staged render/prop model summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelIr {
    pub asset: String,
    pub gltf: String,
    pub skeletal: bool,
    pub has_collision: bool,
}

/// Game-specific lightmap encoding normalized into a tagged union.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LightmapEncoding {
    RawCe {
        light_scale: f32,
    },
    H2Doubled {
        gain: f32,
    },
    H3SphericalHarmonic {
        exposure: f32,
        page_headroom: f32,
        intensity_headroom: f32,
        light_scale: f32,
        probes_file: Option<String>,
        dominant_page: Option<String>,
        intensity_page: Option<String>,
    },
    None,
}

/// Directional sun light extracted from sky or atmosphere tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SunIr {
    pub pitch_rad: f32,
    pub yaw_rad: f32,
    pub atmosphere_pitch_rad: Option<f32>,
    pub color: [f32; 3],
    pub intensity: f32,
}

/// Sky model and sun configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkyIr {
    pub model: Option<String>,
    pub world_scale: Option<f32>,
    pub suns: Vec<SunIr>,
    pub fogs_sky: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FogKind {
    None,
    Halo1PlanarAndSky,
    Halo2ClusteredPlanar,
    Halo3Atmosphere,
    AtmosphereGlobals,
}

/// Unified fog / atmospheric haze summary across H1 `fog.json`, H2 `fog.json`,
/// and H3/Reach embedded `h3_atmosphere`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FogIr {
    pub kind: FogKind,
    pub max_density: f32,
    pub start_distance_wu: f32,
    pub opaque_distance_wu: f32,
    pub color: [f32; 3],
    pub plane_count: usize,
    pub has_cluster_bounds: bool,
    pub has_h3_atmosphere: bool,
}

/// Opt-in UE5 Lumen GI & Skylight bridge hints derived from staged lighting/sky.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LumenBridgeHints {
    pub recommended_skylight_cubemap: Option<String>,
    pub sun_direction_available: bool,
    pub supports_lumen_cells: bool,
    pub supports_shadow_shell: bool,
    pub exposure_ev_offset: Option<f32>,
}

/// Unified lighting, sky, fog, and Lumen descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightingIr {
    pub encoding: LightmapEncoding,
    pub sky: Option<SkyIr>,
    pub fog: Option<FogIr>,
    pub lumen: LumenBridgeHints,
}

/// Opt-in offline Editor PCG scatter candidate derived from `DECR`/`dctr` placements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcgScatterHint {
    pub source_asset: String,
    pub tag_class: String,
    pub instance_count: usize,
    pub target_surface: String,
    pub provenance_locked: bool,
}

/// Normalized decal inventory (H1/H2 billboard quads vs H3/Reach projected surfaces).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecalSummaryIr {
    pub billboard_quad_count: usize,
    pub projected_surface_count: usize,
}

/// Animated rigs, moving machines, and doors inventory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationAndDeviceIr {
    pub moving_device_count: usize,
    pub door_count: usize,
    pub skeletal_model_count: usize,
    pub device_group_count: usize,
}

/// Normalized placement inventory (always counts per entry `"kind"`, avoiding
/// legacy top-level array-length drift).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementSummaryIr {
    pub total_entries: usize,
    pub counts_by_kind: BTreeMap<String, usize>,
    pub player_starts: usize,
    pub netgame_flags: usize,
    pub starting_equipment_count: usize,
    pub respawn_zone_count: usize,
    pub lifts_count: usize,
}

/// Normalized staged audio summary across H1/H2/H3/H4 formats.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSummaryIr {
    pub sound_count: usize,
    pub compression_formats: Vec<String>,
    pub has_sounds_json: bool,
}

/// Opt-in UE5 physics & destructible prop summary derived from staged
/// `h2_physics`, `h2_damage`, `h2_motion`, `h2_door`, `bloc`, and `mach` entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsHintIr {
    pub breakable_prop_count: usize,
    pub rigid_body_prop_count: usize,
    pub moving_machine_count: usize,
    pub door_count: usize,
    pub destructible_assets: Vec<String>,
}

/// Opt-in UE5 Lumen point/emissive/volume light hint in canonical Halo world units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LumenLightHintIr {
    pub source_name: String,
    pub kind: String,
    pub pos_wu: [f64; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius_wu: f32,
}

/// Per-asset animation/rig metadata hint (`jmad` skeletal rigs & device movers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationClipHintIr {
    pub asset: String,
    pub tag_class: String,
    pub skeletal: bool,
    pub motion_kind: String,
    pub instance_count: usize,
}

/// Box trigger volume extracted from scenario `trigger_volumes` (Halo wu, Blam axes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerVolumeIr {
    pub name: String,
    pub pos_wu: [f64; 3],
    pub forward: [f64; 3],
    pub up: [f64; 3],
    pub extents_wu: [f64; 3],
    #[serde(default)]
    pub object_name: i16,
    #[serde(default)]
    pub is_kill: bool,
    #[serde(default)]
    pub is_safe: bool,
}
