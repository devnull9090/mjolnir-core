//! Multi-game typed dual-path Intermediate Representation (`stage_ir.json`),
//! verified MCC header/capability profiles, and cross-game staging validator.
//!
//! Design goals (see `docs/mcc_engine_deltas.md`):
//!
//! 1. **Zero regression for existing Halo 1, Halo 2, and Halo 3 pipelines:**
//!    `stage_ir.json` is written beside legacy `manifest.json`, `materials.json`,
//!    and `placement.json` without changing a single byte of those files.
//! 2. **Dual-path UE5 readiness:** every material and lighting record keeps its
//!    lossless classic shader/lightmap projection alongside explicit opt-in
//!    UE5 PBR, Lumen GI, offline PCG, and Fluid Flux upgrade hints.
//! 3. **Cross-game safety net:** [`validate_staging_dir`] and [`validate_ir`]
//!    enforce coordinate contracts, shipped collision materials, texture/mesh
//!    existence, and finite numeric bounds across all titles.

pub mod games;
pub mod legacy;
pub mod materials;
pub mod scene;
pub mod validate;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use games::{
    inspect_header, AddressingModel, AtmosphereFamily, AudioFamily, EngineProfile, GameCapabilities,
    HeaderLayoutSpec, HeaderProbeSummary, LightmapFamily, ScriptFamily, SectionSpan, ShaderFamily,
    StagingStatus,
};
pub use legacy::{from_legacy_staging, write_stage_ir};
pub use materials::{
    derive_pbr_hints, roughness_from_phong_power, AlphaMode, ClassicShaderProjection, DetailStackIr,
    Gen4MaterialIr, H3TwoLobePhongIr, LumenSurfacePolicy, MaterialClass, MaterialIr, ParallaxIr,
    ReachGlassHoloIr, ReflectionIr, SelfIllumIr, TerrainBlendIr, TerrainLayerIr, TextureRef,
    Ue5BlendMode, Ue5PbrHints, WaterClassicIr, WaterFluxSpec,
};
pub use scene::{
    AiSquadSummaryIr, AnimationAndDeviceIr, AnimationClipHintIr, AnimationNodeMapIr,
    AtmosphereExtIr, AudioSummaryIr, BspClusterIr, BspIr, CinematicSummaryIr, CoordinateContract,
    DecalSummaryIr, FogIr, FogKind, LightingIr, LightmapEncoding, LumenBridgeHints,
    LumenLightHintIr, ModelIr, MpObjectFilterIr, PcgScatterHint, PhysicsHintIr,
    PlacementSummaryIr, ScriptSummaryIr, SkyIr, SoftCeilingIr, SunIr, SurfaceMaterialHintIr,
    TriggerVolumeIr, VfxEmitterHintIr, WorldBounds, ZoneSetIr,
};
pub use validate::{validate_ir, validate_staging_dir, Diagnostic, Severity, ValidationReport};

/// Current schema version written to `stage_ir.json`.
pub const IR_SCHEMA_VERSION: u32 = 1;

/// Sidecar filename emitted inside every staged map directory.
pub const IR_FILENAME: &str = "stage_ir.json";

/// Target rendering pipeline mode for downstream UE5 conversion scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RenderTargetMode {
    /// Default: reproduce each Halo game's classic lightmaps, fog, and shaders.
    #[default]
    ClassicFaithful,
    /// Opt-in: enable UE5 PBR materials, Lumen GI, offline PCG scatter, and/or
    /// Fluid Flux water where hints are present in the IR.
    Ue5Enhanced {
        pbr_materials: bool,
        lumen_gi: bool,
        pcg_decorators: bool,
        fluid_flux_water: bool,
    },
}

/// Complete typed intermediate representation for a staged Halo map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StagedLevelIr {
    pub schema_version: u32,
    pub generator: String,
    pub profile: EngineProfile,
    pub capabilities: GameCapabilities,
    pub render_target: RenderTargetMode,
    pub map_name: String,
    pub scenario: Option<String>,
    pub map_type: String,
    pub coordinate_contract: CoordinateContract,
    pub world_bounds: Option<WorldBounds>,
    pub bsps: Vec<BspIr>,
    pub models: Vec<ModelIr>,
    pub materials: BTreeMap<String, MaterialIr>,
    pub lighting: LightingIr,
    pub pcg_decorators: Vec<PcgScatterHint>,
    pub decals: DecalSummaryIr,
    pub animations: AnimationAndDeviceIr,
    pub placements: PlacementSummaryIr,
    pub audio: AudioSummaryIr,
    #[serde(default)]
    pub physics: PhysicsHintIr,
    #[serde(default)]
    pub lumen_lights: Vec<LumenLightHintIr>,
    #[serde(default)]
    pub animation_clips: Vec<AnimationClipHintIr>,
    #[serde(default)]
    pub trigger_volumes: Vec<TriggerVolumeIr>,
    /// Authored place names are independent of script and kill triggers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_locations: Option<crate::locations::NamedLocations>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_materials: Vec<SurfaceMaterialHintIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft_ceilings: Vec<SoftCeilingIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mp_object_filters: Vec<MpObjectFilterIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation_node_maps: Vec<AnimationNodeMapIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ai_squads: Vec<AiSquadSummaryIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vfx_emitters: Vec<VfxEmitterHintIr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zone_sets: Vec<ZoneSetIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<ScriptSummaryIr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cinematics: Option<CinematicSummaryIr>,
    pub notes: Vec<String>,
}
