//! End-to-end integration tests for Batch 7 (`geometry`, executable `HsVm`,
//! executable `MegaloVm`, and live `SimulationWorld::step_with_vms`).

use blam_sim::build_pin::CU4;
use blam_sim::geometry::{
    rvas as geom_rvas, DeviceState, TriggerVolume, CINEMATIC_GLOBALS_NONDET_TLS_OFFSET,
    CINEMATIC_GLOBALS_TLS_OFFSET, CINEMATIC_NEW_GLOBALS_TLS_OFFSET, DEVICE_GROUP_DATUM_SIZE,
    DEVICE_GROUP_MAX_COUNT, DEVICE_GROUP_TLS_OFFSET, KILL_VOLUME_TLS_OFFSET,
    SCRIPTED_CAMERA_GLOBALS_TLS_OFFSET, SOFT_CEILING_TLS_OFFSET,
};
use blam_sim::haloscript::{
    parse_hs_command, parse_hs_program, HsExpr, HsScriptType, HsStepOutcome, HsValue, HsVm,
    NullHsHost,
};
use blam_sim::megalo::{
    MegaloAction, MegaloCompareOp, MegaloCondition, MegaloNumRef, MegaloObjectSnapshot,
    MegaloTrigger, MegaloTriggerRole, MegaloVm, TriggerExecutionMode,
};
use blam_sim::physics::DEFAULT_GRAVITY_WU_S2;
use blam_sim::sandbox::properties::BoundaryShapeType;
use blam_sim::sandbox::LivePhysicsState;
use blam_sim::sim_core::{RecordingHost, SimObject, SimulationWorld};
use blam_sim::survival::GameOptionsMode;
use blam_sim::world::{
    ObjectClass, DEVICE_TYPE_MASK, TLS_DATA_ARRAYS, UE5_TYPE_REGISTRATIONS,
};

#[test]
fn geometry_constants_and_rvas_cross_check_world_tls() {
    assert_eq!(CU4.va(geom_rvas::SCENARIO_TRIGGER_VOLUME_TEST_POINT), 0x1_802e_4600);
    assert_eq!(CU4.va(geom_rvas::DEVICE_GROUPS_INITIALIZE), 0x1_805b_9940);
    assert_eq!(CU4.va(geom_rvas::CINEMATIC_INITIALIZE), 0x1_8021_0f90);

    // Every new geometry TLS offset is distinct from all core TLS_DATA_ARRAYS
    let new_offsets = [
        DEVICE_GROUP_TLS_OFFSET,
        KILL_VOLUME_TLS_OFFSET,
        SOFT_CEILING_TLS_OFFSET,
        CINEMATIC_GLOBALS_TLS_OFFSET,
        CINEMATIC_NEW_GLOBALS_TLS_OFFSET,
        CINEMATIC_GLOBALS_NONDET_TLS_OFFSET,
        SCRIPTED_CAMERA_GLOBALS_TLS_OFFSET,
    ];
    for &off in &new_offsets {
        assert!(off < 0x650);
        assert!(
            TLS_DATA_ARRAYS.iter().all(|a| a.tls_offset != Some(off)),
            "TLS offset 0x{off:x} collides with world::TLS_DATA_ARRAYS"
        );
    }
    assert_eq!(DEVICE_GROUP_DATUM_SIZE, 0x14);
    assert_eq!(DEVICE_GROUP_MAX_COUNT, 1_536);

    // Device classes match world::DEVICE_TYPE_MASK (0x190) and UE5_TYPE_REGISTRATIONS
    let dev_mask = (1u32 << (ObjectClass::Terminal as u32))
        | (1u32 << (ObjectClass::Machine as u32))
        | (1u32 << (ObjectClass::Control as u32));
    assert_eq!(dev_mask, DEVICE_TYPE_MASK);
    assert!(UE5_TYPE_REGISTRATIONS.iter().any(|r| &r.fourcc == b"cine"));
    assert!(UE5_TYPE_REGISTRATIONS.iter().any(|r| &r.fourcc == b"mach"));
}

#[test]
fn live_haloscript_vm_controls_volumes_devices_kill_volumes_and_cinematics() {
    let mut world = SimulationWorld::new(GameOptionsMode::Campaign, 123);
    let mut host = RecordingHost::default();
    let mut hs = HsVm::default();

    // Add trigger volume "airlock" and a linked kill volume "pit" (index 2)
    world
        .trigger_volumes
        .push(TriggerVolume::axis_aligned_box("airlock", [0.0, 0.0, 0.0], [10.0, 10.0, 5.0]));
    let mut pit = TriggerVolume::axis_aligned_box("pit", [50.0, 0.0, -10.0], [10.0, 10.0, 10.0]);
    pit.kill_volume_index = Some(2);
    world.trigger_volumes.push(pit);
    world.kill_volumes.disable(2);

    // Create a powered machine door backed by a device group + a door sitting inside the pit
    let pos_group = world.device_groups.add_group(0.0, false).unwrap();
    let mut door = SimObject::new(ObjectClass::Machine, 0x0000_0050, [5.0, 5.0, 0.0]);
    door.live_physics = LivePhysicsState::Fixed;
    door.device_state = Some(DeviceState {
        position_group: Some(pos_group),
        position_transition_time_secs: 0.5, // opens in 30 ticks at 60 Hz
        ..Default::default()
    });
    let door_h = world.spawn_object(door).unwrap();

    let mut pit_door = SimObject::new(ObjectClass::Machine, 0x0000_0051, [55.0, 5.0, -5.0]);
    pit_door.live_physics = LivePhysicsState::Fixed;
    let pit_door_h = world.spawn_object(pit_door).unwrap();

    // Spawn a player inside "airlock"
    let mut player_unit = SimObject::new(ObjectClass::Biped, 1, [3.0, 4.0, 2.0]);
    player_unit.live_physics = LivePhysicsState::Fixed;
    let unit_h = world.spawn_object(player_unit).unwrap();
    let _p_h = world.spawn_player(Some(0), 0, unit_h).unwrap();

    // Set active scene handle so cinematic_stop forwards it to RecordingHost (`Host[35]->slot_4`)
    world.cinematic.active_scene_handle = 0x55aa;

    // Cooperative script with `sleep` INSIDE a nested `(begin ...)` inside `(if ...)`!
    hs.define_global("player_unit", HsValue::Handle(unit_h.0));
    hs.define_global("airlock_door", HsValue::Handle(door_h.0));
    let script = parse_hs_program(
        r#"
        (sleep_until (volume_test_object "airlock" player_unit) 1)
        (if true
            (begin
                (device_set_position airlock_door 1.0)
                (cinematic_start)
                (cinematic_show_letterbox true)
                (sleep 30)
                (cinematic_stop)
                (soft_ceiling_enable 4 true)))
        "#,
    )
    .unwrap();
    hs.register_script("open_airlock", HsScriptType::Startup, script);

    world.step_with_vms(&mut host, Some(&mut hs), None);
    world.step_with_vms(&mut host, Some(&mut hs), None);
    assert!(world.cinematic.in_progress);
    assert!(world.cinematic.letterbox);
    assert!(!world.cinematic.ai_enabled);
    assert_eq!(world.device_groups.get_value(pos_group), 1.0);

    // Advance 30 ticks -> trailing statements after nested `(sleep 30)` execute cleanly!
    for _ in 0..30 {
        world.step_with_vms(&mut host, Some(&mut hs), None);
    }
    assert!(!world.cinematic.in_progress);
    assert!(world.cinematic.ai_enabled);
    assert!(world.soft_ceilings.is_enabled(4));
    assert_eq!(host.stopped_cinematic_scenes, vec![(0x55aa, world.tick)]);
    assert_eq!(
        world.eval_haloscript(&mut hs, "(device_get_position airlock_door)"),
        HsStepOutcome::Value(HsValue::Real(1.0))
    );

    // Negative indices return clean false / 0.0 instead of panicking or wrapping
    assert_eq!(
        world.eval_haloscript(&mut hs, "(kill_volume_enable -1)"),
        HsStepOutcome::Value(HsValue::Bool(false))
    );
    assert_eq!(
        world.eval_haloscript(&mut hs, "(device_group_get -3)"),
        HsStepOutcome::Value(HsValue::Real(0.0))
    );

    // Move unit into pit (disabled -> still alive), then enable kill volume 2:
    // unit is killed, while non-unit Machine `pit_door` stays alive!
    world.objects.get_mut(unit_h).unwrap().position = [55.0, 5.0, -5.0];
    world.step_with_vms(&mut host, Some(&mut hs), None);
    assert!(world.objects.get(unit_h).unwrap().alive);

    world.eval_haloscript(&mut hs, "(kill_volume_enable 2)");
    world.step_with_vms(&mut host, Some(&mut hs), None);
    assert!(!world.objects.get(unit_h).unwrap().alive);
    assert!(world.objects.get(pit_door_h).unwrap().alive);
}

#[test]
fn haloscript_parser_and_equality_edge_cases() {
    // Trailing line comment on bare command & leading block comment before parenthesized command
    assert!(parse_hs_command("physics_set_gravity 0.5 ; half gravity").is_ok());
    assert!(parse_hs_command(";* header *; (physics_set_gravity 0.5)").is_ok());
    assert!(parse_hs_command("foo) (bar").is_err());

    // Escaped strings + UTF-8 preserved; "nan"/"inf" stay symbols instead of Real
    let expr = parse_hs_command(r#"(print "line1\nλ" nan inf)"#).unwrap();
    if let HsExpr::List(items) = expr {
        assert_eq!(items[1], HsExpr::Literal(HsValue::String("line1\nλ".into())));
        assert_eq!(items[2], HsExpr::Symbol("nan".into()));
        assert_eq!(items[3], HsExpr::Symbol("inf".into()));
    } else {
        panic!("expected list");
    }

    // Exact integer equality above 2^24 and Bool != Long
    let mut vm = HsVm::default();
    let mut host = NullHsHost;
    assert_eq!(
        vm.eval_command("(= 16777217 16777216)", 0, &mut host),
        HsStepOutcome::Value(HsValue::Bool(false))
    );
    assert_eq!(
        vm.eval_command("(= true 1)", 0, &mut host),
        HsStepOutcome::Value(HsValue::Bool(false))
    );
}

#[test]
fn live_megalo_vm_runs_koth_scoring_cu4_extensions_and_end_round_short_circuit() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 777);
    let mut host = RecordingHost::default();
    let mut hs = HsVm::default();
    let mut megalo = MegaloVm::default();

    // Verify boundary shape guards negative radius and normalizes negative shape_bottom
    let neg_sphere = MegaloObjectSnapshot {
        object_handle: 1,
        position: [0.0; 3],
        label: 0,
        shape_type: BoundaryShapeType::Sphere,
        shape_width_or_radius: -5.0,
        shape_length: 0.0,
        shape_top: 0.0,
        shape_bottom: 0.0,
    };
    assert!(!neg_sphere.contains_point([0.0; 3]));
    let neg_bottom_cyl = MegaloObjectSnapshot {
        object_handle: 2,
        position: [0.0; 3],
        label: 0,
        shape_type: BoundaryShapeType::Cylinder,
        shape_width_or_radius: 5.0,
        shape_length: 0.0,
        shape_top: 4.0,
        shape_bottom: -2.0,
    };
    assert!(neg_bottom_cyl.contains_point([0.0, 0.0, -1.5]));

    // Spawn a player standing inside a King-of-the-Hill boundary object (label 5)
    let mut u0 = SimObject::new(ObjectClass::Biped, 1, [2.0, 1.0, 0.5]);
    u0.live_physics = LivePhysicsState::Fixed;
    let u0_h = world.spawn_object(u0).unwrap();
    let p0_h = world.spawn_player(Some(0), 0, u0_h).unwrap();

    let mut hill = SimObject::new(ObjectClass::Crate, 0x100, [0.0, 0.0, 0.0]);
    hill.live_physics = LivePhysicsState::Fixed;
    hill.forge_properties.label = 5;
    hill.forge_properties.shape_type = BoundaryShapeType::Cylinder as u8;
    hill.forge_properties.shape_width_or_radius = 6.0;
    hill.forge_properties.shape_top = 4.0;
    hill.forge_properties.shape_bottom = 1.0;
    let hill_h = world.spawn_object(hill).unwrap();

    // ForEachTeam visits all 9 teams including Neutral (8)
    megalo.add_trigger(MegaloTrigger {
        role: MegaloTriggerRole::MainTick,
        mode: TriggerExecutionMode::ForEachTeam,
        label_filter: None,
        conditions: vec![],
        actions: vec![MegaloAction::AddNumeric {
            dst: MegaloNumRef::CurrentTeam(0),
            delta: MegaloNumRef::Constant(1),
        }],
    });

    let score_child = megalo.add_trigger(MegaloTrigger {
        role: MegaloTriggerRole::InlineSubroutine,
        mode: TriggerExecutionMode::ForEachPlayer,
        label_filter: None,
        conditions: vec![MegaloCondition::CurrentPlayerInCurrentObjectBoundary],
        actions: vec![
            MegaloAction::ModifyPlayerScore(MegaloNumRef::Constant(1)),
            MegaloAction::ModifyTeamScore(MegaloNumRef::Constant(1)),
            MegaloAction::SendIncident {
                incident_id: 0x0002_0001,
                value: MegaloNumRef::CurrentPlayerScore,
            },
        ],
    });
    let reward_child = megalo.add_trigger(MegaloTrigger {
        role: MegaloTriggerRole::InlineSubroutine,
        mode: TriggerExecutionMode::ForEachPlayer,
        label_filter: None,
        conditions: vec![MegaloCondition::CompareNumeric {
            lhs: MegaloNumRef::CurrentPlayerScore,
            op: MegaloCompareOp::GreaterOrEqual,
            rhs: MegaloNumRef::Constant(2),
        }],
        actions: vec![
            MegaloAction::SpawnVehicleForCurrentPlayer {
                vehicle_tag: 0x0000_0777,
            },
            MegaloAction::ExecuteHaloScript("(physics_set_gravity 0.5)".into()),
            MegaloAction::SetCurrentObjectHidden(true),
            MegaloAction::EndRound,
            // Must NOT execute after EndRound!
            MegaloAction::ModifyPlayerScore(MegaloNumRef::Constant(999)),
        ],
    });
    megalo.add_trigger(MegaloTrigger {
        role: MegaloTriggerRole::MainTick,
        mode: TriggerExecutionMode::ForEachObjectWithLabel,
        label_filter: Some(5),
        conditions: vec![],
        actions: vec![
            MegaloAction::RunInlineTrigger(score_child),
            MegaloAction::RunInlineTrigger(reward_child),
        ],
    });

    // Tick 1: player scores 1 and Neutral team (8) was incremented by ForEachTeam
    world.step_with_vms(&mut host, Some(&mut hs), Some(&mut megalo));
    assert_eq!(megalo.player_scores.get(&p0_h.0), Some(&1));
    assert_eq!(megalo.team_nums.get(&8).map(|a| a[0]), Some(1));
    assert!(!megalo.round_over);

    // Tick 2: hits score 2 -> spawns vehicle, runs HS gravity 0.5, hides hill, ends round & skips +999!
    world.step_with_vms(&mut host, Some(&mut hs), Some(&mut megalo));
    assert_eq!(megalo.player_scores.get(&p0_h.0), Some(&2));
    assert_eq!(megalo.player_spawn_vehicle.get(&p0_h.0), Some(&0x0000_0777));
    assert!(megalo.round_over);
    assert!(world.objects.get(hill_h).unwrap().hidden);
    assert!((world.physics.gravity - DEFAULT_GRAVITY_WU_S2 * 0.5).abs() < 1e-5);
    assert!(world
        .objects
        .iter()
        .any(|(_, o)| o.class == ObjectClass::Vehicle && o.tag_handle == 0x0000_0777));
    assert_eq!(host.incidents.len(), 2);

    // Tick 3: once round_over is true, Megalo short-circuits cleanly on entry!
    world.step_with_vms(&mut host, Some(&mut hs), Some(&mut megalo));
    assert_eq!(megalo.player_scores.get(&p0_h.0), Some(&2));
    assert_eq!(megalo.team_nums.get(&8).map(|a| a[0]), Some(2));
}
