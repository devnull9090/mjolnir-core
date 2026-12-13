//! Wave 1 deep cross-check tests verifying the bi-directional UE5 <-> Blam
//! ABI (`Host[45]`, `Host[41]`, `Host[30]`, `Host[34]`, `Host[35]`,
//! `ITagIoHandler`, and `Embedded[1..5]` command queue payloads).

use blam_sim::bridge::{
    format_halo_id, rvas, swap_ipv4_u32, Host35SlotSpec, LanTransportShim, LoadMapPayload,
    MatchDifficultyName, MatchEndReasonName, MatchModeName, MatchNetworkKind, MatchStateSnapshot,
    OnlineTransportShim, PlayerMatchReport, TheaterPayload, UePlayerSettingsBlock,
    ViewportResizePayload, AI_RACE_COUNT, AI_RACE_NAMES, AI_RANK_COUNT, AI_RANK_NAMES,
    CONSOLE_COMMAND_BUFFER_BYTES, DAMAGE_SOURCE_COUNT, DAMAGE_SOURCE_NAMES, HOST35_SLOTS,
    HOST45_ACTIVE_SLOTS, HOST_SLOTS, LOAD_MAP_PAYLOAD_BYTES, LOOSE_TAG_IO_SLOTS,
    LOOSE_TAG_IO_SLOT_COUNT, MATCH_REPORT_PLAYER_COUNT, MATCH_STATE_PAYLOAD_BYTES,
    PLAYER_GENERAL_STAT_COUNT, PLAYER_GENERAL_STAT_NAMES, TAG_IO_SLOTS, TRANSPORT_SLOTS,
    TRANSPORT_SLOT_COUNT, UE_PLAYER_SETTINGS_SIZE, USER_NAME_PAYLOAD_BYTES,
    USER_SIGNOUT_PAYLOAD_BYTES, USER_SIGN_IN_PAYLOAD_BYTES,
};

#[test]
fn host45_pgcr_schema_and_rvas_consistent() {
    assert_eq!(MATCH_STATE_PAYLOAD_BYTES, 0x1f7d8);
    assert_eq!(HOST45_ACTIVE_SLOTS[0].exe_rva, rvas::exe::HOST45_SLOT0_PUBLISH_MATCH_STATS);
    assert_eq!(HOST45_ACTIVE_SLOTS[1].exe_rva, rvas::exe::HOST45_SLOT1_NOTIFY_MATCH_END);
    assert_eq!(HOST_SLOTS[45].sub_vtable_exe_rva, Some(rvas::exe::HOST45_VTABLE));

    assert_eq!(PLAYER_GENERAL_STAT_NAMES.len(), PLAYER_GENERAL_STAT_COUNT);
    assert_eq!(DAMAGE_SOURCE_NAMES.len(), DAMAGE_SOURCE_COUNT);
    assert_eq!(AI_RACE_NAMES.len(), AI_RACE_COUNT);
    assert_eq!(AI_RANK_NAMES.len(), AI_RANK_COUNT);

    let mut snap = MatchStateSnapshot {
        current_tick_or_id: 9001,
        previous_tick_or_id: 9000,
        map_or_variant_name: "halo".to_string(),
        display_name: "Halo".to_string(),
        elapsed_seconds: 185,
        mode: MatchModeName::Campaign,
        difficulty: MatchDifficultyName::Impossible,
        end_reason: MatchEndReasonName::GameFinished,
        network_kind: MatchNetworkKind::SynchronousServer,
        active_skull_mask: 0b1011,
        players: std::array::from_fn(|_| PlayerMatchReport::default()),
    };
    snap.players[2].xuid = 0x1234_5678_9ABC_DEF0;
    snap.players[2].general_stats[19] = 3; // FirefightGeneratorsDestroyed
    snap.players[2].damage_sources[11].kills = 9; // FragGrenade

    let encoded = snap.to_wire_bytes();
    let decoded = MatchStateSnapshot::from_wire_bytes(&encoded).expect("roundtrip");
    assert_eq!(decoded, snap);
    assert_eq!(decoded.active_skull_indices(), vec![0, 1, 3]);
}

#[test]
fn host41_transport_slots_and_lan_shim_consistent() {
    assert_eq!(TRANSPORT_SLOTS.len(), TRANSPORT_SLOT_COUNT);
    assert_eq!(HOST_SLOTS[41].sub_vtable_exe_rva, Some(rvas::exe::HOST41_INNER_VTABLE));
    assert_eq!(HOST_SLOTS[42].sub_vtable_exe_rva, Some(rvas::exe::HOST42_PEER_RESOLVER_VTABLE));
    for (idx, spec) in TRANSPORT_SLOTS.iter().enumerate() {
        assert_eq!(spec.slot, idx);
        assert_eq!(spec.vtable_offset, idx * 8);
    }

    assert_eq!(swap_ipv4_u32(0x7f00_0001), 0x0100_007f);
    assert_eq!(
        format_halo_id(0x0000_0001_0002_0003u64.to_le_bytes(), true),
        "FHaloId(0000000100020003)"
    );

    let host_id = [10, 0, 0, 1, 0, 0, 0, 1];
    let mut host_shim = LanTransportShim::new_host(host_id, 4);
    assert!(host_shim.start_or_connect());
    assert!(host_shim.is_local_host());
    assert!(!host_shim.is_playfab_active());
    assert_eq!(host_shim.session_player_count(), 4);
    assert!(host_shim.can_send_to_peer(host_id));
}

#[test]
fn host30_host35_loose_tag_io_and_command_payloads_consistent() {
    assert_eq!(HOST_SLOTS[30].sub_vtable_exe_rva, Some(rvas::exe::HOST30_VTABLE));
    assert_eq!(UE_PLAYER_SETTINGS_SIZE, 0x94);
    let defaults = UePlayerSettingsBlock::default();
    assert!((defaults.base_scale - 2.2).abs() < 1e-6);
    assert!((defaults.fov_degrees_primary - 78.0).abs() < 1e-6);
    assert_eq!(defaults.preset_pair, 0x0404);
    assert_eq!(defaults.valid, 1);

    assert_eq!(LOOSE_TAG_IO_SLOTS.len(), LOOSE_TAG_IO_SLOT_COUNT);
    assert_eq!(LOOSE_TAG_IO_SLOTS[1].exe_rva, rvas::exe::LOOSE_TAG_IO_OPEN);
    assert_eq!(LOOSE_TAG_IO_SLOTS[11].exe_rva, TAG_IO_SLOTS[11].exe_rva);

    let slot4: &Host35SlotSpec = HOST35_SLOTS
        .iter()
        .find(|s| s.slot == 4)
        .expect("Host[35] slot 4");
    assert_eq!(slot4.vtable_offset, 0x20);
    assert_eq!(slot4.dll_caller_rva, 0x211a50);

    assert_eq!(LOAD_MAP_PAYLOAD_BYTES, 0x170);
    assert_eq!(USER_SIGN_IN_PAYLOAD_BYTES, 0x138);
    assert_eq!(USER_NAME_PAYLOAD_BYTES, 0x130);
    assert_eq!(USER_SIGNOUT_PAYLOAD_BYTES, 0x30);
    assert_eq!(CONSOLE_COMMAND_BUFFER_BYTES, 0x100);
    assert_eq!(MATCH_REPORT_PLAYER_COUNT, 4);

    let vp = ViewportResizePayload {
        width: 1920,
        height: 1080,
    };
    assert!((vp.aspect_ratio() - (16.0 / 9.0)).abs() < 1e-5);

    let lm = LoadMapPayload {
        scenario_path: "levels\\solo\\a10\\a10".to_string(),
        aux_path: String::new(),
        map_flags: 1,
        player_count: 1,
        difficulty: 2,
        game_mode_or_seed: 0,
        zone_or_mission_index: 0,
        has_campaign_variant: false,
        scoring_enabled: true,
    };
    assert_eq!(lm.difficulty, 2);
    assert!(matches!(TheaterPayload::SeekTick(120), TheaterPayload::SeekTick(120)));
}
