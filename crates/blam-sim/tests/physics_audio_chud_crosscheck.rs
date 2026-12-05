//! Cross-subsystem verification for Batch 5 modules (`physics`, `audio_fx`,
//! and `chud`) against `bridge`, `world`, `camera`, `megalo`, and `replication`.

use blam_sim::audio_fx::{
    rvas as audio_rvas, should_replicate_sound_impulse, SoundEventKind, EFFECT_ARRAY_SPECS,
    HOST23_EFFECT_SLOTS, HOST35_SOUND_ENV_SLOTS, WWISE_INNER_SLOTS,
};
use blam_sim::bridge::{rvas as bridge_rvas, HOST_SLOTS};
use blam_sim::build_pin::{CU4, CU4_HOST_EXE};
use blam_sim::camera::OBSERVER_USER_STRIDE;
use blam_sim::chud::{
    map_perspective_mode, orthonormalize_basis, resolve_default_fov_radians, rvas as chud_rvas,
    IncidentAudienceRole, IncidentGlobalProperties, IncidentModeFlags, MedalBannerQueue,
    MedalClass, ObserverHostSnapshot, PlayerProfileConfig, CHUD_TLS_SPECS, DEFAULT_FOV_RADIANS,
    OBSERVER_HOST_SNAPSHOT_SIZE,
};
use blam_sim::megalo::rvas as megalo_rvas;
use blam_sim::physics::{
    local_to_world_velocity, rvas as phys_rvas, select_vehicle_type, HavokCollisionGroup,
    PhysicsConstants, VehiclePhysicsType, DEFAULT_GRAVITY_WU_S2, HAVOK_ARRAY_SPECS,
    MOTOR_TASK_SPECS, VEHICLE_MOTOR_TASK_INDEX, VEHICLE_PHYSICS_TYPE_COUNT,
    VEHICLE_PHYSICS_TYPE_SPECS,
};
use blam_sim::replication::{SimulationEventType, SIMULATION_EVENTS};
use blam_sim::survival::GameOptionsMode;
use blam_sim::world::{ObjectClass, OBJECT_TYPE_SPECS};

#[test]
fn physics_cross_checks_world_and_vehicle_motor() {
    // Biped and Vehicle type definitions match world::OBJECT_TYPE_SPECS
    assert_eq!(
        OBJECT_TYPE_SPECS[ObjectClass::Biped as usize].definition_rva,
        phys_rvas::object_types::BIPED_TYPE_DEF
    );
    assert_eq!(
        OBJECT_TYPE_SPECS[ObjectClass::Vehicle as usize].definition_rva,
        phys_rvas::object_types::VEHICLE_TYPE_DEF
    );
    assert_eq!(
        MOTOR_TASK_SPECS[VEHICLE_MOTOR_TASK_INDEX].struct_rva,
        phys_rvas::motor::VEHICLE_MOTOR_DEF
    );
    assert_eq!(VEHICLE_PHYSICS_TYPE_SPECS.len(), VEHICLE_PHYSICS_TYPE_COUNT);
    assert_eq!(HAVOK_ARRAY_SPECS.len(), 5);
    assert_eq!(HavokCollisionGroup::Vehicle as u8, 15);

    // Velocity & gravity invariants
    let mut pc = PhysicsConstants::default();
    assert!((pc.gravity - DEFAULT_GRAVITY_WU_S2).abs() < 1e-6);
    assert!(pc.set_gravity_scale(0.25));
    let v = local_to_world_velocity([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 5.0, 0.0, 2.0);
    assert!((v[1] - 5.0).abs() < 1e-5 && (v[2] - 2.0).abs() < 1e-5);

    let mut counts = [0u32; VEHICLE_PHYSICS_TYPE_COUNT];
    counts[VehiclePhysicsType::HumanJeep as usize] = 1;
    assert_eq!(select_vehicle_type(&counts), Some(VehiclePhysicsType::HumanJeep));
}

#[test]
fn audio_fx_cross_checks_bridge_replication_and_megalo() {
    // EXE Host locator RVAs agree with bridge::HOST_SLOTS
    assert_eq!(HOST_SLOTS[20].exe_rva, audio_rvas::exe::HOST_GET_AUDIO);
    assert_eq!(HOST_SLOTS[23].exe_rva, audio_rvas::exe::HOST_GET_EFFECTS);
    assert_eq!(HOST_SLOTS[35].exe_rva, audio_rvas::exe::HOST_GET_SOUND_ENV);
    assert_eq!(
        bridge_rvas::dll::GET_ACTIVE_HOST_FOR_SYNC,
        audio_rvas::dll::GET_ACTIVE_HOST_FOR_SYNC
    );

    // Host[23] slot 4 matches megalo::rvas::vm::MEGALO_EMIT_INCIDENT
    let slot4 = HOST23_EFFECT_SLOTS.iter().find(|s| s.slot == 4).unwrap();
    assert_eq!(slot4.primary_caller_rva, megalo_rvas::vm::MEGALO_EMIT_INCIDENT);
    assert_eq!(slot4.primary_caller_rva, chud_rvas::dll::INCIDENT_NOTIFY_HOST23);

    // Networked impulse sound events 0x16..=0x18 exist in replication::SIMULATION_EVENTS
    assert_eq!(
        SIMULATION_EVENTS[SoundEventKind::ObjectAttached as usize].id,
        SimulationEventType::ScriptedSoundStart
    );
    assert_eq!(
        SIMULATION_EVENTS[SoundEventKind::NonSpatialized2D as usize].id,
        SimulationEventType::ScriptedSoundStartNonPositional
    );
    assert_eq!(
        SIMULATION_EVENTS[SoundEventKind::Positional as usize].id,
        SimulationEventType::ScriptedSoundStartUnattached
    );
    assert!(should_replicate_sound_impulse(5, 0));
    assert!(!should_replicate_sound_impulse(5, 1));

    // Catalog completeness
    assert_eq!(WWISE_INNER_SLOTS.len(), 17);
    assert_eq!(HOST35_SOUND_ENV_SLOTS.len(), 5);
    assert_eq!(EFFECT_ARRAY_SPECS.len(), 4);
}

#[test]
fn chud_profiles_cross_checks_bridge_and_camera() {
    assert_eq!(HOST_SLOTS[21].exe_rva, chud_rvas::exe::HOST_GET_OBSERVER_SNAPSHOT);
    assert_eq!(HOST_SLOTS[30].exe_rva, chud_rvas::exe::HOST_GET_PLAYER_PROFILE);
    assert_eq!(HOST_SLOTS[33].exe_rva, chud_rvas::exe::HOST_GET_CONTROL_SETTINGS);
    assert_eq!(HOST_SLOTS[33].name, "GetInputControlSettingsInterface");

    // Source stride (observer globals) vs packed Host[21] snapshot size
    assert_eq!(OBSERVER_USER_STRIDE, 0x410);
    assert_eq!(std::mem::size_of::<ObserverHostSnapshot>(), OBSERVER_HOST_SNAPSHOT_SIZE);
    assert_eq!(CHUD_TLS_SPECS.len(), 6);

    // End-to-end Host[21] snapshot math + profile FOV + medal queue
    let mut profile = PlayerProfileConfig {
        fov_degrees: 100.0,
        ..Default::default()
    };
    profile.apply_host30_sensitivity(6.0, 5.0);
    assert!(profile.toggle_invert_look_y(0));
    assert!(!profile.toggle_invert_look_x(2));

    let def_fov = resolve_default_fov_radians(true, 1, Some(profile.fov_degrees));
    assert!((def_fov - 100.0_f32.to_radians()).abs() < 1e-4);
    assert_eq!(resolve_default_fov_radians(false, 1, Some(100.0)), DEFAULT_FOV_RADIANS);

    let (f, l, u) = orthonormalize_basis([0.0, 3.0, 0.0], [0.0, 0.0, 4.0]);
    let snap = ObserverHostSnapshot {
        scale: 1.0,
        forward: f,
        left: l,
        up: u,
        position: [1.0, 2.0, 3.0],
        focus_or_velocity: [0.0; 3],
        vertical_fov_rad: def_fov,
        depth_or_focus: 0.0,
        fov_ratio: def_fov / def_fov,
        perspective_mode: map_perspective_mode(0),
        _pad4d: [0; 3],
    };
    assert_eq!(snap.perspective_mode, 1);
    assert!((snap.fov_ratio - 1.0).abs() < 1e-6);

    // Medals & incidents
    let props = IncidentGlobalProperties::default();
    assert_eq!(props.mp_multikill_window_secs, 4.0);
    assert_eq!(MedalClass::Multikill.name(), "multikill");
    assert!(IncidentModeFlags(IncidentModeFlags::MULTIPLAYER)
        .allows_mode(GameOptionsMode::Multiplayer, false));
    assert_eq!(IncidentAudienceRole::CausePlayer as u8, 0);
    let mut fifo = MedalBannerQueue::default();
    fifo.push(42, 600, 60);
    assert_eq!(fifo.active_medals(), vec![42]);

    // Build pin VA math sanity on new RVAs
    assert_eq!(CU4.va(chud_rvas::dll::INCIDENT_NOTIFY_HOST23), 0x1_8040_6560);
    assert_eq!(
        CU4_HOST_EXE.va(chud_rvas::exe::HOST_GET_CONTROL_SETTINGS),
        0x1_47ba_1810
    );
}
