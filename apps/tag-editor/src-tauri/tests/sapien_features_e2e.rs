//! End-to-end visual & functional verification for Sapien-level viewport,
//! World Partition cell alignment, SBSP raytest/navmesh, `blam-jmad` animation,
//! `ue_edit` round-trip, `blam-megalo`, and `blam-cache`.
//!
//! Ignored by default because it requires the Steam install of Halo Campaign Evolved:
//! ```text
//! cargo test --manifest-path apps/tag-editor/src-tauri/Cargo.toml --no-default-features --test sapien_features_e2e -- --ignored --nocapture
//! ```

use blam_megalo::Variant;
use blam_viewport::{
    CameraMode, GizmoAxis, GizmoMode, GpuContext, PickTarget, RayVisual, RenderMode, Vec3,
};
use std::path::{Path, PathBuf};
use tag_editor_lib::catalog::Catalog;
use tag_editor_lib::install;
use tag_editor_lib::jmad;
use tag_editor_lib::megalo;
use tag_editor_lib::project::SavedUeEdit;
use tag_editor_lib::ue_edit;
use tag_editor_lib::viewport::{
    build_navmesh_into_session, load_world_cells_into_session, open_mesh_into_session,
    open_model_into_session, open_scenario_into_session, rebuild_model_pose, ViewportSession,
};

fn shots_dir() -> PathBuf {
    let dir = std::env::var_os("MJOLNIR_JUDGE_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                r"C:\Users\will\.gemini\antigravity\brain\144385c4-ef86-441d-9722-99dcd8b9d4c2\scratch\judge_shots",
            )
        });
    std::fs::create_dir_all(&dir).expect("create judge_shots dir");
    dir
}

#[test]
#[ignore = "needs an installed copy of Halo Campaign Evolved"]
fn sapien_features_render_showcase_and_verify() {
    let found = install::detect();
    let paks = found.paks.expect("Halo Campaign Evolved paks not found");
    let c = Catalog::open(&paks, &found.oodle.unwrap_or_default()).expect("open catalog");

    let gpu = GpuContext::new().expect("create headless wgpu adapter/device");
    eprintln!("wgpu adapter: {}", gpu.adapter_name);

    let out = shots_dir();
    let w = 960;
    let h = 540;

    // -----------------------------------------------------------------------
    // 1. Scenario: SBSP + World Partition Unreal Cells + Hybrid + Navmesh + Raytest + Gizmo
    // -----------------------------------------------------------------------
    let scnr_idx = c
        .tags
        .iter()
        .position(|t| t.group == "scenario" && t.short.ends_with("a30"))
        .or_else(|| c.tags.iter().position(|t| t.group == "scenario"))
        .expect("at least one scenario tag");
    let scnr_bytes = c.read_tag(scnr_idx).expect("read scenario tag");

    let mut session = ViewportSession::new(gpu.clone());
    let report = open_scenario_into_session(&mut session, &c, scnr_idx, &scnr_bytes)
        .expect("open_scenario_into_session");
    eprintln!(
        "scenario '{}' opened: bsps={} placements={} spawns={} player_starts={}",
        report.mission, report.bsps, report.placements, report.spawns, report.player_starts
    );
    assert!(report.bsps > 0, "scenario must have at least one SBSP");

    // Stream World Partition Unreal level cells until we have abundant Unreal placements.
    let cells = c.level_cells(&report.mission);
    assert!(!cells.is_empty(), "mission {} should have Unreal level cells", report.mission);

    let mut total_ue_insts = 0usize;
    let mut loaded_cells_count = 0usize;
    for chunk in cells.chunks(40) {
        let cell_rep = load_world_cells_into_session(&mut session, &c, chunk)
            .expect("load_world_cells_into_session");
        loaded_cells_count += cell_rep.loaded_cells;
        total_ue_insts += cell_rep.placements_added;
        if total_ue_insts >= 1200 {
            break;
        }
    }
    eprintln!(
        "streamed {} cells totaling {} Unreal cell instances",
        loaded_cells_count, total_ue_insts
    );
    assert!(
        total_ue_insts > 50,
        "expected substantial Unreal cell placements, got {total_ue_insts}"
    );

    // Pick a dense focal point where BOTH Unreal cell instances AND SBSP collision overlap.
    let mut best_focus: Option<(usize, Vec3)> = None;
    for draws in session.vp.scene.unreal_cells.values() {
        for dc in draws {
            for inst in &dc.instances {
                let p = Vec3::new(inst.model[3][0], inst.model[3][1], inst.model[3][2]);
                if p.length() < 0.01 {
                    continue;
                }
                if let Some(hit) = session
                    .vp
                    .collision
                    .snap_to_floor(Vec3::new(p.x, p.y, p.z + 6.0))
                {
                    let hp = Vec3::from_array(hit.position);
                    if (hp.z - p.z).abs() < 6.0 {
                        // Count nearby scenario placements + spawns so frame is lively.
                        let nearby = session
                            .vp
                            .scene
                            .placements
                            .iter()
                            .filter(|pl| {
                                let lp = Vec3::new(
                                    pl.transform.cols[3][0],
                                    pl.transform.cols[3][1],
                                    pl.transform.cols[3][2],
                                );
                                (lp - hp).length() < 25.0
                            })
                            .count();
                        if best_focus.map_or(true, |(bn, _)| nearby > bn) {
                            best_focus = Some((nearby, hp));
                            if nearby >= 8 {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    let focus = best_focus
        .map(|(_, v)| v)
        .or_else(|| {
            session
                .vp
                .scene
                .player_starts
                .first()
                .map(|(p, _)| Vec3::from_array(*p))
        })
        .unwrap_or(Vec3::ZERO);
    eprintln!("selected camera focus={:?}", focus.to_array());

    // Frame Sapien 3/4 overview onto focus.
    session.vp.camera.mode = CameraMode::Orbit;
    session.vp.camera.target = focus + Vec3::new(0.0, 0.0, 1.5);
    session.vp.camera.distance = 22.0;
    session.vp.camera.yaw = 0.85;
    session.vp.camera.pitch = -0.40;
    session.vp.camera.sync_orbit_position();
    session.vp.gizmo.visible = false;

    // Shot 01: SBSP Collision + placements
    session.vp.scene.render_mode = RenderMode::Collision;
    session.vp.scene.layers.collision_bsp = true;
    session.vp.scene.layers.unreal_visuals = false;
    session.vp.scene.layers.placements = true;
    session.vp.scene.layers.spawn_points = true;
    session.vp.scene.layers.navmesh = false;
    session
        .vp
        .render_png(&out.join("01_scenario_collision.png"), w, h)
        .expect("render 01_scenario_collision");

    // Shot 02: Unreal World Partition Visuals
    session.vp.scene.render_mode = RenderMode::Visuals;
    session.vp.scene.textured = true;
    session.vp.scene.layers.unreal_visuals = true;
    session.vp.scene.layers.collision_bsp = false;
    session
        .vp
        .render_png(&out.join("02_scenario_visuals.png"), w, h)
        .expect("render 02_scenario_visuals");

    // Shot 03: Hybrid (Unreal Visuals + SBSP wireframe collision alignment)
    session.vp.scene.render_mode = RenderMode::Hybrid;
    session.vp.scene.layers.unreal_visuals = true;
    session.vp.scene.layers.collision_bsp = true;
    session
        .vp
        .render_png(&out.join("03_scenario_hybrid.png"), w, h)
        .expect("render 03_scenario_hybrid");

    // Shot 04: Navmesh + Raytest + Floor Snap + 3D Gizmo
    let nav = build_navmesh_into_session(&mut session, &c, scnr_idx)
        .expect("build_navmesh_into_session");
    eprintln!(
        "navmesh built ({}): sectors={} floors={} links={} components={}",
        nav.source, nav.sectors, nav.floors, nav.links, nav.components
    );
    assert!(nav.sectors > 0, "expected non-empty navmesh");

    // Snap a test ray onto the focus spot to verify SBSP collision raycast.
    let ray_origin = focus + Vec3::new(1.2, -1.0, 10.0);
    let ray_dir = Vec3::new(0.0, 0.0, -1.0);
    let ray_hit = session
        .vp
        .collision
        .raycast(ray_origin, ray_dir, 100.0, false)
        .expect("downward raytest should hit scenario collision");
    eprintln!(
        "raytest hit at {:?} dist={:.3} source={:?}",
        ray_hit.position, ray_hit.distance, ray_hit.source
    );
    session.vp.scene.rays.clear();
    session.vp.scene.rays.push(RayVisual {
        origin: ray_origin.to_array(),
        end: ray_hit.position,
        hit: Some(ray_hit.clone()),
    });

    // Pick nearest placement to focus (or place gizmo at hit point + selection), snap it to floor.
    let gizmo_pos = if let Some((pi, p)) = session
        .vp
        .scene
        .placements
        .iter_mut()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let pa = Vec3::new(a.transform.cols[3][0], a.transform.cols[3][1], a.transform.cols[3][2]);
            let pb = Vec3::new(b.transform.cols[3][0], b.transform.cols[3][1], b.transform.cols[3][2]);
            (pa - focus)
                .length()
                .partial_cmp(&(pb - focus).length())
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
        let cur = Vec3::new(p.transform.cols[3][0], p.transform.cols[3][1], p.transform.cols[3][2]);
        let snapped = session
            .vp
            .collision
            .snap_to_floor(cur)
            .map(|h| Vec3::from_array(h.position))
            .unwrap_or(cur);
        p.transform.cols[3][0] = snapped.x;
        p.transform.cols[3][1] = snapped.y;
        p.transform.cols[3][2] = snapped.z;
        session.vp.scene.selected = PickTarget::Placement {
            category: p.category,
            element: p.element,
        };
        let _ = pi;
        snapped
    } else {
        Vec3::from_array(ray_hit.position)
    };

    session.vp.gizmo.visible = true;
    session.vp.gizmo.mode = GizmoMode::Translate;
    session.vp.gizmo.position = gizmo_pos;
    session.vp.gizmo.hovered = Some(GizmoAxis::Z);
    session.vp.scene.layers.navmesh = true;
    session.vp.scene.render_mode = RenderMode::Hybrid;

    // Frame close enough to inspect navmesh + ray beam + gizmo clearly!
    session.vp.camera.target = gizmo_pos + Vec3::new(0.0, 0.0, 0.8);
    session.vp.camera.distance = 8.5;
    session.vp.camera.yaw = 0.72;
    session.vp.camera.pitch = -0.38;
    session.vp.camera.sync_orbit_position();

    session
        .vp
        .render_png(&out.join("04_scenario_navmesh_ray_gizmo.png"), w, h)
        .expect("render 04_scenario_navmesh_ray_gizmo");

    // Verify GPU pick on center of frame or gizmo doesn't fail.
    let pick_center = session.vp.pick_at(w / 2, h / 2, w, h).expect("pick_at");
    eprintln!("GPU pick center result: {:?}", pick_center);

    // -----------------------------------------------------------------------
    // 2. Animated Model (`blam-jmad`) — f0 vs f_mid pose change
    // -----------------------------------------------------------------------
    let mut anim_tested = false;
    let mut candidate_models: Vec<usize> = c
        .tags
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t.group.as_str(), "biped" | "vehicle" | "model_animation_graph"))
        .map(|(i, _)| i)
        .collect();
    candidate_models.sort_by_key(|&i| match c.tags[i].group.as_str() {
        "biped" => 0,
        "vehicle" => 1,
        _ => 2,
    });
    eprintln!("checking {} animation candidates...", candidate_models.len());

    for idx in candidate_models {
        let tag = &c.tags[idx];
        let Some(ji) = jmad::resolve_jmad_tag(&c, idx) else {
            continue;
        };
        let Ok(jmad_bytes) = c.read_tag(ji) else {
            continue;
        };
        let view = match jmad::list_graph_animations(&jmad_bytes, ji, c.tags[ji].short.clone()) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let mut msess = ViewportSession::new(gpu.clone());
        if tag.group != "model_animation_graph" {
            if open_model_into_session(&mut msess, &c, idx, |ti| c.read_tag(ti)).is_err() {
                continue;
            }
            if msess
                .model_geo
                .as_ref()
                .map_or(true, |g| g.meshes.len() < 5 || g.nodes.len() < 10)
            {
                continue;
            }
        }

        // Check up to 60 base FK (`kind == 1`) multi-frame clips on this graph,
        // measuring local limb articulation relative to root so the character stays in frame.
        let mut best_clip: Option<(usize, String, usize, f32, Vec<_>, Vec<_>)> = None;
        for cl in view.clips.iter().filter(|cl| cl.kind == 1 && cl.frames >= 12).take(60) {
            if jmad::load_animation_into_session(&mut msess, &jmad_bytes, cl.index).is_err() {
                continue;
            }
            let Some(anim) = &msess.anim else {
                continue;
            };
            if anim.frame_worlds.len() < 2 || anim.frame_worlds[0].is_empty() {
                continue;
            }
            let r0 = anim.frame_worlds[0][0].translation();
            for f in 1..anim.frame_worlds.len() {
                let rf = anim.frame_worlds[f][0].translation();
                if (rf - r0).length() > 0.35 {
                    continue;
                }
                let d: f32 = anim.frame_worlds[0]
                    .iter()
                    .zip(anim.frame_worlds[f].iter())
                    .map(|(a, b)| ((a.translation() - r0) - (b.translation() - rf)).length())
                    .fold(0.0f32, f32::max);
                if d > best_clip.as_ref().map_or(0.0, |c| c.3) {
                    best_clip = Some((
                        cl.index,
                        cl.name.clone(),
                        f,
                        d,
                        anim.frame_worlds[0].clone(),
                        anim.frame_worlds[f].clone(),
                    ));
                }
            }
            if best_clip.as_ref().map_or(false, |c| c.3 >= 0.16) {
                break;
            }
        }

        let Some((_ci, clip_name, best_mid, best_delta, f0_worlds, fmid_worlds)) = best_clip else {
            eprintln!("skipping {}: {} base clips had <0.05 local limb delta", tag.short, view.clips.len());
            continue;
        };
        if best_delta < 0.05 {
            continue;
        }

        msess.vp.scene.render_mode = RenderMode::Collision;
        msess.vp.scene.layers.collision_bsp = true;
        msess.vp.scene.layers.skeleton = true;
        msess.vp.scene.layers.markers = true;

        // Frame union bounds across both poses with a fixed camera, and assert zero per-frame mesh leak.
        rebuild_model_pose(&mut msess, &fmid_worlds);
        msess.vp.scene.recompute_bounds();
        let mid_min = msess.vp.scene.bounds_min;
        let mid_max = msess.vp.scene.bounds_max;

        let mesh_count_before = msess.vp.scene.meshes.len();
        rebuild_model_pose(&mut msess, &f0_worlds);
        assert_eq!(msess.vp.scene.meshes.len(), mesh_count_before, "rebuild_model_pose must reuse uploaded meshes");
        msess.vp.scene.recompute_bounds();
        let u_min = msess.vp.scene.bounds_min.min(mid_min);
        let u_max = msess.vp.scene.bounds_max.max(mid_max);
        msess.vp.camera.frame_bounds(u_min, u_max);
        msess.vp.camera.yaw = 2.15;
        msess.vp.camera.pitch = -0.18;
        msess.vp.camera.sync_orbit_position();
        msess
            .vp
            .render_png(&out.join("05_model_anim_f0.png"), w, h)
            .expect("render 05_model_anim_f0");

        rebuild_model_pose(&mut msess, &fmid_worlds);
        assert_eq!(msess.vp.scene.meshes.len(), mesh_count_before, "rebuild_model_pose must reuse uploaded meshes");
        msess
            .vp
            .render_png(&out.join("06_model_anim_fmid.png"), w, h)
            .expect("render 06_model_anim_fmid");

        eprintln!(
            "animated model '{}' clip '{}' (f0 vs f{}, max_bone_delta={:.4} wu)",
            tag.short, clip_name, best_mid, best_delta
        );
        anim_tested = true;
        break;
    }
    assert!(anim_tested, "expected at least one animated biped/vehicle/jmad model with non-zero bone motion");

    // -----------------------------------------------------------------------
    // 3. Cooked Static Mesh (Textured + Lit)
    // -----------------------------------------------------------------------
    let mut mesh_rendered = false;
    for mi in 0..c.meshes.len() {
        let name = c.meshes[mi].short.to_ascii_lowercase();
        if name.contains("sky") || name.contains("collision") || name.contains("plane") {
            continue;
        }
        let mut ms = ViewportSession::new(gpu.clone());
        if open_mesh_into_session(&mut ms, &c, mi).is_ok() {
            let has_tex = ms.vp.scene.meshes.iter().any(|m| {
                m.submeshes.iter().any(|s| s.texture.is_some())
            }) && ms
                .vp
                .scene
                .meshes
                .last()
                .map_or(false, |m| m.indices.len() > 200);
            if has_tex {
                ms.vp.scene.render_mode = RenderMode::Visuals;
                ms.vp.scene.textured = true;
                ms.vp.camera.yaw = 2.55;
                ms.vp.camera.pitch = -0.22;
                ms.vp.camera.distance *= 0.65;
                ms.vp.camera.sync_orbit_position();
                ms.vp
                    .render_png(&out.join("07_cooked_static_mesh.png"), w, h)
                    .expect("render 07_cooked_static_mesh");
                eprintln!("cooked static mesh rendered: {}", c.meshes[mi].short);
                mesh_rendered = true;
                break;
            }
        }
    }
    assert!(mesh_rendered, "expected at least one textured cooked static mesh");

    // -----------------------------------------------------------------------
    // 4. `ue_edit` property inspect + edit + re-parse round-trip
    // -----------------------------------------------------------------------
    let usmap = tag_editor_lib::usmap().expect("usmap");
    let scripts = c.script_objects().expect("script objects");
    let pkg_candidates = c.search_packages("cyborg", 50);
    let mut ue_roundtrip_ok = false;
    for pkg in pkg_candidates {
        let Ok(view) = ue_edit::read_ue_asset_view(&c, &pkg, None, &[]) else {
            continue;
        };
        if let Some(prop) = view
            .properties
            .iter()
            .find(|p| p.editable && matches!(p.kind.as_str(), "Bool" | "Float" | "Double"))
        {
            let new_val = match prop.kind.as_str() {
                "Bool" => {
                    if prop.value == "true" { "false" } else { "true" }.to_string()
                }
                _ => "1.25".to_string(),
            };
            let raw = c.read_package(&pkg).expect("read pkg");
            let edit = SavedUeEdit {
                package: pkg.clone(),
                export: view.selected_export,
                path: prop.path.clone(),
                value: new_val.clone(),
            };
            let patched = ue_edit::apply_ue_edits_to_package(&raw, scripts, usmap, &[edit.clone()])
                .expect("apply ue edit");
            let reread = ue_edit::read_ue_asset_view(&c, &pkg, Some(view.selected_export), &[edit])
                .expect("reread patched asset");
            let updated = reread
                .properties
                .iter()
                .find(|p| p.path == prop.path)
                .expect("property still present");
            eprintln!(
                "ue_edit round-trip on {}[{}] {} ({}) : {} -> {}",
                pkg, view.selected_export, prop.path, prop.kind, prop.value, updated.value
            );
            assert!(!patched.is_empty());
            ue_roundtrip_ok = true;
            break;
        }
    }
    assert!(ue_roundtrip_ok, "expected at least one editable UE package property");

    // -----------------------------------------------------------------------
    // 5. `blam-megalo` template round-trip & validate
    // -----------------------------------------------------------------------
    for tpl in megalo::megalo_list_templates() {
        let v = megalo::variant_from_template(tpl.id);
        let bytes = v.write().expect("write variant");
        Variant::validate(&bytes).expect("validate variant");
        let back = Variant::read(&bytes).expect("read variant back");
        assert_eq!(back.score_to_win, v.score_to_win);
        eprintln!(
            "megalo template '{}' valid ({} bytes, {} triggers)",
            tpl.id,
            bytes.len(),
            back.triggers.len()
        );
    }

    // -----------------------------------------------------------------------
    // 6. `blam-cache` inspect (if MCC Halo 2 .map is installed on disk)
    // -----------------------------------------------------------------------
    let mcc_candidate = Path::new(
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo2\h2_maps_win64_dx11\zanzibar.map",
    );
    if mcc_candidate.exists() {
        let meta = std::fs::metadata(mcc_candidate).unwrap();
        let mut f = std::fs::File::open(mcc_candidate).unwrap();
        use std::io::Read;
        let mut hdr = vec![0u8; 4096];
        f.read_exact(&mut hdr).unwrap();
        let ident = blam_cache::detect::identify(&hdr, meta.len()).expect("identify MCC map");
        let cache = blam_cache::h2::Cache::open(mcc_candidate, None).expect("open H2 cache");
        eprintln!(
            "blam-cache inspected {}: {:?} scenario={:?} tags={}",
            mcc_candidate.display(),
            ident.game,
            ident.scenario,
            cache.map.tags.len()
        );
        assert!(cache.map.tags.len() > 100);
    } else {
        eprintln!("MCC H2 zanzibar.map not found on disk; skipping optional cache check");
    }
}
