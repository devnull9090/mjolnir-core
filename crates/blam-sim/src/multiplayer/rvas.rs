//! Verified CU4 RVAs for multiplayer sessions, life-cycle management, and
//! `g_network_configuration` inside `HaloSimulation_tag_release.dll`.
//!
//! All values are relative to [`crate::build_pin::CU4::IMAGE_BASE`]
//! (`0x1_8000_0000`).

/// Network stack initialization & global configuration.
pub mod init {
    /// `network_initialize`: registers 48 messages, 34 channels, 37 session
    /// parameter codecs, 2 sessions, and 9 life-cycle handlers.
    pub const NETWORK_INITIALIZE: u32 = 0x4c3423;
    /// `network_dispose`: tears down channels (close reason `3`) and sessions.
    pub const NETWORK_DISPOSE: u32 = 0x4c5d60;
    /// `network_configuration_initialize` (part 1: `0x12525e0..0x1252ac0`).
    pub const NETWORK_CONFIG_INIT_PART1: u32 = 0x4f21e0;
    /// `network_configuration_initialize` (part 2: `0x1252ac0..0x1254000`).
    pub const NETWORK_CONFIG_INIT_PART2: u32 = 0x4f4200;
    /// Base of `g_network_configuration`.
    pub const G_NETWORK_CONFIGURATION: u32 = 0x12525e0;
    /// `g_network_configuration.max_network_coop_players` (CU4 default: `4`).
    pub const CFG_MAX_NETWORK_COOP_PLAYERS: u32 = 0x1252a64;
    /// `g_network_configuration.max_forge_players` (CU4 default: `8`).
    pub const CFG_MAX_FORGE_PLAYERS: u32 = 0x1252a68;
    /// `g_network_configuration.inactivity_boot_timeout_ms` (CU4 default: `150_000`).
    pub const CFG_INACTIVITY_BOOT_TIMEOUT_MS: u32 = 0x1252bd8;
    /// `g_network_configuration.inactivity_drop_fraction` (CU4 default: `0.25f`).
    pub const CFG_INACTIVITY_DROP_FRACTION: u32 = 0x1252bdc;
}

/// Session state machine, membership, parameters, and migration.
pub mod session {
    /// Size in bytes of one `c_network_session` instance (squad / group).
    pub const SESSION_STRUCT_SIZE: usize = 0x5b9e8;
    /// Offset of `c_network_session_membership` inside `c_network_session`.
    pub const MEMBERSHIP_OFFSET: usize = 0x30;
    /// Offset of `c_network_session_parameters` inside `c_network_session`.
    pub const PARAMETERS_OFFSET: usize = 0x40f0;
    /// Offset of `m_local_state` (`e_network_session_state`) inside `c_network_session`.
    pub const LOCAL_STATE_OFFSET: usize = 0x5b460;
    /// Size of one `s_network_session_peer` entry (17 peers max).
    pub const PEER_ENTRY_SIZE: usize = 0x128;
    /// Size of one `s_network_session_player` entry (16 players max).
    pub const PLAYER_ENTRY_SIZE: usize = 0xb0;

    /// `c_network_session::initialize(session, index)`.
    pub const SESSION_INITIALIZE: u32 = 0x4baf10;
    /// `c_network_session::idle` (12-state update loop; jump table `0x4bd7a4`).
    pub const SESSION_IDLE: u32 = 0x4bc900;
    /// `c_network_session::idle` jump table for states `1..=10`.
    pub const SESSION_IDLE_JUMP_TABLE: u32 = 0x4bd7a4;
    /// `c_network_session::is_host()` (states `6..=9`).
    pub const SESSION_IS_HOST: u32 = 0x00df10;
    /// `c_network_session::is_client()`.
    pub const SESSION_IS_CLIENT: u32 = 0x00df70;
    /// `c_network_session::is_established()` (states `4..=10`).
    pub const SESSION_IS_ESTABLISHED: u32 = 0x4b7bc0;
    /// `c_network_session_membership::initialize`.
    pub const MEMBERSHIP_INITIALIZE: u32 = 0x516a50;
    /// `c_network_session_parameters::initialize` (binds all 37 parameters).
    pub const PARAMETERS_INITIALIZE: u32 = 0x51b640;
    /// Sets `game-variant` and `simulation-protocol` via `g_game_engines[t]->vtable[+0x318]()`.
    pub const SET_GAME_VARIANT_AND_PROTOCOL: u32 = 0x4c1f20;
    /// Global `g_game_engines[0..5]` singleton pointer table.
    pub const G_GAME_ENGINES: u32 = 0xbd5210;
    /// Shared `vtable[+0x318]` across all 4 engines: `mov eax, 2; ret` (Distributed).
    pub const ENGINE_GET_SIMULATION_PROTOCOL_DISTRIBUTED: u32 = 0x047d60;
    /// CGB parameter getter (`is-custom-games-browser`).
    pub const GET_IS_CUSTOM_GAMES_BROWSER: u32 = 0x4c2b00;
    /// CGB minimum desired player count getter.
    pub const GET_CGB_MIN_DESIRED_PLAYERS: u32 = 0x4c2c20;
    /// Speculative migration / session death transition.
    pub const SPECULATIVE_MIGRATION_OR_DIE: u32 = 0x52bb70;
    /// `idle_host_handoff` (state `8`).
    pub const IDLE_HOST_HANDOFF: u32 = 0x52c760;
    /// `idle_host_reestablish` (state `9`).
    pub const IDLE_HOST_REESTABLISH: u32 = 0x52cd60;
    /// `idle_election` (state `10`).
    pub const IDLE_ELECTION: u32 = 0x52d010;
    /// `c_network_session::boot_peer`.
    pub const BOOT_PEER: u32 = 0x4bf6f0;
}

/// Life-cycle state manager and all 9 state handlers.
pub mod lifecycle {
    /// Global `g_life_cycle_initialized` byte.
    pub const G_LIFE_CYCLE_INITIALIZED: u32 = 0xca3420;
    /// Global `c_life_cycle_state_manager` singleton.
    pub const G_LIFE_CYCLE_MANAGER: u32 = 0xca3428;
    /// `c_life_cycle_state_manager::update`.
    pub const MANAGER_UPDATE: u32 = 0x5594b0;
    /// `c_life_cycle_state_manager::request_state_change`.
    pub const MANAGER_REQUEST_STATE_CHANGE: u32 = 0x559770;
    /// `c_life_cycle_state_manager::transition_to_state`.
    pub const MANAGER_TRANSITION_TO_STATE: u32 = 0x5597e0;
    /// `c_life_cycle_state_handler_pre_game::get_game_start_status`.
    pub const PRE_GAME_GET_START_STATUS: u32 = 0x55a2a0;
    /// 22-entry game-start error string pointer table (`1..=22` indexed via `0x8c0d10 + err*8`).
    pub const GAME_START_ERROR_STRINGS: u32 = 0x8c0d18;

    /// Vtables for all 9 CU4 life-cycle state handlers (6 slots each).
    pub const VTABLE_NONE: u32 = 0x8be1d0;
    pub const VTABLE_PRE_GAME: u32 = 0x8be200;
    pub const VTABLE_START_GAME: u32 = 0x8be320;
    pub const VTABLE_IN_GAME: u32 = 0x8be350;
    pub const VTABLE_END_GAME_WRITE_STATS: u32 = 0x8be2f0;
    pub const VTABLE_LEAVING: u32 = 0x8be260;
    pub const VTABLE_JOINING: u32 = 0x8be290;
    pub const VTABLE_HOST_DISCONNECTED: u32 = 0x8be230;
    pub const VTABLE_BETWEEN_GAME: u32 = 0x8be2c0;
}

/// UE5 shell ↔ Blam simulation network bridge.
pub mod bridge {
    /// Global UE5 shell host pointer (`[0x2c40028]+0x10` carries shell interface vtable).
    pub const G_UE5_SHELL_HOST: u32 = 0x2c40028;
    /// Lock-free UE5 command queue drain called during simulation ticks.
    pub const SHELL_COMMAND_QUEUE_DRAIN: u32 = 0x00e670;
}
