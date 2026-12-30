//! Lossless projection of Halo 1 (`halo2ue`), Halo 2 (`h2::stage`), and Halo 3
//! (`h3::stage`) staging directories into typed [`StagedLevelIr`] (`stage_ir.json`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::ir::games::EngineProfile;
use crate::ir::materials::{
    derive_pbr_hints, AlphaMode, ClassicShaderProjection, DetailStackIr, Gen4MaterialIr,
    H3TwoLobePhongIr, MaterialClass, MaterialIr, ParallaxIr, ReachGlassHoloIr, ReflectionIr,
    SelfIllumIr, TerrainBlendIr, TerrainLayerIr, TextureRef, WaterClassicIr,
};
use crate::ir::scene::{
    AiSquadSummaryIr, AnimationAndDeviceIr, AnimationClipHintIr, AnimationNodeMapIr,
    AtmosphereExtIr, AudioSummaryIr, BspClusterIr, BspIr, CinematicSummaryIr, CoordinateContract,
    DecalSummaryIr, FogIr, FogKind, LightingIr, LightmapEncoding, LumenBridgeHints,
    LumenLightHintIr, ModelIr, MpObjectFilterIr, PcgScatterHint, PhysicsHintIr,
    PlacementSummaryIr, ScriptSummaryIr, SkyIr, SoftCeilingIr, SunIr, SurfaceMaterialHintIr,
    TriggerVolumeIr, VfxEmitterHintIr, WorldBounds, ZoneSetIr,
};
use crate::ir::{RenderTargetMode, StagedLevelIr, IR_FILENAME, IR_SCHEMA_VERSION};
use crate::Error;

fn read_json_file(path: &Path) -> Result<Value, Error> {
    let bytes = std::fs::read(path).map_err(|e| Error::Io(path.to_path_buf(), e))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| Error::Format(format!("{}: invalid JSON: {e}", path.display())))
}

fn read_optional_json(path: &Path) -> Result<Option<Value>, Error> {
    if !path.exists() {
        return Ok(None);
    }
    read_json_file(path).map(Some)
}

fn f32_at(v: &Value, default: f32) -> f32 {
    v.as_f64().map(|n| n as f32).unwrap_or(default)
}

fn f64_arr3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

fn f32_arr3(v: &Value, default: [f32; 3]) -> [f32; 3] {
    v.as_array()
        .filter(|a| a.len() >= 3)
        .and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32]))
        .unwrap_or(default)
}

fn clean_rgb(c: [f32; 3]) -> [f32; 3] {
    [
        if c[0].is_finite() { c[0].max(0.0) } else { 0.0 },
        if c[1].is_finite() { c[1].max(0.0) } else { 0.0 },
        if c[2].is_finite() { c[2].max(0.0) } else { 0.0 },
    ]
}

/// CE/H2/H3 object rotation (yaw about Z, then pitch about Y, roll about X),
/// matching `tools/level/gen_ce_level.py::ce_rotation`.
fn ce_rotate(rot: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    let (cy, sy) = (rot[0].cos(), rot[0].sin());
    let (cp, sp) = (rot[1].cos(), rot[1].sin());
    let (cr, sr) = (rot[2].cos(), rot[2].sin());
    // Rz * v
    let x1 = cy * v[0] - sy * v[1];
    let y1 = sy * v[0] + cy * v[1];
    let z1 = v[2];
    // Ry * (Rz * v)
    let x2 = cp * x1 - sp * z1;
    let y2 = y1;
    let z2 = sp * x1 + cp * z1;
    // Rx * (Ry * Rz * v)
    [x2, cr * y2 - sr * z2, sr * y2 + cr * z2]
}

fn f32_arr4(v: &Value, default: [f32; 4]) -> [f32; 4] {
    v.as_array()
        .filter(|a| a.len() >= 4)
        .and_then(|a| {
            Some([
                a[0].as_f64()? as f32,
                a[1].as_f64()? as f32,
                a[2].as_f64()? as f32,
                a[3].as_f64()? as f32,
            ])
        })
        .unwrap_or(default)
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

fn parse_bounds(v: &Value) -> Option<WorldBounds> {
    Some(WorldBounds {
        min: f64_arr3(&v["min"])?,
        max: f64_arr3(&v["max"])?,
    })
}

fn parse_coordinate_contract(manifest: &Value) -> CoordinateContract {
    let cc = &manifest["coordinate_contract"];
    let canon = CoordinateContract::canonical();
    CoordinateContract {
        units: manifest["units"].as_str().unwrap_or(&canon.units).to_string(),
        world_unit_meters: manifest["world_unit_meters"].as_f64().unwrap_or(canon.world_unit_meters),
        gltf_up_axis: manifest["gltf_up_axis"].as_str().unwrap_or(&canon.gltf_up_axis).to_string(),
        halo_wu_to_gltf_m: cc["halo_wu_to_gltf_m"].as_str().unwrap_or(&canon.halo_wu_to_gltf_m).to_string(),
        halo_wu_to_ue_cm: cc["halo_wu_to_ue_cm"].as_str().unwrap_or(&canon.halo_wu_to_ue_cm).to_string(),
        yaw_ue_deg: cc["yaw_ue_deg"].as_str().unwrap_or(&canon.yaw_ue_deg).to_string(),
        halo_wu_to_blam_wu: cc["halo_wu_to_blam_wu"].as_str().unwrap_or(&canon.halo_wu_to_blam_wu).to_string(),
    }
}

fn texture_has_dds(dir: &Path, filename: &str) -> bool {
    if let Some(stem) = filename.strip_suffix(".png") {
        dir.join("textures").join(format!("{stem}.dds")).exists()
    } else {
        false
    }
}

fn make_tex_ref(dir: &Path, file: &str, scale: f32, aspect: f32, is_srgb: bool) -> TextureRef {
    let s = if scale.is_finite() && scale != 0.0 { scale } else { 1.0 };
    let a = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
    TextureRef {
        file: file.to_string(),
        scale: [s, s * a],
        offset: [0.0, 0.0],
        aspect: a,
        is_srgb,
        has_faded_mips: texture_has_dds(dir, file),
    }
}

fn parse_material(dir: &Path, key: &str, entry: &Value) -> MaterialIr {
    let shader = &entry["shader"];
    let tag_path = entry["tag_path"]
        .as_str()
        .or_else(|| shader["tag_path"].as_str())
        .unwrap_or("")
        .to_string();
    let legacy_class = entry["shader_class"]
        .as_str()
        .or_else(|| shader["shader_class"].as_str())
        .unwrap_or("shad")
        .to_string();
    let alpha_mode = AlphaMode::from_str_lossy(entry["alpha_mode"].as_str().unwrap_or("OPAQUE"));
    let double_sided = entry["double_sided"].as_bool().unwrap_or(false);
    let base_map = entry["base_map"]
        .as_str()
        .or_else(|| shader["base_map"].as_str())
        .map(str::to_string);
    let shader_flags = shader["shader_flags"]
        .as_u64()
        .or_else(|| shader["tag"]["flags"].as_u64())
        .unwrap_or(0) as u32;
    let framebuffer_blend = shader["framebuffer_blend_function"]
        .as_u64()
        .or_else(|| shader["tag"]["framebuffer_blend_function"].as_u64())
        .map(|v| v as u8);
    let base_map_has_alpha = shader["base_map_has_alpha"].as_bool().unwrap_or(false);
    let fogged = shader["fogged"].as_bool().unwrap_or(true);

    // Bump map (environment/model `bump` or glass `tag.bump_map`).
    let bump = shader["bump"]["map"]
        .as_str()
        .map(|f| {
            let scale = f32_at(&shader["bump"]["scale"], 1.0);
            make_tex_ref(dir, f, scale, 1.0, false)
        })
        .or_else(|| {
            shader["tag"]["bump_map"]["file"].as_str().map(|f| {
                let scale = f32_at(&shader["tag"]["bump_map_scale"], 1.0);
                make_tex_ref(dir, f, scale, 1.0, false)
            })
        });

    // Classic detail stack.
    let detail_v = &shader["detail"];
    let detail = if detail_v.is_object() {
        let primary = detail_v["primary"].as_str().map(|f| {
            make_tex_ref(
                dir,
                f,
                f32_at(&detail_v["primary_scale"], 1.0),
                f32_at(&detail_v["primary_aspect"], 1.0),
                true,
            )
        });
        let secondary = detail_v["secondary"].as_str().map(|f| {
            make_tex_ref(
                dir,
                f,
                f32_at(&detail_v["secondary_scale"], 1.0),
                f32_at(&detail_v["secondary_aspect"], 1.0),
                true,
            )
        });
        let micro = detail_v["micro"].as_str().map(|f| {
            make_tex_ref(dir, f, f32_at(&detail_v["micro_scale"], 1.0), 1.0, true)
        });
        if primary.is_some() || secondary.is_some() || micro.is_some() {
            Some(DetailStackIr {
                function: detail_v["function"].as_u64().unwrap_or(0) as u8,
                primary,
                secondary,
                micro,
                micro_function: detail_v["micro_function"].as_u64().unwrap_or(0) as u8,
            })
        } else {
            None
        }
    } else {
        None
    };

    // Multi-layer terrain (`h3_terrain`).
    let terrain = shader["h3_terrain"].as_object().map(|t| {
        let weightiest = t.get("weightiest").and_then(Value::as_u64).map(|w| w as u8);
        let mut layers = Vec::new();
        if let Some(raw_layers) = t.get("layers").and_then(Value::as_array) {
            for (idx, layer) in raw_layers.iter().enumerate() {
                let active = layer["on"].as_bool().unwrap_or(false);
                let base = layer["base"].as_str().map(|f| {
                    make_tex_ref(
                        dir,
                        f,
                        f32_at(&layer["base_scale"], 1.0),
                        f32_at(&layer["base_aspect"], 1.0),
                        true,
                    )
                });
                let l_detail = layer["detail"].as_str().map(|f| {
                    make_tex_ref(
                        dir,
                        f,
                        f32_at(&layer["detail_scale"], 1.0),
                        f32_at(&layer["detail_aspect"], 1.0),
                        true,
                    )
                });
                // Distinguish explicit `"bump": null` (layer genuinely has no bump in
                // the per-layer schema) from an absent `"bump"` key (pre-Batch-2 legacy
                // staging that only recorded a single top-level `bump`).
                let has_explicit_bump_key = layer.as_object().is_some_and(|o| o.contains_key("bump"));
                let mut l_bump = layer["bump"].as_str().map(|f| {
                    make_tex_ref(
                        dir,
                        f,
                        f32_at(&layer["bump_scale"], 1.0),
                        f32_at(&layer["bump_aspect"], 1.0),
                        false,
                    )
                });
                if !has_explicit_bump_key && l_bump.is_none() && weightiest == Some(idx as u8) {
                    l_bump = bump.clone();
                }
                let detail_bump = layer["detail_bump"].as_str().map(|f| {
                    make_tex_ref(dir, f, f32_at(&layer["detail_bump_scale"], 1.0), 1.0, false)
                });
                layers.push(TerrainLayerIr {
                    index: idx as u8,
                    active,
                    base,
                    detail: l_detail,
                    bump: l_bump,
                    detail_bump,
                    specular: layer["specular"].as_bool().unwrap_or(false),
                    mean_weight: layer["mean_weight"].as_f64().map(|w| w as f32),
                });
            }
        }
        TerrainBlendIr {
            blend_map: base_map.clone(),
            global_tint: t.get("tint").map(|v| f32_arr3(v, [1.0; 3])).unwrap_or([1.0; 3]),
            weightiest_layer: weightiest,
            mean_colour: t.get("mean_colour").and_then(|v| {
                let a = f64_arr3(v)?;
                Some([a[0] as f32, a[1] as f32, a[2] as f32])
            }),
            layers,
        }
    });

    // Self-illumination.
    let self_illum = shader["self_illum"].as_object().and_then(|si| {
        let map = si.get("map").and_then(Value::as_str).map(str::to_string);
        map.as_ref()?;
        let channels = si.get("channels").and_then(Value::as_array);
        let three_channel = channels.is_some_and(|c| c.len() >= 3);
        let hdr_color = channels
            .and_then(|c| c.first())
            .and_then(|ch| ch.get("on"))
            .map(|v| f32_arr3(v, [1.0; 3]))
            .unwrap_or_else(|| si.get("on_color").map(|v| f32_arr3(v, [1.0; 3])).unwrap_or([1.0; 3]));
        let moving_detail = si
            .get("detail")
            .and_then(|d| d.get("map"))
            .and_then(Value::as_str)
            .map(str::to_string);
        Some(SelfIllumIr {
            map,
            map_scale: si.get("map_scale").map(|v| f32_at(v, 1.0)).unwrap_or(1.0),
            additive: si.get("additive").and_then(Value::as_bool).unwrap_or(false),
            hdr_color,
            three_channel,
            moving_detail,
        })
    });

    // Reflections (environment `reflection` or glass `tag.reflection_map`).
    let reflection = shader["reflection"]
        .as_object()
        .and_then(|r| {
            let faces = r.get("cube_map").map(str_list).unwrap_or_default();
            if faces.is_empty() {
                return None;
            }
            Some(ReflectionIr {
                cube_faces: faces,
                reflection_type: r.get("type").and_then(Value::as_u64).unwrap_or(0) as u8,
                perp_brightness: r.get("perp_brightness").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
                para_brightness: r.get("para_brightness").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
                lit_by_lightmap: r.get("lit").and_then(Value::as_bool).unwrap_or(false),
                h3_cube_scale: r.get("h3_cube_scale").and_then(Value::as_f64).map(|v| v as f32),
            })
        })
        .or_else(|| {
            if legacy_class == "sgla" {
                let faces = str_list(&shader["tag"]["reflection_map"]["faces"]);
                if !faces.is_empty() {
                    return Some(ReflectionIr {
                        cube_faces: faces,
                        reflection_type: shader["tag"]["reflection_type"].as_u64().unwrap_or(0) as u8,
                        perp_brightness: f32_at(&shader["tag"]["perpendicular_brightness"], 0.0),
                        para_brightness: f32_at(&shader["tag"]["parallel_brightness"], 0.0),
                        lit_by_lightmap: shader["tag"]["reflection_lit"].as_bool().unwrap_or(false),
                        h3_cube_scale: None,
                    });
                }
            }
            None
        });

    // Halo 3 specular block (`two_lobe_phong`, `cook_torrance*`, `single_lobe_phong`).
    let h3_lighting = shader["h3_lighting"].as_object().map(|l| H3TwoLobePhongIr {
        roughness: l.get("roughness").and_then(Value::as_f64).map(|v| v as f32),
        normal_power: l.get("normal_power").map(|v| f32_at(v, 10.0)).unwrap_or(10.0),
        glancing_power: l.get("glancing_power").map(|v| f32_at(v, 10.0)).unwrap_or(10.0),
        normal_tint: l.get("normal_tint").map(|v| f32_arr3(v, [1.0; 3])).unwrap_or([1.0; 3]),
        glancing_tint: l.get("glancing_tint").map(|v| f32_arr3(v, [1.0; 3])).unwrap_or([1.0; 3]),
        fresnel_steepness: l.get("fresnel_steepness").map(|v| f32_at(v, 5.0)).unwrap_or(5.0),
        tint_blend: l.get("tint_blend").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
        anti_shadow: l.get("anti_shadow").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
        analytical: l.get("analytical").map(|v| f32_at(v, 0.5)).unwrap_or(0.5),
        area: l.get("area").map(|v| f32_at(v, 0.05)).unwrap_or(0.05),
        coefficient: l.get("coefficient").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
        no_mask: l.get("no_mask").and_then(Value::as_bool).unwrap_or(false),
    });

    // Parallax.
    let parallax = shader["h3_parallax"].as_object().and_then(|p| {
        let map = p.get("map").and_then(Value::as_str)?.to_string();
        Some(ParallaxIr {
            map,
            scale: p.get("scale").map(|v| f32_at(v, 0.1)).unwrap_or(0.1),
            xform: p.get("xform").map(|v| f32_arr4(v, [1.0, 1.0, 0.0, 0.0])).unwrap_or([1.0, 1.0, 0.0, 0.0]),
        })
    });

    // Classic water (`swat`).
    let water = if legacy_class == "swat" {
        let faces = str_list(&shader["tag"]["reflection_map"]["faces"]);
        let ripple_map = shader["tag"]["ripple_map_files"]["0"]["file"]
            .as_str()
            .or_else(|| shader["tag"]["ripple_maps"]["file"].as_str())
            .map(str::to_string);
        Some(WaterClassicIr {
            reflection_faces: faces,
            ripple_map,
            wave_height_wu: f32_at(&shader["h3_wave_height"], 0.0),
            perp_brightness: f32_at(&shader["tag"]["view_perpendicular_brightness"], 0.0),
            para_brightness: f32_at(&shader["tag"]["view_parallel_brightness"], 0.72),
        })
    } else {
        None
    };

    let specular_brightness = f32_at(&shader["specular"]["brightness"], 0.0);
    let extra_shiny = (shader["specular"]["flags"].as_u64().unwrap_or(0) & 2 != 0)
        || shader["specular"]["extra_shiny"].as_bool().unwrap_or(false);
    let is_h3_glow = shader["h3_glow"].as_bool().unwrap_or(false);
    let rgh_kind = shader["reach_glass_holo"]["kind"].as_str();
    let reach_group = shader["reach_group"].as_str();
    let has_plasma = shader.get("h3_plasma").is_some_and(|v| !v.is_null())
        || shader.get("h2_plasma").is_some_and(|v| !v.is_null());
    let has_holo = shader.get("h3_holo").is_some_and(|v| !v.is_null())
        || rgh_kind == Some("hologram")
        || reach_group == Some("rmhg");
    let has_glass = rgh_kind == Some("glass") || reach_group == Some("rmgl");
    let has_scroll_animation = shader.get("base_scroll").is_some_and(|v| !v.is_null())
        || shader.get("h3_scrolls").is_some_and(|v| v.as_object().is_some_and(|m| !m.is_empty()))
        || shader["tag"]["maps"].as_array().is_some_and(|maps| {
            maps.iter().any(|m| {
                m["u_animation_function"].as_u64().unwrap_or(0) != 0
                    || m["v_animation_function"].as_u64().unwrap_or(0) != 0
                    || m.get("u_animation").is_some_and(|v| !v.is_null())
                    || m.get("v_animation").is_some_and(|v| !v.is_null())
            })
        });
    let lower_path = tag_path.to_ascii_lowercase();
    let is_foliage_hint = alpha_mode == AlphaMode::Mask
        && double_sided
        && (shader["h3_group"].as_str() == Some("rmfl")
            || lower_path.contains("foliage")
            || lower_path.contains("tree")
            || lower_path.contains("leaf"));
    let is_waterfall_hint = shader["h3_group"].as_str() == Some("rmcs")
        || (legacy_class == "schi" && lower_path.contains("waterfall"));

    let class = MaterialClass::classify(
        &legacy_class,
        shader_flags,
        terrain.is_some(),
        has_plasma,
        has_holo,
        has_glass,
        is_foliage_hint,
        is_waterfall_hint,
    );

    let reach_glass_holo = shader["reach_glass_holo"].as_object().map(|gh| ReachGlassHoloIr {
        kind: gh.get("kind").and_then(Value::as_str).unwrap_or("glass").to_string(),
        tint: gh.get("tint").map(|v| f32_arr4(v, [1.0; 4])).unwrap_or([1.0; 4]),
        refraction_scale: gh.get("refraction_scale").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
        fresnel_power: gh.get("fresnel_power").map(|v| f32_at(v, 1.0)).unwrap_or(1.0),
        scanline_speed: gh.get("scanline_speed").map(|v| f32_at(v, 0.0)).unwrap_or(0.0),
        emissive_intensity: gh.get("emissive_intensity").map(|v| f32_at(v, 1.0)).unwrap_or(1.0),
        overlay_map: gh.get("overlay_map").and_then(Value::as_str).map(str::to_string),
        mask_map: gh.get("mask_map").and_then(Value::as_str).map(str::to_string),
    });

    let gen4_material: Option<Gen4MaterialIr> = shader
        .get("gen4_material")
        .filter(|v| v.is_object())
        .and_then(|v| serde_json::from_value::<Gen4MaterialIr>(v.clone()).ok());
    let dual_vmf = shader["dual_vmf"].as_bool().unwrap_or(false)
        || (gen4_material.is_some() && shader.get("dual_vmf").is_none());

    let classic = ClassicShaderProjection {
        legacy_class,
        shader_flags,
        framebuffer_blend,
        base_map,
        base_map_has_alpha,
        fogged,
        bump,
        detail,
        terrain,
        self_illum,
        reflection,
        h3_lighting,
        parallax,
        water,
        reach_glass_holo,
        gen4_material: gen4_material.clone(),
        dual_vmf,
        specular_brightness,
        extra_shiny,
        is_h3_glow,
        has_plasma,
        has_holo,
        has_scroll_animation,
    };

    let pbr = derive_pbr_hints(&class, alpha_mode, double_sided, &classic);
    let lightmap_uv_xform = shader
        .get("lightmap_uv_xform")
        .or_else(|| shader.get("lightmap_uv_scale_offset"))
        .and_then(|v| {
            let a = v.as_array()?;
            if a.len() >= 4 {
                Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32])
            } else {
                None
            }
        })
        .or_else(|| {
            gen4_material
                .as_ref()
                .map(|g| g.lightmap_uv_scale_offset)
                .filter(|x| (x[0] - 1.0).abs() > 1e-6 || (x[1] - 1.0).abs() > 1e-6 || x[2].abs() > 1e-6 || x[3].abs() > 1e-6)
        });

    MaterialIr {
        key: key.to_string(),
        tag_path,
        class,
        alpha_mode,
        double_sided,
        classic,
        pbr,
        lightmap_uv_xform,
    }
}

fn classify_reverb_preset_tag(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let has = |words: &[&str]| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| !t.is_empty() && words.contains(&t))
    };
    if has(&["cave", "caves", "cavern", "caverns", "tunnel", "tunnels", "grotto", "underground", "mine", "mines"]) {
        "cave"
    } else if has(&["hallway", "hallways", "hall", "halls", "corridor", "corridors", "passage", "duct", "ducts", "shaft", "stair", "stairs", "stairwell"]) {
        "hallway"
    } else if has(&["metal", "metallic", "steel", "hull", "hangar", "ship", "reactor", "engine", "forerunner", "covenant", "cov", "unsc"]) {
        "metal"
    } else if has(&["interior", "interiors", "indoor", "indoors", "room", "rooms", "bunker", "base", "chamber", "lobby", "office", "building"]) {
        "interior"
    } else if has(&["exterior", "exteriors", "outdoor", "outdoors", "outside", "canyon", "valley", "field", "cliff", "courtyard", "snow", "beach", "island", "forest", "desert"]) {
        "exterior"
    } else {
        "open"
    }
}

fn parse_bsp_clusters(
    dir: &Path,
    bsp_idx: usize,
    fog_json: Option<&Value>,
    sounds_json: Option<&Value>,
) -> Result<Vec<BspClusterIr>, Error> {
    let mut by_idx: BTreeMap<usize, BspClusterIr> = BTreeMap::new();
    fn ensure_cluster(map: &mut BTreeMap<usize, BspClusterIr>, index: usize) -> &mut BspClusterIr {
        map.entry(index).or_insert_with(|| BspClusterIr {
            index,
            sound_environment: None,
            weather: None,
            portal_count: 0,
            portals: Vec::new(),
            reverb_preset: None,
            bounds_min: None,
            bounds_max: None,
        })
    }

    if let Some(cj) = read_optional_json(&dir.join("bsp").join(format!("clusters_{bsp_idx}.json")))? {
        for (i, c) in cj["clusters"].as_array().into_iter().flatten().enumerate() {
            let idx = c["index"].as_u64().map(|v| v as usize).unwrap_or(i);
            let node = ensure_cluster(&mut by_idx, idx);
            let portals: Vec<usize> = c["portals"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_u64().map(|v| v as usize))
                .collect();
            node.portal_count = portals.len();
            node.portals = portals;
            if let Some(senv) = c["sound_environment"].as_str().filter(|s| !s.is_empty()) {
                node.sound_environment = Some(senv.to_string());
                if node.reverb_preset.is_none() {
                    node.reverb_preset = Some(classify_reverb_preset_tag(senv).to_string());
                }
            }
            if let Some(wx) = c["weather"].as_str().filter(|s| !s.is_empty()) {
                node.weather = Some(wx.to_string());
            }
            if let (Some(mn), Some(mx)) = (f64_arr3(&c["bounds_min"]), f64_arr3(&c["bounds_max"])) {
                node.bounds_min = Some([mn[0] as f32, mn[1] as f32, mn[2] as f32]);
                node.bounds_max = Some([mx[0] as f32, mx[1] as f32, mx[2] as f32]);
            }
        }
    }

    if let Some(fj) = fog_json {
        let mut apply_bounds_arr = |arr: Option<&Vec<Value>>| {
            for cb in arr.into_iter().flatten() {
                let Some(idx) = cb["cluster"].as_u64().map(|v| v as usize) else {
                    continue;
                };
                if let (Some(mn), Some(mx)) = (f64_arr3(&cb["min"]), f64_arr3(&cb["max"])) {
                    let node = ensure_cluster(&mut by_idx, idx);
                    node.bounds_min = Some([mn[0] as f32, mn[1] as f32, mn[2] as f32]);
                    node.bounds_max = Some([mx[0] as f32, mx[1] as f32, mx[2] as f32]);
                }
            }
        };
        if bsp_idx == 0 {
            apply_bounds_arr(fj["cluster_bounds"].as_array());
        }
        for p in fj["planes"].as_array().into_iter().flatten() {
            if p["bsp_index"].as_u64().map(|v| v as usize).unwrap_or(0) == bsp_idx {
                apply_bounds_arr(p["cluster_bounds"].as_array());
            }
        }
    }

    if let Some(sj) = sounds_json {
        for bz in sj["background_zones"].as_array().into_iter().flatten() {
            if bz["bsp_index"].as_u64().map(|v| v as usize).unwrap_or(0) != bsp_idx {
                continue;
            }
            let idx = bz["cluster"].as_u64().map(|v| v as usize).unwrap_or(0);
            let node = ensure_cluster(&mut by_idx, idx);
            if let Some(senv) = bz["sound_environment"].as_str().filter(|s| !s.is_empty()) {
                node.sound_environment = Some(senv.to_string());
                if node.reverb_preset.is_none() {
                    node.reverb_preset = Some(classify_reverb_preset_tag(senv).to_string());
                }
            }
            if node.bounds_min.is_none() {
                if let (Some(mn), Some(mx)) = (f64_arr3(&bz["min"]), f64_arr3(&bz["max"])) {
                    node.bounds_min = Some([mn[0] as f32, mn[1] as f32, mn[2] as f32]);
                    node.bounds_max = Some([mx[0] as f32, mx[1] as f32, mx[2] as f32]);
                }
            }
        }
    }

    Ok(by_idx.into_values().collect())
}

fn parse_bsps(
    dir: &Path,
    manifest: &Value,
    fog_json: Option<&Value>,
    sounds_json: Option<&Value>,
) -> Result<Vec<BspIr>, Error> {
    let mut out = Vec::new();
    for (idx, bsp) in manifest["bsps"].as_array().into_iter().flatten().enumerate() {
        let collision_json = bsp["collision"].as_str().map(str::to_string);
        let collision_bin = bsp["collision_bin"].as_str().map(str::to_string);
        let col_doc = match &collision_json {
            Some(rel) => read_optional_json(&dir.join(rel))?,
            None => None,
        };

        let collision_layout = col_doc
            .as_ref()
            .and_then(|c| c["layout"].as_str())
            .map(str::to_string);
        let mut collision_materials = Vec::new();
        if let Some(col) = &col_doc {
            for m in col["materials"].as_array().into_iter().flatten() {
                if let Some(gm) = m["game_material"].as_str() {
                    collision_materials.push(gm.to_string());
                }
            }
        }
        let instance_surfaces = col_doc
            .as_ref()
            .and_then(|c| c["scenery_surfaces"]["surfaces"].as_u64())
            .unwrap_or(0) as usize;
        let total_surfaces = col_doc
            .as_ref()
            .and_then(|c| c["counts"]["surfaces"].as_u64())
            .unwrap_or(0) as usize;
        let bsp_surfaces = total_surfaces.saturating_sub(instance_surfaces);
        let lightmap_pages = str_list(&bsp["lightmap_pages"]);

        out.push(BspIr {
            index: idx,
            tag_path: bsp["tag_path"].as_str().unwrap_or("").to_string(),
            gltf: bsp["gltf"].as_str().unwrap_or("").to_string(),
            collision_bin,
            collision_json,
            collision_layout,
            collision_materials,
            bsp_surfaces,
            instance_surfaces,
            world_bounds: parse_bounds(&bsp["world_bounds"]),
            lightmap_pages,
            split_required_16bit: bsp["split_required_16bit"].as_bool().unwrap_or(false),
            clusters: parse_bsp_clusters(dir, idx, fog_json, sounds_json)?,
            breakable_surface_count: col_doc
                .as_ref()
                .and_then(|c| c["breakable_surface_count"].as_u64())
                .unwrap_or(0) as usize,
            has_pathfinding_data: bsp["has_pathfinding_data"].as_bool().unwrap_or(false),
        });
    }
    Ok(out)
}

fn parse_lighting_and_fog(
    dir: &Path,
    profile: EngineProfile,
    manifest: &Value,
    placement: &Value,
    fog_json: Option<&Value>,
    materials: &BTreeMap<String, MaterialIr>,
) -> LightingIr {
    let textures_dir = dir.join("textures");
    let has_dual_vmf_mat = materials.values().any(|m| m.classic.dual_vmf);
    let encoding = match profile {
        EngineProfile::Halo1Classic | EngineProfile::Halo1Mcc => {
            LightmapEncoding::RawCe { light_scale: 256.0 }
        }
        EngineProfile::Halo2Classic | EngineProfile::Halo2Mcc => {
            LightmapEncoding::H2Doubled { gain: 2.0 }
        }
        EngineProfile::HaloReachMcc | EngineProfile::Halo4Mcc | EngineProfile::Halo2AnniversaryMcc
            if has_dual_vmf_mat =>
        {
            let dxt5_page = if profile == EngineProfile::HaloReachMcc {
                textures_dir
                    .join("reach_lightmap_0.png")
                    .is_file()
                    .then(|| "reach_lightmap_0.png".to_string())
            } else {
                textures_dir
                    .join("h4_lightmap_0.png")
                    .is_file()
                    .then(|| "h4_lightmap_0.png".to_string())
            };
            LightmapEncoding::DualVmf {
                dxt5_page,
                dominant_page: None,
            }
        }
        EngineProfile::Halo3Mcc
        | EngineProfile::Halo3OdstMcc
        | EngineProfile::HaloReachMcc
        | EngineProfile::Halo4Mcc
        | EngineProfile::Halo2AnniversaryMcc => {
            // Real `h3::stage` writes `h3_lightmap_0.probes` in the staging root
            // (`merge_ce_scene.py` reads it there); also check `textures/` as a fallback.
            let probes_file = if dir.join("h3_lightmap_0.probes").is_file() {
                Some("h3_lightmap_0.probes".to_string())
            } else if textures_dir.join("h3_lightmap_0.probes").is_file() {
                Some("textures/h3_lightmap_0.probes".to_string())
            } else {
                None
            };
            let dominant_page = textures_dir
                .join("h3_dominant_0.png")
                .is_file()
                .then(|| "h3_dominant_0.png".to_string());
            let intensity_page = textures_dir
                .join("h3_intensity_0.png")
                .is_file()
                .then(|| "h3_intensity_0.png".to_string());
            LightmapEncoding::H3SphericalHarmonic {
                exposure: 0.6,
                page_headroom: 0.866_025_4,
                intensity_headroom: 4.0,
                light_scale: 16.0,
                probes_file,
                dominant_page,
                intensity_page,
            }
        }
    };

    let sky_entry = placement["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|e| e["kind"].as_str() == Some("sky")));

    let sky = sky_entry.map(|se| {
        let mut suns = Vec::new();
        for light in se["lights"].as_array().into_iter().flatten() {
            let pitch = f32_at(&light["pitch"], 0.0);
            let yaw = f32_at(&light["yaw"], 0.0);
            let atmo_pitch = light["atmosphere_pitch"].as_f64().map(|v| v as f32);
            let color = f32_arr3(&light["color"], [1.0, 1.0, 1.0]);
            // H1 (`halo2ue`), H2 (`h2::stage`), and H3 (`h3::scenario`) all emit `"power"`;
            // accept `"intensity"` as an alias.
            let intensity = light["power"]
                .as_f64()
                .or_else(|| light["intensity"].as_f64())
                .map(|v| v as f32)
                .unwrap_or(1.0);
            suns.push(SunIr {
                pitch_rad: pitch,
                yaw_rad: yaw,
                atmosphere_pitch_rad: atmo_pitch,
                color,
                intensity,
            });
        }
        SkyIr {
            model: se["model"].as_str().map(str::to_string),
            world_scale: se["world_scale"].as_f64().map(|v| v as f32),
            suns,
            fogs_sky: se["outdoor_fog"]["fogs_sky"].as_bool().unwrap_or(false),
        }
    });

    let has_h3_atmo = sky_entry.is_some_and(|se| {
        se.get("h3_atmosphere").is_some_and(|v| !v.is_null())
            || se.get("h3_atmospheres").is_some_and(|v| !v.is_null())
    });

    let fog = if let Some(fj) = fog_json {
        let planes = fj["planes"].as_array();
        let plane_count = planes.map(Vec::len).unwrap_or(0);
        // Real H2 `fog.json` nests `cluster_bounds` inside `planes[*]`; also allow top-level.
        let has_cluster_bounds = fj.get("cluster_bounds").is_some_and(|v| !v.is_null())
            || planes.is_some_and(|ps| {
                ps.iter()
                    .any(|p| p.get("cluster_bounds").is_some_and(|v| !v.is_null()))
            });
        let indoor = &fj["indoor_fog"];
        let outdoor = sky_entry.map(|se| &se["outdoor_fog"]);
        let first_plane = planes.and_then(|ps| ps.first());
        let src = if fj["sky_clusters"].as_u64() == Some(0) && indoor.is_object() {
            indoor
        } else if let Some(o) = outdoor.filter(|v| v.is_object()) {
            o
        } else if indoor.is_object() {
            indoor
        } else if let Some(p0) = first_plane.filter(|v| v.is_object()) {
            p0
        } else {
            indoor
        };
        let kind = if has_cluster_bounds {
            FogKind::Halo2ClusteredPlanar
        } else {
            FogKind::Halo1PlanarAndSky
        };
        Some(FogIr {
            kind,
            max_density: f32_at(&src["max_density"], 0.0),
            start_distance_wu: f32_at(&src["start_distance"], 0.0),
            opaque_distance_wu: f32_at(&src["opaque_distance"], 0.0),
            color: f32_arr3(&src["color"], [0.0; 3]),
            plane_count,
            has_cluster_bounds,
            has_h3_atmosphere: has_h3_atmo,
        })
    } else if let Some(se) = sky_entry {
        let ofog = &se["outdoor_fog"];
        if ofog.is_object() || has_h3_atmo {
            Some(FogIr {
                kind: if has_h3_atmo {
                    FogKind::Halo3Atmosphere
                } else {
                    FogKind::Halo1PlanarAndSky
                },
                max_density: f32_at(&ofog["max_density"], 0.0),
                start_distance_wu: f32_at(&ofog["start_distance"], 0.0),
                opaque_distance_wu: f32_at(&ofog["opaque_distance"], 0.0),
                color: f32_arr3(&ofog["color"], [0.0; 3]),
                plane_count: 0,
                has_cluster_bounds: false,
                has_h3_atmosphere: has_h3_atmo,
            })
        } else {
            None
        }
    } else {
        None
    };

    let recommended_skylight_cubemap = materials
        .values()
        .find_map(|m| m.classic.reflection.as_ref().and_then(|r| r.cube_faces.first().cloned()));
    let sun_direction_available = sky.as_ref().is_some_and(|s| !s.suns.is_empty());
    // Real H3 `h3_camera` writes `target_log2`, `exposure_min`, `exposure_max`.
    let exposure_ev_offset = sky_entry.and_then(|se| {
        let cam = &se["h3_camera"];
        cam["target_log2"]
            .as_f64()
            .or_else(|| {
                let lo = cam["exposure_min"].as_f64()?;
                let hi = cam["exposure_max"].as_f64()?;
                Some((lo + hi) * 0.5)
            })
            .or_else(|| cam["exposure"].as_f64())
            .map(|v| v as f32)
    });

    let lumen = LumenBridgeHints {
        recommended_skylight_cubemap,
        sun_direction_available,
        supports_lumen_cells: fog.as_ref().is_some_and(|f| f.has_cluster_bounds)
            || matches!(profile, EngineProfile::Halo1Classic | EngineProfile::Halo1Mcc),
        supports_shadow_shell: true,
        exposure_ev_offset,
    };

    let atmosphere_ext: Option<AtmosphereExtIr> = manifest
        .get("atmosphere_ext")
        .or_else(|| placement.get("atmosphere_ext"))
        .filter(|v| v.is_object())
        .and_then(|v| serde_json::from_value::<AtmosphereExtIr>(v.clone()).ok());

    LightingIr { encoding, sky, fog, lumen, atmosphere_ext }
}

/// Build a typed [`StagedLevelIr`] losslessly from an existing Halo 1, Halo 2,
/// or Halo 3 staging directory.
pub fn from_legacy_staging(dir: &Path) -> Result<StagedLevelIr, Error> {
    let manifest = read_json_file(&dir.join("manifest.json"))?;
    let materials_raw = read_optional_json(&dir.join("materials.json"))?.unwrap_or(Value::Object(Default::default()));
    let placement = read_optional_json(&dir.join("placement.json"))?.unwrap_or(Value::Object(Default::default()));
    let fog_json = read_optional_json(&dir.join("fog.json"))?;
    let starting_eq_sidecar = read_optional_json(&dir.join("starting_equipment.json"))?;
    let sounds_json = read_optional_json(&dir.join("sounds_out").join("sounds.json"))?;

    let profile = EngineProfile::from_source_slug(
        manifest["source"].as_str(),
        manifest["game"].as_str(),
    );
    let capabilities = profile.capabilities();
    let bsps = parse_bsps(dir, &manifest, fog_json.as_ref(), sounds_json.as_ref())?;

    // Materials.
    let mut materials = BTreeMap::new();
    if let Some(obj) = materials_raw.as_object() {
        for (k, v) in obj {
            materials.insert(k.clone(), parse_material(dir, k, v));
        }
    }

    // Placements, models, decorators, animations/devices.
    let mut counts_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut model_map: BTreeMap<String, ModelIr> = BTreeMap::new();
    let mut decorator_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut animations = AnimationAndDeviceIr::default();
    let mut physics = PhysicsHintIr::default();
    let mut destructible_assets: BTreeSet<String> = BTreeSet::new();
    let mut lumen_lights: Vec<LumenLightHintIr> = Vec::new();
    let mut anim_clips: BTreeMap<(String, String, String, bool), usize> = BTreeMap::new();
    let mut lifts_count = 0usize;
    let mut device_group_names: BTreeSet<String> = BTreeSet::new();

    let entries = placement["entries"].as_array();
    for entry in entries.into_iter().flatten() {
        let kind = entry["kind"].as_str().unwrap_or("unknown").to_string();
        *counts_by_kind.entry(kind.clone()).or_insert(0) += 1;
        if kind == "lift" || entry.get("h2_lift").is_some_and(|v| !v.is_null()) {
            lifts_count += 1;
        }

        let has_motion = entry.get("h2_motion").is_some_and(|v| !v.is_null());
        let has_door = entry.get("h2_door").is_some_and(|v| !v.is_null());
        let has_physics = entry.get("h2_physics").is_some_and(|v| !v.is_null());
        let has_damage = entry.get("h2_damage").is_some_and(|v| !v.is_null());
        let entry_asset = entry["asset"].as_str().unwrap_or("").to_string();
        let entry_tc = entry["tag_class"].as_str().unwrap_or(&kind).to_string();
        let entry_skeletal = entry["skeletal"].as_bool().unwrap_or(false);

        if has_motion {
            animations.moving_device_count += 1;
            physics.moving_machine_count += 1;
            *anim_clips
                .entry((entry_asset.clone(), entry_tc.clone(), "device_motion".to_string(), entry_skeletal))
                .or_insert(0) += 1;
        }
        if has_door {
            animations.door_count += 1;
            physics.door_count += 1;
            *anim_clips
                .entry((entry_asset.clone(), entry_tc.clone(), "device_door".to_string(), entry_skeletal))
                .or_insert(0) += 1;
        } else if entry_skeletal && !has_motion && !entry_asset.is_empty() {
            *anim_clips
                .entry((entry_asset.clone(), entry_tc.clone(), "skeletal".to_string(), true))
                .or_insert(0) += 1;
        }
        if has_damage {
            physics.breakable_prop_count += 1;
            if !entry_asset.is_empty() {
                destructible_assets.insert(entry_asset.clone());
            }
        }
        if has_physics || entry_tc == "bloc" {
            physics.rigid_body_prop_count += 1;
        }

        // Collect placed lights & light volumes as opt-in Lumen point light hints,
        // honoring real `halo2ue` / `h3::dynamic_light` schemas (`offset` rotated
        // by `entry.rot`, `color_rgb` / `color_lower_argb[1..4]`, skipping zero-
        // intensity flare-only markers, and H3 `tag_class == "ltvl"` volumes).
        if let Some(base_pos) = f64_arr3(&entry["pos"]) {
            if let Some(lights_arr) = entry["lights"].as_array() {
                if kind != "sky" {
                    let rot = f64_arr3(&entry["rot"]).unwrap_or([0.0, 0.0, 0.0]);
                    for (li, l) in lights_arr.iter().enumerate() {
                        let explicit_intensity = l["intensity"].as_f64().or_else(|| l["power"].as_f64());
                        let intensity = match explicit_intensity {
                            Some(v) if v.is_finite() && v > 0.0 => v as f32,
                            Some(_) => continue, // flare-only or off light (intensity <= 0)
                            None => 1.0,
                        };
                        let raw_color = l
                            .get("color_rgb")
                            .and_then(|v| {
                                v.as_array()
                                    .filter(|a| a.len() >= 3)
                                    .and_then(|a| {
                                        Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32])
                                    })
                            })
                            .or_else(|| {
                                l.get("color_lower_argb").and_then(|v| {
                                    let a = v.as_array()?;
                                    if a.len() >= 4 {
                                        Some([a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32])
                                    } else {
                                        None
                                    }
                                })
                            })
                            .unwrap_or_else(|| f32_arr3(&l["color"], [1.0, 1.0, 1.0]));
                        let color = clean_rgb(raw_color);
                        if color[0] <= 0.0 && color[1] <= 0.0 && color[2] <= 0.0 {
                            continue;
                        }
                        let local_off = f64_arr3(&l["offset"])
                            .or_else(|| f64_arr3(&l["pos"]))
                            .unwrap_or([0.0, 0.0, 0.0]);
                        let world_off = ce_rotate(rot, local_off);
                        let pos_wu = [
                            base_pos[0] + world_off[0],
                            base_pos[1] + world_off[1],
                            base_pos[2] + world_off[2],
                        ];
                        let radius_wu = l["radius"]
                            .as_f64()
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .or_else(|| l["cutoff_distance"].as_f64().filter(|v| v.is_finite() && *v > 0.0))
                            .or_else(|| l["h3"]["far"].as_f64().filter(|v| v.is_finite() && *v > 0.0))
                            .map(|v| v as f32)
                            .unwrap_or(4.0);
                        let is_spot = l["h3"]["type"].as_i64() == Some(1)
                            || matches!(l["h2"]["type"].as_i64(), Some(2 | 3))
                            || l["light_type"].as_i64() == Some(1)
                            || l["type"].as_str() == Some("spot");
                        let light_kind = if is_spot {
                            "spot_light"
                        } else {
                            "placed_light"
                        };
                        let (direction_halo, outer_cone_deg, inner_cone_deg) = if is_spot {
                            let local_dir = f64_arr3(&l["direction"]).unwrap_or([1.0, 0.0, 0.0]);
                            let world_dir = ce_rotate(rot, local_dir);
                            let len = (world_dir[0] * world_dir[0]
                                + world_dir[1] * world_dir[1]
                                + world_dir[2] * world_dir[2])
                                .sqrt();
                            let dir = if len.is_finite() && len > 1e-6 {
                                [
                                    (world_dir[0] / len) as f32,
                                    (world_dir[1] / len) as f32,
                                    (world_dir[2] / len) as f32,
                                ]
                            } else {
                                [1.0, 0.0, 0.0]
                            };
                            let has_half_rad = l["light_type"].is_number();
                            let raw_outer = l["outer_cone_deg"]
                                .as_f64()
                                .filter(|v| v.is_finite() && *v > 0.0)
                                .or_else(|| {
                                    if has_half_rad {
                                        l["fov_rad"]
                                            .as_f64()
                                            .or_else(|| l["cutoff_angle"].as_f64())
                                            .filter(|v| v.is_finite() && *v > 0.0)
                                            .map(|r| r.to_degrees())
                                    } else {
                                        l["h2"]["fov_rad"]
                                            .as_f64()
                                            .or_else(|| l["cutoff_angle"].as_f64())
                                            .or_else(|| l["fov_rad"].as_f64())
                                            .filter(|v| v.is_finite() && *v > 0.0)
                                            .map(|r| 0.5 * r.to_degrees())
                                    }
                                })
                                .unwrap_or(44.0);
                            let outer = raw_outer.clamp(5.0, 80.0) as f32;
                            let raw_inner = l["inner_cone_deg"]
                                .as_f64()
                                .filter(|v| v.is_finite() && *v >= 0.0)
                                .or_else(|| {
                                    l["inner_cone_rad"]
                                        .as_f64()
                                        .filter(|v| v.is_finite() && *v > 0.0)
                                        .map(|r| r.to_degrees())
                                })
                                .unwrap_or((outer as f64) * 0.5);
                            let inner = (raw_inner as f32).clamp(0.0, (outer - 1.0).max(0.0));
                            (Some(dir), Some(outer), Some(inner))
                        } else {
                            (None, None, None)
                        };
                        lumen_lights.push(LumenLightHintIr {
                            source_name: format!(
                                "{}_light_{li}",
                                if entry_asset.is_empty() { &kind } else { &entry_asset }
                            ),
                            kind: light_kind.to_string(),
                            pos_wu,
                            color,
                            intensity,
                            radius_wu,
                            direction_halo,
                            outer_cone_deg,
                            inner_cone_deg,
                        });
                    }
                }
            } else if kind == "light_volume" || entry_tc == "ltvl" {
                let color = clean_rgb(f32_arr3(&entry["color"], [1.0, 0.95, 0.85]));
                let intensity = f32_at(&entry["intensity"], 1.5);
                let intensity = if intensity.is_finite() && intensity > 0.0 { intensity } else { 1.5 };
                let radius_wu = f32_at(&entry["radius"], 3.5);
                let radius_wu = if radius_wu.is_finite() && radius_wu > 0.0 { radius_wu } else { 3.5 };
                if color[0] > 0.0 || color[1] > 0.0 || color[2] > 0.0 {
                    lumen_lights.push(LumenLightHintIr {
                        source_name: if entry_asset.is_empty() {
                            format!("light_volume_{}", lumen_lights.len())
                        } else {
                            entry_asset.clone()
                        },
                        kind: "light_volume".to_string(),
                        pos_wu: base_pos,
                        color,
                        intensity,
                        radius_wu,
                        direction_halo: None,
                        outer_cone_deg: None,
                        inner_cone_deg: None,
                    });
                }
            }
        }
        // Real H3 `device::stage` attaches `h3_device_groups: {"power": ..., "position": ...}`
        // inside machine/control entries; H1/H2 attach `h1_device` / `h2_device`.
        if let Some(dg) = entry["h3_device_groups"].as_object() {
            for (slot, val) in dg {
                let gname = val["name"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{slot}:{val}"));
                device_group_names.insert(gname);
            }
        }
        for key in ["h1_device", "h2_device"] {
            if let Some(hd) = entry[key].as_object() {
                for field in ["power_group_name", "position_group_name"] {
                    if let Some(s) = hd.get(field).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                        device_group_names.insert(s.to_string());
                    }
                }
            }
        }

        if let Some(gltf) = entry["model"].as_str() {
            let asset = entry["asset"].as_str().unwrap_or(gltf).to_string();
            let skeletal = entry["skeletal"].as_bool().unwrap_or(false);
            let has_collision = entry["collision"].as_str().is_some();
            model_map
                .entry(gltf.to_string())
                .and_modify(|m| {
                    m.skeletal |= skeletal;
                    m.has_collision |= has_collision;
                })
                .or_insert(ModelIr { asset, gltf: gltf.to_string(), skeletal, has_collision });
        }

        let is_decorator = entry["decorator"].as_bool().unwrap_or(false)
            || matches!(entry["tag_class"].as_str(), Some("DECR" | "dctr"));
        if is_decorator {
            let asset = entry["asset"].as_str().unwrap_or("decorator").to_string();
            let tc = entry["tag_class"].as_str().unwrap_or("dctr").to_string();
            *decorator_counts.entry((asset, tc)).or_insert(0) += 1;
        }
    }

    // Merge manifest.models entries as well (Halo 1 / Halo 2 populate manifest.models).
    for m in manifest["models"].as_array().into_iter().flatten() {
        if let Some(gltf) = m["gltf"].as_str().or_else(|| m.as_str()) {
            let asset = m["tag_path"]
                .as_str()
                .or_else(|| m["asset"].as_str())
                .unwrap_or(gltf)
                .to_string();
            model_map.entry(gltf.to_string()).or_insert(ModelIr {
                asset,
                gltf: gltf.to_string(),
                skeletal: m["skeletal"].as_bool().unwrap_or(false),
                has_collision: false,
            });
        }
    }

    for g in placement["device_groups"].as_array().into_iter().flatten() {
        if let Some(s) = g["name"].as_str().filter(|s| !s.is_empty()) {
            device_group_names.insert(s.to_string());
        }
    }
    let models: Vec<ModelIr> = model_map.into_values().collect();
    animations.skeletal_model_count = models.iter().filter(|m| m.skeletal).count();
    animations.device_group_count = device_group_names.len().max(
        placement["h3_device_groups"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
    );

    for dec in placement["decorators"].as_array().into_iter().flatten() {
        let asset = dec["asset"].as_str().unwrap_or("decorator").to_string();
        *decorator_counts.entry((asset, "dctr".to_string())).or_insert(0) += 1;
    }

    let pcg_decorators: Vec<PcgScatterHint> = decorator_counts
        .into_iter()
        .map(|((source_asset, tag_class), instance_count)| PcgScatterHint {
            source_asset,
            tag_class,
            instance_count,
            target_surface: "bsp_terrain".to_string(),
            provenance_locked: true,
        })
        .collect();

    // Decals (distinguish projected H3 decals from H2 flat quads).
    let mut decals = DecalSummaryIr::default();
    for d in placement["decals"].as_array().into_iter().flatten() {
        if d.get("left").is_some() && d.get("up").is_some() {
            decals.projected_surface_count += 1;
        } else {
            decals.billboard_quad_count += 1;
        }
    }

    // Starting equipment: inline array in H2/H3, or `starting_equipment.json` sidecar in H1
    // (real `ce_starting_equipment.py` emits `{"starting_equipment": [...]}`; also accept raw array).
    let starting_equipment_count = placement["starting_equipment"]
        .as_array()
        .map(Vec::len)
        .or_else(|| {
            starting_eq_sidecar.as_ref().and_then(|v| {
                v["starting_equipment"]
                    .as_array()
                    .or_else(|| v.as_array())
                    .map(Vec::len)
            })
        })
        .unwrap_or(0);

    // Lifts appear as a top-level array `placement["lifts"]` in H2/H3 (and occasionally as entry kinds).
    let top_level_lifts = placement["lifts"].as_array().map(Vec::len).unwrap_or(0);
    let respawn_zone_count = placement["respawn_zones"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0)
        + placement["h3_respawn_zones"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);

    let placements = PlacementSummaryIr {
        total_entries: entries.map(Vec::len).unwrap_or(0),
        counts_by_kind,
        player_starts: placement["player_starts"].as_array().map(Vec::len).unwrap_or(0),
        netgame_flags: placement["netgame_flags"].as_array().map(Vec::len).unwrap_or(0),
        starting_equipment_count,
        respawn_zone_count,
        lifts_count: top_level_lifts + lifts_count,
    };

    // Audio summary (handles `sounds` as either a tag-path object map—the real H1/H2/H3
    // format—or an array, with numeric `u8` H1/H2 codes or string H3 `"fsb5_vorbis"`).
    let audio = if let Some(sj) = &sounds_json {
        let mut formats = BTreeSet::new();
        let mut count = 0usize;
        let mut record_sound = |snd: &Value| {
            count += 1;
            if let Some(s) = snd["compression"].as_str() {
                formats.insert(s.to_string());
            } else if let Some(code) = snd["compression"].as_u64() {
                formats.insert(format!("codec_{code}"));
            }
        };
        if let Some(obj) = sj["sounds"].as_object() {
            for snd in obj.values() {
                record_sound(snd);
            }
        } else if let Some(arr) = sj["sounds"].as_array().or_else(|| sj.as_array()) {
            for snd in arr {
                record_sound(snd);
            }
        }
        AudioSummaryIr {
            sound_count: count,
            compression_formats: formats.into_iter().collect(),
            has_sounds_json: true,
        }
    } else {
        AudioSummaryIr::default()
    };

    let lighting = parse_lighting_and_fog(dir, profile, &manifest, &placement, fog_json.as_ref(), &materials);

    let world_bounds = parse_bounds(&manifest["world_bounds"])
        .or_else(|| bsps.first().and_then(|b| b.world_bounds));

    let notes = str_list(&manifest["notes"]);
    physics.destructible_assets = destructible_assets.into_iter().collect();
    let animation_clips: Vec<AnimationClipHintIr> = anim_clips
        .into_iter()
        .map(|((asset, tag_class, motion_kind, skeletal), instance_count)| AnimationClipHintIr {
            asset,
            tag_class,
            skeletal,
            motion_kind,
            instance_count,
        })
        .collect();

    let trigger_volumes: Vec<TriggerVolumeIr> = placement["trigger_volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = v["name"].as_str()?.to_string();
            let pos_wu = f64_arr3(&v["position"])
                .or_else(|| f64_arr3(&v["pos_wu"]))
                .or_else(|| f64_arr3(&v["pos"]))?;
            let forward = f64_arr3(&v["forward"])?;
            let up = f64_arr3(&v["up"])?;
            let extents_wu = f64_arr3(&v["extents"]).or_else(|| f64_arr3(&v["extents_wu"]))?;
            if !(pos_wu.iter().all(|c| c.is_finite())
                && forward.iter().all(|c| c.is_finite())
                && up.iter().all(|c| c.is_finite())
                && extents_wu.iter().all(|c| c.is_finite()))
            {
                return None;
            }
            Some(TriggerVolumeIr {
                name,
                pos_wu,
                forward,
                up,
                extents_wu,
                object_name: v["object_name"]
                    .as_i64()
                    .or_else(|| v["object_name_index"].as_i64())
                    .unwrap_or(-1) as i16,
                is_kill: v["is_kill"].as_bool().unwrap_or(false),
                is_safe: v["is_safe"].as_bool().unwrap_or(false),
            })
        })
        .collect();

    let mut surface_materials = Vec::new();
    let mut seen_mats = BTreeSet::new();
    for bsp in &bsps {
        for mat_name in &bsp.collision_materials {
            if seen_mats.insert(mat_name.clone()) {
                let lower = mat_name.to_ascii_lowercase();
                surface_materials.push(SurfaceMaterialHintIr {
                    ce_name: mat_name.clone(),
                    material_class: mat_name.clone(),
                    climbable: lower.contains("ladder"),
                    breakable: lower.contains("glass") || lower.contains("ice"),
                    one_way: lower.contains("shield") || lower.contains("one_way"),
                });
            }
        }
    }

    let soft_ceilings: Vec<SoftCeilingIr> = placement["soft_ceilings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(SoftCeilingIr {
                name: c["name"].as_str()?.to_string(),
                kind: c["kind"].as_str().unwrap_or("soft_ceiling").to_string(),
                plane_count: c["plane_count"].as_u64().unwrap_or(0) as usize,
            })
        })
        .collect();

    let mp_object_filters: Vec<MpObjectFilterIr> = ["entries", "player_starts", "netgame_flags", "h3_respawn_zones"]
        .into_iter()
        .flat_map(|bucket| placement[bucket].as_array().into_iter().flatten())
        .filter_map(|e| {
            let mp = e.get("mp_filter").or_else(|| e.get("multiplayer"))?;
            if !mp.is_object() {
                return None;
            }
            Some(MpObjectFilterIr {
                asset: e["asset"].as_str().or_else(|| e["source"].as_str()).unwrap_or("").to_string(),
                role: mp["role"]
                    .as_str()
                    .or_else(|| e["kind"].as_str())
                    .unwrap_or("")
                    .to_string(),
                symmetry: mp["symmetry"].as_i64().unwrap_or(0) as i32,
                game_flags: mp["game_flags"].as_u64().unwrap_or(0) as u16,
                team: mp["team"].as_u64().unwrap_or(8) as u16,
                teleporter_channel: mp["teleporter_channel"].as_u64().map(|v| v as u8),
                spawn_order: mp["spawn_order"].as_i64().unwrap_or(0) as i8,
            })
        })
        .collect();

    let animation_node_maps: Vec<AnimationNodeMapIr> = manifest["animation_graphs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|ag| {
            let asset = ag["tag_path"].as_str()?.to_string();
            Some(AnimationNodeMapIr {
                asset,
                codec_count: ag["codecs"].as_array().map(Vec::len).unwrap_or(0),
                frame_event_count: ag["frame_event_count"].as_u64().unwrap_or(0) as usize,
                has_rigid_node_skin: ag["has_rigid_node_skin"].as_bool().unwrap_or(false),
                has_per_mesh_node_map: ag["has_per_mesh_node_map"].as_bool().unwrap_or(false),
            })
        })
        .collect();

    let vfx_emitters: Vec<VfxEmitterHintIr> = manifest
        .get("vfx_emitters")
        .or_else(|| placement.get("vfx_emitters"))
        .and_then(|v| serde_json::from_value::<Vec<VfxEmitterHintIr>>(v.clone()).ok())
        .unwrap_or_default();

    let ai_squads_json = read_optional_json(&dir.join("ai_squads.json"))?;
    let ai_squads: Vec<AiSquadSummaryIr> = ai_squads_json
        .as_ref()
        .and_then(|v| v["squads"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|sq| {
            let name = sq["name"].as_str()?.to_string();
            Some(AiSquadSummaryIr {
                name,
                cell_count: sq["cell_count"].as_u64().unwrap_or(0) as usize,
                initial_count: sq["initial_count"].as_u64().unwrap_or(0) as usize,
                zone: sq["zone_name"]
                    .as_str()
                    .or_else(|| sq["zone"].as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                squad_group: sq["group_name"]
                    .as_str()
                    .or_else(|| sq["squad_group"].as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                character: sq["character_name"]
                    .as_str()
                    .or_else(|| sq["character"].as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                team: sq["team"].as_u64().unwrap_or(0) as u16,
                spawn_point_count: sq["spawn_points"].as_array().map(Vec::len).unwrap_or(0),
            })
        })
        .collect();

    let zone_sets_json = read_optional_json(&dir.join("zone_sets.json"))?;
    let zone_sets: Vec<ZoneSetIr> = zone_sets_json
        .as_ref()
        .and_then(|v| v["zone_sets"].as_array().or_else(|| v.as_array()))
        .into_iter()
        .flatten()
        .filter_map(|z| {
            let name = z["name"].as_str()?.to_string();
            let bsp_indices: Vec<usize> = z["bsp_indices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_u64().map(|x| x as usize))
                .collect();
            let seam_indices: Vec<usize> = z["seam_indices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_u64().map(|x| x as usize))
                .collect();
            Some(ZoneSetIr {
                name,
                bsp_mask: z["bsp_mask"].as_u64().unwrap_or(0),
                bsp_indices,
                design_mask: z["design_mask"].as_u64().unwrap_or(0),
                seam_indices,
            })
        })
        .collect();

    let scripts_rel = if dir.join("scripts.json").exists() {
        Some("scripts.json")
    } else if dir.join("scripts/scripts.json").exists() {
        Some("scripts/scripts.json")
    } else {
        None
    };
    let scripts: Option<ScriptSummaryIr> = scripts_rel.and_then(|rel| {
        let doc = read_optional_json(&dir.join(rel)).ok().flatten()?;
        let source_engine = doc["engine"]
            .as_str()
            .or_else(|| manifest["source"].as_str())
            .unwrap_or("unknown")
            .to_string();
        let script_count = doc["script_count"]
            .as_u64()
            .map(|n| n as usize)
            .unwrap_or_else(|| doc["scripts"].as_array().map(Vec::len).unwrap_or(0));
        let global_count = doc["global_count"]
            .as_u64()
            .map(|n| n as usize)
            .unwrap_or_else(|| doc["globals"].as_array().map(Vec::len).unwrap_or(0));
        let syntax_node_count = doc["syntax_node_count"].as_u64().unwrap_or(0) as usize;
        let translated_hsc_path = dir
            .join("translated.hsc")
            .exists()
            .then(|| "translated.hsc".to_string())
            .or_else(|| {
                std::fs::read_dir(dir.join("scripts")).ok().and_then(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .find(|p| p.extension().is_some_and(|x| x == "hsc"))
                        .and_then(|p| p.file_name().map(|n| format!("scripts/{}", n.to_string_lossy())))
                })
            });
        Some(ScriptSummaryIr {
            source_engine,
            script_count,
            global_count,
            syntax_node_count,
            translated_hsc_path,
            scripts_json_path: Some(rel.to_string()),
        })
    });

    let cinematics: Option<CinematicSummaryIr> =
        read_optional_json(&dir.join("cinematics.json"))?.map(|doc| {
            let camera_point_count = doc["camera_points"].as_array().map(Vec::len).unwrap_or(0);
            let recorded_animation_count =
                doc["recorded_animations"].as_array().map(Vec::len).unwrap_or(0);
            let cutscene_flag_count = doc["flags"].as_array().map(Vec::len).unwrap_or(0);
            let has_cinematic_lighting = doc["lighting_refs"]
                .as_array()
                .is_some_and(|a| !a.is_empty());
            CinematicSummaryIr {
                camera_point_count,
                recorded_animation_count,
                cutscene_flag_count,
                has_cinematic_lighting,
                cinematics_json_path: Some("cinematics.json".to_string()),
            }
        });

    Ok(StagedLevelIr {
        schema_version: IR_SCHEMA_VERSION,
        generator: concat!("blam-cache ir ", env!("CARGO_PKG_VERSION")).to_string(),
        profile,
        capabilities,
        render_target: RenderTargetMode::ClassicFaithful,
        map_name: manifest["map_name"].as_str().unwrap_or("").to_string(),
        scenario: manifest["scenario"].as_str().map(str::to_string),
        map_type: manifest["map_type"].as_str().unwrap_or("Unknown").to_string(),
        coordinate_contract: parse_coordinate_contract(&manifest),
        world_bounds,
        bsps,
        models,
        materials,
        lighting,
        pcg_decorators,
        decals,
        animations,
        placements,
        audio,
        physics,
        lumen_lights,
        animation_clips,
        trigger_volumes,
        named_locations: placement
            .get("named_locations")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map_err(|e| Error::Format(format!("placement named_locations: {e}")))?,
        surface_materials,
        soft_ceilings,
        mp_object_filters,
        animation_node_maps,
        ai_squads,
        vfx_emitters,
        zone_sets,
        scripts,
        cinematics,
        notes,
    })
}

/// Write optional Wave 3 staging sidecars (`scripts.json`, `translated.hsc`,
/// `ai_squads.json`, `cinematics.json`, `zone_sets.json`) when non-empty.
pub(crate) fn write_wave3_sidecars(
    dir: &Path,
    scripts: Option<&crate::h1::script::ExtractedScriptDump>,
    ai: Option<&crate::h1::scenario_ai::ScenarioAiDump>,
    cinematics: Option<&crate::h1::cinematic::CinematicDump>,
    zone_sets: Option<&Value>,
) -> Result<(), Error> {
    let write_pretty = |path: &Path, val: &Value| -> Result<(), Error> {
        let s = serde_json::to_string_pretty(val).map_err(|e| Error::Format(e.to_string()))?;
        std::fs::write(path, s + "\n").map_err(|e| Error::Io(path.to_path_buf(), e))
    };

    if let Some(sc) = scripts {
        if !sc.scripts.is_empty()
            || !sc.globals.is_empty()
            || !sc.source_files.is_empty()
            || sc.syntax_node_count > 0
        {
            let doc = serde_json::to_value(sc).map_err(|e| Error::Format(e.to_string()))?;
            write_pretty(&dir.join("scripts.json"), &doc)?;
            if !sc.hsc_source.is_empty() {
                let p = dir.join("translated.hsc");
                std::fs::write(&p, &sc.hsc_source).map_err(|e| Error::Io(p, e))?;
            }
        }
    }
    if let Some(ai_dump) = ai {
        if !ai_dump.squads.is_empty()
            || !ai_dump.zones.is_empty()
            || !ai_dump.characters.is_empty()
            || !ai_dump.objectives.is_empty()
            || !ai_dump.point_sets.is_empty()
            || !ai_dump.command_lists.is_empty()
        {
            let doc = serde_json::to_value(ai_dump).map_err(|e| Error::Format(e.to_string()))?;
            write_pretty(&dir.join("ai_squads.json"), &doc)?;
        }
    }
    if let Some(cin) = cinematics {
        if !cin.camera_points.is_empty()
            || !cin.flags.is_empty()
            || !cin.recorded_animations.is_empty()
            || !cin.lighting_refs.is_empty()
        {
            let doc = serde_json::to_value(cin).map_err(|e| Error::Format(e.to_string()))?;
            write_pretty(&dir.join("cinematics.json"), &doc)?;
        }
    }
    if let Some(zs) = zone_sets {
        let has_sets = zs["zone_sets"].as_array().is_some_and(|a| !a.is_empty())
            || zs.as_array().is_some_and(|a| !a.is_empty());
        if has_sets {
            write_pretty(&dir.join("zone_sets.json"), zs)?;
        }
    }
    Ok(())
}

/// Expand a bitmask (`bsp_mask`) into sorted valid BSP indices in `0..bsp_count`.
pub(crate) fn expand_bsp_indices(mask: u64, bsp_count: usize) -> Vec<usize> {
    (0..bsp_count.min(64))
        .filter(|&i| (mask >> i) & 1 == 1)
        .collect()
}

/// Compute the world-space axis-aligned bounding box enclosing a Blam
/// corner-origin oriented bounding box (`pos + sx*ext[0]*f + sy*ext[1]*left + sz*ext[2]*up`
/// for `sx, sy, sz in {0, 1}`).
pub(crate) fn obb_world_aabb(
    pos: [f32; 3],
    forward: [f32; 3],
    up: [f32; 3],
    extents: [f32; 3],
) -> Option<([f32; 3], [f32; 3])> {
    if !pos.iter().all(|v| v.is_finite())
        || !forward.iter().all(|v| v.is_finite())
        || !up.iter().all(|v| v.is_finite())
        || !extents.iter().all(|&v| v.is_finite() && v > 0.0)
    {
        return None;
    }
    let norm = |v: [f32; 3], fb: [f64; 3]| -> [f64; 3] {
        let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
        let len = (x * x + y * y + z * z).sqrt();
        if len > 1e-6 { [x / len, y / len, z / len] } else { fb }
    };
    let cross = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let f = norm(forward, [1.0, 0.0, 0.0]);
    let u0 = norm(up, [0.0, 0.0, 1.0]);
    let mut l_raw = cross(u0, f);
    let mut l_len = (l_raw[0] * l_raw[0] + l_raw[1] * l_raw[1] + l_raw[2] * l_raw[2]).sqrt();
    if l_len <= 1e-6 {
        let alt = if f[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
        l_raw = cross(alt, f);
        l_len = (l_raw[0] * l_raw[0] + l_raw[1] * l_raw[1] + l_raw[2] * l_raw[2]).sqrt();
    }
    if l_len <= 1e-6 {
        return None;
    }
    let l = [l_raw[0] / l_len, l_raw[1] / l_len, l_raw[2] / l_len];
    let u = cross(f, l);
    let mut mn = [f64::INFINITY; 3];
    let mut mx = [f64::NEG_INFINITY; 3];
    let ex = [extents[0] as f64, extents[1] as f64, extents[2] as f64];
    for sx in [0.0f64, 1.0f64] {
        for sy in [0.0f64, 1.0f64] {
            for sz in [0.0f64, 1.0f64] {
                for k in 0..3 {
                    let c = pos[k] as f64 + sx * ex[0] * f[k] + sy * ex[1] * l[k] + sz * ex[2] * u[k];
                    mn[k] = mn[k].min(c);
                    mx[k] = mx[k].max(c);
                }
            }
        }
    }
    Some((
        [mn[0] as f32, mn[1] as f32, mn[2] as f32],
        [mx[0] as f32, mx[1] as f32, mx[2] as f32],
    ))
}

/// Build `zone_sets.json["seams"]` entries from scenario `(trigger_volume, source_bsp, dest_bsp)`
/// records and staged trigger volume objects in Halo world units.
pub(crate) fn build_bsp_switch_seams(
    switches: &[(i16, i16, i16)],
    trigger_volumes: &[Value],
    bsp_count: usize,
) -> Vec<Value> {
    let val_f32_3 = |v: &Value| -> Option<[f32; 3]> {
        let arr = v.as_array()?;
        if arr.len() < 3 {
            return None;
        }
        let out = [
            arr[0].as_f64()? as f32,
            arr[1].as_f64()? as f32,
            arr[2].as_f64()? as f32,
        ];
        if out.iter().all(|c| c.is_finite()) { Some(out) } else { None }
    };
    let mut seams = Vec::new();
    for &(tv_i, src_i, dst_i) in switches {
        if tv_i < 0 || src_i < 0 || dst_i < 0 || src_i == dst_i {
            continue;
        }
        if (src_i as usize) >= bsp_count || (dst_i as usize) >= bsp_count {
            continue;
        }
        let Some(tv) = trigger_volumes.get(tv_i as usize) else {
            continue;
        };
        let Some(pos) = tv.get("pos").or_else(|| tv.get("position")).and_then(val_f32_3) else {
            continue;
        };
        let Some(extents) = tv.get("extents").and_then(val_f32_3) else {
            continue;
        };
        let forward = tv.get("forward").and_then(val_f32_3).unwrap_or([1.0, 0.0, 0.0]);
        let up = tv.get("up").and_then(val_f32_3).unwrap_or([0.0, 0.0, 1.0]);
        let Some((bmin, bmax)) = obb_world_aabb(pos, forward, up, extents) else {
            continue;
        };
        let raw_name = tv["name"].as_str().unwrap_or("").trim();
        let name = if raw_name.is_empty() {
            format!("bsp_{src_i}_to_{dst_i}_{tv_i}")
        } else {
            raw_name.to_string()
        };
        seams.push(serde_json::json!({
            "index": seams.len(),
            "name": name,
            "trigger_volume": tv_i,
            "from_zone": src_i,
            "to_zone": dst_i,
            "bsp_a": src_i,
            "bsp_b": dst_i,
            "bounds_min": bmin,
            "bounds_max": bmax,
        }));
    }
    seams
}

/// Build the canonical `zone_sets.json` document from staged BSP manifest entries
/// and optional `(zone_sets, initial_zone_set, seams)` extracted from `scnr`, plus
/// the union `world_bounds` over initial-zone-set collision-bearing BSPs (falling
/// back to BSP 0 so visual-only vista BSPs do not inflate collision canvas bounds).
pub(crate) fn build_zone_sets_and_world_bounds(
    bsp_entries: &[Value],
    decoded: Option<(Vec<Value>, usize, Vec<Value>)>,
) -> (Value, Value) {
    let fallback_bounds = bsp_entries
        .first()
        .and_then(|b| b.get("world_bounds").cloned())
        .unwrap_or_else(|| serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [0.0, 0.0, 0.0]}));

    let zs_bsps: Vec<Value> = bsp_entries
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut item = serde_json::json!({
                "index": i,
                "tag_path": b["tag_path"],
                "gltf": b["gltf"],
                "collision": b["collision"],
            });
            if let Some(wb) = b.get("world_bounds") {
                item["world_bounds"] = wb.clone();
            }
            if let Some(fog) = b.get("fog").filter(|v| !v.is_null()) {
                item["fog"] = fog.clone();
            }
            if let Some(clusters) = b.get("clusters").filter(|v| !v.is_null()) {
                item["clusters"] = clusters.clone();
            }
            if let Some(skies) = b.get("sky_indices").filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
                item["sky_indices"] = skies.clone();
            }
            item
        })
        .collect();

    let (sets, initial_idx, seams) = match decoded {
        Some((s, init, sm)) if !s.is_empty() => (s, init, sm),
        _ => {
            let count = bsp_entries.len().min(63);
            let mask = if count > 0 { 1u64 } else { 0u64 };
            (
                vec![serde_json::json!({
                    "index": 0,
                    "name": "default",
                    "bsp_mask": mask,
                    "bsp_indices": expand_bsp_indices(mask, bsp_entries.len()),
                    "design_mask": 0,
                })],
                0,
                Vec::new(),
            )
        }
    };

    let active_indices: Vec<usize> = sets
        .iter()
        .find(|z| z["index"].as_u64() == Some(initial_idx as u64))
        .or_else(|| sets.first())
        .and_then(|z| z["bsp_indices"].as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().map(|n| n as usize))
                .filter(|&i| i < bsp_entries.len())
                .collect()
        })
        .filter(|v: &Vec<usize>| !v.is_empty())
        .unwrap_or_else(|| if bsp_entries.is_empty() { Vec::new() } else { vec![0] });

    let mut union_min = [f64::INFINITY; 3];
    let mut union_max = [f64::NEG_INFINITY; 3];
    let mut any_col = false;
    for &idx in &active_indices {
        let Some(b) = bsp_entries.get(idx) else { continue };
        let surfs = b["collision_counts"]["surfaces"].as_u64().unwrap_or(0);
        if surfs == 0 {
            continue;
        }
        let Some((mn, mx)) = (
            f64_arr3(&b["world_bounds"]["min"]),
            f64_arr3(&b["world_bounds"]["max"]),
        )
            .into_option()
        else {
            continue;
        };
        for k in 0..3 {
            union_min[k] = union_min[k].min(mn[k]);
            union_max[k] = union_max[k].max(mx[k]);
        }
        any_col = true;
    }

    let world_bounds = if any_col {
        let mut wb = serde_json::json!({
            "min": [union_min[0] as f32, union_min[1] as f32, union_min[2] as f32],
            "max": [union_max[0] as f32, union_max[1] as f32, union_max[2] as f32],
        });
        if let Some(u) = fallback_bounds.get("units") {
            wb["units"] = u.clone();
        }
        wb
    } else {
        fallback_bounds
    };

    let seams = if seams.is_empty() && zs_bsps.len() > 1 {
        let mut inferred = Vec::new();
        for i in 0..zs_bsps.len() {
            let Some((min_a, max_a)) = (
                f64_arr3(&zs_bsps[i]["world_bounds"]["min"]),
                f64_arr3(&zs_bsps[i]["world_bounds"]["max"]),
            )
                .into_option()
            else {
                continue;
            };
            for j in (i + 1)..zs_bsps.len() {
                let Some((min_b, max_b)) = (
                    f64_arr3(&zs_bsps[j]["world_bounds"]["min"]),
                    f64_arr3(&zs_bsps[j]["world_bounds"]["max"]),
                )
                    .into_option()
                else {
                    continue;
                };
                let margin = 2.0f64;
                let lo = [
                    min_a[0].max(min_b[0]) - margin,
                    min_a[1].max(min_b[1]) - margin,
                    min_a[2].max(min_b[2]) - margin,
                ];
                let hi = [
                    max_a[0].min(max_b[0]) + margin,
                    max_a[1].min(max_b[1]) + margin,
                    max_a[2].min(max_b[2]) + margin,
                ];
                if lo[0] <= hi[0] && lo[1] <= hi[1] && lo[2] <= hi[2] {
                    inferred.push(serde_json::json!({
                        "bsp_a": i,
                        "bsp_b": j,
                        "bounds_min": [lo[0] as f32, lo[1] as f32, lo[2] as f32],
                        "bounds_max": [hi[0] as f32, hi[1] as f32, hi[2] as f32],
                    }));
                }
            }
        }
        inferred
    } else {
        seams
    };

    let zone_sets_doc = serde_json::json!({
        "bsps": zs_bsps,
        "zone_sets": sets,
        "initial_zone_set": initial_idx,
        "seams": seams,
    });
    (zone_sets_doc, world_bounds)
}

trait TupleOptExt<A, B> {
    fn into_option(self) -> Option<(A, B)>;
}
impl<A, B> TupleOptExt<A, B> for (Option<A>, Option<B>) {
    fn into_option(self) -> Option<(A, B)> {
        match self {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }
}

/// Generate and write `stage_ir.json` into a staging directory without altering
/// any legacy file.
pub fn write_stage_ir(dir: &Path) -> Result<StagedLevelIr, Error> {
    let ir = from_legacy_staging(dir)?;
    let path = dir.join(IR_FILENAME);
    let text = serde_json::to_string_pretty(&ir).map_err(|e| Error::Format(e.to_string()))?;
    std::fs::write(&path, text + "\n").map_err(|e| Error::Io(path, e))?;
    Ok(ir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_sets_world_bounds_ignores_vista_and_excluded_bsps() {
        let bsps = vec![
            serde_json::json!({
                "index": 0,
                "tag_path": "levels\\multi\\ca_lockout\\ca_lockout_bsp01",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "collision_counts": {"surfaces": 1200},
                "world_bounds": {"min": [-10.0, -20.0, -5.0], "max": [15.0, 25.0, 12.0], "units": "wu"},
            }),
            serde_json::json!({
                "index": 1,
                "tag_path": "levels\\multi\\ca_lockout\\ca_lockout_bsp_vista",
                "gltf": "bsp/bsp_1.gltf",
                "collision": "bsp/collision_1.json",
                "collision_counts": {"surfaces": 0},
                "world_bounds": {"min": [-900.0, -900.0, -200.0], "max": [900.0, 900.0, 500.0], "units": "wu"},
            }),
            serde_json::json!({
                "index": 2,
                "tag_path": "levels\\solo\\20_sword_slayer\\20_sword_slayer_hidden",
                "gltf": "bsp/bsp_2.gltf",
                "collision": "bsp/collision_2.json",
                "collision_counts": {"surfaces": 400},
                "world_bounds": {"min": [200.0, 200.0, 200.0], "max": [300.0, 300.0, 300.0], "units": "wu"},
            }),
            serde_json::json!({
                "index": 3,
                "tag_path": "levels\\solo\\20_sword_slayer\\20_sword_slayer_shared",
                "gltf": "bsp/bsp_3.gltf",
                "collision": "bsp/collision_3.json",
                "collision_counts": {"surfaces": 50},
                "world_bounds": {"min": [-12.0, -10.0, -8.0], "max": [20.0, 10.0, 18.0], "units": "wu"},
            }),
        ];
        let decoded = Some((
            vec![serde_json::json!({
                "index": 0,
                "name": "zs_default",
                "bsp_mask": 0b1011u64,
                "bsp_indices": [0, 1, 3],
                "design_mask": 0u64,
            })],
            0usize,
            Vec::new(),
        ));
        let (zs, wb) = build_zone_sets_and_world_bounds(&bsps, decoded);
        assert_eq!(zs["bsps"].as_array().unwrap().len(), 4);
        assert_eq!(zs["zone_sets"][0]["bsp_indices"], serde_json::json!([0, 1, 3]));
        assert_eq!(wb["min"], serde_json::json!([-12.0, -20.0, -8.0]));
        assert_eq!(wb["max"], serde_json::json!([20.0, 25.0, 18.0]));
        assert_eq!(wb["units"], "wu");
    }

    #[test]
    fn zone_sets_propagates_per_bsp_fog_clusters_and_skies() {
        let bsps = vec![
            serde_json::json!({
                "index": 0,
                "tag_path": "levels\\multi\\ext\\bsp0",
                "gltf": "bsp/bsp_0.gltf",
                "collision": "bsp/collision_0.json",
                "fog": "bsp/fog_0.json",
                "clusters": "bsp/clusters_0.json",
                "sky_indices": [0],
                "collision_counts": {"surfaces": 10},
                "world_bounds": {"min": [-5.0, -5.0, -5.0], "max": [5.0, 5.0, 5.0], "units": "halo_wu"},
            }),
            serde_json::json!({
                "index": 1,
                "tag_path": "levels\\multi\\ext\\bsp1",
                "gltf": "bsp/bsp_1.gltf",
                "collision": "bsp/collision_1.json",
                "fog": "bsp/fog_1.json",
                "clusters": "bsp/clusters_1.json",
                "sky_indices": [1],
                "collision_counts": {"surfaces": 10},
                "world_bounds": {"min": [-5.0, -5.0, -5.0], "max": [5.0, 5.0, 5.0], "units": "halo_wu"},
            }),
        ];
        let (zs, _) = build_zone_sets_and_world_bounds(&bsps, None);
        assert_eq!(zs["bsps"][0]["fog"], "bsp/fog_0.json");
        assert_eq!(zs["bsps"][0]["clusters"], "bsp/clusters_0.json");
        assert_eq!(zs["bsps"][0]["sky_indices"], serde_json::json!([0]));
        assert_eq!(zs["bsps"][1]["fog"], "bsp/fog_1.json");
        assert_eq!(zs["bsps"][1]["sky_indices"], serde_json::json!([1]));
    }

    #[test]
    fn from_legacy_staging_extracts_spot_lights_across_engines_and_skips_flares() {
        let dir = std::env::temp_dir().join(format!("blam_ir_spot_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let manifest = serde_json::json!({
            "source": "halo2_mcc",
            "game": "halo2",
            "bsps": [],
            "world_bounds": {"min": [-10.0, -10.0, -10.0], "max": [10.0, 10.0, 10.0], "units": "wu"},
        });
        std::fs::write(dir.join("manifest.json"), serde_json::to_string(&manifest).unwrap()).unwrap();

        let pi = std::f64::consts::PI;
        let placement = serde_json::json!({
            "entries": [
                {
                    "kind": "light",
                    "asset": "scenarios\\multi\\coagulation\\spot_a",
                    "tag_class": "ligh",
                    "pos": [1.0, 2.0, 3.0],
                    "rot": [pi * 0.5, 0.0, 0.0],
                    "lights": [{
                        "offset": [0.0, 0.0, 0.0],
                        "direction": [1.0, 0.0, 0.0],
                        "color_rgb": [1.0, 0.8, 0.6],
                        "intensity": 2.0,
                        "radius": 6.0,
                        "h2": { "type": 2, "fov_rad": pi * 0.5, "flags": 0, "falloff_distance": 4.0 }
                    }]
                },
                {
                    "kind": "scenery",
                    "asset": "objects\\levels\\solo\\fixture_b",
                    "tag_class": "scen",
                    "pos": [0.0, 0.0, 5.0],
                    "rot": [0.0, 0.0, 0.0],
                    "lights": [
                        {
                            "offset": [0.0, 0.0, 0.0],
                            "direction": [0.0, 0.0, -1.0],
                            "color_rgb": [0.4, 0.6, 1.0],
                            "intensity": 3.0,
                            "radius": 8.0,
                            "light_type": 1,
                            "fov_rad": 30.0f64.to_radians(),
                            "inner_cone_rad": 15.0f64.to_radians()
                        },
                        {
                            "offset": [0.0, 0.0, 0.0],
                            "color_rgb": [1.0, 1.0, 1.0],
                            "intensity": 0.0,
                            "radius": 0.0,
                            "lens_flare": { "tag_path": "flare", "reflections": [] }
                        }
                    ]
                }
            ]
        });
        std::fs::write(dir.join("placement.json"), serde_json::to_string(&placement).unwrap()).unwrap();

        let ir = from_legacy_staging(&dir).expect("ir extraction succeeds");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(ir.lumen_lights.len(), 2, "flare-only light must be skipped");
        let h2_spot = &ir.lumen_lights[0];
        assert_eq!(h2_spot.kind, "spot_light");
        let d0 = h2_spot.direction_halo.expect("h2 spot direction");
        assert!(d0[0].abs() < 1e-4 && (d0[1] - 1.0).abs() < 1e-4 && d0[2].abs() < 1e-4, "{d0:?}");
        assert!((h2_spot.outer_cone_deg.unwrap() - 45.0).abs() < 1e-3);

        let r_spot = &ir.lumen_lights[1];
        assert_eq!(r_spot.kind, "spot_light");
        let d1 = r_spot.direction_halo.expect("reach/gen4 spot direction");
        assert!(d1[0].abs() < 1e-4 && d1[1].abs() < 1e-4 && (d1[2] + 1.0).abs() < 1e-4, "{d1:?}");
        assert!((r_spot.outer_cone_deg.unwrap() - 30.0).abs() < 1e-3);
        assert!((r_spot.inner_cone_deg.unwrap() - 15.0).abs() < 1e-3);
    }

    #[test]
    fn obb_world_aabb_and_bsp_switch_seams_compute_exact_envelopes() {
        let (mn0, mx0) = obb_world_aabb([1.0, -2.0, 3.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [4.0, 5.0, 6.0])
            .expect("axis-aligned obb");
        assert!((mn0[0] - 1.0).abs() < 1e-5 && (mn0[1] + 2.0).abs() < 1e-5 && (mn0[2] - 3.0).abs() < 1e-5);
        assert!((mx0[0] - 5.0).abs() < 1e-5 && (mx0[1] - 3.0).abs() < 1e-5 && (mx0[2] - 9.0).abs() < 1e-5);

        let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
        let (mn45, mx45) = obb_world_aabb([0.0, 0.0, 0.0], [inv_s2, inv_s2, 0.0], [0.0, 0.0, 1.0], [2.0, 2.0, 3.0])
            .expect("45 deg rotated obb");
        let s2 = std::f32::consts::SQRT_2;
        assert!((mn45[0] + s2).abs() < 1e-5 && (mn45[1] - 0.0).abs() < 1e-5 && (mn45[2] - 0.0).abs() < 1e-5);
        assert!((mx45[0] - s2).abs() < 1e-5 && (mx45[1] - 2.0 * s2).abs() < 1e-5 && (mx45[2] - 3.0).abs() < 1e-5);

        assert!(obb_world_aabb([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]).is_none());

        let tvs = vec![
            serde_json::json!({
                "name": "switch_0_to_1",
                "pos": [10.0, 20.0, -5.0],
                "forward": [1.0, 0.0, 0.0],
                "up": [0.0, 0.0, 1.0],
                "extents": [2.0, 4.0, 3.0],
            }),
            serde_json::json!({
                "name": "switch_1_to_0",
                "position": [8.0, 20.0, -5.0],
                "extents": [2.0, 4.0, 3.0],
            }),
        ];
        let switches = [
            (0i16, 0i16, 1i16),
            (1, 1, 0),
            (0, 0, 0),   // same src/dst skipped
            (99, 0, 1),  // OOB trigger volume skipped
            (0, 0, 2),   // OOB bsp skipped (bsp_count = 2)
        ];
        let seams = build_bsp_switch_seams(&switches, &tvs, 2);
        assert_eq!(seams.len(), 2);
        assert_eq!(seams[0]["name"], "switch_0_to_1");
        assert_eq!(seams[0]["from_zone"], 0);
        assert_eq!(seams[0]["to_zone"], 1);
        assert_eq!(seams[0]["bounds_min"], serde_json::json!([10.0, 20.0, -5.0]));
        assert_eq!(seams[0]["bounds_max"], serde_json::json!([12.0, 24.0, -2.0]));
        assert_eq!(seams[1]["name"], "switch_1_to_0");
        assert_eq!(seams[1]["from_zone"], 1);
        assert_eq!(seams[1]["to_zone"], 0);
        assert_eq!(seams[1]["bounds_min"], serde_json::json!([8.0, 20.0, -5.0]));
        assert_eq!(seams[1]["bounds_max"], serde_json::json!([10.0, 24.0, -2.0]));
    }
}
