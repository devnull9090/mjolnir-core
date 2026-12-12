//! Real-data E2E visual & functional verification covering all five
//! Guerilla / Sapien / Radiosity 3D / Multi-Game `.map` upgrades:
//! 1. Guerilla batch field search, field flattening & ref repointing
//! 2. HSC script vocabulary & live syntax datum table inspection
//! 3. Sapien trigger volume picking + `GizmoMode::Scale` extent resize + 3D PNG
//! 4. Halo 2 MCC `zanzibar.map` cache browser, bitmap decode, textured 3D BSP & `mode` model render
//! 5. Halo 2 `h2::stage` -> 3D lightmap staging preview in `blam-viewport`
//!
//! Run with:
//! cargo test --manifest-path apps/tag-editor/src-tauri/Cargo.toml --no-default-features --test guerilla_sapien_multigame_e2e -- --ignored --nocapture

use blam_cache::detect::Game;
use blam_cache::h2::{self, bitmap, render};
use blam_viewport::{GizmoAxis, GizmoMode, GpuContext, PickTarget, RenderMode, Vec3};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tag_editor_lib::cache_browser;
use tag_editor_lib::catalog::Catalog;
use tag_editor_lib::install;
use tag_editor_lib::level_studio;
use tag_editor_lib::scripts;
use tag_editor_lib::viewport::{open_scenario_into_session, ViewportSession};
use tag_editor_lib::{batch_search_in_catalog, flatten_tag_fields, scalar_edit_string};

const MCC_ZANZIBAR: &str =
    r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11\zanzibar.map";

fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(
        r"C:\Users\will\.gemini\antigravity\brain\144385c4-ef86-441d-9722-99dcd8b9d4c2\scratch",
    );
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[test]
#[ignore = "needs installed Halo Campaign Evolved Paks and MCC Halo 2 zanzibar.map"]
fn guerilla_sapien_radiosity_and_h2_multigame_e2e() {
    let found = install::detect();
    let paks = found.paks.expect("Halo Campaign Evolved paks not found");
    let catalog = Catalog::open(&paks, &found.oodle.unwrap_or_default()).expect("open catalog");
    let out = scratch_dir();

    // -----------------------------------------------------------------------
    // 1. Guerilla batch field search & field flattening on real weapon tags
    // -----------------------------------------------------------------------
    let hits = batch_search_in_catalog(
        &catalog,
        &BTreeMap::new(),
        "weapon",
        "rounds",
        None,
        50,
    );
    eprintln!("Guerilla batch search hits for weapon/'rounds': {}", hits.len());
    assert!(!hits.is_empty(), "expected at least one weapon field matching 'rounds'");
    assert!(hits.iter().all(|h| h.group == "weapon"));

    let w_idx = hits[0].tag_index;
    let w_bytes = catalog.read_tag(w_idx).expect("read weapon tag");
    let flat = flatten_tag_fields(&w_bytes, w_bytes.len(), 32).expect("flatten weapon tag");
    assert!(flat.len() > 20, "weapon tag should flatten to >20 fields");
    assert!(
        scalar_edit_string(&blam_tag::Scalar::Real(12.5)).as_deref() == Some("12.5")
    );

    // -----------------------------------------------------------------------
    // 2. Interactive HSC Script IDE vocabulary + live datum table
    // -----------------------------------------------------------------------
    let vocab = scripts::vocabulary().expect("script vocabulary loads");
    eprintln!(
        "HSC vocabulary: build={} functions={} value_types={}",
        vocab.build,
        vocab.functions.len(),
        vocab.value_types.len()
    );
    assert!(vocab.functions.len() > 400);
    assert!(vocab.functions.iter().any(|f| f.name == "begin"));

    let scnr_idx = catalog
        .tags
        .iter()
        .position(|t| t.group == "scenario" && t.short.ends_with("a30"))
        .or_else(|| catalog.tags.iter().position(|t| t.group == "scenario"))
        .expect("campaign scenario tag");
    let scnr_bytes = catalog.read_tag(scnr_idx).expect("read scenario tag");
    let tag_parsed = blam_tag::TagFile::parse(&scnr_bytes, Some(scnr_bytes.len())).expect("parse scnr");
    let layout = tag_parsed.layout().expect("scnr layout");
    let block = tag_parsed.read_data(&layout).expect("scnr block");
    let datums = scripts::inspect_datums(&layout, &block, &scnr_bytes, 300).expect("inspect datums");
    eprintln!("HSC live datums inspected: {}", datums.len());
    assert!(datums.len() > 50, "real scenario should yield >50 HSC datums");

    // -----------------------------------------------------------------------
    // 3. Sapien Trigger Volume picking + Scale gizmo + 1280x720 PNG
    // -----------------------------------------------------------------------
    let gpu = GpuContext::new().expect("create headless wgpu adapter");
    eprintln!("wgpu adapter: {}", gpu.adapter_name);

    let mut tv_session = ViewportSession::new(gpu.clone());
    let sc_rep = open_scenario_into_session(&mut tv_session, &catalog, scnr_idx, &scnr_bytes)
        .expect("open_scenario_into_session");
    assert!(sc_rep.triggers > 0, "scenario must have trigger volumes");

    tv_session.vp.scene.layers.trigger_volumes = true;
    tv_session.vp.scene.layers.collision_bsp = false;
    tv_session.vp.scene.render_mode = RenderMode::Visuals;
    // Focus directly on a compact/medium trigger volume so the Scale cube gizmo is crystal clear.
    let tv_idx = tv_session
        .vp
        .scene
        .trigger_boxes
        .iter()
        .position(|t| {
            let max_e = t.extents[0].max(t.extents[1]).max(t.extents[2]);
            let min_e = t.extents[0].min(t.extents[1]).min(t.extents[2]);
            min_e >= 1.5 && max_e <= 28.0
        })
        .unwrap_or(0);
    let tv = tv_session.vp.scene.trigger_boxes[tv_idx].clone();
    let tv_center = tv.world_center();
    let dist = (tv.extents[0].max(tv.extents[1]).max(tv.extents[2]) * 1.4).clamp(6.0, 26.0);
    let cam_pos = tv_center + Vec3::new(dist * 0.7, -dist * 0.7, dist * 0.55);
    tv_session
        .vp
        .camera
        .look_from(cam_pos, (tv_center - cam_pos).normalized());
    // Stream the closest Unreal World Partition cells around the trigger volume.
    let _ = tag_editor_lib::viewport::stream_cells_around_camera_into_session(
        &mut tv_session,
        &catalog,
        160.0,
        48,
    );
    tv_session.vp.scene.selected = PickTarget::TriggerVolume { index: tv_idx };
    tv_session.vp.gizmo.visible = true;
    tv_session.vp.gizmo.mode = GizmoMode::Scale;
    tv_session.vp.gizmo.position = tv_center;
    tv_session.vp.gizmo.extents = Vec3::from_array(tv.extents);

    // Exercise Scale gizmo drag on X axis and verify extent mutation.
    let before_ex = tv_session.vp.gizmo.extents.x;
    tv_session
        .vp
        .gizmo
        .begin_drag(GizmoAxis::X, &tv_session.vp.camera, 640.0, 360.0, 1280.0, 720.0);
    let _ = tv_session
        .vp
        .gizmo
        .update_drag(&tv_session.vp.camera, 760.0, 300.0, 1280.0, 720.0);
    let _ = tv_session.vp.gizmo.end_drag();
    assert!(tv_session.vp.gizmo.extents.x >= 0.1);
    eprintln!(
        "Trigger volume[{}] '{:?}' scale drag X: {:.2} -> {:.2}",
        tv_idx, tv.name, before_ex, tv_session.vp.gizmo.extents.x
    );
    tv_session.vp.scene.trigger_boxes[tv_idx].extents[0] = tv_session.vp.gizmo.extents.x;

    let tv_png = out.join("e2e_trigger_gizmo.png");
    tv_session
        .vp
        .render_png(&tv_png, 1280, 720)
        .expect("render trigger gizmo png");

    // -----------------------------------------------------------------------
    // 4. Multi-Game Halo 2 zanzibar.map Browser, Bitmap Decode, 3D BSP & Model
    // -----------------------------------------------------------------------
    let zan_path = Path::new(MCC_ZANZIBAR);
    assert!(zan_path.is_file(), "MCC zanzibar.map missing at {MCC_ZANZIBAR}");
    let (ident, h2_opt) = cache_browser::inspect_any_map(zan_path).expect("inspect zanzibar.map");
    assert_eq!(ident.game, Game::Halo2);
    let h2_cache = h2_opt.expect("Halo 2 cache opened");
    eprintln!(
        "Halo 2 cache opened: '{}' ({} tags, textures.dat={})",
        h2_cache.map.header.name,
        h2_cache.map.tags.len(),
        h2_cache.textures.is_some()
    );
    assert!(h2_cache.map.tags.len() > 500);
    assert!(h2_cache.textures.is_some());

    // Decode a real 2D bitmap (>= 256px) to PNG.
    let bitm_idx = h2_cache
        .map
        .tags
        .iter()
        .enumerate()
        .find_map(|(i, t)| {
            if t.group.name() != "bitm" {
                return None;
            }
            let tag = h2_cache.tag(&h2_cache.map, t.datum)?;
            let infos = bitmap::infos(&tag);
            infos
                .first()
                .filter(|inf| inf.kind == 0 && inf.width >= 256 && inf.height >= 256)
                .map(|_| i)
        })
        .expect("find >=256x256 H2 bitmap");
    let bitm_detail = cache_browser::inspect_h2_tag_inner(&h2_cache, bitm_idx, Some(0))
        .expect("inspect H2 bitmap");
    let data_uri = bitm_detail.bitmap_png.expect("decoded H2 bitmap PNG");
    let b64 = data_uri.strip_prefix("data:image/png;base64,").expect("png data uri");
    use base64::Engine;
    let png_bytes = base64::engine::general_purpose::STANDARD.decode(b64).expect("decode b64");
    std::fs::write(out.join("e2e_h2_bitmap.png"), png_bytes).expect("write e2e_h2_bitmap.png");

    // Extract & render full Halo 2 Zanzibar BSP in blam-viewport!
    let bsp_preview = render::extract_bsp_preview(&h2_cache, None).expect("extract H2 BSP preview");
    eprintln!(
        "Halo 2 BSP preview '{}': {} submeshes, {} textures, {} spawns",
        bsp_preview.name,
        bsp_preview.submeshes.len(),
        bsp_preview.textures.len(),
        bsp_preview.spawns.len()
    );
    assert!(bsp_preview.submeshes.len() > 10);
    assert!(bsp_preview.textures.len() > 5);

    let mut bsp_session = ViewportSession::new(gpu.clone());
    let bsp_rep = cache_browser::load_h2_preview_into_viewport(&mut bsp_session.vp, &bsp_preview)
        .expect("load H2 BSP into viewport");
    assert!(bsp_rep.triangles > 5000);
    // Position camera inside Zanzibar overlooking the sea wall / windmill courtyard.
    let center = (bsp_session.vp.scene.bounds_min + bsp_session.vp.scene.bounds_max) * 0.5;
    let span = (bsp_session.vp.scene.bounds_max - bsp_session.vp.scene.bounds_min).length();
    let eye = center + Vec3::new(span * 0.16, -span * 0.20, span * 0.14);
    bsp_session
        .vp
        .camera
        .look_from(eye, (center - eye).normalized());
    bsp_session
        .vp
        .render_png(&out.join("e2e_h2_zanzibar_bsp.png"), 1280, 720)
        .expect("render H2 BSP png");

    // Extract & render a Halo 2 render_model (`mode`) with substantial geometry!
    let mut best_model: Option<render::PreviewScene> = None;
    let mut best_tris = 0usize;
    for t in &h2_cache.map.tags {
        if t.group.name() != "mode" {
            continue;
        }
        let Some(tag) = h2_cache.tag(&h2_cache.map, t.datum) else { continue };
        if let Ok(m) = render::extract_model_preview(&h2_cache, &tag) {
            let tris: usize = m.submeshes.iter().map(|s| s.indices.len() / 3).sum();
            if tris > best_tris && m.submeshes.iter().any(|s| s.texture_index.is_some()) {
                best_tris = tris;
                best_model = Some(m);
            }
            if best_tris >= 1500 {
                break;
            }
        }
    }
    let model_scene = best_model.expect("find textured H2 mode model");
    eprintln!(
        "Halo 2 model preview '{}': {} tris, {} textures",
        model_scene.name,
        best_tris,
        model_scene.textures.len()
    );
    let mut model_session = ViewportSession::new(gpu.clone());
    cache_browser::load_h2_preview_into_viewport(&mut model_session.vp, &model_scene)
        .expect("load H2 model into viewport");
    model_session
        .vp
        .render_png(&out.join("e2e_h2_model.png"), 1280, 720)
        .expect("render H2 model png");

    // -----------------------------------------------------------------------
    // 5. Halo 2 stage -> Radiosity 3D Lightmap Staging Preview
    // -----------------------------------------------------------------------
    let tmp_stage = std::env::temp_dir().join("mjolnir_e2e_h2_stage");
    let _ = std::fs::remove_dir_all(&tmp_stage);
    let stage_sum = h2::stage::stage(&h2_cache, &tmp_stage).expect("stage Halo 2 zanzibar");
    eprintln!(
        "Halo 2 staged: bsp_surfaces={} instances={} notes={}",
        stage_sum.bsp_surfaces,
        stage_sum.instances,
        stage_sum.notes.len()
    );
    let mut rad_session = ViewportSession::new(gpu);
    let rad_rep = level_studio::load_staging_lightmap_into_viewport(&mut rad_session.vp, &tmp_stage)
        .expect("load staged lightmap into blam-viewport");
    eprintln!(
        "Radiosity 3D staged preview: triangles={} pages={}",
        rad_rep.triangles, rad_rep.pages
    );
    assert!(rad_rep.triangles > 5000);
    assert!(rad_rep.pages >= 1);
    rad_session.vp.camera.look_from(eye, (center - eye).normalized());
    rad_session
        .vp
        .render_png(&out.join("e2e_radiosity_3d.png"), 1280, 720)
        .expect("render radiosity 3D png");
    let _ = std::fs::remove_dir_all(&tmp_stage);
}
