//! Wave 2 clean-room integration cross-check across multiplayer replication
//! extension codecs (`biped`, `vehicle`, `custom-engine-globals`,
//! `sandbox-engine-globals`, `game-engine-player`), Megalo Action 101 button
//! slot safety, and Survival / Theater boot configurations.

use blam_sim::bitstream::{BitReader, BitWriter};
use blam_sim::megalo::{MegaloButtonIndex, MEGALO_BUTTON_SLOTS};
use blam_sim::replication::{
    BipedExtensionState, BipedMountState, CustomEngineGlobalsDelta, GameEnginePlayerDelta,
    MegaloHudWidgetDelta, SandboxEngineGlobalsDelta, UnitAiStateRef, UnitAnimationState,
    UnitControlState, UnitExtensionState, UnitSyncActionState, VehicleExtensionState,
    VehiclePrimaryState, VehicleSeatRates, WeaponSetSelection, BIPED_SECTION_STARTS,
    BIPED_STATE_SIZE_BYTES, CUSTOM_ENGINE_GLOBALS_SIZE_BYTES, GAME_ENGINE_PLAYER_SECTION_STARTS,
    GAME_ENGINE_PLAYER_SIZE_BYTES, SANDBOX_ENGINE_GLOBALS_SIZE_BYTES, UNIT_STATE_SIZE_BYTES,
    VEHICLE_SECTION_STARTS, VEHICLE_STATE_SIZE_BYTES,
};
use blam_sim::sandbox::orientation::{
    decode_orientation, decode_world_point, encode_orientation, encode_world_point, Vec3,
    WorldBounds,
};
use blam_sim::survival::SurvivalBootConfig;
use blam_sim::theater::{SavedFilmMode, TheaterBootConfig, SAVED_FILM_HEADER_BYTES};

#[test]
fn wave2_biped_and_unit_extension_section_skips_and_round_trip() {
    assert_eq!(UNIT_STATE_SIZE_BYTES, 0x4d8);
    assert_eq!(BIPED_STATE_SIZE_BYTES, 1592);
    assert_eq!(BIPED_SECTION_STARTS, [28, 33, 38, 43, 48, 52]);

    let biped = BipedExtensionState {
        unit: UnitExtensionState {
            dirty_flags: (1 << 23) | (1 << 24) | (1 << 25) | (1 << 26),
            control: Some(UnitControlState {
                ai_state: UnitAiStateRef::PresetTable(5),
                action_flag_bit0: true,
                compressed_control_flags: 1 << 10,
                throttle: [0.5, -0.25, 0.0],
                extra_crouch_or_boost: (false, false),
                facing_vector: [1.0, 0.0, 0.0],
                aiming_vector: [0.0, 1.0, 0.0],
                looking_vector: [0.0, 0.0, 1.0],
                gaze_world_pos: Some([10.0, -20.0, 5.0]),
                trigger_level: 0.75,
            }),
            weapon_set: Some(WeaponSetSelection {
                desired_weapon_set: 1,
                slot_a: Some(0),
                slot_b: Some(2),
            }),
            sync_action: Some(UnitSyncActionState {
                active: true,
                sync_type: 4,
                is_flag: true,
                jmad_tag_datum: 0xe001_0002,
                target_object_handle: Some(0x8002_0010),
                sync_entity_ref: Some(7),
                origin_time: Some(1.0),
                duration: Some(0.5),
            }),
            animation: Some(UnitAnimationState {
                state_a: Some(3),
                state_b: 42,
                anim_fraction: 0.5,
            }),
        },
        biped_dirty_flags: (1 << 27) | (1 << 52) | (1 << 59) | (1 << 63),
        aiming_direction: Some([0.0, 0.6, 0.8]),
        grenades: Some((3, 2)),
        mount_state: Some(BipedMountState {
            mount_entity_ref: Some(15),
            mounted_flag: true,
            host_object_handle: None,
            local_pos: [0.0, 1.0, 2.0],
            local_normal: [0.0, 0.0, 1.0],
        }),
        tail_state_63: Some((true, 256)),
        ..BipedExtensionState::default()
    };

    let wire = biped.encode(false).expect("biped encode");
    let decoded = BipedExtensionState::decode(&wire, false).expect("biped decode");
    assert_eq!(decoded.unit.weapon_set, biped.unit.weapon_set);
    assert_eq!(decoded.grenades, Some((3, 2)));
    assert_eq!(decoded.tail_state_63, Some((true, 256)));
    assert!(decoded.aiming_direction.is_some());
}

#[test]
fn wave2_vehicle_extension_round_trip() {
    assert_eq!(VEHICLE_STATE_SIZE_BYTES, 1312);
    assert_eq!(VEHICLE_SECTION_STARTS, [27, 29]);

    let vehicle = VehicleExtensionState {
        unit: UnitExtensionState::default(),
        vehicle_dirty_flags: (1 << 27) | (1 << 28) | (1 << 32),
        primary: Some(VehiclePrimaryState {
            linked_entity_a: Some(10),
            linked_entity_b: None,
            seat_rates: Some(VehicleSeatRates {
                seat_index: 2,
                speed_a: 18.0,
                speed_b: 0.0,
                turn_rate: 2.5,
            }),
            active_trick_or_boost: true,
        }),
        driver_or_tether_entity: Some(3),
        flag_29: None,
        flag_30: None,
        flag_31: None,
        seat_masks: Some((16, 0x00ff, 0x0001)),
    };

    let wire = vehicle.encode().expect("vehicle encode");
    let decoded = VehicleExtensionState::decode(&wire).expect("vehicle decode");
    assert_eq!(decoded.driver_or_tether_entity, Some(3));
    assert_eq!(decoded.seat_masks, Some((16, 0x00ff, 0x0001)));
    assert!(decoded.primary.expect("primary").active_trick_or_boost);
}

#[test]
fn wave2_sandbox_16_player_globals_and_game_engine_player_round_trip() {
    assert_eq!(CUSTOM_ENGINE_GLOBALS_SIZE_BYTES, 552);
    assert_eq!(SANDBOX_ENGINE_GLOBALS_SIZE_BYTES, 692);
    assert_eq!(GAME_ENGINE_PLAYER_SIZE_BYTES, 352);
    assert_eq!(GAME_ENGINE_PLAYER_SECTION_STARTS, [0, 2, 8, 17, 24, 29]);

    let mut held = [None; 16];
    for (slot, slot_ref) in held.iter_mut().enumerate() {
        *slot_ref = Some((slot as u32) + 100);
    }

    let sandbox = SandboxEngineGlobalsDelta {
        custom: CustomEngineGlobalsDelta {
            dirty_flags: (1 << 38) | (1 << 40) | (1 << 44) | (1 << 45) | (1 << 46) | (1 << 47),
            megalo_global_group_1: Some(vec![7, 13, 42]),
            megalo_global_group_2: None,
            widgets: [
                Some(MegaloHudWidgetDelta {
                    widget_mode: 2,
                    visibility_mask: 0xffff,
                    text_token: (5, -1),
                    meter_mode: 1,
                    icon_index: Some(9),
                }),
                None,
                None,
                None,
            ],
        },
        flag_44_mask: Some(0xffff),
        player_held_objects: Some(held),
        flag_46_mask: Some(0x8001),
        flag_47_enabled: Some(true),
    };

    let sb_wire = sandbox.encode().expect("sandbox encode");
    let sb_decoded = SandboxEngineGlobalsDelta::decode(&sb_wire).expect("sandbox decode");
    assert_eq!(sb_decoded.flag_44_mask, Some(0xffff));
    assert_eq!(sb_decoded.flag_46_mask, Some(0x8001));
    assert_eq!(sb_decoded.flag_47_enabled, Some(true));
    assert_eq!(sb_decoded.player_held_objects, Some(held));
    assert_eq!(
        sb_decoded.custom.megalo_global_group_1,
        Some(vec![7, 13, 42])
    );

    let player = GameEnginePlayerDelta {
        dirty_flags: (1 << 0) | (1 << 8) | (1 << 24) | (1 << 29),
        flag_0_role: Some(2),
        flag_8_u16: Some(0x1234),
        megalo_player_vars: [Some(vec![11, 22]), None],
        flag_29_pos: Some([12.0, -34.0, 5.5]),
        ..GameEnginePlayerDelta::default()
    };
    let p_wire = player.encode().expect("player encode");
    let p_decoded = GameEnginePlayerDelta::decode(&p_wire).expect("player decode");
    assert_eq!(p_decoded.flag_0_role, Some(2));
    assert_eq!(p_decoded.flag_8_u16, Some(0x1234));
    assert_eq!(p_decoded.megalo_player_vars[0], Some(vec![11, 22]));
    assert!(p_decoded.flag_29_pos.is_some());
}

#[test]
fn wave2_forge_21bit_position_and_megalo_action101_slot10_guard() {
    let bounds = WorldBounds::default();
    let pt = Vec3::new(123.45, -67.89, 14.25);
    let fwd = Vec3::new(0.6, 0.8, 0.0).normalized();
    let up = Vec3::Z;

    let mut w = BitWriter::new();
    encode_world_point(&mut w, pt, 21, &bounds).expect("encode 21-bit world pos");
    encode_orientation(&mut w, fwd, up).expect("encode 20b+14b sandbox orientation");
    let wire = w.finish();

    let mut r = BitReader::new(&wire);
    let round = decode_world_point(&mut r, 21, &bounds).expect("decode 21-bit world pos");
    let (dec_fwd, dec_up) = decode_orientation(&mut r).expect("decode 20b+14b orientation");
    assert!((round.x - pt.x).abs() < 0.002);
    assert!((round.y - pt.y).abs() < 0.002);
    assert!((round.z - pt.z).abs() < 0.002);
    assert!(dec_fwd.dot(fwd) > 0.999);
    assert!(dec_up.dot(up) > 0.999);

    assert_eq!(MEGALO_BUTTON_SLOTS.len(), 14);
    assert!(!MEGALO_BUTTON_SLOTS[10].active);
    assert_eq!(MEGALO_BUTTON_SLOTS[10].table_rva, None);
    assert!(MegaloButtonIndex::from_raw(10).is_none());
    assert!(MegaloButtonIndex::from_raw(14).is_none());
    for raw in (0..=9u8).chain(11..=13u8) {
        let idx = MegaloButtonIndex::from_raw(raw).expect("valid slot");
        assert_ne!(idx.table_rva(), 0);
    }
}

#[test]
fn wave2_survival_and_theater_boot_configs() {
    let good = SurvivalBootConfig::default();
    let rt = good.boot().expect("default survival boot config valid");
    assert_eq!(rt.current_wave, 1);

    let bad_type = SurvivalBootConfig {
        variant_type: 2,
        ..SurvivalBootConfig::default()
    };
    assert!(bad_type.boot().is_err());

    let bad_size = SurvivalBootConfig {
        variant_size_bytes: 0x100,
        ..SurvivalBootConfig::default()
    };
    assert!(bad_size.boot().is_err());

    assert_eq!(SAVED_FILM_HEADER_BYTES, 0x1f9b8);
    let playback = TheaterBootConfig::playback("valhalla_clip", 60, 1200);
    assert_eq!(playback.boot_control_state(), SavedFilmMode::LocalPlayback);
    assert!((playback.duration_seconds() - 20.0).abs() < 1e-6);

    let rec = TheaterBootConfig::recording("live_match", 60);
    assert_eq!(rec.boot_control_state(), SavedFilmMode::Recording);
    assert!(rec.boot_control_state().is_active());
}
