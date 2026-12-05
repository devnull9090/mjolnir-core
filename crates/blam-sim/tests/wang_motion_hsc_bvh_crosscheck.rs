//! End-to-end integration and regression tests for Batch 9:
//! - `_curve_codec` (`WANG`) 6-byte packed quaternion (`0x3aeac0`) & cubic Hermite
//!   spline rotation tracks (`0x3b5690`, `0x3b43b0`),
//! - `c_replication_control_view` `0x4c`-byte player motion bitstream (`0x549330`,
//!   `0x564ee0`, `0x4de6d0`, `0x5654f0`) & prediction snapback (`0x1f`),
//! - compiled binary `.hsc` `HsSyntaxNode` (`0x18` B) loader -> `HsVm` -> `SimulationWorld`,
//! - static triangle-mesh `CollisionWorld` BVH raycast, floor contact, projectile
//!   wall impact, and area-damage LOS occlusion in `SimulationWorld`.

use blam_sim::animation::{
    decode_curve_codec_node_rotation, decode_curve_codec_quat6, decode_curve_codec_rotation_track,
    encode_curve_codec_quat6, CURVE_TANGENT_C1, CURVE_TANGENT_C2,
};
use blam_sim::bitstream::{BitReader, BitWriter};
use blam_sim::combat::WeaponSlotState;
use blam_sim::geometry::{Aabb, CollisionWorld, DeviceGroup};
use blam_sim::haloscript::{
    hs_node_flags, HsBinaryHandle, HsBinaryScriptMeta, HsScriptType, HsSyntaxNode, HsSyntaxTable,
    HsValue, HsVm, HS_FREE_SLOT_FILL,
};
use blam_sim::replication::{
    decode_angle_12bit, decode_throttle_5bit, decode_trigger_5bit, encode_angle_12bit,
    encode_throttle_5bit, encode_trigger_5bit, reconcile_predicted_position, AimAssistTarget,
    ControlViewMotionEnvelope, PlayerMotionUpdate, SimulationEventType,
};
use blam_sim::sandbox::LivePhysicsState;
use blam_sim::sim_core::{RecordingHost, SimObject, SimulationWorld};
use blam_sim::survival::GameOptionsMode;
use blam_sim::world::ObjectClass;

#[test]
fn curve_codec_wang_6byte_quat_and_hermite_spline_match_cu4() {
    // 1. 6-byte spherical-polar quaternion roundtrip across both z-hemispheres (0x3aeac0)
    let samples = [
        [0.0f32, 0.0, 0.0, 1.0],
        [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2],
        [0.0, 0.0, -std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2],
        [0.5, -0.5, 0.5, 0.5],
        [-0.5, 0.5, -0.5, 0.5],
    ];
    for q in samples {
        let enc = encode_curve_codec_quat6(q);
        let dec = decode_curve_codec_quat6(enc);
        let norm = (dec[0] * dec[0] + dec[1] * dec[1] + dec[2] * dec[2] + dec[3] * dec[3]).sqrt();
        assert!((norm - 1.0).abs() < 1e-3, "non-unit decoded quat: {dec:?}");
        for k in 0..4 {
            assert!(
                (dec[k] - q[k]).abs() < 2e-3,
                "quat mismatch comp {k}: expected {q:?}, got {dec:?}"
            );
        }
    }

    // 2. Uncompressed 'R' track (flags bit 0 = 1)
    let q_start = [0.0f32, 0.0, 0.0, 1.0];
    let q_end = [0.0f32, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    let e0 = encode_curve_codec_quat6(q_start);
    let e1 = encode_curve_codec_quat6(q_end);
    let mut raw_track = vec![b'R', 0, 2, 0, 1, 0, 0, 0];
    for w in e0.iter().chain(e1.iter()) {
        raw_track.extend_from_slice(&w.to_le_bytes());
    }
    let f1 = decode_curve_codec_rotation_track(&raw_track, 1).unwrap();
    assert!((f1[2] - q_end[2]).abs() < 2e-3);

    // 3. Spline-compressed 'R' track (flags bit 0 = 0):
    //    1 segment of duration 4 frames, zero-tangent nibbles (0x77 -> n0=0, n1=0)
    //    gives exact linear interpolation q0 + u*(q1 - q0) at u = 0.5!
    let mut lin_track = vec![b'R', 0, 1, 0, 0, 0, 0, 0, 4]; // seg_count=1, dur[0]=4
    for w in &e0 {
        lin_track.extend_from_slice(&w.to_le_bytes());
    }
    lin_track.extend_from_slice(&[0x77, 0x77, 0x77, 0x77]); // all nibbles = 7 -> delta 0
    for w in &e1 {
        lin_track.extend_from_slice(&w.to_le_bytes());
    }
    let dec0 = decode_curve_codec_quat6(e0);
    let dec1 = decode_curve_codec_quat6(e1);
    let mid = decode_curve_codec_rotation_track(&lin_track, 2).unwrap();
    for k in 0..4 {
        let expected = 0.5 * (dec0[k] + dec1[k]);
        assert!((mid[k] - expected).abs() < 1e-5);
    }

    // 4. Non-zero tangent nibbles (hi=15 -> n0=+8, lo=0 -> n1=-7) deviate by exact C1/C2 formula
    let mut curved_track = lin_track.clone();
    curved_track[9 + 6] = 0xf0; // x component: n0=+8, n1=-7
    let curved_mid = decode_curve_codec_rotation_track(&curved_track, 2).unwrap();
    let dq = dec1[0] - dec0[0];
    let m0 = dq + (8.0 * CURVE_TANGENT_C1).abs() * 8.0 * CURVE_TANGENT_C2;
    let m1 = dq + (-7.0 * CURVE_TANGENT_C1).abs() * -7.0 * CURVE_TANGENT_C2;
    let expected_x = 0.5 * dec0[0] + 0.125 * m0 + 0.5 * dec1[0] - 0.125 * m1;
    assert!((curved_mid[0] - expected_x).abs() < 1e-5);

    // 5. Block-level per-node offset table lookup (0x3b43b0: track = block + table_off + track_rel, then normalized)
    let mut block = vec![0u8; 0x20 + 4];
    block[0x00] = 9; // Codec 9 (_curve_codec)
    block[0x01] = 1; // rotated_node_count = 1
    block[0x14..0x18].copy_from_slice(&0x20u32.to_le_bytes());
    let track_rel = (block.len() - 0x20) as u32;
    block[0x20..0x24].copy_from_slice(&track_rel.to_le_bytes());
    block.extend_from_slice(&lin_track);
    let node_q = decode_curve_codec_node_rotation(&block, 0, 2).unwrap();
    let expected_norm = blam_sim::animation::quat_normalize(mid);
    for k in 0..4 {
        assert!((node_q[k] - expected_norm[k]).abs() < 1e-5);
    }
    assert!(decode_curve_codec_node_rotation(&block, 1, 0).is_none());

    // 7. Multi-node bounds: uncompressed track rejects out-of-range frame & out-of-range node_idx
    let mut multi = vec![0u8; 0x20 + 8];
    multi[0x00] = 9;
    multi[0x01] = 2; // 2 nodes
    multi[0x14..0x18].copy_from_slice(&0x20u32.to_le_bytes());
    let t0_rel = (multi.len() - 0x20) as u32;
    multi[0x20..0x24].copy_from_slice(&t0_rel.to_le_bytes());
    // Node 0: uncompressed 1-frame track (frame_count = 1)
    let mut t0 = vec![b'R', 0, 1, 0, 1, 0, 0, 0];
    for w in &e0 {
        t0.extend_from_slice(&w.to_le_bytes());
    }
    multi.extend_from_slice(&t0);
    let t1_rel = (multi.len() - 0x20) as u32;
    multi[0x24..0x28].copy_from_slice(&t1_rel.to_le_bytes());
    multi.extend_from_slice(&raw_track); // Node 1: 2 frames
    assert!(decode_curve_codec_node_rotation(&multi, 0, 0).is_some());
    assert!(decode_curve_codec_node_rotation(&multi, 0, 1).is_none()); // no bleed into Node 1!
    assert!(decode_curve_codec_node_rotation(&multi, 1, 1).is_some());
    assert!(decode_curve_codec_node_rotation(&multi, 2, 0).is_none()); // out-of-range node_idx!

    // 6. Safety: zero-duration segment at frame 0 does not produce NaN; bad magic rejected
    let mut zero_dur = lin_track.clone();
    zero_dur[8] = 0;
    let zd = decode_curve_codec_rotation_track(&zero_dur, 0).unwrap();
    assert!(zd.iter().all(|v| v.is_finite()));
    zero_dur[0] = b'X';
    assert!(decode_curve_codec_rotation_track(&zero_dur, 0).is_none());
}

#[test]
fn control_view_motion_codec_and_validation_match_cu4() {
    // Verify exact CU4 quantization tables across endpoints & midpoints
    assert_eq!(encode_throttle_5bit(f32::NAN), 15);
    assert_eq!(decode_throttle_5bit(15), 0.0);
    assert_eq!(encode_trigger_5bit(0.0), 0);
    assert_eq!(decode_trigger_5bit(31), 1.0);
    assert!((decode_angle_12bit(encode_angle_12bit(-std::f32::consts::FRAC_PI_2)) + std::f32::consts::FRAC_PI_2).abs() < 0.01);

    // Standard mode (`extended_mp = false`) roundtrip with AimAssistTarget type 2
    let env = ControlViewMotionEnvelope {
        player_index: 12,
        motion: Some(PlayerMotionUpdate {
            control_context: 1,
            control_context_identifier: 3,
            throttle: [-1.0, 1.0],
            primary_trigger: 0.75,
            secondary_trigger: 0.0,
            facing_angle: 2.0,
            motion_flags: 0x0b,
            action_flags: [false, true, false, false],
            selected_item_index: 4,
            weapon_slot_a: 2,
            weapon_slot_b: 0xff,
            aim_assist: Some(AimAssistTarget {
                aim_type: 2,
                target_entity_id: 0x123 | (1 << 30),
                model_target_index: None,
                primary_autoaim: 0.0,
                magnetism: 0.0,
                use_world_point_only: true,
            }),
        }),
        has_prediction_feedback: false,
    };
    let mut w = BitWriter::new();
    env.encode_bits(false, &mut w).unwrap();
    let bytes = w.as_bytes().to_vec();
    let dec = ControlViewMotionEnvelope::decode_bits(false, &mut BitReader::new(&bytes))
        .unwrap()
        .unwrap();
    assert_eq!(dec.player_index, 12);
    let m = dec.motion.unwrap();
    assert_eq!(m.throttle, [-1.0, 1.0]);
    assert_eq!(m.motion_flags, 0x0b);
    assert_eq!(m.weapon_slot_a, 2);
    assert!(m.aim_assist.unwrap().use_world_point_only);

    // Validation rejections (0x565133..0x5651de)
    let mut bad = PlayerMotionUpdate::default();
    bad.throttle[0] = f32::NAN;
    assert!(bad.validate(false).is_err());
    bad.throttle[0] = 1.5;
    assert!(bad.validate(false).is_err());
    bad = PlayerMotionUpdate::default();
    bad.motion_flags = 0x20; // > 4-bit mask in non-extended mode
    assert!(bad.validate(false).is_err());
    assert!(bad.validate(true).is_ok());

    // Prediction snapback check (`0x1f`)
    assert_eq!(
        reconcile_predicted_position([f32::NAN, 0.0, 0.0], [0.0; 3], 0.5),
        Some(SimulationEventType::AuthorityIgnoredPredictedPosition)
    );
}

#[test]
fn compiled_binary_hs_script_drives_live_simulation_world_devices() {
    // Compile `(begin (device_group_set 0 1.0) (set door_opened true))` into raw 0x18B nodes
    // Strings: "begin\0"@0, "device_group_set\0"@6, "set\0"@23, "door_opened\0"@27
    let strings = b"begin\0device_group_set\0set\0door_opened\0".to_vec();
    let grp = hs_node_flags::PERMANENT;
    let prim = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE;
    let glob = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE | hs_node_flags::VARIABLE;

    let nodes = [
        // 0: Group (begin <2> <6>)
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 4,
            flags: grp,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: HsBinaryHandle::new(1, 1).0,
            line_number: 1,
            reserved: 0,
        },
        // 1: Symbol "begin" -> next 2
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 1,
            flags: prim,
            next_sibling: HsBinaryHandle::new(2, 1).0,
            string_offset: 0,
            data: 0,
            line_number: 1,
            reserved: 0,
        },
        // 2: Group (device_group_set 0 1.0) -> next 6
        HsSyntaxNode {
            generation: 1,
            opcode: 100,
            value_type: 4,
            flags: grp,
            next_sibling: HsBinaryHandle::new(6, 1).0,
            string_offset: 0,
            data: HsBinaryHandle::new(3, 1).0,
            line_number: 2,
            reserved: 0,
        },
        // 3: Symbol "device_group_set" -> next 4
        HsSyntaxNode {
            generation: 1,
            opcode: 100,
            value_type: 2,
            flags: prim,
            next_sibling: HsBinaryHandle::new(4, 1).0,
            string_offset: 6,
            data: 0,
            line_number: 2,
            reserved: 0,
        },
        // 4: Long 0 -> next 5
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 8,
            flags: prim,
            next_sibling: HsBinaryHandle::new(5, 1).0,
            string_offset: 0,
            data: 0,
            line_number: 2,
            reserved: 0,
        },
        // 5: Real 1.0 -> NULL
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 6,
            flags: prim,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 1.0f32.to_bits(),
            line_number: 2,
            reserved: 0,
        },
        // 6: Group (set door_opened true) -> NULL
        HsSyntaxNode {
            generation: 1,
            opcode: 1,
            value_type: 5,
            flags: grp,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: HsBinaryHandle::new(7, 1).0,
            line_number: 3,
            reserved: 0,
        },
        // 7: Symbol "set" -> next 8
        HsSyntaxNode {
            generation: 1,
            opcode: 1,
            value_type: 1,
            flags: prim,
            next_sibling: HsBinaryHandle::new(8, 1).0,
            string_offset: 23,
            data: 0,
            line_number: 3,
            reserved: 0,
        },
        // 8: Global "door_opened" -> next 9
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 5,
            flags: glob,
            next_sibling: HsBinaryHandle::new(9, 1).0,
            string_offset: 27,
            data: 0,
            line_number: 3,
            reserved: 0,
        },
        // 9: Bool true -> NULL
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 5,
            flags: prim,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 1,
            line_number: 3,
            reserved: 0,
        },
        // 10: Freed 0xBABA slot
        HsSyntaxNode {
            generation: 0,
            opcode: HS_FREE_SLOT_FILL,
            value_type: HS_FREE_SLOT_FILL,
            flags: HS_FREE_SLOT_FILL,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 0,
            line_number: 0,
            reserved: 0,
        },
    ];
    let mut raw = Vec::new();
    for n in &nodes {
        raw.extend_from_slice(&HsSyntaxTable::encode_node(n));
    }
    let table = HsSyntaxTable::from_raw_bytes(&raw, strings).unwrap();

    // Reject sibling cycle cleanly
    let mut cyclic_raw = raw.clone();
    let mut cyc = nodes[1];
    cyc.next_sibling = HsBinaryHandle::new(1, 1).0; // points to itself!
    cyclic_raw[24..48].copy_from_slice(&HsSyntaxTable::encode_node(&cyc));
    let cyclic_table = HsSyntaxTable::from_raw_bytes(&cyclic_raw, table.string_data.clone()).unwrap();
    assert!(cyclic_table
        .decode_expr(HsBinaryHandle::new(0, 1), &[], &[], &[])
        .is_err());

    let mut world = SimulationWorld::new(GameOptionsMode::Campaign, 1);
    world.device_groups.groups.push(DeviceGroup::new(0.0, false));
    let mut hs_vm = HsVm::default();
    hs_vm.set_global("door_opened", HsValue::Bool(false));
    table
        .load_scripts_into_vm(
            &[HsBinaryScriptMeta {
                name: "open_airlock".into(),
                script_type: HsScriptType::Startup,
                return_type: 4,
                root: HsBinaryHandle::new(0, 1),
                param_names: vec![],
            }],
            &["door_opened".into()],
            &mut hs_vm,
        )
        .unwrap();

    let mut host = RecordingHost::default();
    world.step_with_vms(&mut host, Some(&mut hs_vm), None);
    assert_eq!(world.device_groups.get_value(0), 1.0);
    assert_eq!(hs_vm.get_global("door_opened"), Some(&HsValue::Bool(true)));
}

#[test]
fn collision_bvh_grounds_crates_detonates_rockets_on_walls_and_occludes_blast_los() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x9001);
    let mut host = RecordingHost::default();

    // Static world: solid floor z in [-1, 0] and solid cover wall x in [4.5, 5.5]
    world.collision = CollisionWorld::from_aabbs(&[
        (
            Aabb {
                min: [-30.0, -30.0, -1.0],
                max: [30.0, 30.0, 0.0],
            },
            1,
        ),
        (
            Aabb {
                min: [4.5, -5.0, 0.0],
                max: [5.5, 5.0, 6.0],
            },
            2,
        ),
    ]);

    // 1. Falling dynamic crate settles onto the floor at z = bounding_radius (0.5)
    let mut falling_crate = SimObject::new(ObjectClass::Crate, 0x55, [-5.0, 0.0, 1.0]);
    falling_crate.bounding_radius = 0.5;
    let crate_h = world.spawn_object(falling_crate).unwrap();

    // 2. Shooter fires rocket straight into the solid wall at x = 4.5
    let mut shooter = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 1.0]);
    shooter.live_physics = LivePhysicsState::Fixed;
    shooter.weapon = Some(WeaponSlotState::rocket_launcher(0x10, 0x20));
    let shooter_h = world.spawn_object(shooter).unwrap();
    let _shooter_p = world.spawn_player(Some(0), 0, shooter_h).unwrap();

    // Exposed enemy on SAME side of the wall (x = 3.5 -> 1.0 wu from wall blast!)
    let mut exposed = SimObject::new(ObjectClass::Biped, 1, [3.5, 1.0, 1.0]);
    exposed.live_physics = LivePhysicsState::Fixed;
    let exposed_h = world.spawn_object(exposed).unwrap();

    // Covered enemy BEHIND the solid wall (x = 6.0 -> 1.5 wu from blast, but wall blocks LOS!)
    let mut covered = SimObject::new(ObjectClass::Biped, 1, [6.0, 0.0, 1.0]);
    covered.live_physics = LivePhysicsState::Fixed;
    let covered_h = world.spawn_object(covered).unwrap();

    assert!(world.fire_weapon(shooter_h, [1.0, 0.0, 0.0], &mut host));
    for _ in 0..40 {
        world.step(&mut host);
    }

    // Crate landed on floor (z == 0.5) with zero downward velocity
    let c = world.objects.get(crate_h).unwrap();
    assert!((c.position[2] - 0.5).abs() < 1e-3, "crate pos={:?}", c.position);
    assert!(c.velocity[2].abs() < 1e-4, "crate vel={:?}", c.velocity);

    // Rocket detonated against wall at x=4.5: killed exposed enemy, zero damage to covered enemy!
    assert!(world.projectiles.is_empty());
    assert!(!world.objects.get(exposed_h).unwrap().alive);
    assert!(world.objects.get(covered_h).unwrap().alive);
    assert_eq!(world.objects.get(covered_h).unwrap().shield_vitality, 70.0);
}

#[test]
fn regression_batch9_hsc_booleans_indices_dag_swept_proj_collision_and_motion() {
    use blam_sim::geometry::CollisionTriangle;
    use blam_sim::haloscript::HsExpr;
    use blam_sim::SimError;

    // Defects 1 & 2: CU4 0xFFFF_FF00 false / 0xFFFF_FF01 true + GlobalsRef/ParamRef use node.data
    let prim = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE;
    let glob = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE | hs_node_flags::VARIABLE;
    let param = hs_node_flags::PERMANENT
        | hs_node_flags::PRIMITIVE
        | hs_node_flags::VARIABLE
        | hs_node_flags::PARAMETER;
    let grp = hs_node_flags::PERMANENT;
    let test_nodes = [
        // 0: bool false encoded with CU4 0xFFFF_FF00 fill word
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 5,
            flags: prim,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 0xffff_ff00,
            line_number: 1,
            reserved: 0,
        },
        // 1: bool true encoded with CU4 0xFFFF_FF01 fill word
        HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 5,
            flags: prim,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 0xffff_ff01,
            line_number: 1,
            reserved: 0,
        },
        // 2: GlobalsRef with empty string_offset, opcode=8 (value_type), data=1 (real global index!)
        HsSyntaxNode {
            generation: 1,
            opcode: 8,
            value_type: 8,
            flags: glob,
            next_sibling: u32::MAX,
            string_offset: 0, // points to ""
            data: 1,
            line_number: 1,
            reserved: 0,
        },
        // 3: ParameterRef with empty string_offset, opcode=6 (value_type), data=1 (real param index!)
        HsSyntaxNode {
            generation: 1,
            opcode: 6,
            value_type: 6,
            flags: param,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: 1,
            line_number: 1,
            reserved: 0,
        },
    ];
    let mut raw = Vec::new();
    for n in &test_nodes {
        raw.extend_from_slice(&HsSyntaxTable::encode_node(n));
    }
    let table = HsSyntaxTable::from_raw_bytes(&raw, vec![0]).unwrap();
    let globals = vec!["g0".to_string(), "g1_real".to_string()];
    let params = vec!["p0".to_string(), "p1_real".to_string()];
    assert_eq!(
        table
            .decode_expr(HsBinaryHandle::new(0, 1), &[], &globals, &params)
            .unwrap(),
        HsExpr::Literal(HsValue::Bool(false))
    );
    assert_eq!(
        table
            .decode_expr(HsBinaryHandle::new(1, 1), &[], &globals, &params)
            .unwrap(),
        HsExpr::Literal(HsValue::Bool(true))
    );
    assert_eq!(
        table
            .decode_expr(HsBinaryHandle::new(2, 1), &[], &globals, &params)
            .unwrap(),
        HsExpr::Symbol("g1_real".to_string())
    );
    assert_eq!(
        table
            .decode_expr(HsBinaryHandle::new(3, 1), &[], &globals, &params)
            .unwrap(),
        HsExpr::Symbol("p1_real".to_string())
    );

    // Defect 3: Shared-node DAG blowup rejected fast via hs_syntax_node_budget
    // 10-level binary DAG: each level i has 2 wrapper nodes referencing level i+1 (2^10 = 1024 >> 30 nodes)
    let mut dag_nodes = Vec::new();
    for lvl in 0..10u16 {
        let base = lvl * 3;
        let child_target = if lvl + 1 < 10 {
            HsBinaryHandle::new((lvl + 1) * 3, 1).0
        } else {
            u32::MAX
        };
        // base+0: Group -> child base+1
        dag_nodes.push(HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 4,
            flags: grp,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: HsBinaryHandle::new(base + 1, 1).0,
            line_number: 1,
            reserved: 0,
        });
        // base+1: Group -> child_target, next_sibling base+2
        dag_nodes.push(HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 4,
            flags: grp,
            next_sibling: HsBinaryHandle::new(base + 2, 1).0,
            string_offset: 0,
            data: child_target,
            line_number: 1,
            reserved: 0,
        });
        // base+2: Group -> child_target, next_sibling NULL
        dag_nodes.push(HsSyntaxNode {
            generation: 1,
            opcode: 0,
            value_type: 4,
            flags: grp,
            next_sibling: u32::MAX,
            string_offset: 0,
            data: child_target,
            line_number: 1,
            reserved: 0,
        });
    }
    let mut dag_raw = Vec::new();
    for n in &dag_nodes {
        dag_raw.extend_from_slice(&HsSyntaxTable::encode_node(n));
    }
    let dag_table = HsSyntaxTable::from_raw_bytes(&dag_raw, vec![0]).unwrap();
    assert!(matches!(
        dag_table.decode_expr(HsBinaryHandle::new(0, 1), &[], &[], &[]),
        Err(SimError::InvalidPacketField {
            field: "hs_syntax_node_budget",
            ..
        })
    ));

    // Defect 4a & 4b: Swept fast projectile hits thin target mid-tick AND cannot hit vehicle behind wall
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 123);
    let mut host = RecordingHost::default();
    world.collision = CollisionWorld::from_aabbs(&[(
        Aabb {
            min: [4.5, -5.0, -5.0],
            max: [5.5, 5.0, 5.0],
        },
        1,
    )]);
    // Large vehicle standing behind the wall with bounding_radius = 2.0 (reaches x = 4.5!)
    let mut covered_veh = SimObject::new(ObjectClass::Vehicle, 0x30, [6.5, 0.0, 1.0]);
    covered_veh.live_physics = LivePhysicsState::Fixed;
    covered_veh.bounding_radius = 2.0;
    let veh_h = world.spawn_object(covered_veh).unwrap();
    // Shooter fires a fast AR bullet (speed 120 wu/s = 2.0 wu/tick!) at the wall from x=3.5
    let mut shooter = SimObject::new(ObjectClass::Biped, 1, [3.5, 0.0, 1.0]);
    shooter.live_physics = LivePhysicsState::Fixed;
    let mut fast_ar = WeaponSlotState::assault_rifle(1, 2);
    fast_ar.projectile_speed = 120.0;
    shooter.weapon = Some(fast_ar);
    let shooter_h = world.spawn_object(shooter).unwrap();
    assert!(world.fire_weapon(shooter_h, [1.0, 0.0, 0.0], &mut host));
    world.step(&mut host);
    assert!(world.projectiles.is_empty()); // stopped by wall!
    assert_eq!(world.objects.get(veh_h).unwrap().shield_vitality, 70.0); // NOT hit through wall!

    // Fast bullet (120 wu/s = 2.0 wu/tick) hits thin biped (radius 0.2) at x=1.0 without tunneling!
    let mut open_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 124);
    let mut s2 = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 1.0]);
    s2.live_physics = LivePhysicsState::Fixed;
    s2.weapon = Some(fast_ar);
    let s2_h = open_world.spawn_object(s2).unwrap();
    let mut thin_target = SimObject::new(ObjectClass::Biped, 1, [1.0, 0.0, 1.0]);
    thin_target.live_physics = LivePhysicsState::Fixed;
    thin_target.bounding_radius = 0.2;
    let thin_h = open_world.spawn_object(thin_target).unwrap();
    assert!(open_world.fire_weapon(s2_h, [1.0, 0.0, 0.0], &mut host));
    open_world.step(&mut host);
    assert!(open_world.projectiles.is_empty());
    assert!(open_world.objects.get(thin_h).unwrap().shield_vitality < 70.0);

    // Swept ray-sphere f64 overflow & NaN guard: distant finite target at 1e20 & NaN target NOT falsely hit!
    let mut far_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 125);
    let mut s3 = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]);
    s3.live_physics = LivePhysicsState::Fixed;
    s3.weapon = Some(WeaponSlotState::assault_rifle(1, 2));
    let s3_h = far_world.spawn_object(s3).unwrap();
    let mut far_target = SimObject::new(ObjectClass::Biped, 1, [1e20, 0.0, 0.0]);
    far_target.live_physics = LivePhysicsState::Fixed;
    let far_h = far_world.spawn_object(far_target).unwrap();
    let mut nan_target = SimObject::new(ObjectClass::Biped, 1, [f32::NAN, 0.0, 0.0]);
    nan_target.live_physics = LivePhysicsState::Fixed;
    let nan_h = far_world.spawn_object(nan_target).unwrap();
    assert!(far_world.fire_weapon(s3_h, [1.0, 0.0, 0.0], &mut host));
    far_world.step(&mut host);
    assert_eq!(far_world.projectiles.len(), 1);
    assert_eq!(far_world.objects.get(far_h).unwrap().shield_vitality, 70.0);
    assert_eq!(far_world.objects.get(nan_h).unwrap().shield_vitality, 70.0);

    // Defect 5: Collision AABB/triangle/LOS/single-sided depenetration edge cases
    let unit_box = Aabb {
        min: [-1.0; 3],
        max: [1.0; 3],
    };
    assert!(!unit_box.intersects_ray([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], 5.0));
    assert!(!unit_box.intersects_ray([0.0; 3], [0.0; 3], -1.0));
    assert!(!unit_box.intersects_sphere([0.0; 3], -2.0));
    assert!(!unit_box.intersects_sphere([f32::NAN, 0.0, 0.0], 1.0));

    let huge_tri = CollisionTriangle {
        v0: [0.0, 0.0, 0.0],
        v1: [1e20, 0.0, 0.0],
        v2: [0.0, 1e20, 0.0],
        material_index: 0,
        double_sided: false,
    };
    assert!(huge_tri.is_valid());
    assert!(huge_tri.normal().iter().all(|v| v.is_finite()));
    let degen_tri = CollisionTriangle {
        v0: [1.0, 1.0, 1.0],
        v1: [1.0, 1.0, 1.0],
        v2: [1.0, 1.0, 1.0],
        material_index: 0,
        double_sided: false,
    };
    assert!(degen_tri.closest_point([2.0, 3.0, 4.0]).iter().all(|v| v.is_finite()));
    // Far-apart LOS across wall does not overflow to false true
    assert!(!world.collision.has_line_of_sight([-1e20, 0.0, 1.0], [1e20, 0.0, 1.0]));

    // Single-sided floor triangle (+Z normal) pushes a slightly penetrated sphere UPWARD
    let single_floor = CollisionWorld::build(vec![CollisionTriangle {
        v0: [-10.0, -10.0, 0.0],
        v1: [10.0, -10.0, 0.0],
        v2: [0.0, 10.0, 0.0],
        material_index: 1,
        double_sided: false,
    }]);
    let (pushed, grounded) = single_floor.resolve_sphere_contacts([0.0, 0.0, -0.1], 0.5);
    assert!(grounded);
    assert!((pushed[2] - 0.5).abs() < 1e-4, "expected +0.5 pushout, got {pushed:?}");

    // Defect 6: Motion selected_item_index preserved, facing_angle & unused bits validated, f64 snapback
    let item_only = PlayerMotionUpdate {
        selected_item_index: 2,
        ..Default::default()
    };
    let mut bw = BitWriter::new();
    item_only.encode_bits(false, &mut bw).unwrap();
    let dec_item = PlayerMotionUpdate::decode_bits(false, &mut BitReader::new(bw.as_bytes())).unwrap();
    assert_eq!(dec_item.selected_item_index, 2);

    let bad_angle = PlayerMotionUpdate {
        facing_angle: 4.0,
        ..Default::default()
    };
    assert!(bad_angle.validate(false).is_err());

    let bad_aim_bits = PlayerMotionUpdate {
        aim_assist: Some(AimAssistTarget {
            aim_type: 2,
            target_entity_id: 1 << 15, // garbage bit inside 11..30
            model_target_index: None,
            primary_autoaim: 0.0,
            magnetism: 0.0,
            use_world_point_only: false,
        }),
        ..Default::default()
    };
    assert!(bad_aim_bits.validate(false).is_err());

    let bad_aim_mt = PlayerMotionUpdate {
        aim_assist: Some(AimAssistTarget {
            aim_type: 2,
            target_entity_id: 5,
            model_target_index: Some(1), // forbidden for aim_type == 2
            primary_autoaim: 0.0,
            magnetism: 0.0,
            use_world_point_only: false,
        }),
        ..Default::default()
    };
    assert!(bad_aim_mt.validate(false).is_err());

    assert_eq!(
        reconcile_predicted_position([2e20, 0.0, 0.0], [0.0; 3], 1e20),
        Some(SimulationEventType::AuthorityIgnoredPredictedPosition)
    );
}
