//! Multi-game `.map` cache explorer, Halo 2 3D BSP/model preview in
//! `blam-viewport`, bitmap/sound decoding, and one-click `h2::stage` conversion.

use crate::viewport::ViewportManager;
use blam_cache::detect;
use blam_cache::h2::{self, bitmap, render::PreviewScene, sound};
use blam_viewport::{
    compute_tangents, CollisionDef, CollisionWorld, DrawCall, Mat4, MeshData, MeshInstance,
    MeshSubmesh, MeshVertex, PbrMaterial, RenderMode, Scene, TextureData, Viewport,
    INST_FLAG_ALPHA_MASK, INST_FLAG_TEXTURED, PICK_NONE,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;
use tauri::State;

#[derive(Default)]
pub struct CacheBrowserState(pub Mutex<HashMap<String, h2::Cache>>);

#[derive(Debug, Clone, Serialize)]
pub struct CacheGroupCount {
    pub group: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheTagRow {
    pub index: usize,
    pub group: String,
    pub name: String,
    pub datum: u32,
    pub size: u32,
    pub shared: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheOpenView {
    pub path: String,
    pub game: String,
    pub title: String,
    pub build: String,
    pub scenario_name: String,
    pub map_name: String,
    pub stager: Option<String>,
    pub can_preview_3d: bool,
    pub can_stage: bool,
    pub has_textures_dat: bool,
    pub tag_count: usize,
    pub groups: Vec<CacheGroupCount>,
    pub tags: Vec<CacheTagRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct H2BitmapSubmapInfo {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub kind: u16,
    pub format: String,
    pub mipmaps: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct H2TagDetail {
    pub index: usize,
    pub group: String,
    pub name: String,
    pub datum: u32,
    pub size: u32,
    pub resident_file: String,
    pub can_preview_3d: bool,
    pub bitmaps: Vec<H2BitmapSubmapInfo>,
    pub bitmap_png: Option<String>,
    pub sound_codec: Option<String>,
    pub sound_rate: Option<u32>,
    pub sound_channels: Option<u16>,
    pub sound_audio_uri: Option<String>,
    pub hex_preview: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct H2PreviewReport {
    pub name: String,
    pub submeshes: usize,
    pub triangles: usize,
    pub textures: usize,
    pub spawns: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct H2StageReport {
    pub output_dir: String,
    pub bsp_surfaces: usize,
    pub instance_surfaces: usize,
    pub instances: usize,
    pub placements: usize,
    pub notes: Vec<String>,
}

fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())?;
    drop(w);
    Ok(bytes)
}

fn format_hex_dump(bytes: &[u8], max_bytes: usize) -> String {
    let mut out = String::new();
    for (row, chunk) in bytes.iter().take(max_bytes).collect::<Vec<_>>().chunks(16).enumerate() {
        let hex: String = chunk
            .iter()
            .map(|b| format!("{:02x}", **b))
            .collect::<Vec<_>>()
            .join(" ");
        let ascii: String = chunk
            .iter()
            .map(|&&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '.' })
            .collect();
        out.push_str(&format!("{:04x}: {:<47}  {}\n", row * 16, hex, ascii));
    }
    out
}

pub fn inspect_any_map(path: &Path) -> Result<(detect::Identity, Option<h2::Cache>), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    use std::io::Read;
    let mut header = vec![0u8; 4096.min(meta.len() as usize)];
    f.read_exact(&mut header)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let ident = detect::identify(&header, meta.len()).map_err(|e| format!("{e:?}"))?;
    let h2_cache = if ident.game == detect::Game::Halo2 {
        Some(h2::Cache::open(path, None).map_err(|e| format!("{e}"))?)
    } else {
        None
    };
    Ok((ident, h2_cache))
}

fn build_open_view(path: String, ident: &detect::Identity, h2: Option<&h2::Cache>) -> CacheOpenView {
    let mut group_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut tags = Vec::new();
    let mut map_name = ident.scenario.clone().unwrap_or_default();
    let mut scenario_name = map_name.clone();
    let mut has_textures_dat = false;
    let mut can_preview_3d = false;
    let mut can_stage = false;

    if let Some(c) = h2 {
        map_name = c.map.header.name.clone();
        scenario_name = c.map.header.scenario.clone();
        has_textures_dat = c.textures.is_some();
        can_preview_3d = true;
        can_stage = true;
        for (i, t) in c.map.tags.iter().enumerate() {
            let g = t.group.name();
            *group_counts.entry(g.clone()).or_insert(0) += 1;
            tags.push(CacheTagRow {
                index: i,
                group: g,
                name: t.name.clone(),
                datum: t.datum,
                size: t.size,
                shared: t.address.is_none(),
            });
        }
    }

    let groups: Vec<CacheGroupCount> = group_counts
        .into_iter()
        .map(|(group, count)| CacheGroupCount { group, count })
        .collect();

    CacheOpenView {
        path,
        game: ident.game.slug().to_string(),
        title: ident.game.title().to_string(),
        build: ident.build.slug().to_string(),
        scenario_name,
        map_name,
        stager: ident.stager().map(str::to_string),
        can_preview_3d,
        can_stage,
        has_textures_dat,
        tag_count: tags.len(),
        groups,
        tags,
    }
}

pub fn inspect_h2_tag_inner(
    cache: &h2::Cache,
    tag_index: usize,
    sub_index: Option<usize>,
) -> Result<H2TagDetail, String> {
    let entry = cache
        .map
        .tags
        .get(tag_index)
        .ok_or("tag index out of range")?;
    let group = entry.group.name();
    let tag = cache
        .tag(&cache.map, entry.datum)
        .ok_or_else(|| format!("{} tag data is not resident in cache or shared.map", entry.name))?;
    let resident_file = tag
        .file
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("map")
        .to_string();

    let slice_start = tag.root.at;
    let slice_len = (entry.size as usize).clamp(64, 512);
    let raw_end = slice_start.saturating_add(slice_len).min(tag.file.data.len());
    let hex_slice = tag.file.data.get(slice_start..raw_end).unwrap_or(&[]);
    let hex_preview = format_hex_dump(hex_slice, 512);

    let mut bitmaps = Vec::new();
    let mut bitmap_png = None;
    let mut note = None;
    if group == "bitm" {
        let infos = bitmap::infos(&tag);
        for (i, inf) in infos.iter().enumerate() {
            bitmaps.push(H2BitmapSubmapInfo {
                index: i,
                width: inf.width,
                height: inf.height,
                depth: inf.depth,
                kind: inf.kind,
                format: bitmap::format_name(inf.format).to_string(),
                mipmaps: inf.mipmaps,
            });
        }
        if let Some(tex_path) = cache.textures.as_ref() {
            if let Some(inf) = infos.get(sub_index.unwrap_or(0)).or_else(|| infos.first()) {
                match bitmap::read_entry(tex_path, inf.offset, inf.size)
                    .and_then(|raw| {
                        if inf.kind == 2 {
                            bitmap::decode_cube(inf, &raw)
                        } else {
                            bitmap::decode(inf, &raw)
                        }
                    }) {
                    Ok(imgs) => {
                        if let Some(top) = imgs.first() {
                            if let Ok(png) = encode_png_rgba(top.width, top.height, &top.rgba) {
                                use base64::Engine;
                                bitmap_png = Some(format!(
                                    "data:image/png;base64,{}",
                                    base64::engine::general_purpose::STANDARD.encode(&png)
                                ));
                            }
                        }
                    }
                    Err(e) => note = Some(format!("bitmap decode: {e}")),
                }
            }
        } else {
            note = Some("textures.dat not found beside this .map".into());
        }
    }

    let (mut sound_codec, mut sound_rate, mut sound_channels, mut sound_audio_uri) =
        (None, None, None, None);
    if group == "snd!" {
        match sound::decode_preview(cache, &tag) {
            Ok(sp) => {
                use base64::Engine;
                sound_codec = Some(sp.codec);
                sound_rate = Some(sp.sample_rate);
                sound_channels = Some(sp.channels);
                sound_audio_uri = Some(format!(
                    "data:{};base64,{}",
                    sp.mime,
                    base64::engine::general_purpose::STANDARD.encode(&sp.bytes)
                ));
            }
            Err(e) => note = Some(format!("sound decode: {e}")),
        }
    }

    Ok(H2TagDetail {
        index: tag_index,
        group: group.clone(),
        name: entry.name.clone(),
        datum: entry.datum,
        size: entry.size,
        resident_file,
        can_preview_3d: matches!(group.as_str(), "sbsp" | "mode" | "scnr"),
        bitmaps,
        bitmap_png,
        sound_codec,
        sound_rate,
        sound_channels,
        sound_audio_uri,
        hex_preview,
        note,
    })
}

/// Upload a Halo 2 extracted `PreviewScene` into a pure-Rust `blam-viewport`.
pub fn load_h2_preview_into_viewport(
    vp: &mut Viewport,
    preview: &PreviewScene,
) -> Result<H2PreviewReport, String> {
    vp.scene = Scene::new();
    vp.scene.render_mode = RenderMode::Visuals;
    vp.scene.textured = true;
    vp.scene.layers.player_starts = true;
    vp.scene.atmosphere.sky_enabled = true;
    vp.scene.atmosphere.shadows_enabled = true;

    let mut tex_ids = Vec::with_capacity(preview.textures.len());
    for tex in &preview.textures {
        let tid = vp
            .scene
            .add_texture(TextureData::srgb(tex.width, tex.height, tex.rgba.clone()));
        tex_ids.push(tid);
    }

    let mut coll_pos_flat = Vec::new();
    let mut coll_indices = Vec::new();
    let mut coll_flags = Vec::new();
    let mut total_tris = 0usize;

    for sm in &preview.submeshes {
        if sm.indices.is_empty() {
            continue;
        }
        let albedo_tex = sm.texture_index.and_then(|i| tex_ids.get(i).copied());
        let mut base_color = sm.base_color;
        if sm.transparent {
            base_color[3] = 0.45;
        }
        let mat_id = vp.scene.add_material(PbrMaterial {
            base_color,
            albedo_tex,
            roughness: 0.72,
            metallic: 0.05,
            alpha_cutoff: if sm.alpha_tested { 0.4 } else { 0.0 },
            two_sided: sm.alpha_tested || sm.transparent,
            ..Default::default()
        });

        let c_base = (coll_pos_flat.len() / 3) as u32;
        let mut vertices = Vec::with_capacity(sm.positions.len());
        for i in 0..sm.positions.len() {
            let p = sm.positions[i];
            let n = sm.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]);
            let uv = sm.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            vertices.push(MeshVertex::simple(p, n, uv, [1.0, 1.0, 1.0, 1.0]));
            coll_pos_flat.extend_from_slice(&p);
        }
        for tri in sm.indices.chunks_exact(3) {
            coll_indices.extend_from_slice(&[c_base + tri[0], c_base + tri[1], c_base + tri[2]]);
            coll_flags.push(0);
            total_tris += 1;
        }

        let mut indices = sm.indices.clone();
        compute_tangents(&mut vertices, &indices);
        let (bmin, bmax) = MeshData::compute_bounds(&vertices);
        let mut flags = INST_FLAG_TEXTURED;
        if sm.alpha_tested {
            flags |= INST_FLAG_ALPHA_MASK;
        }
        let mut sub = MeshSubmesh::simple(0, indices.len() as u32, albedo_tex, base_color, flags);
        sub.material = Some(mat_id);
        let mesh_id = vp.scene.add_mesh(MeshData {
            vertices,
            indices: std::mem::take(&mut indices),
            submeshes: vec![sub],
            bounds_min: bmin,
            bounds_max: bmax,
        });
        vp.scene.model_render_draws.push(DrawCall {
            mesh_id,
            instances: vec![MeshInstance::new(Mat4::IDENTITY, base_color, PICK_NONE, flags)],
        });
    }

    vp.collision = CollisionWorld::default();
    if !coll_indices.is_empty() {
        vp.collision.world_meshes.push(CollisionDef::from_buffers(
            &coll_pos_flat,
            coll_indices,
            coll_flags,
        ));
    }
    for sp in &preview.spawns {
        vp.scene.player_starts.push((*sp, 0.0));
    }
    vp.frame_scene();

    Ok(H2PreviewReport {
        name: preview.name.clone(),
        submeshes: preview.submeshes.len(),
        triangles: total_tris,
        textures: preview.textures.len(),
        spawns: preview.spawns.len(),
    })
}

#[tauri::command]
pub fn cache_open_map(
    path: String,
    browser: State<'_, CacheBrowserState>,
) -> Result<CacheOpenView, String> {
    let p = Path::new(&path);
    let (ident, h2_cache) = inspect_any_map(p)?;
    let view = build_open_view(path.clone(), &ident, h2_cache.as_ref());
    if let Some(c) = h2_cache {
        let mut guard = browser.0.lock().map_err(|e| e.to_string())?;
        guard.insert(path, c);
    }
    Ok(view)
}

#[tauri::command]
pub fn cache_inspect_h2_tag(
    map_path: String,
    tag_index: usize,
    sub_index: Option<usize>,
    browser: State<'_, CacheBrowserState>,
) -> Result<H2TagDetail, String> {
    let guard = browser.0.lock().map_err(|e| e.to_string())?;
    let cache = guard
        .get(&map_path)
        .ok_or("open the Halo 2 .map file first")?;
    inspect_h2_tag_inner(cache, tag_index, sub_index)
}

#[tauri::command]
pub fn cache_preview_h2_3d(
    viewport_id: String,
    map_path: String,
    tag_index: Option<usize>,
    browser: State<'_, CacheBrowserState>,
    viewports: State<'_, ViewportManager>,
) -> Result<H2PreviewReport, String> {
    let guard = browser.0.lock().map_err(|e| e.to_string())?;
    let cache = guard
        .get(&map_path)
        .ok_or("open the Halo 2 .map file first")?;
    let preview = match tag_index {
        None => h2::render::extract_bsp_preview(cache, None).map_err(|e| format!("{e}"))?,
        Some(idx) => {
            let entry = cache
                .map
                .tags
                .get(idx)
                .ok_or("tag index out of range")?;
            let group = entry.group.name();
            let tag = cache
                .tag(&cache.map, entry.datum)
                .ok_or_else(|| format!("{} is not resident", entry.name))?;
            match group.as_str() {
                "sbsp" => h2::render::extract_bsp_preview(cache, Some(tag))
                    .map_err(|e| format!("{e}"))?,
                "mode" => h2::render::extract_model_preview(cache, &tag)
                    .map_err(|e| format!("{e}"))?,
                "scnr" => h2::render::extract_bsp_preview(cache, None)
                    .map_err(|e| format!("{e}"))?,
                other => {
                    return Err(format!(
                        "{other} tags do not carry 3D geometry (pick sbsp, mode, or scnr)"
                    ))
                }
            }
        }
    };
    viewports.replace_session(&viewport_id, |s| {
        load_h2_preview_into_viewport(&mut s.vp, &preview)
    })
}

#[tauri::command]
pub async fn cache_stage_h2_map(
    map_path: String,
    output_dir: String,
) -> Result<H2StageReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache = h2::Cache::open(Path::new(&map_path), None).map_err(|e| format!("{e}"))?;
        let out = Path::new(&output_dir);
        let summary = h2::stage::stage(&cache, out).map_err(|e| format!("{e}"))?;
        Ok(H2StageReport {
            output_dir,
            bsp_surfaces: summary.bsp_surfaces,
            instance_surfaces: summary.instance_surfaces,
            instances: summary.instances,
            placements: summary.placements.values().sum(),
            notes: summary.notes,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
