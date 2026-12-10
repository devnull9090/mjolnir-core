//! Custom `.level.json` studio, classic `.map` cache inspection (`blam-cache`),
//! and GPU lightmap radiosity (`blam-radiosity`).

use crate::viewport::{open_scenario_into_session, ViewportManager};
use crate::{tag_by_ref, with_catalog, AppState};
use blam_cache::detect;
use blam_viewport::{
    compute_tangents, placement_matrix, CollisionDef, DrawCall, Mat4, MeshData, MeshInstance,
    MeshSubmesh, MeshVertex, PbrMaterial, PickTarget, PlacementItem, RenderMode, Scene,
    SpawnItem, TextureData, Vec3, Viewport, INST_FLAG_TEXTURED, INST_FLAG_UNLIT, PICK_NONE,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use tauri::{Manager, State};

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

const GLTF_WU_TO_M: f32 = blam_radiosity::elements::WU_TO_M;

fn gltf_m_to_halo_wu(p: [f32; 3]) -> [f32; 3] {
    [p[0] / GLTF_WU_TO_M, -p[2] / GLTF_WU_TO_M, p[1] / GLTF_WU_TO_M]
}

fn gltf_norm_to_halo(n: [f32; 3]) -> [f32; 3] {
    Vec3::new(n[0], -n[2], n[1]).normalized().to_array()
}

fn page_to_rgba8(page: &blam_radiosity::raster::Page) -> (u32, u32, Vec<u8>) {
    let mut rgba = Vec::with_capacity(page.width * page.height * 4);
    for px in &page.rgb {
        rgba.push((px[0].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
        rgba.push((px[1].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
        rgba.push((px[2].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
        rgba.push(255);
    }
    (page.width as u32, page.height as u32, rgba)
}

#[derive(Clone)]
pub struct CachedTri {
    pub p: [[f32; 3]; 3],
    pub n: [[f32; 3]; 3],
    pub uv1: [[f32; 2]; 3],
    pub page: usize,
}

#[derive(Clone)]
pub struct CachedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone)]
pub struct CachedRadiosity {
    pub tris: Vec<CachedTri>,
    pub total: Vec<CachedPage>,
    pub sun: Vec<CachedPage>,
    pub ambient: Vec<CachedPage>,
    pub potential: Vec<CachedPage>,
}

#[derive(Default)]
pub struct RadiosityPreviewCache(pub Mutex<Option<CachedRadiosity>>);

#[derive(Debug, Clone, Serialize)]
pub struct RadiosityPreviewReport {
    pub channel: String,
    pub triangles: usize,
    pub pages: usize,
}

/// Upload cached lightmap pages and solved triangles into a pure-Rust `blam-viewport`.
pub fn load_radiosity_channel_into_viewport(
    vp: &mut Viewport,
    cached: &CachedRadiosity,
    channel: &str,
) -> Result<RadiosityPreviewReport, String> {
    let pages = match channel {
        "sun" if !cached.sun.is_empty() => &cached.sun,
        "ambient" if !cached.ambient.is_empty() => &cached.ambient,
        "potential" if !cached.potential.is_empty() => &cached.potential,
        _ => &cached.total,
    };
    if pages.is_empty() {
        return Err("no lightmap pages available for preview".into());
    }

    vp.scene = Scene::new();
    vp.scene.render_mode = RenderMode::Visuals;
    vp.scene.textured = true;
    vp.scene.atmosphere.sky_enabled = true;
    vp.scene.atmosphere.fog_enabled = false;

    let mut mat_ids = Vec::with_capacity(pages.len());
    for pg in pages {
        let tex_id = vp
            .scene
            .add_texture(TextureData::srgb(pg.width, pg.height, pg.rgba.clone()));
        let mat_id = vp.scene.add_material(PbrMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            albedo_tex: Some(tex_id),
            roughness: 1.0,
            metallic: 0.0,
            ..Default::default()
        });
        mat_ids.push((tex_id, mat_id));
    }

    let mut by_page: HashMap<usize, Vec<&CachedTri>> = HashMap::new();
    for t in &cached.tris {
        by_page.entry(t.page).or_default().push(t);
    }

    let mut coll_pos_flat: Vec<f32> = Vec::new();
    let mut coll_indices: Vec<u32> = Vec::new();
    let mut coll_flags: Vec<u32> = Vec::new();
    let mut tri_count = 0usize;

    let mut page_keys: Vec<usize> = by_page.keys().copied().collect();
    page_keys.sort_unstable();
    for page_idx in page_keys {
        let Some(&(tex_id, mat_id)) = mat_ids.get(page_idx) else {
            continue;
        };
        let tris = &by_page[&page_idx];
        let mut vertices = Vec::with_capacity(tris.len() * 3);
        let mut indices = Vec::with_capacity(tris.len() * 3);
        for tri in tris {
            let base = vertices.len() as u32;
            let c_base = (coll_pos_flat.len() / 3) as u32;
            for k in 0..3 {
                vertices.push(MeshVertex::simple(
                    tri.p[k],
                    tri.n[k],
                    tri.uv1[k],
                    [1.0, 1.0, 1.0, 1.0],
                ));
                coll_pos_flat.extend_from_slice(&tri.p[k]);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2]);
            coll_indices.extend_from_slice(&[c_base, c_base + 1, c_base + 2]);
            coll_flags.push(0);
            tri_count += 1;
        }
        compute_tangents(&mut vertices, &indices);
        let (bmin, bmax) = MeshData::compute_bounds(&vertices);
        let mut sub = MeshSubmesh::simple(
            0,
            indices.len() as u32,
            Some(tex_id),
            [1.0, 1.0, 1.0, 1.0],
            INST_FLAG_TEXTURED | INST_FLAG_UNLIT,
        );
        sub.material = Some(mat_id);
        let mesh_id = vp.scene.add_mesh(MeshData {
            vertices,
            indices,
            submeshes: vec![sub],
            bounds_min: bmin,
            bounds_max: bmax,
        });
        vp.scene.model_render_draws.push(DrawCall {
            mesh_id,
            instances: vec![MeshInstance::new(
                Mat4::IDENTITY,
                [1.0, 1.0, 1.0, 1.0],
                PICK_NONE,
                INST_FLAG_TEXTURED | INST_FLAG_UNLIT,
            )],
        });
    }

    vp.collision = blam_viewport::CollisionWorld::default();
    if !coll_indices.is_empty() {
        vp.collision.world_meshes.push(CollisionDef::from_buffers(
            &coll_pos_flat,
            coll_indices,
            coll_flags,
        ));
    }
    vp.frame_scene();

    Ok(RadiosityPreviewReport {
        channel: channel.to_string(),
        triangles: tri_count,
        pages: pages.len(),
    })
}

/// Load a converted/staged map's `bsp/bsp_0.gltf` and lightmap PNGs directly
/// into `blam-viewport` for instant 3D baked-lightmap inspection.
pub fn load_staging_lightmap_into_viewport(
    vp: &mut Viewport,
    staging_dir: &Path,
) -> Result<RadiosityPreviewReport, String> {
    let gltf_path = staging_dir.join("bsp").join("bsp_0.gltf");
    let scene_path = if gltf_path.is_file() {
        gltf_path
    } else {
        staging_dir.join("scene.gltf")
    };
    if !scene_path.is_file() {
        return Err(format!(
            "no bsp/bsp_0.gltf or scene.gltf found in {}",
            staging_dir.display()
        ));
    }
    let gltf_scene = blam_radiosity::gltf::Scene::load(&scene_path)?;
    let staging = blam_radiosity::staging::Staging::load(staging_dir)?;

    let mut page_images: Vec<CachedPage> = Vec::with_capacity(staging.pages.len().max(1));
    for name in &staging.pages {
        let img_path = staging_dir.join("textures").join(name);
        if img_path.is_file() {
            if let Ok(img) = blam_radiosity::staging::Image::load(&img_path) {
                let mut rgba = Vec::with_capacity(img.width * img.height * 4);
                for px in &img.rgb {
                    rgba.push((px[0].clamp(0.0, 1.0) * 255.0) as u8);
                    rgba.push((px[1].clamp(0.0, 1.0) * 255.0) as u8);
                    rgba.push((px[2].clamp(0.0, 1.0) * 255.0) as u8);
                    rgba.push(255);
                }
                page_images.push(CachedPage {
                    width: img.width as u32,
                    height: img.height as u32,
                    rgba,
                });
                continue;
            }
        }
        page_images.push(CachedPage {
            width: 4,
            height: 4,
            rgba: vec![200, 200, 200, 255].repeat(16),
        });
    }
    if page_images.is_empty() {
        page_images.push(CachedPage {
            width: 4,
            height: 4,
            rgba: vec![215, 215, 215, 255].repeat(16),
        });
    }

    let mut tris = Vec::with_capacity(gltf_scene.tris.len());
    for tri in &gltf_scene.tris {
        let page = tri.page.unwrap_or(0).min(page_images.len() - 1);
        let uv1 = tri.uv1.unwrap_or(tri.uv0);
        tris.push(CachedTri {
            p: [
                gltf_m_to_halo_wu(tri.p[0]),
                gltf_m_to_halo_wu(tri.p[1]),
                gltf_m_to_halo_wu(tri.p[2]),
            ],
            n: [
                gltf_norm_to_halo(tri.n[0]),
                gltf_norm_to_halo(tri.n[1]),
                gltf_norm_to_halo(tri.n[2]),
            ],
            uv1,
            page,
        });
    }

    let cached = CachedRadiosity {
        tris,
        total: page_images,
        sun: Vec::new(),
        ambient: Vec::new(),
        potential: Vec::new(),
    };
    load_radiosity_channel_into_viewport(vp, &cached, "staged")
}

#[tauri::command]
pub fn viewport_open_radiosity_preview(
    id: String,
    channel: String,
    rad_cache: State<'_, RadiosityPreviewCache>,
    viewports: State<'_, ViewportManager>,
) -> Result<RadiosityPreviewReport, String> {
    let guard = rad_cache.0.lock().map_err(|e| e.to_string())?;
    let cached = guard
        .as_ref()
        .ok_or("run a radiosity bake first to preview its solved 3D lightmaps")?;
    viewports.replace_session(&id, |s| {
        load_radiosity_channel_into_viewport(&mut s.vp, cached, &channel)
    })
}

#[tauri::command]
pub fn radiosity_preview_staging(
    id: String,
    staging_dir: String,
    viewports: State<'_, ViewportManager>,
) -> Result<RadiosityPreviewReport, String> {
    let dir = Path::new(&staging_dir);
    viewports.replace_session(&id, |s| load_staging_lightmap_into_viewport(&mut s.vp, dir))
}

#[tauri::command]
pub async fn radiosity_solve(
    staging_dir: String,
    scene: String,
    scale: usize,
    use_gpu: bool,
    app: tauri::AppHandle,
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
                    let (_, _, rgba) = page_to_rgba8(page);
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

        let to_pages = |src: &[blam_radiosity::raster::Page]| -> Vec<CachedPage> {
            src.iter()
                .map(|pg| {
                    let (width, height, rgba) = page_to_rgba8(pg);
                    CachedPage { width, height, rgba }
                })
                .collect()
        };
        let mut tris = Vec::with_capacity(solved.detail.elements.len());
        let verts = &solved.detail.pool.vertices;
        let mats = &solved.detail.materials;
        for elem in &solved.detail.elements {
            let Some(mat) = mats.get(elem.material as usize) else { continue };
            let v = elem.patch.v;
            let (Some(v0), Some(v1), Some(v2)) = (
                verts.get(v[0] as usize),
                verts.get(v[1] as usize),
                verts.get(v[2] as usize),
            ) else {
                continue;
            };
            tris.push(CachedTri {
                p: [
                    gltf_m_to_halo_wu(v0.p),
                    gltf_m_to_halo_wu(v1.p),
                    gltf_m_to_halo_wu(v2.p),
                ],
                n: [
                    gltf_norm_to_halo(v0.n),
                    gltf_norm_to_halo(v1.n),
                    gltf_norm_to_halo(v2.n),
                ],
                uv1: elem.patch.uv1,
                page: mat.page,
            });
        }
        let cached = CachedRadiosity {
            tris,
            total: to_pages(&solved.pages),
            sun: to_pages(&solved.sun_pages),
            ambient: to_pages(&solved.ambient_pages),
            potential: to_pages(&solved.potential_pages),
        };
        let preview_cache = app.state::<RadiosityPreviewCache>();
        if let Ok(mut guard) = preview_cache.0.lock() {
            *guard = Some(cached);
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
