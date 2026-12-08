use std::path::Path;

use blam_cache::anim::{
    classify_codec, decode_segmented_member, h1_antr, h4_jmad, parse_codec_header, reach_jmad,
    summarize_to_node_map_ir, CodecKind, FrameEventKind, SegmentedMemberLayout,
};
use blam_cache::h2::door::NodePose;
use blam_cache::h2::render::GltfJoint;
use blam_cache::h3::geometry::Mesh;
use blam_cache::h3::model::apply_per_mesh_node_map;
use serde_json::Value;

const MCC_ROOT: &str =
    r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection";

#[test]
fn synthetic_anim_codecs_and_ir_summary_roundtrip() {
    // 1. Segmented codec 2 (uncompressed) + static codec 1 via decode_segmented_member
    let mut payload = Vec::new();
    // seg[0] static codec 1: 1 rotating node (index 0)
    let mut static_blk = vec![0u8; 0x20];
    static_blk[0] = 1;
    static_blk[1] = 1;
    for c in [0i16, 0, 0, 32767] {
        static_blk.extend_from_slice(&c.to_le_bytes());
    }
    payload.extend_from_slice(&static_blk);

    // seg[1] animated codec 3: 1 rotating node (index 1), 2 frames
    let mut anim_blk = vec![0u8; 0x20];
    anim_blk[0] = 3;
    anim_blk[1] = 1;
    anim_blk[0x14..0x18].copy_from_slice(&8u32.to_le_bytes());
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let q0 = [0i16, 0, 0, 32767];
    let q1 = [0i16, 0, (s * 32767.0).round() as i16, (s * 32767.0).round() as i16];
    for c in q0.into_iter().chain(q1) {
        anim_blk.extend_from_slice(&c.to_le_bytes());
    }
    payload.extend_from_slice(&anim_blk);

    // seg[2] static flags (12 bytes): rot bit 0
    let mut s_flags = vec![0u8; 12];
    s_flags[0..4].copy_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&s_flags);

    // seg[3] animated flags (12 bytes): rot bit 1
    let mut a_flags = vec![0u8; 12];
    a_flags[0..4].copy_from_slice(&2u32.to_le_bytes());
    payload.extend_from_slice(&a_flags);

    let layout = SegmentedMemberLayout {
        anim_type: 0,
        frame_count: 2,
        node_count: 2,
        seg_sizes: [static_blk.len(), anim_blk.len(), 12, 12, 0, 0, 0],
    };
    let rest = vec![
        NodePose::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
        NodePose::new([1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ];
    let out = decode_segmented_member(&payload, layout, &[Some(0), Some(1)], &rest);
    assert!(out.decoded_poses);
    assert_eq!(out.codec, CodecKind::Quantized8Byte);
    assert_eq!(out.static_codec, Some(CodecKind::UncompressedStatic));
    assert_eq!(out.frames.len(), 2);
    assert!((out.frames[1][1].r[2] - s).abs() < 1e-3);

    // 2. Curve fallback to segment 6 (codec 2 uncompressed) when segment 1 is WANG (9)
    let mut wang_blk = vec![0u8; 0x24];
    wang_blk[0] = 9;
    wang_blk[1] = 1;
    wang_blk[0x1C..0x20].copy_from_slice(b"WANG");
    let mut seg6_blk = vec![0u8; 0x20];
    seg6_blk[0] = 2;
    seg6_blk[1] = 1;
    seg6_blk[0x14..0x18].copy_from_slice(&16u32.to_le_bytes());
    for c in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, s, s] {
        seg6_blk.extend_from_slice(&c.to_le_bytes());
    }
    let mut curve_payload = Vec::new();
    curve_payload.extend_from_slice(&static_blk);
    curve_payload.extend_from_slice(&wang_blk);
    curve_payload.extend_from_slice(&s_flags);
    curve_payload.extend_from_slice(&a_flags);
    curve_payload.extend_from_slice(&seg6_blk);
    let curve_layout = SegmentedMemberLayout {
        anim_type: 0,
        frame_count: 2,
        node_count: 2,
        seg_sizes: [
            static_blk.len(),
            wang_blk.len(),
            12,
            12,
            0,
            0,
            seg6_blk.len(),
        ],
    };
    let curve_out = decode_segmented_member(&curve_payload, curve_layout, &[Some(0), Some(1)], &rest);
    assert!(curve_out.decoded_poses);
    assert_eq!(curve_out.codec, CodecKind::UncompressedAnimated);
    assert!((curve_out.frames[1][1].r[2] - s).abs() < 1e-4);

    // 3. Header classification & IR summary helper
    assert_eq!(classify_codec(9), CodecKind::WangCurve);
    assert_eq!(classify_codec(10), CodecKind::RangCurve);
    assert_eq!(parse_codec_header(&wang_blk).unwrap().magic, Some(*b"WANG"));
}

#[test]
fn synthetic_h3_per_mesh_node_map_and_h1_antr_overlay() {
    // H3 multi-part mesh remap
    let mut meshes = vec![
        Mesh {
            vertex_type: 2,
            node: 255,
            skin: vec![([0, 1, 0, 0], [128, 127, 0, 0])],
            ..Default::default()
        },
        Mesh {
            vertex_type: 1,
            node: 0,
            ..Default::default()
        },
    ];
    let mut notes = Vec::new();
    apply_per_mesh_node_map(&mut meshes, &[vec![4, 8], vec![6]], 10, &mut notes);
    assert!(notes.is_empty());
    assert_eq!(meshes[0].skin[0].0, [4, 8, 0, 0]);
    assert_eq!(meshes[1].node, 6);

    // H1 antr overlay (anim_type == 1) composes onto rest pose translation
    let frm = [1.5f32, -0.5, 0.25]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<u8>>();
    let def = [0i16, 0, 0, 32767]
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .chain(1.0f32.to_le_bytes())
        .collect::<Vec<u8>>();
    let rest = vec![NodePose::new([10.0, 2.0, 1.0], [0.0, 0.0, 0.0, 1.0])];
    let frames = h1_antr::decode_uncompressed_frames(
        &frm,
        &def,
        1,
        12,
        1,
        [0, 0],
        [1, 0],
        [0, 0],
        1,
        &[Some(0)],
        &rest,
    )
    .unwrap();
    assert_eq!(frames[0][0].t, [11.5, 1.5, 1.25]);
}

#[test]
fn synthetic_missing_resource_headers_reject_gracefully() {
    assert!(reach_jmad::decode_reach_member_slice(&[0u8; 8], &[], 0, &[], &[]).is_err());
    assert!(h4_jmad::decode_h4_member_slice(&[0u8; 8], &[], 0, &[], &[]).is_err());
    assert!(h1_antr::decode_uncompressed_frames(&[], &[], 2, 12, 1, [0, 0], [1, 0], [0, 0], 0, &[Some(0)], &[]).is_err());

    let summary = blam_cache::anim::DecodedGraphSummary {
        tag_path: "test\\rig".into(),
        engine: "reach".into(),
        node_count: 2,
        nodes: Vec::new(),
        animation_count: 1,
        sound_references: Vec::new(),
        effect_references: Vec::new(),
        codecs_seen: vec![3, 9],
        missing_resource_pages: 1,
        clips: Vec::new(),
        notes: Vec::new(),
    };
    let ir = summarize_to_node_map_ir("test\\rig", &summary, true, true);
    assert_eq!(ir.codec_count, 2);
    assert!(ir.has_rigid_node_skin && ir.has_per_mesh_node_map);
}

#[test]
fn optional_live_h1_mcc_antr_and_stage_parity() {
    let p = Path::new(MCC_ROOT).join(r"halo1\maps\bloodgulch.map");
    if !p.exists() {
        return;
    }
    let mut cache = blam_cache::h1::Cache::open(&p, None).expect("open bloodgulch.map");
    let antr_g = blam_cache::h1::Group::new(b"antr");
    let mut decoded_graphs = 0usize;
    let mut total_clips = 0usize;
    let mut sound_events = 0usize;

    for te in cache.map.tags.iter().filter(|t| t.group == antr_g) {
        let g = h1_antr::decode_graph(&cache.map, te.datum, 64).expect("decode H1 antr");
        decoded_graphs += 1;
        for clip in &g.clips {
            total_clips += 1;
            if !(clip.decoded_poses || clip.frame_count == 0) {
                panic!("H1 antr '{}' clip '{}' (frames={}) failed to decode; notes={:?}", te.name, clip.name, clip.frame_count, g.notes);
            }
            for fr in &clip.frames {
                for pose in fr {
                    assert!(pose.t.iter().all(|v| v.is_finite()));
                    assert!(pose.r.iter().all(|v| v.is_finite()));
                    assert!(pose.s.is_finite());
                }
            }
            for ev in &clip.events {
                if ev.kind == FrameEventKind::Sound {
                    sound_events += 1;
                }
            }
        }
        if te.name == r"weapons\assault rifle\fp\fp" {
            let melee = g
                .clips
                .iter()
                .find(|c| c.name == "first-person melee")
                .expect("ar fp melee");
            assert!(melee.events.iter().any(|e| {
                e.kind == FrameEventKind::Sound
                    && e.frame == 3
                    && e.tag_path.as_deref() == Some(r"sound\sfx\weapons\weapon_anims\ar_melee")
            }));
        }
    }
    assert!(decoded_graphs >= 20 && total_clips >= 200 && sound_events >= 10);

    // Stage bloodgulch and verify `manifest.json` + `placement.json` carry `antr` summaries.
    let tmp = std::env::temp_dir().join("blam_cache_test_h1_antr_stage");
    let _ = std::fs::remove_dir_all(&tmp);
    blam_cache::h1::stage::stage(&mut cache, &tmp).expect("stage bloodgulch");
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(tmp.join("manifest.json")).unwrap()).unwrap();
    let graphs = manifest["animation_graphs"].as_array().unwrap();
    assert!(!graphs.is_empty(), "expected H1 manifest animation_graphs");
    let placement: Value =
        serde_json::from_slice(&std::fs::read(tmp.join("placement.json")).unwrap()).unwrap();
    let hog = placement["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["asset"].as_str() == Some(r"vehicles\warthog\mp_warthog"))
        .expect("warthog placement");
    assert_eq!(
        hog["animation_graph"]["tag_path"].as_str(),
        Some(r"vehicles\warthog\warthog")
    );
    assert!(hog["animation_graph"]["animation_count"].as_u64().unwrap() >= 10);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn optional_live_h2_rigid_skin_and_jmad_events() {
    let p = Path::new(MCC_ROOT).join(r"halo2\h2_maps_win64_dx11\zanzibar.map");
    if !p.exists() {
        return;
    }
    let cache = blam_cache::h2::Cache::open(&p, None).expect("open zanzibar.map");

    // 1. H2 jmad sound events via decode_graph_summary
    let jmad_g = blam_cache::h2::Group::new(b"jmad");
    let mut sound_ev_total = 0usize;
    for te in &cache.map.tags {
        if te.group != jmad_g {
            continue;
        }
        let Some(tag) = cache.tag(&cache.map, te.datum) else { continue };
        let summary = blam_cache::h2::animation::decode_graph_summary(&tag, &[], 16);
        sound_ev_total += summary.frame_event_count();
    }
    assert!(sound_ev_total > 0, "expected H2 zanzibar jmad frame events");

    // 2. Rigid-only multi-node H2 model (main_crane) exports JOINTS_0/WEIGHTS_0/skins/IBM
    let crane_mode = cache
        .map
        .tags
        .iter()
        .find(|t| t.group == blam_cache::h2::Group::new(b"mode") && t.name.contains("main_crane"))
        .and_then(|t| cache.tag(&cache.map, t.datum))
        .expect("main_crane mode");
    let tmp = std::env::temp_dir().join("blam_cache_test_h2_rigid_skin");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("models")).unwrap();
    std::fs::create_dir_all(tmp.join("textures")).unwrap();
    let mut render = blam_cache::h2::render::Renderer::new(&cache, &tmp);
    let rec = render
        .model(&crane_mode, None, "main_crane_test", "mach", 1.0)
        .unwrap()
        .expect("main_crane record");
    assert_eq!(rec["skeletal"].as_bool(), Some(true), "rigid-only multi-node model must export skinned");
    let gltf_rel = rec["gltf"].as_str().unwrap();
    let doc: Value = serde_json::from_slice(&std::fs::read(tmp.join(gltf_rel)).unwrap()).unwrap();
    assert!(doc["skins"][0]["inverseBindMatrices"].is_u64());
    assert!(doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].is_u64());
    assert!(doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_0"].is_u64());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn optional_live_h3_per_mesh_node_map() {
    let p = Path::new(MCC_ROOT).join(r"halo3\maps\guardian.map");
    if !p.exists() {
        return;
    }
    let mut cache = blam_cache::h3::Cache::open(&p, None).expect("open guardian.map");
    let ammo = cache
        .map
        .tags
        .iter()
        .find(|t| {
            t.group == blam_cache::h3::Group::new(b"mode")
                && t.offset.is_some()
                && t.name.contains("battle_rifle_ammo")
        })
        .map(|t| t.datum)
        .expect("battle_rifle_ammo mode");
    let model = blam_cache::h3::model::read(&mut cache, ammo).expect("read H3 mode");
    assert!(!model.per_mesh_node_map.is_empty());
    assert_eq!(model.per_mesh_node_map[0], vec![0]);
}

#[test]
fn optional_live_reach_jmad_codecs_and_events() {
    let p = Path::new(MCC_ROOT).join(r"haloreach\maps\20_sword_slayer.map");
    if !p.exists() {
        return;
    }
    let mut cache = blam_cache::reach::Cache::open(&p, None).expect("open 20_sword_slayer.map");
    let jmad_g = blam_cache::reach::Group::new(b"jmad");
    let datums: Vec<u32> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == jmad_g && t.offset.is_some())
        .map(|t| t.datum)
        .collect();
    assert!(datums.len() >= 50);

    let mut total_events = 0usize;
    let mut decoded_pose_clips = 0usize;
    let mut wang_clips = 0usize;

    for d in datums {
        let g = reach_jmad::decode_graph(&mut cache, d, &[], 64).expect("decode Reach jmad");
        assert_eq!(g.missing_resource_pages, 0);
        total_events += g.frame_event_count();
        for c in &g.clips {
            if c.decoded_poses && !c.frames.is_empty() {
                decoded_pose_clips += 1;
            }
            if c.codec == CodecKind::WangCurve {
                wang_clips += 1;
            }
        }
    }
    assert!(decoded_pose_clips > 50, "expected Reach codec-3/8 decoded clips");
    assert!(wang_clips > 0, "expected Reach WANG clips");
    assert!(total_events > 100, "expected Reach frame events");
}

#[test]
fn optional_live_h4_and_h2a_jmad_codecs_and_events() {
    for (rel, expected_engine) in [
        (r"halo4\maps\z11_valhalla.map", "halo4"),
        (r"groundhog\maps\ca_lockout.map", "groundhog"),
    ] {
        let p = Path::new(MCC_ROOT).join(rel);
        if !p.exists() {
            continue;
        }
        let mut cache = blam_cache::h4::Cache::open(&p, None).expect("open Gen 4 map");
        let jmad_g = blam_cache::h4::Group::new(b"jmad");
        let datums: Vec<u32> = cache
            .map
            .tags_of(jmad_g)
            .map(|t| t.datum)
            .take(25)
            .collect();
        assert!(!datums.is_empty());

        let mut decoded_pose_clips = 0usize;
        let mut rang_clips = 0usize;
        let mut events = 0usize;

        for d in datums {
            let dummy_nodes: Vec<GltfJoint> = Vec::new();
            let g = h4_jmad::decode_graph(&mut cache, d, &dummy_nodes, 8).expect("decode Gen 4 jmad");
            assert_eq!(g.engine, expected_engine);
            assert_eq!(g.missing_resource_pages, 0);
            events += g.frame_event_count();
            for c in &g.clips {
                if c.decoded_poses && !c.frames.is_empty() {
                    decoded_pose_clips += 1;
                }
                if c.codec == CodecKind::RangCurve {
                    rang_clips += 1;
                }
            }
        }
        assert!(decoded_pose_clips > 10, "{rel}: expected codec-3 decoded clips");
        assert!(rang_clips > 0, "{rel}: expected RANG clips");
        assert!(events > 10, "{rel}: expected frame events");
    }
}
