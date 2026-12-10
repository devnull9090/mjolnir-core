//! Custom `.level.json` studio, classic `.map` cache inspection (`blam-cache`),
//! and GPU lightmap radiosity (`blam-radiosity`).

use crate::viewport::{open_scenario_into_session, ViewportManager};
use crate::{tag_by_ref, with_catalog, AppState};
use blam_cache::detect;
use blam_viewport::{placement_matrix, PickTarget, PlacementItem, Scene, SpawnItem, Vec3};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::State;

#[derive(Serialize, Deserialize, Clone)]
pub struct LevelJsonPlacement {
    #[serde(default)]
    pub palette: String,
    #[serde(default)]
    pub tag: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default = "one_scale")]
    pub scale: f32,
}

fn one_scale() -> f32 {
    1.0
}

#[derive(Serialize)]
pub struct LevelJsonSummary {
    pub path: String,
    pub name: String,
    pub canvas: String,
    pub placements: usize,
    pub spawns: usize,
    pub raw_json: String,
}

#[tauri::command]
pub fn level_json_open(path: String) -> Result<LevelJsonSummary, String> {
    let raw_json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("{path}: {e}"))?;
    let name = val["name"].as_str().unwrap_or("custom").to_string();
    let canvas = val["canvas"]
        .as_str()
        .or_else(|| val["scenario"].as_str())
        .unwrap_or("")
        .to_string();
    let placements = ["vehicles", "weapons", "equipment", "scenery", "crates"]
        .iter()
        .map(|k| val[k].as_array().map_or(0, Vec::len))
        .sum();
    let spawns = val["spawns"].as_array().map_or(0, Vec::len);
    Ok(LevelJsonSummary {
        path,
        name,
        canvas,
        placements,
        spawns,
        raw_json,
    })
}

#[tauri::command]
pub fn level_json_save(path: String, raw_json: String) -> Result<LevelJsonSummary, String> {
    let _: serde_json::Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("invalid JSON: {e}"))?;
    std::fs::write(&path, &raw_json).map_err(|e| format!("{path}: {e}"))?;
    level_json_open(path)
}

#[tauri::command]
pub fn viewport_open_level_json(
    viewport_id: String,
    path: String,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<LevelJsonSummary, String> {
    let summary = level_json_open(path.clone())?;
    let val: serde_json::Value =
        serde_json::from_str(&summary.raw_json).map_err(|e| e.to_string())?;
    viewports.get_or_create_session(&viewport_id)?;

    with_catalog(&state, |c| {
        viewports.with_session(&viewport_id, |s| {
            // Load canvas scenario BSP if canvas is named and resolved in catalog.
            if !summary.canvas.is_empty() {
                if let Some(si) = tag_by_ref(c, "scenario", &summary.canvas).or_else(|| {
                    c.tags.iter().position(|t| {
                        t.group == "scenario"
                            && t.short
                                .to_ascii_lowercase()
                                .contains(&summary.canvas.to_ascii_lowercase())
                    })
                }) {
                    if let Ok(bytes) = c.read_tag(si) {
                        let _ = open_scenario_into_session(s, c, si, &bytes);
                    }
                }
            } else {
                s.vp.scene = Scene::new();
                s.vp.collision.clear();
            }

            // Add custom placements from `.level.json`.
            s.vp.scene.placements.clear();
            for (ci, cat) in ["vehicles", "weapons", "equipment", "scenery", "crates"]
                .iter()
                .enumerate()
            {
                if let Some(arr) = val[*cat].as_array() {
                    for (ei, item) in arr.iter().enumerate() {
                        let pos = [
                            item["position"][0].as_f64().unwrap_or(0.0) as f32,
                            item["position"][1].as_f64().unwrap_or(0.0) as f32,
                            item["position"][2].as_f64().unwrap_or(0.0) as f32,
                        ];
                        let rot = [
                            item["rotation"][0].as_f64().unwrap_or(0.0) as f32,
                            item["rotation"][1].as_f64().unwrap_or(0.0) as f32,
                            item["rotation"][2].as_f64().unwrap_or(0.0) as f32,
                        ];
                        let scale = item["scale"].as_f64().unwrap_or(1.0) as f32;
                        s.vp.scene.placements.push(PlacementItem {
                            category: ci,
                            category_name: (*cat).to_string(),
                            element: ei,
                            mesh_id: s.vp.scene.prim_box,
                            transform: placement_matrix(pos, rot, scale),
                            tint: [0.95, 0.72, 0.24, 1.0],
                            bounds_min: Vec3::new(-0.5, -0.5, -0.5),
                            bounds_max: Vec3::new(0.5, 0.5, 0.5),
                        });
                    }
                }
            }
            if let Some(spawns) = val["spawns"].as_array() {
                s.vp.scene.spawns.clear();
                for (i, sp) in spawns.iter().enumerate() {
                    let pos = [
                        sp["position"][0].as_f64().unwrap_or(0.0) as f32,
                        sp["position"][1].as_f64().unwrap_or(0.0) as f32,
                        sp["position"][2].as_f64().unwrap_or(0.0) as f32,
                    ];
                    let yaw = sp["facing"].as_f64().unwrap_or(0.0) as f32;
                    s.vp.scene.spawns.push(SpawnItem {
                        squad: 0,
                        point: i,
                        squad_name: "level_spawn".into(),
                        position: pos,
                        yaw,
                        color: [0.3, 0.92, 0.5, 1.0],
                    });
                }
            }
            s.vp.scene.selected = PickTarget::None;
            s.vp.frame_scene();
            Ok(())
        })
    })?;
    Ok(summary)
}

#[derive(Serialize)]
pub struct CacheMapSummary {
    pub path: String,
    pub game: String,
    pub title: String,
    pub build: String,
    pub scenario_name: String,
    pub stager: Option<String>,
    pub tag_count: usize,
    pub sample_tags: Vec<String>,
}

#[tauri::command]
pub fn cache_inspect_map(path: String) -> Result<CacheMapSummary, String> {
    let p = Path::new(&path);
    let meta = std::fs::metadata(p).map_err(|e| format!("{path}: {e}"))?;
    let mut file = std::fs::File::open(p).map_err(|e| format!("{path}: {e}"))?;
    use std::io::Read;
    let mut header = vec![0u8; 4096.min(meta.len() as usize)];
    file.read_exact(&mut header).map_err(|e| format!("{path}: {e}"))?;
    let ident = detect::identify(&header, meta.len()).map_err(|e| format!("{e:?}"))?;

    let mut tag_count = 0usize;
    let mut sample_tags = Vec::new();
    if ident.game == detect::Game::Halo2 {
        if let Ok(cache) = blam_cache::h2::Cache::open(p, None) {
            tag_count = cache.map.tags.len();
            sample_tags = cache
                .map
                .tags
                .iter()
                .take(150)
                .map(|t| format!("{}.{}", t.name, t.group.name()))
                .collect();
        }
    }

    Ok(CacheMapSummary {
        path,
        game: ident.game.slug().to_string(),
        title: ident.game.title().to_string(),
        build: ident.build.slug().to_string(),
        scenario_name: ident.scenario.clone().unwrap_or_default(),
        stager: ident.stager().map(str::to_string),
        tag_count,
        sample_tags,
    })
}

#[tauri::command]
pub fn radiosity_check_gpu(viewports: State<'_, ViewportManager>) -> String {
    match viewports.gpu() {
        Ok(g) => g.adapter_name.clone(),
        Err(e) => format!("CPU fallback ({e})"),
    }
}

#[derive(Serialize)]
pub struct RadiosityResultView {
    pub backend: String,
    pub elements: usize,
    pub vertices: usize,
    pub steps: usize,
    pub residual: f32,
    pub pages: usize,
    pub page_previews: Vec<String>,
}

#[tauri::command]
pub async fn radiosity_solve(
    staging_dir: String,
    scene: String,
    scale: usize,
    use_gpu: bool,
) -> Result<RadiosityResultView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = Path::new(&staging_dir);
        let scene_path = Path::new(&scene);
        let staging = blam_radiosity::staging::Staging::load(dir)?;
        let page_sizes: Vec<(usize, usize)> = staging
            .pages
            .iter()
            .map(|p| {
                let path = dir.join("textures").join(p);
                std::fs::File::open(&path)
                    .ok()
                    .and_then(|f| png::Decoder::new(f).read_info().ok())
                    .map(|r| (r.info().width as usize, r.info().height as usize))
                    .unwrap_or((128, 128))
            })
            .collect();
        let job = blam_radiosity::Job {
            staging_dir: dir,
            scene: scene_path,
            translucent: None,
            occluders: None,
            lights: None,
            options: Default::default(),
            scale: scale.clamp(1, 4),
            objects_occlude: true,
            supersample: 2,
            flat_reflectance: false,
            bsp_solid: true,
            gpu: use_gpu,
            texel_elements: 0.0,
        };
        let solved = blam_radiosity::solve(&job, &page_sizes)?;
        use base64::Engine;
        let mut previews = Vec::new();
        for page in solved.pages.iter().take(4) {
            let mut png_bytes = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut png_bytes, page.width as u32, page.height as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                if let Ok(mut w) = enc.write_header() {
                    let mut rgba = Vec::with_capacity(page.width * page.height * 4);
                    for px in &page.rgb {
                        rgba.push((px[0].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                        rgba.push((px[1].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                        rgba.push((px[2].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                        rgba.push(255);
                    }
                    let _ = w.write_image_data(&rgba);
                }
            }
            if !png_bytes.is_empty() {
                previews.push(format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(&png_bytes)
                ));
            }
        }
        Ok(RadiosityResultView {
            backend: solved.backend,
            elements: solved.elements,
            vertices: solved.vertices,
            steps: solved.steps,
            residual: solved.residual,
            pages: solved.pages.len(),
            page_previews: previews,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
