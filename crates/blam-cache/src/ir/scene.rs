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

/// Per-cluster BSP environment and portal summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BspClusterIr {
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather: Option<String>,
    #[serde(default)]
    pub portal_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub portals: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_min: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_max: Option<[f32; 3]>,
}

/// Collision material hint extracted from staged BSP / global material tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceMaterialHintIr {
    pub ce_name: String,
    pub material_class: String,
    #[serde(default)]
    pub climbable: bool,
    #[serde(default)]
    pub breakable: bool,
    #[serde(default)]
    pub one_way: bool,
}

/// Soft ceiling / invisible barrier plane cluster extracted from scenario/design tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftCeilingIr {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub plane_count: usize,
}

/// Multiplayer object filter / teleporter channel metadata extracted from scenario placements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MpObjectFilterIr {
    pub asset: String,
    pub role: String,
    #[serde(default)]
    pub symmetry: i32,
    #[serde(default)]
    pub game_flags: u16,
    #[serde(default)]
    pub team: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teleporter_channel: Option<u8>,
    #[serde(default)]
    pub spawn_order: i8,
}

/// Skeletal animation node-map / codec capability descriptor per asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationNodeMapIr {
    pub asset: String,
    #[serde(default)]
    pub codec_count: usize,
    #[serde(default)]
    pub frame_event_count: usize,
    #[serde(default)]
    pub has_rigid_node_skin: bool,
    #[serde(default)]
    pub has_per_mesh_node_map: bool,
}

/// Campaign AI squad summary extracted from scenario `squads` / `zones`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSquadSummaryIr {
    pub name: String,
    #[serde(default)]
    pub cell_count: usize,
    #[serde(default)]
    pub initial_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub squad_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(default)]
    pub team: u16,
    #[serde(default)]
    pub spawn_point_count: usize,
}

/// Multi-BSP scenario zone set descriptor extracted from scenario `zone_sets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneSetIr {
    pub name: String,
    #[serde(default)]
    pub bsp_mask: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bsp_indices: Vec<usize>,
    #[serde(default)]
    pub design_mask: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seam_indices: Vec<usize>,
}

/// Extracted & translated HaloScript (`.hsc`) summary for staged scenarios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptSummaryIr {
    pub source_engine: String,
    #[serde(default)]
    pub script_count: usize,
    #[serde(default)]
    pub global_count: usize,
    #[serde(default)]
    pub syntax_node_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translated_hsc_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts_json_path: Option<String>,
}

/// Cutscene cameras, recorded animations, cutscene flags, and cinematic lighting summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CinematicSummaryIr {
    #[serde(default)]
    pub camera_point_count: usize,
    #[serde(default)]
    pub recorded_animation_count: usize,
    #[serde(default)]
    pub cutscene_flag_count: usize,
    #[serde(default)]
    pub has_cinematic_lighting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cinematics_json_path: Option<String>,
}

/// Particle / beam / light-volume VFX hint routed to parameterized UE5 Niagara templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfxEmitterHintIr {
    pub source_name: String,
    pub tag_class: String,
    #[serde(default)]
    pub instance_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_niagara: Option<String>,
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
    #[serde(default)]
    pub split_required_16bit: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clusters: Vec<BspClusterIr>,
    #[serde(default)]
    pub breakable_surface_count: usize,
    #[serde(default)]
    pub has_pathfinding_data: bool,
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
    DualVmf {
        dxt5_page: Option<String>,
        dominant_page: Option<String>,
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

/// Extended Reach/Gen 4 atmosphere, fog, color grading, and sky parameters (`atgf`/`fogg`/`cfxs`/`skya`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtmosphereExtIr {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atgf_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fogg_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfxs_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skya_tag: Option<String>,
    #[serde(default)]
    pub rayleigh_scatter: [f32; 3],
    #[serde(default)]
    pub mie_scatter: [f32; 3],
    #[serde(default)]
    pub fog_color: [f32; 3],
    #[serde(default)]
    pub fog_density: f32,
    #[serde(default)]
    pub fog_start_wu: f32,
    #[serde(default)]
    pub exposure_min: f32,
    #[serde(default)]
    pub exposure_max: f32,
    #[serde(default)]
    pub bloom_intensity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_fog_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_fog_base_height_wu: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_fog_height_wu: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_fog_thickness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky_fog_distance_wu: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_grading_lut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_gain: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_inherent: Option<f32>,
}

/// Unified lighting, sky, fog, and Lumen descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightingIr {
    pub encoding: LightmapEncoding,
    pub sky: Option<SkyIr>,
    pub fog: Option<FogIr>,
    pub lumen: LumenBridgeHints,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atmosphere_ext: Option<AtmosphereExtIr>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction_halo: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_cone_deg: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_cone_deg: Option<f32>,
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
