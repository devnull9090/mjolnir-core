//! End-to-end integration and regression tests for Batch 10:
//! - Exact CU4 Reach sector 5-plane convex triangular prisms (`0x2e477a..0x2e48e6`,
//!   `0x70` B stride) including concave L-shaped sectors, CW/CCW winding, and raw parsing,
//! - Exact CU4 `0x14`-byte `HsStackFrame` (`0x1fe910`/`0x1fe9c0`/`0x1fea30`),
//!   `hs_destination_pointer` (`0x1fe080`, `0x5c3` scenario global bias), and
//!   cycle-safe `walk_hs_thread_stack`,
//! - Clean-room 4-point raycast vehicle suspension (`Warthog` / `Ghost`) driving
//!   over static `CollisionWorld` terrain & ramps inside `SimulationWorld`.

use blam_sim::geometry::{
    Aabb, CollisionWorld, TriggerVolume, TriggerVolumePrism, TriggerVolumeShape,
    TRIGGER_VOLUME_PRISM_STRIDE,
};
use blam_sim::haloscript::{
    decode_hs_destination, walk_hs_thread_stack, HsDestinationTarget, HsStackFrame,
    HS_EXTERNAL_GLOBAL_COUNT, HS_SCENARIO_GLOBAL_SLOT_BIAS, HS_STACK_FRAME_SIZE,
    HS_THREAD_STACK_SIZE,
};
use blam_sim::physics::{step_vehicle_suspension, VehiclePhysicsType, VehicleSuspensionSpec};
use blam_sim::sim_core::{RecordingHost, SimObject, SimulationWorld};
use blam_sim::survival::GameOptionsMode;
use blam_sim::world::ObjectClass;

#[test]
fn reach_sector_convex_prisms_match_0x2e4820_including_concave_l_shape() {
    // Build a concave L-shaped sector out of 2 pre-triangulated 5-plane prisms:
    // Arm 1: triangle (0,0)-(4,0)-(0,1) + (4,0)-(4,1)-(0,1) -> box [0..4] x [0..1]
    // Arm 2: triangle (0,1)-(1,1)-(0,4) + (1,1)-(1,4)-(0,4) -> box [0..1] x [1..4]
    // Concave notch [1.5..4] x [1.5..4] is INSIDE the AABB [0..4]x[0..4] but OUTSIDE the sector!
    let p1 = TriggerVolumePrism::from_extruded_2d_triangle([0.0, 0.0], [4.0, 0.0], [0.0, 1.0], 0.0, 3.0)
        .unwrap();
    // Deliberately pass CW winding to verify automatic CCW normalization
    let p2 = TriggerVolumePrism::from_extruded_2d_triangle([4.0, 0.0], [0.0, 1.0], [4.0, 1.0], 0.0, 3.0)
        .unwrap();
    let p3 = TriggerVolumePrism::from_extruded_2d_triangle([0.0, 1.0], [1.0, 1.0], [0.0, 4.0], 0.0, 3.0)
        .unwrap();
    let p4 = TriggerVolumePrism::from_extruded_2d_triangle([1.0, 1.0], [1.0, 4.0], [0.0, 4.0], 0.0, 3.0)
        .unwrap();

    // Verify raw 0x70-byte CU4 tag-element roundtrip on p1
    let mut raw = vec![0u8; TRIGGER_VOLUME_PRISM_STRIDE];
    for (pi, plane) in p1.planes.iter().enumerate() {
        for (ci, &comp) in plane.iter().enumerate() {
            let off = pi * 16 + ci * 4;
            raw[off..off + 4].copy_from_slice(&comp.to_le_bytes());
        }
    }
    assert_eq!(TriggerVolumePrism::from_raw_bytes(&raw).unwrap(), p1);
    assert!(TriggerVolumePrism::from_raw_bytes(&raw[..0x6f]).is_none());

    let sector = TriggerVolume {
        name: "l_sector".into(),
        scale: 1.0,
        basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        origin: [0.0, 0.0, 0.0],
        shape: TriggerVolumeShape::SectorPrisms {
            bounds: [0.0, 4.0, 0.0, 4.0, 0.0, 3.0],
            prisms: vec![p1, p2, p3, p4],
        },
        kill_volume_index: None,
    };

    assert!(sector.contains_point([3.5, 0.5, 1.5])); // inside arm 1
    assert!(sector.contains_point([0.5, 3.5, 1.5])); // inside arm 2
    assert!(!sector.contains_point([2.5, 2.5, 1.5])); // inside AABB, outside concave L-notch!
    assert!(!sector.contains_point([0.5, 0.5, 3.5])); // above z_max
    assert!(!sector.contains_point([f32::NAN, 0.5, 1.0]));

    // Empty prism list returns false (matching 0x2e477f `test r8d, r8d; jle false`)
    let empty_sector = TriggerVolume {
        shape: TriggerVolumeShape::SectorPrisms {
            bounds: [0.0, 4.0, 0.0, 4.0, 0.0, 3.0],
            prisms: vec![],
        },
        ..sector
    };
    assert!(!empty_sector.contains_point([0.5, 0.5, 1.0]));

    // Degenerate collinear triangle or inverted Z bounds rejected
    assert!(
        TriggerVolumePrism::from_extruded_2d_triangle([0.0, 0.0], [1.0, 1.0], [2.0, 2.0], 0.0, 1.0)
            .is_none()
    );
    assert!(
        TriggerVolumePrism::from_extruded_2d_triangle([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], 2.0, 1.0)
            .is_none()
    );
}

#[test]
fn hs_stack_frame_destination_resolver_and_cycle_safe_walker_match_cu4() {
    assert_eq!(HS_STACK_FRAME_SIZE, 0x14);
    assert_eq!(HS_SCENARIO_GLOBAL_SLOT_BIAS, HS_EXTERNAL_GLOBAL_COUNT);
    assert_eq!(HS_SCENARIO_GLOBAL_SLOT_BIAS, 0x5c3);

    // Verify all 4 hs_destination_pointer kinds (0x1fe080..0x1fe0f2)
    assert_eq!(decode_hs_destination(0x0000_0000), HsDestinationTarget::Null);
    assert_eq!(
        decode_hs_destination((0x0024u32 << 16) | 1),
        HsDestinationTarget::Stack { offset: 0x24 }
    );
    assert_eq!(
        decode_hs_destination((0x8007u32 << 16) | 2),
        HsDestinationTarget::ExternalGlobal { index: 7 }
    );
    assert_eq!(
        decode_hs_destination((0x0004u32 << 16) | 2),
        HsDestinationTarget::ScenarioGlobal {
            index: 4,
            table_slot: 0x5c3 + 4,
        }
    );
    assert_eq!(decode_hs_destination(0x0000_0003), HsDestinationTarget::ThreadResult);

    // Build a 3-frame call stack inside a 0x500-byte hs_thread stack buffer
    let mut stack = [0u8; HS_THREAD_STACK_SIZE];
    let f0 = HsStackFrame {
        expression_index: 0x1001_0001,
        script_index: 0,
        destination: 3, // ThreadResult
        parameters_offset: -1,
        parent_frame_offset: -1, // root frame
        size: 0x10,
        reserved: 0,
    };
    let f1 = HsStackFrame {
        expression_index: 0x1002_0005,
        script_index: 2,
        destination: (0x0014u32 << 16) | 1, // Stack offset 0x14
        parameters_offset: 0x38,
        parent_frame_offset: 0x00,
        size: 0x0c,
        reserved: 0,
    };
    let f2 = HsStackFrame {
        expression_index: 0x1003_0009,
        script_index: -1,
        destination: (0x0002u32 << 16) | 2, // ScenarioGlobal 2
        parameters_offset: -1,
        parent_frame_offset: 0x24,
        size: 0x04,
        reserved: 0,
    };
    stack[0x00..0x14].copy_from_slice(&f0.to_le_bytes());
    stack[0x24..0x38].copy_from_slice(&f1.to_le_bytes());
    stack[0x44..0x58].copy_from_slice(&f2.to_le_bytes());

    let walked = walk_hs_thread_stack(&stack, 0x44);
    assert_eq!(walked.len(), 3);
    assert_eq!(walked[0], (0x44, f2));
    assert_eq!(walked[1], (0x24, f1));
    assert_eq!(walked[2], (0x00, f0));

    // Cycle safety: link f0 -> 0x44 and confirm walker terminates cleanly after 3 unique frames
    let mut cyc = f0;
    cyc.parent_frame_offset = 0x44;
    stack[0x00..0x14].copy_from_slice(&cyc.to_le_bytes());
    assert_eq!(walk_hs_thread_stack(&stack, 0x44).len(), 3);

    // Out-of-bounds offset safely yields empty
    assert!(walk_hs_thread_stack(&stack, (HS_THREAD_STACK_SIZE - 4) as i16).is_empty());
    assert!(walk_hs_thread_stack(&stack, -1).is_empty());
}

#[test]
fn vehicle_suspension_drives_steers_hovers_and_guards_nan_in_simulation_world() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x4242);
    let mut host = RecordingHost::default();
    world.collision = CollisionWorld::from_aabbs(&[(
        Aabb {
            min: [-100.0, -100.0, -2.0],
            max: [100.0, 100.0, 0.0],
        },
        1,
    )]);

    // Spawn a Warthog (`HumanJeep`) above the floor and drive forward while turning left
    let mut hog = SimObject::new(ObjectClass::Vehicle, 0x70, [0.0, 0.0, 0.85]);
    let spec = VehicleSuspensionSpec::warthog();
    hog.vehicle_physics = Some(VehiclePhysicsType::HumanJeep);
    hog.vehicle_suspension = Some(spec);
    hog.vehicle_throttle = 1.0;
    hog.vehicle_steer = 0.5;
    let hog_h = world.spawn_object(hog).unwrap();

    // Spawn a Ghost (`AlienScout`) hovering slightly higher with lateral slip to verify grip damping
    let mut ghost = SimObject::new(ObjectClass::Vehicle, 0x71, [0.0, 10.0, 0.95]);
    ghost.vehicle_physics = Some(VehiclePhysicsType::AlienScout);
    ghost.vehicle_suspension = Some(VehicleSuspensionSpec::ghost());
    ghost.vehicle_throttle = 1.0;
    ghost.velocity = [0.0, 4.0, 0.0]; // pure lateral slide initially
    let ghost_h = world.spawn_object(ghost).unwrap();

    for _ in 0..90 {
        world.step(&mut host);
    }

    let hog_after = world.objects.get(hog_h).unwrap();
    // Warthog supported cleanly above z = 0 floor, moved forward & turned into +Y!
    assert!(hog_after.position[2] >= spec.hull_radius && hog_after.position[2] < 1.2);
    assert!(hog_after.position[0] > 2.0);
    assert!(hog_after.position[1] > 1.0);
    assert!(hog_after.forward[1] > 0.5);
    assert!(hog_after.position.iter().all(|v| v.is_finite()));

    let ghost_after = world.objects.get(ghost_h).unwrap();
    // Ghost damped its initial +Y lateral slip while accelerating along +X
    assert!(ghost_after.velocity[0] > 8.0);
    assert!(ghost_after.velocity[1].abs() < 0.5);
    assert!(ghost_after.position[2] > 0.5 && ghost_after.position[2] < 1.3);

    // Direct edge-case guard check: NaN dt / huge forward / yaw_delta overflow / hull_radius overflow
    let safe = step_vehicle_suspension(
        [0.0, 0.0, 0.8],
        [1e20, 0.0, 0.0],
        [0.0; 3],
        [0.0; 3],
        f32::NAN,
        f32::NAN,
        &spec,
        &world.collision,
        4.171_259_4,
        1.0 / 60.0,
    );
    assert!(safe.position.iter().all(|v| v.is_finite()));
    assert!(safe.forward.iter().all(|v| v.is_finite()));
    assert!(safe.velocity.iter().all(|v| v.is_finite()));
    assert_eq!(safe.grounded_wheels, 4);

    let bad_dt = step_vehicle_suspension(
        [1.0, 2.0, 3.0],
        [1.0, 0.0, 0.0],
        [0.0; 3],
        [0.0; 3],
        1.0,
        0.0,
        &spec,
        &world.collision,
        4.171_259_4,
        -1.0,
    );
    assert_eq!(bad_dt.position, [1.0, 2.0, 3.0]);

    // Defect 1: finite yaw_delta overflow (turn_rate = 1e38, dt = 10) never yields NaN forward
    let mut overflow_yaw_spec = spec;
    overflow_yaw_spec.turn_rate_rad_per_sec = 1e38;
    let yaw_safe = step_vehicle_suspension(
        [0.0, 0.0, 0.8],
        [1.0, 0.0, 0.0],
        [0.0; 3],
        [0.0; 3],
        0.0,
        1.0,
        &overflow_yaw_spec,
        &world.collision,
        4.171_259_4,
        10.0,
    );
    assert!(yaw_safe.forward.iter().all(|v| v.is_finite()));
    assert!(yaw_safe.position.iter().all(|v| v.is_finite()));

    // Defect 2: huge hull_radius near f32::MAX rolls back cleanly instead of writing non-finite pos
    let mut huge_hull_spec = spec;
    huge_hull_spec.hull_radius = 2e38;
    let hull_safe = step_vehicle_suspension(
        [0.0, 0.0, 0.8],
        [1.0, 0.0, 0.0],
        [0.0; 3],
        [0.0; 3],
        0.0,
        0.0,
        &huge_hull_spec,
        &world.collision,
        4.171_259_4,
        1.0 / 60.0,
    );
    assert!(hull_safe.position.iter().all(|v| v.is_finite()));

    // Defect 3: live vehicles honor SimulationWorld::physics.velocity_frame
    let mut vf_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x4243);
    vf_world.collision = world.collision.clone();
    vf_world.physics.velocity_frame = [6.0, 0.0, 0.0];
    let mut idle_hog = SimObject::new(ObjectClass::Vehicle, 0x70, [0.0, 0.0, 0.85]);
    idle_hog.vehicle_suspension = Some(spec);
    let idle_h = vf_world.spawn_object(idle_hog).unwrap();
    for _ in 0..30 {
        vf_world.step(&mut host);
    }
    assert!(vf_world.objects.get(idle_h).unwrap().position[0] > 2.5);

    // Defect 4: killing a grounded Warthog settles onto hull_radius (0.45), NOT levitating to bounding_radius (2.0)!
    vf_world.physics.velocity_frame = [0.0; 3];
    vf_world.objects.get_mut(idle_h).unwrap().alive = false;
    for _ in 0..60 {
        vf_world.step(&mut host);
    }
    let dead_z = vf_world.objects.get(idle_h).unwrap().position[2];
    assert!(
        (dead_z - spec.hull_radius).abs() < 0.05,
        "dead Warthog should settle on hull_radius ({}), got z={}",
        spec.hull_radius,
        dead_z
    );
}
