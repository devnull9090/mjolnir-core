//! End-to-end integration tests for Batch 6 (`animation`, `ai`, and executable
//! `sim_core`) cross-checked against all earlier `blam-sim` subsystems.

use blam_sim::ai::{
    find_behavior_index, rvas as ai_rvas, AiBehaviorMask, AI_ACTOR_DATUM_SIZE, AI_ACTOR_MAX_COUNT,
    AI_BEHAVIOR_NAMES, AI_SQUAD_DATUM_SIZE, AI_SQUAD_MAX_COUNT, AI_TLS_TABLE_SPECS,
};
use blam_sim::animation::{
    decode_quantized_quaternion_i16, encode_quantized_quaternion_i16, rvas as anim_rvas,
    AnimationCodecType, FrameInfoType, ANIMATION_CODEC_SPECS, CACHED_RENDER_STATE_ENTRY_SIZE,
    CACHED_RENDER_STATE_MAX_COUNT, CACHED_RENDER_STATE_TLS_OFFSET,
};
use blam_sim::build_pin::CU4;
use blam_sim::camera::{CameraMode, DirectorMode};
use blam_sim::combat::{DamageEffectFlag, DamageRollInput};
use blam_sim::haloscript::ShellDeterminismPrefix;
use blam_sim::sandbox::{
    EditorRequest, ForgeObjectFlags, ForgeObjectProperties, LivePhysicsState, PhysicsMode, Vec3,
};
use blam_sim::sim_core::{DataArray, RecordingHost, SimObject, SimulationWorld};
use blam_sim::survival::{GameOptionsMode, HAVOK_PROXIES_MAX_COUNT};
use blam_sim::theater::SavedFilmMode;
use blam_sim::world::{data_array_generation_seed, ObjectClass, TLS_DATA_ARRAYS};

#[test]
fn animation_and_ai_cross_check_world_tls_arrays() {
    // Verify actor, squad, and cached object render states match world::TLS_DATA_ARRAYS
    let actor_world = TLS_DATA_ARRAYS.iter().find(|a| a.name == "actor").unwrap();
    assert_eq!(actor_world.element_size, AI_ACTOR_DATUM_SIZE as u32);
    assert_eq!(actor_world.max_count, AI_ACTOR_MAX_COUNT as u32);

    let squad_world = TLS_DATA_ARRAYS.iter().find(|a| a.name == "squad").unwrap();
    assert_eq!(squad_world.element_size, AI_SQUAD_DATUM_SIZE as u32);
    assert_eq!(squad_world.max_count, AI_SQUAD_MAX_COUNT as u32);

    let render_world = TLS_DATA_ARRAYS
        .iter()
        .find(|a| a.name == "cached object render states")
        .unwrap();
    assert_eq!(render_world.element_size, CACHED_RENDER_STATE_ENTRY_SIZE as u32);
    assert_eq!(render_world.max_count, CACHED_RENDER_STATE_MAX_COUNT as u32);
    assert_eq!(render_world.tls_offset, Some(CACHED_RENDER_STATE_TLS_OFFSET));

    // Animation codec & AI build pin VA checks
    assert_eq!(CU4.va(anim_rvas::ANIMATION_CODEC_TABLE), 0x1_80c7_9890);
    assert_eq!(CU4.va(ai_rvas::G_BEHAVIOR_NAMES), 0x1_8099_2bc0);
    assert_eq!(ANIMATION_CODEC_SPECS[AnimationCodecType::Curve as usize].compress_rva, 0x003b_3040);
    assert_eq!(FrameInfoType::DxDyDyaw.bytes_per_frame(), 12);

    // Quantized quaternion roundtrip
    let q = [0.5, 0.5, 0.5, 0.5];
    let dec = decode_quantized_quaternion_i16(encode_quantized_quaternion_i16(q));
    for &c in &dec {
        assert!((c - 0.5).abs() < 1e-4);
    }

    // AI behavior catalog & TLS specs
    assert_eq!(AI_BEHAVIOR_NAMES.len(), 221);
    assert_eq!(AI_TLS_TABLE_SPECS.len(), 35);
    assert_eq!(find_behavior_index("deploy_turret"), Some(218));
}

#[test]
fn sim_core_combat_shields_flags_spree_and_recharge() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 0x0bad_c0de);
    let mut host = RecordingHost::default();

    let attacker_u = world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [0.0, 0.0, 0.0]))
        .unwrap();
    let attacker_p = world.spawn_player(Some(0), 0, attacker_u).unwrap();

    // Friendly target blocked by DoesNotHurtFriends
    let ally_u = world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [2.0, 0.0, 0.0]))
        .unwrap();
    let _ally_p = world.spawn_player(None, 0, ally_u).unwrap();
    let dmg_50 = DamageRollInput {
        damage_minimum: 50.0,
        damage_lower_bound: 50.0,
        damage_upper_bound: 50.0,
        bonus_damage: 0.0,
        damage_scale: 1.0,
        modifier_scale: 1.0,
        apply_bonus: false,
    };
    let ally_res = world
        .apply_damage(
            ally_u,
            Some(attacker_p),
            &dmg_50,
            DamageEffectFlag::DoesNotHurtFriends.mask(),
            &mut host,
        )
        .unwrap();
    assert_eq!(ally_res.shield_damage, 0.0);
    assert_eq!(ally_res.body_damage, 0.0);

    // Enemy target: OnlyHurtsShields drains shields without hurting body; SkipsShields hits body directly
    let enemy_u = world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [4.0, 0.0, 0.0]))
        .unwrap();
    let _enemy_p = world.spawn_player(None, 1, enemy_u).unwrap();

    let emp = DamageRollInput {
        damage_minimum: 120.0,
        damage_lower_bound: 120.0,
        damage_upper_bound: 120.0,
        bonus_damage: 0.0,
        damage_scale: 1.0,
        modifier_scale: 1.0,
        apply_bonus: false,
    };
    let emp_res = world
        .apply_damage(
            enemy_u,
            Some(attacker_p),
            &emp,
            DamageEffectFlag::OnlyHurtsShields.mask(),
            &mut host,
        )
        .unwrap();
    assert_eq!(emp_res.shield_damage, 70.0);
    assert_eq!(emp_res.body_damage, 0.0);
    assert!(!emp_res.target_killed);

    // Wait 5 seconds (300 ticks > 240 delay) -> shields recharge back toward 70
    for _ in 0..300 {
        world.step(&mut host);
    }
    assert!(world.objects.get(enemy_u).unwrap().shield_vitality > 30.0);

    // SkipsShields kills directly even with shields active!
    let skip_res = world
        .apply_damage(
            enemy_u,
            Some(attacker_p),
            &dmg_50,
            DamageEffectFlag::SkipsShields.mask(),
            &mut host,
        )
        .unwrap();
    assert_eq!(skip_res.shield_damage, 0.0);
    assert_eq!(skip_res.body_damage, 45.0);
    assert!(skip_res.target_killed);

    // Score 4 more kills -> 5th kill awards Killing Spree!
    let mut got_spree = false;
    for k in 0..4 {
        let u = world
            .spawn_object(SimObject::new(ObjectClass::Biped, 1, [10.0 + k as f32, 0.0, 0.0]))
            .unwrap();
        let _p = world.spawn_player(None, 1, u).unwrap();
        let r = world.apply_damage(u, Some(attacker_p), &emp, 0, &mut host).unwrap();
        if r.awarded_spree {
            got_spree = true;
        }
    }
    assert!(got_spree);
    assert!(!host.sounds.is_empty());
    assert!(host.sounds[0].replicated_over_net);
}

#[test]
fn sim_core_forge_ai_proxy_cap_theater_and_data_array_seeds() {
    // Verify DataArray deterministic generation seeds
    let obj_arr: DataArray<u8> = DataArray::new("object", 16);
    assert_eq!(Some(obj_arr.next_identifier()), data_array_generation_seed(b"object"));
    let plr_arr: DataArray<u8> = DataArray::new("players", 16);
    assert_eq!(Some(plr_arr.next_identifier()), data_array_generation_seed(b"players"));
    assert_eq!(
        SimulationWorld::classify_shell_command("determinize (physics_set_gravity 0.5)"),
        ShellDeterminismPrefix::ForceDeterministic
    );

    // Survival mode enforces 16-slot havok proxies budget and releases proxies on delete/death!
    let mut ff = SimulationWorld::new(GameOptionsMode::Survival, 7);
    let mask = AiBehaviorMask::from_names(&["root", "engage"]);
    let mut first_ai_unit = None;
    for i in 0..HAVOK_PROXIES_MAX_COUNT {
        let u = ff
            .spawn_object(SimObject::new(ObjectClass::Biped, 0x300, [i as f32, 0.0, 0.0]))
            .unwrap();
        if first_ai_unit.is_none() {
            first_ai_unit = Some(u);
        }
        assert!(ff.spawn_actor(u, 0, 1, mask, true).is_some());
    }
    let extra_u = ff
        .spawn_object(SimObject::new(ObjectClass::Biped, 0x300, [99.0, 0.0, 0.0]))
        .unwrap();
    assert!(ff.spawn_actor(extra_u, 0, 1, mask, true).is_none());
    // Deleting one proxy unit frees its Havok proxy slot cleanly
    assert!(ff.delete_object(first_ai_unit.unwrap()).is_some());
    assert_eq!(ff.havok_proxies_in_use, HAVOK_PROXIES_MAX_COUNT - 1);
    assert!(ff.spawn_actor(extra_u, 0, 1, mask, true).is_some());
    assert_eq!(ff.havok_proxies_in_use, HAVOK_PROXIES_MAX_COUNT);

    // Forge PlaceObject + Release(Normal->Settling) + SetProperties(Fixed clears settling) +
    // Release(Phased 0x80 -> 0xc0) + DuplicateObject + DeleteObject
    let spawned = ff
        .execute_editor_request(&EditorRequest::PlaceObject {
            player: Some(0),
            palette: 0,
            entry: 0,
            variant: 0,
            position: Vec3::new(0.0, 0.0, 5.0),
        })
        .unwrap();
    // Release Normal object -> enters settling; re-release while settling stays HeldOrSettling
    ff.execute_editor_request(&EditorRequest::ReleaseObject {
        player: Some(0),
        object: spawned.0,
        freeze_fixed: false,
    });
    assert_eq!(
        ff.objects.get(spawned).unwrap().live_physics,
        LivePhysicsState::HeldOrSettling
    );
    ff.execute_editor_request(&EditorRequest::ReleaseObject {
        player: Some(0),
        object: spawned.0,
        freeze_fixed: false,
    });
    assert_eq!(
        ff.objects.get(spawned).unwrap().live_physics,
        LivePhysicsState::HeldOrSettling
    );
    // SetProperties to Fixed on settling (unheld) object clears settling -> Fixed
    let props = ForgeObjectProperties {
        flags: ForgeObjectFlags::PHYSICS_FIXED,
        ..Default::default()
    };
    assert_eq!(props.flags_typed().physics_mode(), PhysicsMode::Fixed);
    ff.execute_editor_request(&EditorRequest::SetProperties {
        player: Some(0),
        object: spawned.0,
        properties: props,
    });
    assert!(!ff.settling.contains(spawned.0));
    assert_eq!(
        ff.objects.get(spawned).unwrap().live_physics,
        LivePhysicsState::Fixed
    );
    // Raw PHYSICS_PHASED (0x80) released without freeze_fixed ORs in 0x40 -> 0xc0 via release_transition
    let raw_phased = ForgeObjectProperties {
        flags: ForgeObjectFlags::PHYSICS_PHASED,
        ..Default::default()
    };
    ff.execute_editor_request(&EditorRequest::SetProperties {
        player: Some(0),
        object: spawned.0,
        properties: raw_phased,
    });
    ff.execute_editor_request(&EditorRequest::ReleaseObject {
        player: Some(0),
        object: spawned.0,
        freeze_fixed: false,
    });
    assert_eq!(
        ff.objects.get(spawned).unwrap().forge_properties.flags,
        ForgeObjectFlags::PHYSICS_PHASED | ForgeObjectFlags::PHYSICS_FIXED
    );
    assert_eq!(
        ff.objects.get(spawned).unwrap().live_physics,
        LivePhysicsState::Fixed
    );
    let dup = ff
        .execute_editor_request(&EditorRequest::DuplicateObject {
            player: Some(0),
            source_object: spawned.0,
            position: Vec3::new(2.0, 0.0, 5.0),
        })
        .unwrap();
    assert_ne!(dup, spawned);
    assert!(ff
        .execute_editor_request(&EditorRequest::DeleteObject {
            player: Some(0),
            object: spawned.0,
        })
        .is_some());
    assert!(ff.objects.get(spawned).is_none());

    // Saved Film speed clamp [0.0, 3.0], 3.0x fast-forward -> 0.5x slow-mo with zero backlog leak,
    // exact CU4 console command name `saved_film_set_playback_game_speed`, & inversion lockout
    let p_u = ff
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [0.0; 3]))
        .unwrap();
    let p_h = ff.spawn_player(Some(0), 0, p_u).unwrap();
    assert!(ff.set_player_camera(p_h, DirectorMode::SavedFilm, CameraMode::Flying));
    ff.film.mode = SavedFilmMode::LocalPlayback;
    assert!(ff.execute_shell_command("saved_film_set_playback_game_speed 9.0"));
    assert_eq!(ff.film_speed, 3.0);
    assert!(!ff.execute_shell_command("player_invert_look_y")); // blocked in Theater!

    let mut host = RecordingHost::default();
    ff.step(&mut host); // 3.0x fast-forward advances 3 ticks with 0.0 accumulator remainder
    assert_eq!(ff.tick, 3);
    assert_eq!(ff.film_speed_accumulator, 0.0);
    assert!(ff.execute_shell_command("saved_film_set_playback_game_speed 0.5"));
    ff.step(&mut host); // accumulator = 0.5 -> tick stays 3 (no leaked backlog!)
    assert_eq!(ff.tick, 3);
    ff.step(&mut host); // accumulator = 1.0 -> advances to tick 4
    assert_eq!(ff.tick, 4);
    assert_eq!(host.observer_snapshots[0].1.perspective_mode, 0); // Flying camera
}

#[test]
fn sim_core_combat_guards_suicide_and_betrayal_from_kill_medals() {
    let mut world = SimulationWorld::new(GameOptionsMode::Multiplayer, 99);
    let mut host = RecordingHost::default();

    let u0 = world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [0.0; 3]))
        .unwrap();
    let p0 = world.spawn_player(Some(0), 0, u0).unwrap();
    let ally_u = world
        .spawn_object(SimObject::new(ObjectClass::Biped, 1, [1.0, 0.0, 0.0]))
        .unwrap();
    let _ally_p = world.spawn_player(None, 0, ally_u).unwrap();

    let lethal = DamageRollInput {
        damage_minimum: 200.0,
        damage_lower_bound: 200.0,
        damage_upper_bound: 200.0,
        bonus_damage: 0.0,
        damage_scale: 1.0,
        modifier_scale: 1.0,
        apply_bonus: false,
    };

    // Betrayal kills ally (no DoesNotHurtFriends) but grants ZERO kills/incidents/medals
    let betray = world
        .apply_damage(ally_u, Some(p0), &lethal, 0, &mut host)
        .unwrap();
    assert!(betray.target_killed);
    assert!(!betray.awarded_multikill);
    assert_eq!(world.players.get(p0).unwrap().kills_in_life, 0);
    assert!(host.incidents.is_empty());

    // Suicide kills self but grants ZERO kills/incidents/medals
    let suicide = world
        .apply_damage(u0, Some(p0), &lethal, 0, &mut host)
        .unwrap();
    assert!(suicide.target_killed);
    assert_eq!(world.players.get(p0).unwrap().kills_in_life, 0);
    assert!(host.incidents.is_empty());
}
