//! Integration cross-check tests for Batch 11 CU4 models:
//! - AI `g_behavior_definitions` (`0x993320`) taxonomy + top-level behavior selector
//! - 4-channel `cs_atom` command-script queue (`0x7d5080`, `0x08e7a0`, `0x1ec`-byte layout)
//! - 6-group 13-DOF quintic minimum-jerk `ObserverCamera` (`0x233370`, `0x234720..0x235840`)
//! - Rumble -> `input_set_rumble` (`0x1a9610`) -> `XInputSetState` (`0x1a9750`) pipeline

use blam_sim::ai::{
    cs_atom_spec, find_behavior_index, select_top_level_behavior, AiBehaviorMask,
    CommandScriptState, CsAtomChannel, CsAtomSlot, AI_BEHAVIOR_ACTION_COUNT,
    AI_BEHAVIOR_CATEGORY_COUNT, AI_BEHAVIOR_COMPOSITE_COUNT, AI_BEHAVIOR_CONCRETE_COUNT,
    AI_BEHAVIOR_CONCRETE_DEF_COUNT, AI_BEHAVIOR_IMPULSE_COUNT, AI_BEHAVIOR_NAMES,
    AI_BEHAVIOR_SUBSTATE_DECORATORS, AI_BEHAVIOR_SUBSTATE_DECORATOR_COUNT,
    AI_BEHAVIOR_TOTAL_COUNT, AI_COMBAT_STATUS_ACTIVE, AI_COMBAT_STATUS_ALERT,
    AI_COMBAT_STATUS_ASLEEP, AI_COMBAT_STATUS_BROKEN, AI_COMBAT_STATUS_IDLE,
    AI_COMPOSITE_BEHAVIORS, CS_ATOM_SLOT_SIZE, CS_ATOM_SPECS,
};
use blam_sim::audio_fx::{RumbleMotorOutput, RumbleProfileGate, RumbleState};
use blam_sim::camera::{
    observer_user_offsets, ObserverCamera, ObserverGroup, ObserverPose, QuinticCoeffs,
    OBSERVER_POLY_DOF_COUNT, OBSERVER_POLY_VEC_BYTES, OBSERVER_POLY_WIDTHS,
    OBSERVER_STORAGE_WIDTHS, OBSERVER_USER_STRIDE,
};
use blam_sim::chud::{
    PROFILE_DISABLE_IMPULSE_TRIGGERS_OFFSET, PROFILE_DISABLE_VIBRATION_OFFSET,
    PROFILE_SWAP_TRIGGERS_OFFSET,
};
use std::mem::{offset_of, size_of};

#[test]
fn ai_behavior_definition_taxonomy_and_selector_match_cu4() {
    assert_eq!(
        AI_BEHAVIOR_IMPULSE_COUNT + AI_BEHAVIOR_COMPOSITE_COUNT + AI_BEHAVIOR_ACTION_COUNT,
        AI_BEHAVIOR_CONCRETE_DEF_COUNT
    );
    assert_eq!(
        AI_BEHAVIOR_CONCRETE_DEF_COUNT + AI_BEHAVIOR_SUBSTATE_DECORATOR_COUNT,
        AI_BEHAVIOR_CONCRETE_COUNT
    );
    assert_eq!(
        AI_BEHAVIOR_CONCRETE_COUNT + AI_BEHAVIOR_CATEGORY_COUNT,
        AI_BEHAVIOR_TOTAL_COUNT
    );

    for &(idx, name) in &AI_BEHAVIOR_SUBSTATE_DECORATORS {
        assert_eq!(AI_BEHAVIOR_NAMES[idx as usize], name);
        assert!(name.contains('@'));
    }

    for comp in &AI_COMPOSITE_BEHAVIORS {
        assert_eq!(AI_BEHAVIOR_NAMES[comp.index as usize], comp.name);
        if let Some(p) = comp.parent {
            assert!((p as usize) < AI_BEHAVIOR_TOTAL_COUNT);
        }
    }

    // Selector priority aligns with CU4 combat status scale:
    // obey > broken (>=6) > self_preservation (>=3) > engage (>=3) > alert (>=2) > guard (>=1) > idle (0).
    let mask = AiBehaviorMask::from_names(&[
        "root",
        "obey",
        "guard",
        "combat",
        "broken behavior",
        "engage",
        "self_preservation",
        "alert",
        "idle",
    ]);
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_ALERT, false, false, true),
        find_behavior_index("obey").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_BROKEN, true, false, false),
        find_behavior_index("broken behavior").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_ACTIVE, false, true, false),
        find_behavior_index("self_preservation").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_ACTIVE, false, false, false),
        find_behavior_index("engage").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_ALERT, false, false, false),
        find_behavior_index("alert").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_IDLE, false, false, false),
        find_behavior_index("guard").map(|i| i as u16)
    );
    assert_eq!(
        select_top_level_behavior(&mask, AI_COMBAT_STATUS_ASLEEP, false, false, false),
        find_behavior_index("idle").map(|i| i as u16)
    );
}

#[test]
fn command_script_four_channel_execution_and_abort_gates() {
    assert_eq!(size_of::<CsAtomSlot>(), CS_ATOM_SLOT_SIZE);
    assert_eq!(offset_of!(CsAtomSlot, opcode), 0x00);
    assert_eq!(offset_of!(CsAtomSlot, flags), 0x01);
    assert_eq!(offset_of!(CsAtomSlot, status), 0x02);
    assert_eq!(offset_of!(CsAtomSlot, payload), 0x04);
    assert_eq!(CS_ATOM_SPECS.len(), 33);
    assert_eq!(cs_atom_spec(0x00).unwrap().hs_name, Some("cs_pause"));
    assert_eq!(cs_atom_spec(0x12).unwrap().hs_name, Some("cs_fly_to"));
    assert_eq!(cs_atom_spec(0x1a).unwrap().hs_name, Some("cs_play_sound"));

    let mut cs = CommandScriptState::new(7);
    cs.abort_policy.abort_on_alert = true;

    // Push concurrent atoms on all 4 channels (Movement, Combat, Vocal, Pause).
    assert_eq!(cs.push_atom(0x12, true, None), Some(CsAtomChannel::Movement));
    assert_eq!(cs.push_atom(0x08, false, Some(3)), Some(CsAtomChannel::Combat));
    assert_eq!(cs.push_atom(0x0f, false, Some(2)), Some(CsAtomChannel::Vocal));
    assert_eq!(cs.push_atom(0x00, true, Some(4)), Some(CsAtomChannel::Pause));
    assert!(cs.is_thread_blocked());

    assert_eq!(cs.tick(), 0);
    assert_eq!(cs.tick(), 1); // Vocal done
    assert_eq!(cs.tick(), 1); // Combat done
    assert_eq!(cs.tick(), 1); // Pause done
    assert!(cs.is_thread_blocked()); // Movement (cs_fly_to) still blocking

    // Combat status 1 (guard/idle) does NOT abort; status 2 (alert) DOES abort cleanly.
    assert!(!cs.check_abort(false, AI_COMBAT_STATUS_IDLE, false));
    assert!(cs.check_abort(false, AI_COMBAT_STATUS_ALERT, false));
    assert!(!cs.is_thread_blocked());
    assert!(!cs.has_active_atom());
}

#[test]
fn observer_quintic_layout_moving_target_roll_and_target_velocity_end_to_end() {
    assert_eq!(OBSERVER_STORAGE_WIDTHS.iter().sum::<usize>(), 16);
    assert_eq!(OBSERVER_POLY_WIDTHS.iter().sum::<usize>(), OBSERVER_POLY_DOF_COUNT);
    assert_eq!(
        observer_user_offsets::DISPLACEMENTS + OBSERVER_POLY_VEC_BYTES,
        OBSERVER_USER_STRIDE
    );

    // Verify all 6 boundary conditions on QuinticCoeffs with non-zero target velocity.
    let q = QuinticCoeffs::solve(0.5, 4.0, -1.2, 0.8, -2.5).unwrap();
    assert!(q.eval_position(0.5).abs() < 1e-11);
    assert!((q.eval_velocity(0.5) - (-1.2)).abs() < 1e-11);
    assert!((q.eval_acceleration(0.5) - 0.8).abs() < 1e-10);
    assert!((q.eval_position(0.0) - 4.0).abs() < 1e-11);
    assert!((q.eval_velocity(0.0) - (-2.5)).abs() < 1e-11);
    assert!(q.eval_acceleration(0.0).abs() < 1e-11);

    // 1) Smooth 60 Hz blend across 0.5 s with 180-deg yaw (verifying up never flips) & faster FOV timer.
    let mut cam = ObserverCamera::new(ObserverPose::default());
    let tgt = ObserverPose {
        focus_position: [6.0, -3.0, 1.5],
        focus_distance: 3.0,
        fov_radians: 110.0_f32.to_radians(),
        forward: [-1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        ..Default::default()
    };
    cam.set_target(tgt, 0.5);
    cam.set_group_timer(ObserverGroup::FieldOfView, 0.25);

    for tick in 0..30 {
        cam.step(1.0 / 60.0);
        assert!(cam.current.is_finite());
        assert!(cam.current.up[2] > 0.999, "tick {tick}: up inverted {:?}", cam.current.up);
        let eye = cam.world_eye_position();
        assert!(eye.iter().all(|v| v.is_finite()));
        if tick == 14 {
            assert!((cam.current.fov_radians - tgt.fov_radians).abs() < 1e-4);
            assert!((cam.current.focus_position[0] - 3.0).abs() < 1e-3);
            assert!((cam.current.focus_position[1] - (-1.5)).abs() < 1e-3);
            assert!((cam.current.focus_position[2] - 0.75).abs() < 1e-3);
        }
    }
    assert!((cam.current.focus_position[0] - 6.0).abs() < 1e-4);
    assert!((cam.current.forward[0] - (-1.0)).abs() < 1e-4);

    // 2) Moving target + non-zero target_velocity + simultaneous roll (target.up != current.up).
    let mut track_cam = ObserverCamera::new(ObserverPose::default());
    let dt = 1.0 / 60.0;
    track_cam.target_velocity = [2.0, 0.0, 0.0];
    track_cam.set_target(
        ObserverPose {
            focus_position: [1.0, 0.0, 0.0],
            forward: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0], // 90 deg roll
            ..Default::default()
        },
        0.5,
    );
    for tick in 0..30 {
        track_cam.target.focus_position[0] += track_cam.target_velocity[0] * dt;
        track_cam.step(dt);
        if tick == 14 {
            // Roll must be halfway (~45 deg) at midpoint, not stuck at 0 until final tick!
            assert!((track_cam.current.up[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03);
            assert!((track_cam.current.up[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03);
        }
    }
    // Arrival preserves group 0 target_velocity (-2.0 in countdown convention) and exact target position.
    assert!((track_cam.current.focus_position[0] - track_cam.target.focus_position[0]).abs() < 1e-4);
    assert!((track_cam.velocities[0] - (-2.0)).abs() < 1e-4);
    assert!((track_cam.current.up[1] - 1.0).abs() < 1e-4);
}

#[test]
fn rumble_to_xinput_profile_gates_and_quantization_match_cu4() {
    assert_eq!(size_of::<RumbleMotorOutput>(), 8);
    assert_eq!(offset_of!(RumbleMotorOutput, low_grip), 0x00);
    assert_eq!(offset_of!(RumbleMotorOutput, high_grip), 0x02);
    assert_eq!(offset_of!(RumbleMotorOutput, left_trigger), 0x04);
    assert_eq!(offset_of!(RumbleMotorOutput, right_trigger), 0x06);
    assert_eq!(PROFILE_SWAP_TRIGGERS_OFFSET, 0x08 + 0x14);
    assert_eq!(PROFILE_DISABLE_IMPULSE_TRIGGERS_OFFSET, 0x08 + 0x17);
    assert_eq!(PROFILE_DISABLE_VIBRATION_OFFSET, 0x08 + 0x18);

    let mut r = RumbleState::default();
    r.low_motor[0] = 1.0;
    r.high_motor[0] = 0.5;
    r.left_trigger[0] = 0.25;
    r.right_trigger[0] = 0.75;

    let normal = r.evaluate_motor_output(0, RumbleProfileGate::default(), false);
    assert_eq!(normal.low_grip, 65535);
    assert_eq!(normal.high_grip, 32768);
    assert_eq!(normal.left_trigger, 16384);
    assert_eq!(normal.right_trigger, 49151);

    let swapped = r.evaluate_motor_output(
        0,
        RumbleProfileGate {
            triggers_swapped: true,
            ..Default::default()
        },
        false,
    );
    assert_eq!(swapped.left_trigger, normal.right_trigger);
    assert_eq!(swapped.right_trigger, normal.left_trigger);

    let no_grip = r.evaluate_motor_output(
        0,
        RumbleProfileGate {
            vibration_disabled: true,
            ..Default::default()
        },
        false,
    );
    assert_eq!((no_grip.low_grip, no_grip.high_grip), (0, 0));
    assert_eq!((no_grip.left_trigger, no_grip.right_trigger), (16384, 49151));

    let no_trig = r.evaluate_motor_output(
        0,
        RumbleProfileGate {
            impulse_triggers_disabled: true,
            ..Default::default()
        },
        false,
    );
    assert_eq!((no_trig.low_grip, no_trig.high_grip), (65535, 32768));
    assert_eq!((no_trig.left_trigger, no_trig.right_trigger), (0, 0));

    assert_eq!(
        r.evaluate_motor_output(0, RumbleProfileGate::default(), true),
        RumbleMotorOutput::default()
    );
    r.low_motor[0] = f32::NAN;
    r.high_motor[0] = f32::INFINITY;
    let safe = r.evaluate_motor_output(0, RumbleProfileGate::default(), false);
    assert_eq!((safe.low_grip, safe.high_grip), (0, 0));
}
