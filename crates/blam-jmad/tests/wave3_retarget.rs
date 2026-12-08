//! Wave 3 Track C (G4.3) integration tests for `blam_jmad::retarget`.
//!
//! Constructs a self-contained synthetic `.model_animation_graph` tag file
//! in memory (no external paks required) and verifies node canonicalization,
//! constant-track collapsing, missing-node insertion, sanitization, and
//! round-trip rewrite verification via `retarget_into_graph`.

use std::collections::BTreeMap;

use blam_jmad::clip::{Channel, Clip, Pose, Skeleton, Track};
use blam_jmad::retarget::{
    build_retarget_spec, canonicalize_node_name, retarget_into_graph, RetargetOptions,
    StagedAnimationInput, StagedClip, StagedJoint, StagedTrack,
};
use blam_jmad::resource::Group;
use blam_jmad::spec::Values;
use blam_jmad::Graph;
use blam_tag::write::raw_section;

fn words(ws: &[u32]) -> Vec<u8> {
    ws.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn struct_record(name_offset: u32, first_field: u32) -> Vec<u8> {
    let mut out = vec![0u8; 16];
    out.extend_from_slice(&name_offset.to_le_bytes());
    out.extend_from_slice(&first_field.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

/// Build a minimal valid `.model_animation_graph` tag file containing 4 nodes
/// (`root`, `chassis`, `wheel_front_left`, `gun`) and 2 animations
/// (`any:idle`, `stand:fire`).
fn build_synthetic_jmad() -> Vec<u8> {
    // String blob for layout fields & type names.
    let names = [
        "terminator X",                    // 0
        "struct",                          // 1
        "block",                           // 2
        "string id",                       // 3
        "pad",                             // 4
        "long integer",                    // 5
        "pageable resource",               // 6
        "definitions",                     // 7
        "run time data",                   // 8
        "tag resource groups",             // 9
        "arm pad",                         // 10
        "skeleton nodes",                  // 11
        "additional node data",            // 12
        "node usage",                      // 13
        "node masks",                      // 14
        "ik chains",                       // 15
        "animations",                      // 16
        "inheritence list",                // 17
        "new inheritance list",            // 18
        "name",                            // 19
        "body",                            // 20
        "shared animation data",           // 21
        "object-space parent nodes",       // 22
        "foot tracking",                   // 23
        "object space offset nodes",       // 24
        "forward-invert kinetic anchor nodes", // 25
        "reference_count",               // 26
        "resource",                        // 27
    ];
    let mut blob = Vec::new();
    let mut at = Vec::new();
    for n in names {
        at.push(blob.len() as u32);
        blob.extend_from_slice(n.as_bytes());
        blob.push(0);
    }

    // Type table (tgft):
    // 0: terminator X (0, 0)
    // 1: struct (0, 1)
    // 2: block (12, 1)
    // 3: string id (4, 0)
    // 4: pad (0, 0) -> aux holds byte count
    // 5: long integer (4, 0)
    // 6: pageable resource (8, 0)
    let tgft = words(&[
        at[0], 0, 0, // 0
        at[1], 0, 1, // 1
        at[2], 12, 1, // 2
        at[3], 4, 0, // 3
        at[4], 0, 0, // 4
        at[5], 4, 0, // 5
        at[6], 8, 0, // 6
    ]);

    // Struct indices (stv4):
    // 0: root
    // 1: definitions
    // 2: run time data
    // 3: tag resource groups elem
    // 4: skeleton nodes elem (40 bytes + string id)
    // 5: additional node data elem (60 bytes + string id)
    // 6: empty 4-byte elem (node usage, node masks, ik chains, inheritance, etc.)
    // 7: animations elem (12 bytes + string id + shared animation data block)
    // 8: shared animation data elem (40 bytes + 4 empty blocks)
    //
    // Field runs (gras):
    // Run 0 (root, fields 0..=5):
    //   0: struct definitions -> stv4[1]
    //   1: block additional node data -> blv2[2] (stv4[5])
    //   2: struct run time data -> stv4[2]
    //   3: block tag resource groups -> blv2[0] (stv4[3])
    //   4: pad (400 bytes, covers ARM_BITS at +332..+396)
    //   5: terminator
    // Run 1 (definitions, fields 6..=11):
    //   6: block skeleton nodes -> blv2[1] (stv4[4])
    //   7: block node usage -> blv2[3] (stv4[6])
    //   8: block node masks -> blv2[4] (stv4[6])
    //   9: block ik chains -> blv2[5] (stv4[6])
    //   10: block animations -> blv2[6] (stv4[7])
    //   11: terminator
    // Run 2 (run time data, fields 12..=14):
    //   12: block inheritence list -> blv2[7] (stv4[6])
    //   13: block new inheritance list -> blv2[8] (stv4[6])
    //   14: terminator

    let gras = words(&[
        // Run 0 (0..6)
        at[7], 1, 1,   // 0: struct definitions
        at[12], 2, 2,  // 1: block additional node data
        at[8], 1, 2,   // 2: struct run time data
        at[9], 2, 0,   // 3: block tag resource groups
        at[10], 4, 400,// 4: pad 400
        0, 0, 0,       // 5: terminator
        // Run 1 (6..12)
        at[11], 2, 1,  // 6: skeleton nodes
        at[13], 2, 3,  // 7: node usage
        at[14], 2, 4,  // 8: node masks
        at[15], 2, 5,  // 9: ik chains
        at[16], 2, 6,  // 10: animations
        0, 0, 0,       // 11: terminator
        // Run 2 (12..15)
        at[17], 2, 7,  // 12: inheritence list
        at[18], 2, 8,  // 13: new inheritance list
        0, 0, 0,       // 14: terminator
        // Run 3 (15..18)
        at[26], 5, 0,  // 15: reference_count
        at[27], 6, 0,  // 16: resource
        0, 0, 0,       // 17: terminator
        // Run 4 (18..21)
        at[19], 3, 0,  // 18: name
        at[20], 4, 36, // 19: pad 36
        0, 0, 0,       // 20: terminator
        // Run 5 (21..24)
        at[19], 3, 0,  // 21: name
        at[20], 4, 56, // 22: pad 56
        0, 0, 0,       // 23: terminator
        // Run 6 (24..26)
        at[20], 4, 4,  // 24: pad 4
        0, 0, 0,       // 25: terminator
        // Run 7 (26..29)
        at[19], 3, 0,  // 26: name
        at[21], 2, 9,  // 27: shared animation data
        0, 0, 0,       // 28: terminator
        // Run 8 (29..35)
        at[20], 4, 40, // 29: pad 40
        at[22], 2, 10, // 30: object-space parent nodes
        at[23], 2, 11, // 31: foot tracking
        at[24], 2, 12, // 32: object space offset nodes
        at[25], 2, 13, // 33: forward-invert kinetic anchor nodes
        0, 0, 0,       // 34: terminator
    ]);

    // Block table (blv2): { name_offset, max_count, struct_index }
    let blv2 = words(&[
        at[9], 64, 3,   // 0: tag resource groups -> stv4[3]
        at[11], 255, 4, // 1: skeleton nodes -> stv4[4]
        at[12], 255, 5, // 2: additional node data -> stv4[5]
        at[13], 255, 6, // 3: node usage -> stv4[6]
        at[14], 255, 6, // 4: node masks -> stv4[6]
        at[15], 255, 6, // 5: ik chains -> stv4[6]
        at[16], 255, 7, // 6: animations -> stv4[7]
        at[17], 255, 6, // 7: inheritence list -> stv4[6]
        at[18], 255, 6, // 8: new inheritance list -> stv4[6]
        at[21], 1, 8,   // 9: shared animation data -> stv4[8]
        at[22], 255, 6, // 10: object-space parent nodes -> stv4[6]
        at[23], 255, 6, // 11: foot tracking -> stv4[6]
        at[24], 255, 6, // 12: object space offset nodes -> stv4[6]
        at[25], 255, 6, // 13: forward-invert kinetic anchor nodes -> stv4[6]
    ]);

    let mut stv4 = Vec::new();
    for first in [0u32, 6, 12, 15, 18, 21, 24, 26, 29] {
        stv4.extend_from_slice(&struct_record(0, first));
    }

    let mut tgly = raw_section("str*", 0, &blob);
    tgly.extend_from_slice(&raw_section("sz+x", 0, &[]));
    tgly.extend_from_slice(&raw_section("tgft", 0, &tgft));
    tgly.extend_from_slice(&raw_section("gras", 0, &gras));
    tgly.extend_from_slice(&raw_section("blv2", 0, &blv2));
    tgly.extend_from_slice(&raw_section("stv4", 0, &stv4));

    let mut blay_content = vec![0u8; 0x4C];
    blay_content.extend_from_slice(&raw_section("tgly", 4, &tgly));
    let blay = raw_section("blay", 2, &blay_content);

    // Build skeleton data: 4 nodes: root (0), chassis (1 -> 0), wheel_front_left (2 -> 1), gun (3 -> 1)
    let node_defs: [(&str, i16, i16, i16); 4] = [
        ("root", -1, 1, -1),
        ("chassis", 0, 3, -1),
        ("wheel_front_left", 1, -1, -1),
        ("gun", 1, -1, 2),
    ];
    let mut skel_elems = Vec::new();
    let mut skel_wraps = Vec::new();
    let mut extra_elems = Vec::new();
    let mut extra_wraps = Vec::new();
    for (name, parent, first_child, next_sibling) in node_defs {
        let mut e = vec![0u8; 40];
        e[4..6].copy_from_slice(&next_sibling.to_le_bytes());
        e[6..8].copy_from_slice(&first_child.to_le_bytes());
        e[8..10].copy_from_slice(&parent.to_le_bytes());
        e[10] = 1;
        skel_elems.extend_from_slice(&e);
        let name_sec = raw_section("tgsi", 0, name.as_bytes());
        skel_wraps.extend_from_slice(&raw_section("tgst", name_sec.len() as u32, &name_sec));

        let mut x = vec![0u8; 60];
        x[4..20].copy_from_slice(
            &[0.0f32, 0.0, 0.0, 1.0]
                .into_iter()
                .flat_map(|f| f.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        x[32..36].copy_from_slice(&1.0f32.to_le_bytes());
        extra_elems.extend_from_slice(&x);
        extra_wraps.extend_from_slice(&raw_section("tgst", name_sec.len() as u32, &name_sec));
    }

    // Build 2 clips -> Members -> Group 0.
    let parents = [None, Some(0), Some(1), Some(1)];
    let defaults = [Pose::IDENTITY; 4];
    let skel = Skeleton {
        parents: &parents,
        defaults: &defaults,
    };
    let tail = [0x10, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0];
    let idle_clip = Clip::new(
        4,
        vec![
            Track::ABSENT,
            Track::holding(Pose::IDENTITY),
            Track::holding(Pose::IDENTITY),
            Track::ABSENT,
        ],
    );
    let fire_clip = Clip::new(
        2,
        vec![
            Track::ABSENT,
            Track::ABSENT,
            Track::ABSENT,
            Track::holding(Pose {
                translation: [0.0, 0.0, 0.1],
                ..Pose::IDENTITY
            }),
        ],
    );
    let mut lead = Vec::new();
    lead.extend_from_slice(&2u32.to_le_bytes());
    lead.extend_from_slice(&0u64.to_le_bytes());
    let group = Group {
        lead,
        members: vec![
            idle_clip.write(skel, true, tail).unwrap(),
            fire_clip.write(skel, true, tail).unwrap(),
        ],
    };
    let group_bytes = group.write();

    let empty_block = |elems: &[u8], wraps: &[u8]| -> Vec<u8> {
        let count = if wraps.is_empty() { 0u32 } else { 0 };
        let _ = (elems, count);
        let mut c = words(&[0, 1]);
        c.extend_from_slice(&[]);
        raw_section("tgbl", 0, &c)
    };
    let block_with = |count: u32, flags: u32, elems: &[u8], wraps: &[u8]| -> Vec<u8> {
        let mut c = words(&[count, flags]);
        c.extend_from_slice(elems);
        c.extend_from_slice(wraps);
        raw_section("tgbl", 0, &c)
    };

    // Build animations[0..2]
    let anim_specs = [("any:idle", 4i16, 0i16), ("stand:fire", 2i16, 1i16)];
    let mut anim_elems = Vec::new();
    let mut anim_wraps = Vec::new();
    for (name, frames, member_idx) in anim_specs {
        let mut ae = vec![0u8; 16];
        ae[4..8].copy_from_slice(&1u32.to_le_bytes()); // shared animation data count = 1
        anim_elems.extend_from_slice(&ae);

        let mut shared_e = vec![0u8; 88];
        shared_e[0] = 4; // nodes
        shared_e[2..4].copy_from_slice(&frames.to_le_bytes());
        shared_e[4] = 1; // base
        shared_e[32..34].copy_from_slice(&0i16.to_le_bytes()); // group 0
        shared_e[34..36].copy_from_slice(&member_idx.to_le_bytes()); // member

        let mut shared_wrap_inner = Vec::new();
        for _ in 0..4 {
            shared_wrap_inner.extend_from_slice(&empty_block(&[], &[]));
        }
        let shared_wrap = raw_section("tgst", shared_wrap_inner.len() as u32, &shared_wrap_inner);
        let shared_block = block_with(1, 0, &shared_e, &shared_wrap);

        let mut aw_inner = raw_section("tgsi", 0, name.as_bytes());
        aw_inner.extend_from_slice(&shared_block);
        anim_wraps.extend_from_slice(&raw_section("tgst", aw_inner.len() as u32, &aw_inner));
    }

    // definitions wrapper
    let mut def_inner = Vec::new();
    def_inner.extend_from_slice(&block_with(4, 0, &skel_elems, &skel_wraps));
    def_inner.extend_from_slice(&empty_block(&[], &[])); // node usage
    def_inner.extend_from_slice(&empty_block(&[], &[])); // node masks
    def_inner.extend_from_slice(&empty_block(&[], &[])); // ik chains
    def_inner.extend_from_slice(&block_with(2, 0, &anim_elems, &anim_wraps));
    let def_tgst = raw_section("tgst", def_inner.len() as u32, &def_inner);

    // additional node data block (on root)
    let extra_tgbl = block_with(4, 0, &extra_elems, &extra_wraps);

    // run time data wrapper
    let mut rt_inner = Vec::new();
    rt_inner.extend_from_slice(&empty_block(&[], &[]));
    rt_inner.extend_from_slice(&empty_block(&[], &[]));
    let rt_tgst = raw_section("tgst", rt_inner.len() as u32, &rt_inner);

    // tag resource groups block (1 group)
    let mut grp_elem = vec![0u8; 12];
    grp_elem[0..4].copy_from_slice(&2u32.to_le_bytes()); // reference_count = 2
    let res_sec = raw_section("tgrc", 0, &group_bytes);
    let grp_wrap = raw_section("tgst", res_sec.len() as u32, &res_sec);
    let grp_block = block_with(1, 0, &grp_elem, &grp_wrap);

    // root struct packed bytes: 60 (defs: 5 blocks*12) + 12 (extra) + 24 (rt: 2 blocks*12) + 12 (groups) + 400 (arm pad) = 508
    let root_packed_size = 60 + 12 + 24 + 12 + 400;
    let mut root_inner = Vec::new();
    root_inner.extend_from_slice(&def_tgst);
    root_inner.extend_from_slice(&extra_tgbl);
    root_inner.extend_from_slice(&rt_tgst);
    root_inner.extend_from_slice(&grp_block);

    let root_tgbl = block_with(1, 0, &vec![0u8; root_packed_size], &raw_section("tgst", root_inner.len() as u32, &root_inner));
    let bdat = raw_section("bdat", 1, &root_tgbl);

    let mut body = blay;
    body.extend_from_slice(&bdat);

    let mut file = vec![0u8; 0x4C];
    file[0x30..0x34].copy_from_slice(&u32::from_le_bytes(*b"damj").to_le_bytes());
    file[0x34..0x38].copy_from_slice(&1u32.to_le_bytes());
    file[0x38..0x3C].copy_from_slice(&1u32.to_le_bytes());
    file[0x3C..0x40].copy_from_slice(b"MALB");
    file[0x40..0x44].copy_from_slice(b"!gat");
    file[0x48..0x4C].copy_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn turn_z(deg: f32) -> [f32; 4] {
    let h = deg.to_radians() / 2.0;
    [0.0, 0.0, h.sin(), h.cos()]
}

#[test]
fn retarget_aliases_collapse_constant_and_add_missing_nodes_roundtrips() {
    assert_eq!(canonicalize_node_name("frame lf_tire"), "wheel_front_left");
    assert_eq!(canonicalize_node_name("frame hull"), "chassis");
    assert_eq!(canonicalize_node_name("turret"), "gun");
    assert_eq!(canonicalize_node_name("Bip01 Pelvis"), "root");

    let donor_bytes = build_synthetic_jmad();
    let donor = Graph::read(&donor_bytes).expect("synthetic donor graph parses");
    assert_eq!(donor.nodes.len(), 4);
    assert_eq!(donor.write_resources(&donor_bytes).unwrap(), donor_bytes);

    let mut clip_nodes = BTreeMap::new();
    clip_nodes.insert(
        "frame lf_tire".to_string(),
        StagedTrack {
            rotation: Some(vec![turn_z(0.0), turn_z(30.0), turn_z(60.0)]),
            translation: None,
            scale: None,
        },
    );
    clip_nodes.insert(
        "frame hull".to_string(),
        StagedTrack {
            // Constant across all 3 frames -> collapses to Values::One -> Channel::Static
            rotation: Some(vec![[0.0, 0.0, 0.0, 1.0]; 3]),
            translation: Some(vec![[0.0, 0.0, 0.25]; 3]),
            scale: None,
        },
    );
    clip_nodes.insert(
        "turret".to_string(),
        StagedTrack {
            // Zero + NaN quaternion -> identity; NaN translation component -> 0.0
            rotation: Some(vec![[0.0, 0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0, 1.0], [0.0; 4]]),
            translation: Some(vec![[f32::NAN, 1.0, 2.0]; 3]),
            scale: Some(vec![f32::NAN; 3]),
        },
    );
    clip_nodes.insert(
        "custom_antenna".to_string(),
        StagedTrack {
            rotation: Some(vec![turn_z(0.0), turn_z(15.0), turn_z(30.0)]),
            translation: None,
            scale: None,
        },
    );

    let input = StagedAnimationInput {
        source_game: Some("h1".to_string()),
        skeleton: vec![
            StagedJoint {
                name: "Bip01 Pelvis".into(),
                parent: None,
                translation: None,
                rotation: None,
                scale: None,
            },
            StagedJoint {
                name: "frame hull".into(),
                parent: Some("Bip01 Pelvis".into()),
                translation: None,
                rotation: None,
                scale: None,
            },
            StagedJoint {
                name: "frame lf_tire".into(),
                parent: Some("frame hull".into()),
                translation: None,
                rotation: None,
                scale: None,
            },
            StagedJoint {
                name: "turret".into(),
                parent: Some("frame hull".into()),
                translation: None,
                rotation: None,
                scale: None,
            },
            StagedJoint {
                name: "custom_antenna".into(),
                parent: Some("frame hull".into()),
                translation: Some([0.0, 0.0, 0.5]),
                rotation: Some([0.0, 0.0, 0.0, 1.0]),
                scale: Some(1.0),
            },
        ],
        clips: vec![
            StagedClip {
                name: "idle".into(),
                frames: 3,
                nodes: clip_nodes,
                frame_events: Vec::new(),
            },
            StagedClip {
                name: "unmapped_taunt".into(),
                frames: 2,
                nodes: BTreeMap::new(),
                frame_events: Vec::new(),
            },
        ],
    };

    let opts = RetargetOptions {
        add_missing_source_nodes: true,
        ..Default::default()
    };

    let (spec, _) = build_retarget_spec(&donor, &input, &opts).unwrap();
    assert_eq!(spec.animations.len(), 1);
    assert_eq!(spec.animations[0].name, "any:idle");
    assert!(matches!(
        spec.animations[0].nodes["chassis"].rotation,
        Some(Values::One(_))
    ));
    assert!(matches!(
        spec.animations[0].nodes["wheel_front_left"].rotation,
        Some(Values::Each(_))
    ));

    let (out_bytes, report) = retarget_into_graph(&donor_bytes, &input, &opts).unwrap();
    assert!(report.roundtrip_verified);
    assert_eq!(report.matched_nodes.get("frame hull").map(String::as_str), Some("chassis"));
    assert_eq!(
        report.matched_nodes.get("frame lf_tire").map(String::as_str),
        Some("wheel_front_left")
    );
    assert_eq!(report.matched_nodes.get("turret").map(String::as_str), Some("gun"));
    assert_eq!(report.matched_nodes.get("Bip01 Pelvis").map(String::as_str), Some("root"));
    assert_eq!(report.added_nodes, vec!["custom_antenna".to_string()]);
    assert_eq!(report.retargeted_clips, vec!["any:idle".to_string()]);
    assert_eq!(report.skipped_source_clips, vec!["unmapped_taunt".to_string()]);

    let out_graph = Graph::read(&out_bytes).unwrap();
    assert_eq!(out_graph.nodes.len(), 5);
    assert_eq!(out_graph.nodes[4].name, "custom_antenna");
    assert_eq!(out_graph.nodes[4].parent, Some(1));
    assert_eq!(out_graph.write_resources(&out_bytes).unwrap(), out_bytes);

    let idle_data = out_graph
        .animations
        .iter()
        .find(|a| a.name == "any:idle")
        .unwrap()
        .data
        .unwrap();
    assert_eq!((idle_data.nodes, idle_data.frames), (5, 3));
    let idle_clip = Clip::read(out_graph.member(&idle_data).unwrap()).unwrap();
    // Constant track collapsed to Static.
    assert!(matches!(idle_clip.nodes[1].rotation, Channel::Static(_)));
    assert_eq!(idle_clip.nodes[1].translation, Channel::Static([0.0, 0.0, 0.25]));
    // Animated track on wheel_front_left and custom_antenna.
    match &idle_clip.nodes[2].rotation {
        Channel::Animated(frames) => {
            assert_eq!(frames.len(), 3);
            let want = turn_z(60.0);
            assert!((frames[2][2] - want[2]).abs() < 1e-3 && (frames[2][3] - want[3]).abs() < 1e-3);
        }
        other => panic!("expected animated wheel_front_left, got {other:?}"),
    }
    match &idle_clip.nodes[4].rotation {
        Channel::Animated(frames) => {
            assert_eq!(frames.len(), 3);
            let want = turn_z(30.0);
            assert!((frames[2][2] - want[2]).abs() < 1e-3 && (frames[2][3] - want[3]).abs() < 1e-3);
        }
        other => panic!("expected animated custom_antenna, got {other:?}"),
    }
    // Sanitized NaN/zero track on gun.
    assert_eq!(idle_clip.nodes[3].rotation, Channel::Static([0.0, 0.0, 0.0, 1.0]));
    assert_eq!(idle_clip.nodes[3].translation, Channel::Static([0.0, 1.0, 2.0]));
    assert_eq!(idle_clip.nodes[3].scale, Channel::Static(1.0));

    // Unmatched animation carried across at the new node count.
    let fire_data = out_graph
        .animations
        .iter()
        .find(|a| a.name == "stand:fire")
        .unwrap()
        .data
        .unwrap();
    assert_eq!((fire_data.nodes, fire_data.frames), (5, 2));
}

#[test]
fn retarget_supports_explicit_clip_and_rename_maps_and_dropping_unmatched_donor() {
    let donor_bytes = build_synthetic_jmad();
    let mut rename_map = BTreeMap::new();
    rename_map.insert("my_bone".to_string(), "gun".to_string());
    let mut clip_map = BTreeMap::new();
    clip_map.insert("custom_shoot".to_string(), "stand:fire".to_string());

    let mut nodes = BTreeMap::new();
    nodes.insert(
        "my_bone".to_string(),
        StagedTrack {
            rotation: Some(vec![turn_z(0.0), turn_z(45.0)]),
            ..Default::default()
        },
    );

    let input = StagedAnimationInput {
        source_game: Some("h2".into()),
        skeleton: vec![
            StagedJoint {
                name: "root".into(),
                parent: None,
                translation: None,
                rotation: None,
                scale: None,
            },
            StagedJoint {
                name: "my_bone".into(),
                parent: Some("root".into()),
                translation: None,
                rotation: None,
                scale: None,
            },
        ],
        clips: vec![StagedClip {
            name: "custom_shoot".into(),
            frames: 2,
            nodes,
            frame_events: Vec::new(),
        }],
    };

    let opts = RetargetOptions {
        rename_map,
        clip_map,
        keep_unmatched_donor_nodes: false,
        add_missing_source_nodes: false,
        reencode_all: true,
    };

    let (out_bytes, report) = retarget_into_graph(&donor_bytes, &input, &opts).unwrap();
    assert!(report.roundtrip_verified);
    assert_eq!(report.retargeted_clips, vec!["stand:fire".to_string()]);

    let g = Graph::read(&out_bytes).unwrap();
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.nodes[0].name, "root");
    assert_eq!(g.nodes[1].name, "gun");
    assert_eq!(g.nodes[1].parent, Some(0));
}
