//! Cross-checks ensuring CU4 multiplayer and replication catalogs in `blam-sim`
//! stay mutually consistent (unique names, contiguous IDs, cross-module RVA
//! pins, and sandbox-to-replication invariants).

use std::collections::HashSet;

use blam_sim::multiplayer::{
    CU4_NETWORK_CONFIG, GameEngineType, GameStartError, LIFE_CYCLE_STATES, LifeCycleState,
    SESSION_PARAMETERS, SessionParameterId, SessionState, SessionType, SimulationProtocol,
    UiGameMode,
};
use blam_sim::replication::{
    ChannelCloseReason, CongestionState, InactivityAction, MessageDeliveryPath, NETWORK_MESSAGES,
    NetworkMessageType, SIMULATION_ENTITIES, SIMULATION_EVENTS, SimulationEntityType,
    SimulationEventType, SimulationViewMode, SimulationViewStateMachine, SimulationViewType,
    ViewKillReason, evaluate_world_inactivity,
};
use blam_sim::sandbox::rvas as sandbox_rvas;

#[test]
fn catalogs_have_unique_names_and_valid_rvas() {
    let mut param_names = HashSet::new();
    for spec in &SESSION_PARAMETERS {
        assert!(param_names.insert(spec.wire_name), "dup param {}", spec.wire_name);
        assert!(spec.update_encode_rva >= 0x1000);
        assert!(spec.update_decode_rva >= 0x1000);
    }

    let mut ent_names = HashSet::new();
    let mut ent_vtables = HashSet::new();
    for spec in &SIMULATION_ENTITIES {
        assert!(ent_names.insert(spec.name), "dup entity {}", spec.name);
        assert!(ent_vtables.insert(spec.vtable_rva), "dup entity vtable {:#x}", spec.vtable_rva);
    }

    let mut evt_names = HashSet::new();
    let mut evt_vtables = HashSet::new();
    for spec in &SIMULATION_EVENTS {
        assert!(evt_names.insert(spec.name), "dup event {}", spec.name);
        assert!(evt_vtables.insert(spec.vtable_rva), "dup event vtable {:#x}", spec.vtable_rva);
    }

    let mut lc_names = HashSet::new();
    for spec in &LIFE_CYCLE_STATES {
        assert!(lc_names.insert(spec.name), "dup lifecycle {}", spec.name);
    }
}

#[test]
fn sandbox_and_replication_rvas_agree() {
    // Entity 8 (map-variant) and Event 62 (player_editor_request) bridge Forge and Replication.
    let mvar = SimulationEntityType::MapVariant.spec();
    assert_eq!(mvar.name, "map-variant");
    assert_eq!(mvar.dirty_flag_count, 63);
    assert_eq!(mvar.state_size, 1680);

    let editor_evt = SimulationEventType::PlayerEditorRequest.spec();
    assert_eq!(editor_evt.name, "player_editor_request");
    assert_eq!(editor_evt.vtable_rva, sandbox_rvas::globals::NET_EVENT_3E_VTABLE);
    assert_eq!(editor_evt.payload_size, 64);
    assert_eq!(editor_evt.entity_ref_count, 1);
    assert_eq!(editor_evt.encode_rva, sandbox_rvas::funcs::NET_EVENT_3E_ENCODE);
    assert_eq!(editor_evt.decode_rva, sandbox_rvas::funcs::NET_EVENT_3E_DECODE);
    assert_eq!(editor_evt.perform_rva, sandbox_rvas::funcs::NET_EVENT_3E_APPLY);

    assert_eq!(
        sandbox_rvas::globals::GAME_ENGINE_TABLE,
        blam_sim::multiplayer::rvas::session::G_GAME_ENGINES
    );
    assert_eq!(
        SessionParameterId::SimulationProtocol.spec().session_offset(),
        0x5eb8
    );
}

#[test]
fn game_start_errors_all_22_present() {
    let mut seen = HashSet::new();
    for code in 1..=GameStartError::COUNT as u8 {
        let err = GameStartError::from_raw(code).unwrap();
        assert!(seen.insert(err.cu4_string()));
    }
    assert_eq!(seen.len(), 22);
    assert_eq!(GameStartError::from_raw(0), None);
    assert_eq!(GameStartError::from_raw(23), None);
}

#[test]
fn delivery_paths_and_drop_diagnostics_consistent() {
    let oob_only = NETWORK_MESSAGES
        .iter()
        .filter(|m| m.delivery() == MessageDeliveryPath::OutOfBandOnly)
        .count();
    let both = NETWORK_MESSAGES
        .iter()
        .filter(|m| m.delivery() == MessageDeliveryPath::Both)
        .count();
    let in_channel = NETWORK_MESSAGES
        .iter()
        .filter(|m| m.delivery() == MessageDeliveryPath::InChannelOnly)
        .count();
    let unused = NETWORK_MESSAGES
        .iter()
        .filter(|m| m.delivery() == MessageDeliveryPath::UnusedInRelease)
        .count();
    assert_eq!(oob_only + both + in_channel + unused, NetworkMessageType::COUNT);
    assert_eq!(unused, 2); // Test + TestForceHostMachineName

    assert!(!ChannelCloseReason::ConnectReinitiated.sends_connect_closed());
    assert!(ChannelCloseReason::HostLossOrMigration.sends_connect_closed());
    assert_eq!(CongestionState::Balance.name(), "balance");
    assert!(SimulationViewType::DistributedToRemoteClient.is_host_to_client());
    assert!(SimulationViewType::DistributedToRemoteAuthority.is_client_to_host());
    assert_eq!(
        evaluate_world_inactivity(2, 6, 10_000),
        InactivityAction::DropViewsToJoining
    );
    assert_eq!(CU4_NETWORK_CONFIG.max_network_coop_players, 4);
    assert_eq!(CU4_NETWORK_CONFIG.max_forge_players, 8);
    assert!(SessionState::HostEstablished.is_host());
    assert!(!SessionState::Election.is_host());
    assert!(SessionState::Election.is_established());
    assert_eq!(
        SimulationProtocol::select_cu4(SessionType::Networked, Some(GameEngineType::Campaign)),
        SimulationProtocol::Distributed
    );
    assert_eq!(UiGameMode::Forge.expected_engine(), Some(GameEngineType::Sandbox));
    assert_eq!(LifeCycleState::InGame.spec().name, "in-game");

    let mut view = SimulationViewStateMachine::new(SimulationViewType::DistributedToRemoteAuthority);
    assert!(view.set_mode(SimulationViewMode::Connected, 10));
    view.kill(ViewKillReason::AuthorityChanged);
    assert_eq!(view.last_closed_id, 10);
    assert_eq!(view.kill_reason, ViewKillReason::AuthorityChanged);
}
