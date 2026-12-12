//! End-to-end integration tests for Batch 8: bit-packed Host↔Client replication,
//! executable weapons/projectiles/64-object area damage/equipment, Firefight
//! wave/lives/skulls runtime, and `jmad` skeleton pose & SLERP evaluation.

use blam_sim::animation::{
    blend_poses, compose_bone_transform, decode_codec2_uncompressed_frame,
    decode_codec3_quantized_rotation, decode_frame_info_delta, encode_quantized_quaternion_i16,
    BoneTransform, FrameInfoType, SkeletonDef,
};
use blam_sim::audio_fx::SoundEventKind;
use blam_sim::bitstream::{BitReader, BitWriter};
use blam_sim::combat::{
    DamageRollInput, EquipmentLoadout, EquipmentTypeFlag, WeaponSlotState,
    AREA_DAMAGE_CANDIDATE_CAP,
};
use blam_sim::replication::{
    InactivityAction, ReplicatedSimEvent, ReplicationPacket, ReplicationViewSession,
    SimulationEventType, SimulationViewType,
};
use blam_sim::sandbox::LivePhysicsState;
use blam_sim::sim_core::{RecordingHost, SimObject, SimulationWorld};
use blam_sim::survival::{
    FirefightConfig, FirefightPhase, FirefightRuntime, GameOptionsMode, SurvivalSkull,
};
use blam_sim::world::ObjectClass;
use blam_sim::SimError;

#[test]
fn end_to_end_weapons_projectiles_armor_lock_jetpack_and_64_object_area_damage() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x1337);
    let mut host = RecordingHost::default();

    // Shooter with Rocket Launcher + JetPack
    let mut shooter = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 2.0]);
    shooter.weapon = Some(WeaponSlotState::rocket_launcher(0x10, 0x20));
    let mut jp = EquipmentLoadout::new(EquipmentTypeFlag::JetPack);
    assert!(jp.set_active(true));
    shooter.equipment = Some(jp);
    let shooter_h = world.spawn_object(shooter).unwrap();
    let shooter_p = world.spawn_player(Some(0), 0, shooter_h).unwrap();

    // Target 1: Enemy with active Armor Lock (`InvincibilityMode`) at x=5.0
    let mut locked_enemy = SimObject::new(ObjectClass::Biped, 1, [5.0, 0.0, 2.0]);
    locked_enemy.live_physics = LivePhysicsState::Fixed;
    let mut armor_lock = EquipmentLoadout::new(EquipmentTypeFlag::InvincibilityMode);
    assert!(armor_lock.set_active(true));
    locked_enemy.equipment = Some(armor_lock);
    let locked_h = world.spawn_object(locked_enemy).unwrap();
    let _locked_p = world.spawn_player(None, 1, locked_h).unwrap();

    // Target 2: Unprotected enemy standing 1.0 wu away from target 1 (inside rocket splash!)
    let mut splash_enemy = SimObject::new(ObjectClass::Biped, 1, [6.0, 0.0, 2.0]);
    splash_enemy.live_physics = LivePhysicsState::Fixed;
    let splash_h = world.spawn_object(splash_enemy).unwrap();
    let _splash_p = world.spawn_player(None, 1, splash_h).unwrap();

    // Fire rocket along +X (speed 20 wu/s -> hits locked_enemy at x=5.0 in ~14 ticks)
    assert!(world.fire_weapon(shooter_h, [1.0, 0.0, 0.0], &mut host));
    assert_eq!(world.projectiles.len(), 1);
    for _ in 0..20 {
        world.step(&mut host);
    }

    // JetPack lifted shooter upward against gravity!
    assert!(world.objects.get(shooter_h).unwrap().position[2] > 2.0);
    // Armor Lock blocked all rocket splash damage on locked_enemy, while splash_enemy was killed!
    assert!(world.objects.get(locked_h).unwrap().alive);
    assert_eq!(world.objects.get(locked_h).unwrap().shield_vitality, 70.0);
    assert!(!world.objects.get(splash_h).unwrap().alive);
    assert_eq!(world.players.get(shooter_p).unwrap().kills_in_life, 1);

    // Verify 64-object area-damage cap (#526) directly in SimulationWorld
    let mut cap_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 55);
    for i in 0..AREA_DAMAGE_CANDIDATE_CAP {
        let mut scenery = SimObject::new(ObjectClass::Scenery, 0x99, [10.0, i as f32 * 0.01, 0.0]);
        scenery.bounding_radius = 25.0; // large undamageable scenery saturates 64-slot search
        cap_world.spawn_object(scenery).unwrap();
    }
    let victim_h = cap_world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]))
        .unwrap();
    let blast = DamageRollInput {
        damage_minimum: 200.0,
        damage_lower_bound: 200.0,
        damage_upper_bound: 200.0,
        bonus_damage: 0.0,
        damage_scale: 1.0,
        modifier_scale: 1.0,
        apply_bonus: false,
    };
    let hits = cap_world.apply_area_damage([0.0; 3], 1.0, 5.0, None, &blast, 0, &mut host);
    assert!(hits.is_empty());
    assert!(cap_world.objects.get(victim_h).unwrap().alive);
}

#[test]
fn end_to_end_host_client_replication_firefight_and_skeleton_pose() {
    // 1. Two-world Host -> Client bit-packed replication over simulated ticks
    let mut host_world = SimulationWorld::new(GameOptionsMode::Survival, 42);
    let mut client_world = SimulationWorld::new(GameOptionsMode::Survival, 42);
    client_world.network_protocol = 4;
    let mut host_cb = RecordingHost::default();

    let mut host_view = ReplicationViewSession::new(SimulationViewType::DistributedToRemoteClient);
    let mut client_view =
        ReplicationViewSession::new(SimulationViewType::DistributedToRemoteAuthority);
    assert!(host_view.establish(11));
    assert!(client_view.establish(11));

    let crate_h = host_world
        .spawn_object(SimObject::new(ObjectClass::Crate, 0x777, [0.0, 0.0, 20.0]))
        .unwrap();

    // Advance 10 host ticks, replicate delta packet over BitWriter/BitReader to client
    for _ in 0..10 {
        host_world.step(&mut host_cb);
    }
    let ev = ReplicatedSimEvent::SandboxEditorEdit {
        request_type: 5,
        host_handle: crate_h.0,
        position: host_world.objects.get(crate_h).unwrap().position,
    };
    assert_eq!(ev.cu4_event_type(), SimulationEventType::PlayerEditorRequest);
    let pkt = host_view
        .build_delta_packet(
            &host_world,
            vec![
                ev,
                ReplicatedSimEvent::SoundImpulse {
                    kind: SoundEventKind::NonSpatialized2D,
                    sound_tag: 0x33,
                    host_handle: crate_h.0,
                    position: [0.0; 3],
                    scale: 1.0,
                },
            ],
        )
        .unwrap();
    let wire = pkt.encode_bits().unwrap();
    let decoded = ReplicationPacket::decode_bits(&wire).unwrap();
    assert!(client_view.apply_packet(&decoded, 500, &mut client_world));
    let client_h = client_view.host_to_client[&crate_h.0];
    assert_eq!(
        client_world.objects.get(client_h).unwrap().position,
        host_world.objects.get(crate_h).unwrap().position
    );
    assert_eq!(client_world.tick, host_world.tick);
    assert_eq!(
        client_view.check_inactivity(155_000, 2, 7),
        InactivityAction::BootInactiveMachines
    );

    // 2. Firefight runtime with Mythic + Iron skulls & bitstream sync
    let mut ff = FirefightRuntime::new(FirefightConfig {
        sets_total: 1,
        rounds_per_set: 1,
        waves_per_round: 1,
        enemies_per_wave: 2,
        starting_team_lives: 3,
        active_skulls: (SurvivalSkull::Mythic as u32) | (SurvivalSkull::Iron as u32),
        ..Default::default()
    });
    ff.on_enemy_killed(100, 0);
    ff.on_enemy_killed(100, 0);
    assert_eq!(ff.phase, FirefightPhase::Victory);
    let mut bw = BitWriter::new();
    ff.encode_replicated_state(&mut bw).unwrap();
    let ff_bytes = bw.as_bytes().to_vec();
    let mut ff_client = FirefightRuntime::new(FirefightConfig::default());
    ff_client
        .apply_replicated_state(&mut BitReader::new(&ff_bytes))
        .unwrap();
    assert_eq!(ff_client.phase, FirefightPhase::Victory);

    // 3. Animation pose Codec 2 + Codec 3 + blend + root motion
    let mut c3 = vec![0u8; 0x20 + 8];
    c3[0x14..0x18].copy_from_slice(&8u32.to_le_bytes());
    for (i, w) in encode_quantized_quaternion_i16([0.0, 0.0, 0.0, 1.0])
        .iter()
        .enumerate()
    {
        c3[0x20 + i * 2..0x20 + i * 2 + 2].copy_from_slice(&w.to_le_bytes());
    }
    let q_c3 = decode_codec3_quantized_rotation(&c3, 0, 0).unwrap();
    let mut c2_rot = Vec::new();
    for f in [0.0f32, 0.0, 0.0, 1.0] {
        c2_rot.extend_from_slice(&f.to_le_bytes());
    }
    let mut c2_tr = Vec::new();
    for f in [2.0f32, 4.0, 6.0] {
        c2_tr.extend_from_slice(&f.to_le_bytes());
    }
    let b_c2 = decode_codec2_uncompressed_frame(&c2_rot, Some(&c2_tr), 0).unwrap();
    let blended = blend_poses(
        &[BoneTransform {
            rotation: q_c3,
            translation: [0.0; 3],
            scale: 1.0,
        }],
        &[b_c2],
        0.5,
    )
    .unwrap();
    assert_eq!(blended[0].translation, [1.0, 2.0, 3.0]);
    let skel = SkeletonDef {
        parent_indices: vec![None],
    };
    assert_eq!(skel.evaluate_object_pose(&blended).unwrap()[0].translation, [1.0, 2.0, 3.0]);
    let mut fi = Vec::new();
    for f in [1.0f32, 2.0, 3.0, 0.5] {
        fi.extend_from_slice(&f.to_le_bytes());
    }
    assert_eq!(
        decode_frame_info_delta(FrameInfoType::DxDyDzDyaw, &fi, 0)
            .unwrap()
            .dz,
        3.0
    );
}

#[test]
fn regression_combat_falloff_nan_dt_hidden_and_expire_detonation() {
    // Defect 1: Rocket Launcher splash strictly reduces damage between inner (1.5) and outer (4.5)
    let rl = WeaponSlotState::rocket_launcher(0x10, 0x20);
    assert_eq!(rl.damage.damage_minimum, 0.0);
    assert!(!rl.detonate_on_expire);

    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 77);
    let mut host = RecordingHost::default();
    let mut victim = SimObject::new(ObjectClass::Biped, 1, [3.0, 0.0, 0.0]);
    victim.live_physics = LivePhysicsState::Fixed;
    victim.body_vitality = 200.0;
    victim.shield_vitality = 0.0;
    let victim_h = world.spawn_object(victim).unwrap();

    // Hidden object at blast center must be ignored by area damage (Defect 3)
    let mut hidden_target = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]);
    hidden_target.hidden = true;
    hidden_target.live_physics = LivePhysicsState::Fixed;
    let hidden_h = world.spawn_object(hidden_target).unwrap();

    let hits = world.apply_area_damage(
        [0.0; 3],
        rl.splash_inner_radius,
        rl.splash_outer_radius,
        None,
        &rl.damage,
        rl.jpt_flags,
        &mut host,
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, victim_h);
    // At dist=3.0 (midpoint of [1.5, 4.5]), falloff = 0.5 -> ~110 damage (not full 220!)
    assert!(
        (hits[0].1.rolled_damage - 110.0).abs() < 0.01,
        "expected ~110 mid-radius splash damage, got {}",
        hits[0].1.rolled_damage
    );
    assert_eq!(world.objects.get(hidden_h).unwrap().shield_vitality, 70.0);

    // Defect 3: Non-detonating rocket expiration does NOT detonate on timeout
    let mut shooter = SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]);
    let mut short_rl = WeaponSlotState::rocket_launcher(0x10, 0x20);
    short_rl.projectile_max_ticks = 2;
    short_rl.detonate_on_expire = false;
    shooter.weapon = Some(short_rl);
    let shooter_h = world.spawn_object(shooter).unwrap();
    let mut bystander = SimObject::new(ObjectClass::Biped, 1, [0.6, 2.0, 0.0]);
    bystander.live_physics = LivePhysicsState::Fixed;
    let bystander_h = world.spawn_object(bystander).unwrap();
    assert!(world.fire_weapon(shooter_h, [1.0, 0.0, 0.0], &mut host));
    for _ in 0..4 {
        world.step(&mut host);
    }
    assert!(world.projectiles.is_empty());
    assert_eq!(world.objects.get(bystander_h).unwrap().shield_vitality, 70.0);

    // Defect 2: NaN / negative dt safety on WeaponSlotState & EquipmentLoadout
    let mut weap = WeaponSlotState::assault_rifle(1, 2);
    weap.battery_heat = 0.5;
    weap.step(f32::NAN);
    weap.step(-1.0);
    assert_eq!(weap.battery_heat, 0.5);

    let mut eq = EquipmentLoadout::new(EquipmentTypeFlag::JetPack);
    assert!(eq.set_active(true));
    eq.step(f32::NAN);
    eq.step(-5.0);
    assert_eq!(eq.energy, 1.0);
    assert_eq!(eq.jetpack_thrust(f32::NAN), 0.0);
}

#[test]
fn regression_replication_validation_wraparound_and_256_item_chunking() {
    // Defect 4: NaN floats inside events & request_type > 14 rejected on decode & apply
    let mut bad_nan_pkt = ReplicationPacket {
        sequence: 1,
        host_tick: 1,
        created_or_updated: vec![],
        deleted_handles: vec![],
        events: vec![ReplicatedSimEvent::SoundImpulse {
            kind: SoundEventKind::Positional,
            sound_tag: 1,
            host_handle: 0,
            position: [f32::NAN, 0.0, 0.0],
            scale: 1.0,
        }],
    };
    let wire_nan = bad_nan_pkt.encode_bits().unwrap();
    assert!(matches!(
        ReplicationPacket::decode_bits(&wire_nan),
        Err(SimError::InvalidPacketField { field: "float", .. })
    ));

    let mut client_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 1);
    let mut client_view =
        ReplicationViewSession::new(SimulationViewType::DistributedToRemoteAuthority);
    assert!(client_view.establish(5));
    assert!(!client_view.apply_packet(&bad_nan_pkt, 100, &mut client_world));

    bad_nan_pkt.events = vec![ReplicatedSimEvent::SandboxEditorEdit {
        request_type: 15, // out of CU4 0..=14 range
        host_handle: 1,
        position: [0.0; 3],
    }];
    let wire_req = bad_nan_pkt.encode_bits().unwrap();
    assert!(matches!(
        ReplicationPacket::decode_bits(&wire_req),
        Err(SimError::InvalidPacketField {
            field: "sandbox_editor_request_type",
            ..
        })
    ));
    assert!(!client_view.apply_packet(&bad_nan_pkt, 200, &mut client_world));

    // Defect 5: RFC-1982 u32 sequence wraparound u32::MAX -> 0 -> 1
    let mut wrap_pkt = ReplicationPacket {
        sequence: u32::MAX,
        host_tick: 10,
        created_or_updated: vec![],
        deleted_handles: vec![],
        events: vec![],
    };
    assert!(client_view.apply_packet(&wrap_pkt, 300, &mut client_world));
    wrap_pkt.sequence = 0;
    wrap_pkt.host_tick = 11;
    assert!(client_view.apply_packet(&wrap_pkt, 310, &mut client_world));
    wrap_pkt.sequence = 1;
    wrap_pkt.host_tick = 12;
    assert!(client_view.apply_packet(&wrap_pkt, 320, &mut client_world));
    // Replaying sequence 0 after 1 is stale and rejected
    wrap_pkt.sequence = 0;
    assert!(!client_view.apply_packet(&wrap_pkt, 320, &mut client_world));

    // Defect 6: > 256 spawned entities stream cleanly across 2 delta packets
    let mut host_world = SimulationWorld::new(GameOptionsMode::Multiplayer, 2);
    for i in 0..260u32 {
        host_world
            .spawn_object(SimObject::new(ObjectClass::Crate, i, [i as f32, 0.0, 0.0]))
            .unwrap();
    }
    let mut host_view = ReplicationViewSession::new(SimulationViewType::DistributedToRemoteClient);
    assert!(host_view.establish(5));
    let p1 = host_view.build_delta_packet(&host_world, vec![]).unwrap();
    assert_eq!(p1.created_or_updated.len(), 256);
    assert!(p1.encode_bits().is_ok());
    let p2 = host_view.build_delta_packet(&host_world, vec![]).unwrap();
    assert_eq!(p2.created_or_updated.len(), 4);
    assert!(p2.encode_bits().is_ok());
}

#[test]
fn regression_firefight_phase_validation_clamp_and_final_life_respawn() {
    // Defect 7: Invalid phase discriminant (5) rejected with InvalidPacketField
    let mut bw = BitWriter::new();
    bw.write_u32(5, 3).unwrap(); // invalid FirefightPhase
    let mut ff = FirefightRuntime::new(FirefightConfig::default());
    assert!(matches!(
        ff.apply_replicated_state(&mut BitReader::new(bw.as_bytes())),
        Err(SimError::InvalidPacketField {
            field: "firefight_phase",
            value: 5
        })
    ));

    // Defect 7: Oversized fields clamp cleanly without ValueTooWide
    ff.current_set = 999;
    ff.current_round = 999;
    ff.current_wave = 999;
    ff.enemies_remaining = 999_999;
    ff.team_lives[0] = 999_999;
    let mut bw2 = BitWriter::new();
    ff.encode_replicated_state(&mut bw2).unwrap();
    let mut ff_dec = FirefightRuntime::new(FirefightConfig::default());
    ff_dec
        .apply_replicated_state(&mut BitReader::new(bw2.as_bytes()))
        .unwrap();
    assert_eq!(ff_dec.current_set, 255);
    assert_eq!(ff_dec.enemies_remaining, u32::from(u16::MAX));
    assert_eq!(ff_dec.team_lives[0], i32::from(u16::MAX));

    // Defect 8: Final-life solo player respawn allowed on last life, GameOver on next death
    let mut solo = FirefightRuntime::new(FirefightConfig {
        starting_team_lives: 1,
        ..Default::default()
    });
    solo.on_player_death(0, 0);
    assert_eq!(solo.team_lives[0], 0);
    assert_eq!(solo.phase, FirefightPhase::InWave);
    solo.on_player_death(0, 0);
    assert_eq!(solo.phase, FirefightPhase::GameOver);
}

#[test]
fn regression_pose_codec3_stride_bounds_and_unnormalized_parent_rotation() {
    // Defect 9: Codec 3 rejects rot_stride < 8 and cross-node frame_idx overread
    let mut small_stride = vec![0u8; 0x20 + 16];
    small_stride[0x14..0x18].copy_from_slice(&4u32.to_le_bytes());
    assert!(decode_codec3_quantized_rotation(&small_stride, 0, 0).is_none());

    let mut two_nodes_one_frame = vec![0u8; 0x20 + 16];
    two_nodes_one_frame[0x14..0x18].copy_from_slice(&8u32.to_le_bytes());
    assert!(decode_codec3_quantized_rotation(&two_nodes_one_frame, 0, 0).is_some());
    assert!(decode_codec3_quantized_rotation(&two_nodes_one_frame, 0, 1).is_none());

    // Defect 10: compose_bone_transform normalizes parent.rotation before rotating child
    let parent = BoneTransform {
        rotation: [0.0, 0.0, 0.0, 2.0], // unnormalized identity (length 2)
        translation: [1.0, 0.0, 0.0],
        scale: 1.0,
    };
    let child = BoneTransform {
        rotation: [0.0, 0.0, 0.0, 1.0],
        translation: [0.0, 3.0, 0.0],
        scale: 1.0,
    };
    let composed = compose_bone_transform(parent, child);
    assert!((composed.translation[0] - 1.0).abs() < 1e-5);
    assert!((composed.translation[1] - 3.0).abs() < 1e-5);
    assert!((composed.translation[2]).abs() < 1e-5);
}
