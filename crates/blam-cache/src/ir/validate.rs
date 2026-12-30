//! Cross-game contract validator for [`StagedLevelIr`] and staged directories.
//!
//! Catches silent schema drift, unmapped collision materials, non-finite
//! bounds, missing textures/glTFs, and broken coordinate contracts before a
//! change in one Halo game's stager can regress another.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::h2::stage::GAME_MATERIALS;
use crate::ir::games::EngineProfile;
use crate::ir::legacy::from_legacy_staging;
use crate::ir::scene::CoordinateContract;
use crate::ir::{StagedLevelIr, IR_FILENAME, IR_SCHEMA_VERSION};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub profile: Option<EngineProfile>,
    pub map_name: Option<String>,
    pub error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    pub fn push(&mut self, severity: Severity, code: impl Into<String>, path: impl Into<String>, message: impl Into<String>) {
        match severity {
            Severity::Error => self.error_count += 1,
            Severity::Warning => self.warning_count += 1,
        }
        self.diagnostics.push(Diagnostic {
            severity,
            code: code.into(),
            path: path.into(),
            message: message.into(),
        });
    }

    pub fn is_ok(&self, strict: bool) -> bool {
        self.error_count == 0 && (!strict || self.warning_count == 0)
    }
}

fn check_bounds(report: &mut ValidationReport, path: &str, min: [f64; 3], max: [f64; 3]) {
    for axis in 0..3 {
        if !min[axis].is_finite() || !max[axis].is_finite() {
            report.push(
                Severity::Error,
                "BOUNDS_NON_FINITE",
                path,
                format!("axis {axis} has non-finite bound (min={}, max={})", min[axis], max[axis]),
            );
        } else if min[axis] > max[axis] {
            report.push(
                Severity::Error,
                "BOUNDS_INVERTED",
                path,
                format!("axis {axis} has min {} > max {}", min[axis], max[axis]),
            );
        }
    }
}

/// Validate a [`StagedLevelIr`] in memory for cross-game structural invariants.
pub fn validate_ir(ir: &StagedLevelIr) -> ValidationReport {
    let mut report = ValidationReport {
        profile: Some(ir.profile),
        map_name: Some(ir.map_name.clone()),
        ..Default::default()
    };

    if ir.schema_version != IR_SCHEMA_VERSION {
        report.push(
            Severity::Error,
            "IR_SCHEMA_VERSION",
            "schema_version",
            format!("expected schema_version {IR_SCHEMA_VERSION}, got {}", ir.schema_version),
        );
    }

    if ir.map_name.trim().is_empty() {
        report.push(Severity::Error, "MAP_NAME_EMPTY", "map_name", "map_name must not be empty");
    }

    // Coordinate contract invariants.
    let canon = CoordinateContract::canonical();
    if !ir.coordinate_contract.world_unit_meters.is_finite()
        || (ir.coordinate_contract.world_unit_meters - canon.world_unit_meters).abs() > 1e-4
    {
        report.push(
            Severity::Error,
            "COORD_WORLD_UNIT",
            "coordinate_contract.world_unit_meters",
            format!(
                "world_unit_meters must be 3.048, got {}",
                ir.coordinate_contract.world_unit_meters
            ),
        );
    }
    if ir.coordinate_contract.gltf_up_axis != "Y" {
        report.push(
            Severity::Error,
            "COORD_UP_AXIS",
            "coordinate_contract.gltf_up_axis",
            format!("gltf_up_axis must be \"Y\", got {:?}", ir.coordinate_contract.gltf_up_axis),
        );
    }
    if ir.coordinate_contract.halo_wu_to_gltf_m != canon.halo_wu_to_gltf_m {
        report.push(
            Severity::Error,
            "COORD_GLTF_TRANSFORM",
            "coordinate_contract.halo_wu_to_gltf_m",
            format!(
                "expected {:?}, got {:?}",
                canon.halo_wu_to_gltf_m, ir.coordinate_contract.halo_wu_to_gltf_m
            ),
        );
    }
    if ir.coordinate_contract.halo_wu_to_ue_cm != canon.halo_wu_to_ue_cm {
        report.push(
            Severity::Error,
            "COORD_UE_TRANSFORM",
            "coordinate_contract.halo_wu_to_ue_cm",
            format!(
                "expected {:?}, got {:?}",
                canon.halo_wu_to_ue_cm, ir.coordinate_contract.halo_wu_to_ue_cm
            ),
        );
    }
    if ir.coordinate_contract.yaw_ue_deg != canon.yaw_ue_deg {
        report.push(
            Severity::Error,
            "COORD_YAW_TRANSFORM",
            "coordinate_contract.yaw_ue_deg",
            format!(
                "expected {:?}, got {:?}",
                canon.yaw_ue_deg, ir.coordinate_contract.yaw_ue_deg
            ),
        );
    }
    if ir.coordinate_contract.halo_wu_to_blam_wu != canon.halo_wu_to_blam_wu {
        report.push(
            Severity::Error,
            "COORD_BLAM_TRANSFORM",
            "coordinate_contract.halo_wu_to_blam_wu",
            format!(
                "expected {:?}, got {:?}",
                canon.halo_wu_to_blam_wu, ir.coordinate_contract.halo_wu_to_blam_wu
            ),
        );
    }

    // MCC H2+ profiles always carry a scenario path in their header.
    if matches!(
        ir.profile,
        EngineProfile::Halo2Mcc
            | EngineProfile::Halo3Mcc
            | EngineProfile::Halo3OdstMcc
            | EngineProfile::HaloReachMcc
            | EngineProfile::Halo4Mcc
            | EngineProfile::Halo2AnniversaryMcc
    ) && ir.scenario.as_deref().unwrap_or("").trim().is_empty()
    {
        report.push(
            Severity::Warning,
            "SCENARIO_PATH_MISSING",
            "scenario",
            format!("{} stagings should record a scenario tag path", ir.profile.display_name()),
        );
    }

    if let Some(wb) = ir.world_bounds {
        check_bounds(&mut report, "world_bounds", wb.min, wb.max);
    }

    // BSPs & shipped collision materials.
    if ir.bsps.is_empty() {
        report.push(Severity::Error, "NO_BSPS", "bsps", "staging must contain at least one structure BSP");
    }
    for bsp in &ir.bsps {
        let bp = format!("bsps[{}]", bsp.index);
        if bsp.gltf.trim().is_empty() {
            report.push(Severity::Error, "BSP_NO_GLTF", format!("{bp}.gltf"), "BSP gltf path is empty");
        }
        if let Some(wb) = bsp.world_bounds {
            check_bounds(&mut report, &format!("{bp}.world_bounds"), wb.min, wb.max);
        }
        if let Some(layout) = &bsp.collision_layout {
            if layout != "ce_pc_v7" {
                report.push(
                    Severity::Error,
                    "COLLISION_LAYOUT_UNSUPPORTED",
                    format!("{bp}.collision_layout"),
                    format!("collision layout must be \"ce_pc_v7\", got {:?}", layout),
                );
            }
        }
        for gm in &bsp.collision_materials {
            if !GAME_MATERIALS.contains(&gm.as_str()) {
                report.push(
                    Severity::Error,
                    "COLLISION_MATERIAL_UNKNOWN",
                    format!("{bp}.collision_materials"),
                    format!("unmapped collision material {gm:?} is not in CU4 GAME_MATERIALS"),
                );
            }
        }
    }

    // Materials & dual-path PBR invariants.
    for (key, mat) in &ir.materials {
        let mp = format!("materials.{key}");
        if !(0.0..=1.0).contains(&mat.pbr.roughness_estimate) || !mat.pbr.roughness_estimate.is_finite() {
            report.push(
                Severity::Error,
                "PBR_ROUGHNESS_RANGE",
                format!("{mp}.pbr.roughness_estimate"),
                format!("roughness_estimate {} outside [0.0, 1.0]", mat.pbr.roughness_estimate),
            );
        }
        if !(0.0..=1.0).contains(&mat.pbr.metallic_estimate) || !mat.pbr.metallic_estimate.is_finite() {
            report.push(
                Severity::Error,
                "PBR_METALLIC_RANGE",
                format!("{mp}.pbr.metallic_estimate"),
                format!("metallic_estimate {} outside [0.0, 1.0]", mat.pbr.metallic_estimate),
            );
        }
        if !(0.0..=1.0).contains(&mat.pbr.specular_level) || !mat.pbr.specular_level.is_finite() {
            report.push(
                Severity::Error,
                "PBR_SPECULAR_RANGE",
                format!("{mp}.pbr.specular_level"),
                format!("specular_level {} outside [0.0, 1.0]", mat.pbr.specular_level),
            );
        }
        if !mat.pbr.emissive_hdr_scale.is_finite() || mat.pbr.emissive_hdr_scale < 0.0 {
            report.push(
                Severity::Error,
                "PBR_EMISSIVE_INVALID",
                format!("{mp}.pbr.emissive_hdr_scale"),
                format!("emissive_hdr_scale {} must be finite and >= 0", mat.pbr.emissive_hdr_scale),
            );
        }
        if let Some(ref flux) = mat.pbr.water_flux {
            if !flux.wave_height_m.is_finite() || flux.wave_height_m < 0.0 {
                report.push(
                    Severity::Error,
                    "WATER_FLUX_WAVE_HEIGHT",
                    format!("{mp}.pbr.water_flux.wave_height_m"),
                    format!("wave_height_m {} must be finite and >= 0", flux.wave_height_m),
                );
            }
        }
        if let Some(ref refl) = mat.classic.reflection {
            if !refl.cube_faces.is_empty() && refl.cube_faces.len() != 6 {
                report.push(
                    Severity::Error,
                    "CUBEMAP_FACE_COUNT",
                    format!("{mp}.classic.reflection.cube_faces"),
                    format!("cubemap reflection must have 6 faces, got {}", refl.cube_faces.len()),
                );
            }
        }
        if let Some(ref terrain) = mat.classic.terrain {
            if terrain.layers.len() > 4 {
                report.push(
                    Severity::Error,
                    "TERRAIN_LAYER_COUNT",
                    format!("{mp}.classic.terrain.layers"),
                    format!("terrain has {} layers (maximum supported is 4)", terrain.layers.len()),
                );
            }
            for layer in &terrain.layers {
                if layer.index >= 4 {
                    report.push(
                        Severity::Error,
                        "TERRAIN_LAYER_INDEX",
                        format!("{mp}.classic.terrain.layers[{}]", layer.index),
                        format!("terrain layer index {} out of 0..4", layer.index),
                    );
                }
                if let Some(w) = layer.mean_weight {
                    if !w.is_finite() || !(0.0..=1.0).contains(&w) {
                        report.push(
                            Severity::Error,
                            "TERRAIN_LAYER_WEIGHT",
                            format!("{mp}.classic.terrain.layers[{}].mean_weight", layer.index),
                            format!("terrain layer mean_weight {w} must be finite and in [0.0, 1.0]"),
                        );
                    }
                }
            }
        }
        if let Some(ref water) = mat.classic.water {
            if !water.wave_height_wu.is_finite() || water.wave_height_wu < 0.0 {
                report.push(
                    Severity::Error,
                    "WATER_WAVE_HEIGHT",
                    format!("{mp}.classic.water.wave_height_wu"),
                    format!("wave_height_wu {} must be finite and >= 0", water.wave_height_wu),
                );
            }
        }
    }

    // Lighting / Sky / Fog sanity.
    if let Some(ref sky) = ir.lighting.sky {
        for (i, sun) in sky.suns.iter().enumerate() {
            if !sun.pitch_rad.is_finite() || !sun.yaw_rad.is_finite() || !sun.intensity.is_finite() {
                report.push(
                    Severity::Error,
                    "SUN_NON_FINITE",
                    format!("lighting.sky.suns[{i}]"),
                    "sun pitch, yaw, and intensity must be finite",
                );
            }
        }
    }
    if let Some(ref fog) = ir.lighting.fog {
        if !fog.max_density.is_finite() || !fog.start_distance_wu.is_finite() || !fog.opaque_distance_wu.is_finite() {
            report.push(
                Severity::Error,
                "FOG_NON_FINITE",
                "lighting.fog",
                "fog density and distances must be finite",
            );
        } else if fog.max_density > 0.0 && fog.opaque_distance_wu < fog.start_distance_wu {
            report.push(
                Severity::Warning,
                "FOG_DISTANCE_INVERTED",
                "lighting.fog",
                format!(
                    "opaque_distance_wu ({}) < start_distance_wu ({})",
                    fog.opaque_distance_wu, fog.start_distance_wu
                ),
            );
        }
    }

    for (i, light) in ir.lumen_lights.iter().enumerate() {
        let lp = format!("lumen_lights[{i}]");
        if !light.pos_wu.iter().all(|v| v.is_finite())
            || !light.color.iter().all(|v| v.is_finite() && *v >= 0.0)
            || !light.intensity.is_finite()
            || light.intensity < 0.0
            || !light.radius_wu.is_finite()
            || light.radius_wu <= 0.0
        {
            report.push(
                Severity::Error,
                "LUMEN_LIGHT_INVALID",
                lp,
                "Lumen light hint must have finite position, non-negative color/intensity, and positive radius_wu",
            );
        }
    }

    for (key, mat) in &ir.materials {
        if let Some(xform) = mat.lightmap_uv_xform {
            if !xform.iter().all(|v| v.is_finite()) {
                report.push(
                    Severity::Error,
                    "MATERIAL_NON_FINITE",
                    format!("materials.{key}.lightmap_uv_xform"),
                    "lightmap_uv_xform must contain finite floats",
                );
            }
        }
        if let Some(ref rgh) = mat.classic.reach_glass_holo {
            if !rgh.tint.iter().all(|v| v.is_finite())
                || !rgh.refraction_scale.is_finite()
                || !rgh.fresnel_power.is_finite()
                || !rgh.scanline_speed.is_finite()
                || !rgh.emissive_intensity.is_finite()
            {
                report.push(
                    Severity::Error,
                    "MATERIAL_NON_FINITE",
                    format!("materials.{key}.classic.reach_glass_holo"),
                    "reach_glass_holo scalar/tint fields must be finite",
                );
            }
        }
    }

    report
}

/// Collect every texture filename referenced by a [`MaterialIr`].
fn collect_material_textures(ir: &StagedLevelIr) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    for m in ir.materials.values() {
        let c = &m.classic;
        if let Some(ref f) = c.base_map {
            files.insert(f.clone());
        }
        if let Some(ref b) = c.bump {
            files.insert(b.file.clone());
        }
        if let Some(ref d) = c.detail {
            for t in [&d.primary, &d.secondary, &d.micro].into_iter().flatten() {
                files.insert(t.file.clone());
            }
        }
        if let Some(ref t) = c.terrain {
            if let Some(ref bm) = t.blend_map {
                files.insert(bm.clone());
            }
            for l in &t.layers {
                for tr in [&l.base, &l.detail, &l.bump, &l.detail_bump].into_iter().flatten() {
                    files.insert(tr.file.clone());
                }
            }
        }
        if let Some(ref si) = c.self_illum {
            if let Some(ref f) = si.map {
                files.insert(f.clone());
            }
            if let Some(ref f) = si.moving_detail {
                files.insert(f.clone());
            }
        }
        if let Some(ref r) = c.reflection {
            for f in &r.cube_faces {
                files.insert(f.clone());
            }
        }
        if let Some(ref p) = c.parallax {
            files.insert(p.map.clone());
        }
        if let Some(ref w) = c.water {
            if let Some(ref r) = w.ripple_map {
                files.insert(r.clone());
            }
            for f in &w.reflection_faces {
                files.insert(f.clone());
            }
        }
        if let Some(ref rgh) = c.reach_glass_holo {
            for f in [&rgh.overlay_map, &rgh.mask_map].into_iter().flatten() {
                files.insert(f.clone());
            }
        }
    }
    files
}

/// Validate a complete staging directory on disk: required legacy JSON files,
/// `stage_ir.json` consistency, on-disk asset existence (glTFs, collision files,
/// textures), and every cross-game IR invariant.
pub fn validate_staging_dir(dir: &Path) -> ValidationReport {
    let mut report = ValidationReport::default();

    if !dir.is_dir() {
        report.push(
            Severity::Error,
            "STAGING_NOT_DIR",
            dir.display().to_string(),
            "staging path does not exist or is not a directory",
        );
        return report;
    }

    for req in ["manifest.json", "materials.json", "placement.json"] {
        if !dir.join(req).exists() {
            report.push(
                Severity::Error,
                "LEGACY_FILE_MISSING",
                req,
                format!("required legacy staging file {req} is missing"),
            );
        }
    }

    let ir_from_legacy = match from_legacy_staging(dir) {
        Ok(ir) => ir,
        Err(e) => {
            report.push(
                Severity::Error,
                "LEGACY_PARSE_FAILED",
                "manifest.json",
                format!("failed to parse staging directory: {e}"),
            );
            return report;
        }
    };

    let ir_path = dir.join(IR_FILENAME);
    let active_ir = if ir_path.exists() {
        match std::fs::read(&ir_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<StagedLevelIr>(&b).ok())
        {
            Some(disk_ir) => {
                if disk_ir.profile != ir_from_legacy.profile {
                    report.push(
                        Severity::Error,
                        "IR_PROFILE_MISMATCH",
                        IR_FILENAME,
                        format!(
                            "stage_ir.json profile {:?} disagrees with manifest.json profile {:?}",
                            disk_ir.profile, ir_from_legacy.profile
                        ),
                    );
                }
                if disk_ir.map_name != ir_from_legacy.map_name {
                    report.push(
                        Severity::Error,
                        "IR_MAP_NAME_MISMATCH",
                        IR_FILENAME,
                        format!(
                            "stage_ir.json map_name {:?} disagrees with manifest.json {:?}",
                            disk_ir.map_name, ir_from_legacy.map_name
                        ),
                    );
                }
                disk_ir
            }
            None => {
                report.push(
                    Severity::Error,
                    "IR_PARSE_FAILED",
                    IR_FILENAME,
                    "stage_ir.json exists but could not be deserialized as StagedLevelIr",
                );
                ir_from_legacy
            }
        }
    } else {
        report.push(
            Severity::Warning,
            "IR_MISSING_SIDECAR",
            IR_FILENAME,
            "stage_ir.json not found (legacy staging); validated from manifest/materials/placement",
        );
        ir_from_legacy
    };

    let ir_report = validate_ir(&active_ir);
    report.profile = ir_report.profile;
    report.map_name = ir_report.map_name;
    for d in ir_report.diagnostics {
        report.push(d.severity, d.code, d.path, d.message);
    }

    // Verify referenced files exist on disk.
    for bsp in &active_ir.bsps {
        if !bsp.gltf.is_empty() && !dir.join(&bsp.gltf).is_file() {
            report.push(
                Severity::Error,
                "ASSET_MISSING",
                &bsp.gltf,
                format!("referenced BSP glTF {} does not exist", bsp.gltf),
            );
        }
        if let Some(ref bin) = bsp.collision_bin {
            if !dir.join(bin).is_file() {
                report.push(
                    Severity::Error,
                    "ASSET_MISSING",
                    bin,
                    format!("referenced collision binary {bin} does not exist"),
                );
            }
        }
        if let Some(ref cj) = bsp.collision_json {
            if !dir.join(cj).is_file() {
                report.push(
                    Severity::Error,
                    "ASSET_MISSING",
                    cj,
                    format!("referenced collision JSON {cj} does not exist"),
                );
            }
        }
    }

    for model in &active_ir.models {
        if !model.gltf.is_empty() && !dir.join(&model.gltf).is_file() {
            report.push(
                Severity::Error,
                "ASSET_MISSING",
                &model.gltf,
                format!("referenced model glTF {} does not exist", model.gltf),
            );
        }
    }

    let tex_dir = dir.join("textures");
    for tex in collect_material_textures(&active_ir) {
        if tex.is_empty() || !tex_dir.join(&tex).is_file() {
            report.push(
                Severity::Error,
                "TEXTURE_MISSING",
                format!("textures/{tex}"),
                format!("referenced texture {tex:?} is missing from textures/"),
            );
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use crate::ir::games::EngineProfile;

    #[test]
    fn wave0_optional_ir_fields_preserve_v1_roundtrip_and_validate_finiteness() {
        let profile = EngineProfile::HaloReachMcc;
        let ir = StagedLevelIr {
            schema_version: IR_SCHEMA_VERSION,
            generator: "test".to_string(),
            profile,
            capabilities: profile.capabilities(),
            render_target: crate::ir::RenderTargetMode::ClassicFaithful,
            map_name: "sword_base".to_string(),
            scenario: Some("levels\\solo\\m20\\20_sword_slayer".to_string()),
            map_type: "Multiplayer".to_string(),
            coordinate_contract: CoordinateContract::canonical(),
            world_bounds: None,
            bsps: vec![crate::ir::BspIr {
                index: 0,
                tag_path: "levels\\solo\\m20\\20_sword_slayer".to_string(),
                gltf: "scene.gltf".to_string(),
                collision_bin: None,
                collision_json: None,
                collision_layout: None,
                collision_materials: Vec::new(),
                bsp_surfaces: 10,
                instance_surfaces: 0,
                world_bounds: None,
                lightmap_pages: Vec::new(),
                split_required_16bit: false,
                clusters: Vec::new(),
                breakable_surface_count: 0,
                has_pathfinding_data: false,
            }],
            models: Vec::new(),
            materials: BTreeMap::new(),
            lighting: crate::ir::LightingIr {
                encoding: crate::ir::LightmapEncoding::None,
                sky: None,
                fog: None,
                lumen: crate::ir::LumenBridgeHints {
                    recommended_skylight_cubemap: None,
                    sun_direction_available: false,
                    supports_lumen_cells: true,
                    supports_shadow_shell: true,
                    exposure_ev_offset: None,
                },
                atmosphere_ext: None,
            },
            pcg_decorators: Vec::new(),
            decals: crate::ir::DecalSummaryIr::default(),
            animations: crate::ir::AnimationAndDeviceIr::default(),
            placements: crate::ir::PlacementSummaryIr::default(),
            audio: crate::ir::AudioSummaryIr::default(),
            physics: crate::ir::PhysicsHintIr::default(),
            lumen_lights: Vec::new(),
            animation_clips: Vec::new(),
            trigger_volumes: Vec::new(),
            named_locations: None,
            surface_materials: Vec::new(),
            soft_ceilings: Vec::new(),
            mp_object_filters: Vec::new(),
            animation_node_maps: Vec::new(),
            ai_squads: Vec::new(),
            vfx_emitters: Vec::new(),
            zone_sets: Vec::new(),
            scripts: None,
            cinematics: None,
            notes: Vec::new(),
        };
        let v1_json = serde_json::to_string(&ir).expect("serialize");
        assert!(!v1_json.contains("surface_materials"));
        assert!(!v1_json.contains("ai_squads"));
        assert!(!v1_json.contains("zone_sets"));
        assert!(!v1_json.contains("\"scripts\""));
        assert!(!v1_json.contains("\"cinematics\""));
        let decoded: StagedLevelIr = serde_json::from_str(&v1_json).expect("deserialize v1");
        assert_eq!(decoded, ir);
        assert!(validate_ir(&decoded).is_ok(true));
    }
}
