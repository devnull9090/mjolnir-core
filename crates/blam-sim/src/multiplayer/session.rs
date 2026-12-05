//! CU4 `c_network_session` states, game engines, `simulation-protocol`,
//! `g_network_configuration` defaults, and `get_game_start_status` (`0x55a2a0`)
//! validation.

/// Maximum peers supported by `c_network_session_membership` (`0x1ffff` bitmask).
pub const MAX_SESSION_PEERS: usize = 17;
/// Maximum players supported by `c_network_session_membership` (`0xffff` bitmask)
/// and the simulation `players` table (`16 * 0x4b0`).
pub const MAX_SESSION_PLAYERS: usize = 16;
/// Maximum local split-screen players on a single peer (`0..=3`).
pub const MAX_LOCAL_PLAYERS_PER_PEER: usize = 4;
/// Total `c_network_channel` slots allocated in `network_initialize` (`0x22`).
pub const MAX_NETWORK_CHANNELS: usize = 34;

/// CU4 `e_network_session_state` (`c_network_session + 0x5b460`, 12 states).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SessionState {
    None = 0,
    PeerCreating = 1,
    PeerJoining = 2,
    PeerJoinAbort = 3,
    PeerEstablished = 4,
    PeerLeaving = 5,
    HostEstablished = 6,
    HostDisband = 7,
    HostHandoff = 8,
    HostReestablish = 9,
    Election = 10,
    Dead = 11,
}

impl SessionState {
    pub const COUNT: usize = 12;

    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::PeerCreating),
            2 => Some(Self::PeerJoining),
            3 => Some(Self::PeerJoinAbort),
            4 => Some(Self::PeerEstablished),
            5 => Some(Self::PeerLeaving),
            6 => Some(Self::HostEstablished),
            7 => Some(Self::HostDisband),
            8 => Some(Self::HostHandoff),
            9 => Some(Self::HostReestablish),
            10 => Some(Self::Election),
            11 => Some(Self::Dead),
            _ => None,
        }
    }

    /// Matches `c_network_session::is_established` (`0x4b7bc0`, jump table `0x4b7c34`):
    /// states `4..=10` return true.
    pub const fn is_established(self) -> bool {
        let v = self as u32;
        v >= 4 && v <= 10
    }

    /// Matches `c_network_session::is_host` (`0x00df10`): states `6..=9` return true.
    pub const fn is_host(self) -> bool {
        let v = self as u32;
        v >= 6 && v <= 9
    }

    /// Returns whether this state is an active idle state in `0x4bd7a4` (`1..=10`).
    pub const fn is_active(self) -> bool {
        let v = self as u32;
        v >= 1 && v <= 10
    }
}

/// Session slot class (`c_network_session + 0x20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SessionClass {
    Squad = 0,
    Group = 1,
}

/// Session transport scope (`c_network_session + 0x28`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SessionType {
    None = 0,
    Local = 1,
    Networked = 2,
}

/// Game engine index stored in `c_game_variant` (`g_game_engines` @ `0xbd5210`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum GameEngineType {
    Sandbox = 1,
    CustomMegalo = 2,
    Campaign = 3,
    Survival = 4,
}

impl GameEngineType {
    /// Matches `g_game_engines[type]->vtable[+0x318]()` in CU4 (`0x047d60`):
    /// every shipped engine returns `SimulationProtocol::Distributed` (`2`).
    pub const fn cu4_network_protocol(self) -> SimulationProtocol {
        let _ = self;
        SimulationProtocol::Distributed
    }
}

/// Session parameter `12` (`simulation-protocol`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SimulationProtocol {
    Local = 0,
    Synchronous = 1,
    Distributed = 2,
}

impl SimulationProtocol {
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Local),
            1 => Some(Self::Synchronous),
            2 => Some(Self::Distributed),
            _ => None,
        }
    }

    /// Reproduces `0x4c1f81..0x4c1fb7`: local sessions or missing game variants
    /// use `Local (0)`; networked sessions query the engine's `vtable[+0x318]()`
    /// (which returns `Distributed (2)` for all four CU4 engines).
    pub const fn select_cu4(
        session_type: SessionType,
        engine: Option<GameEngineType>,
    ) -> Self {
        if matches!(session_type, SessionType::Local) {
            return Self::Local;
        }
        match engine {
            None => Self::Local,
            Some(eng) => eng.cu4_network_protocol(),
        }
    }
}

/// Session parameter `3` (`ui-game-mode`) values checked in `0x55a2a0` & `0x55e342`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum UiGameMode {
    Campaign = 1,
    Theater = 2,
    Multiplayer = 3,
    Forge = 4,
    MainMenu = 5,
    Survival = 6,
}

impl UiGameMode {
    /// Required `GameEngineType` enforced at `0x55af8c..0x55afba` (mismatch yields
    /// `GameStartError::NoGameSelected`).
    pub const fn expected_engine(self) -> Option<GameEngineType> {
        match self {
            Self::Campaign => Some(GameEngineType::Campaign),
            Self::Multiplayer => Some(GameEngineType::CustomMegalo),
            Self::Forge => Some(GameEngineType::Sandbox),
            Self::Survival => Some(GameEngineType::Survival),
            Self::Theater | Self::MainMenu => None,
        }
    }
}

/// All 22 CU4 game-start error codes (`1..=22`, strings at `0x8c0d18[code-1]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GameStartError {
    NoMapSelected = 1,
    NoGameSelected = 2,
    MapLoadFailure = 3,
    MapLoadPrecaching = 4,
    InvalidFilmSelected = 5,
    NoFilmSelected = 6,
    TooManyTeams = 7,
    AllObservers = 8,
    TooManyForLocalCoop = 9,
    TooManyForNetCoop = 10,
    IncompatibleForNetCoop = 11,
    MultiplayerSplitScreen = 12,
    NoLiveInLiveLobby = 13,
    TheaterTooManyPlayers = 14,
    TheaterMustHaveHardDrive = 15,
    TheaterLeaderMustBeHost = 16,
    TheaterAllNotCompatible = 17,
    TooManyPlayersInForge = 18,
    UserContentNotPermitted = 19,
    ControllerNotAttached = 20,
    SurvivalTooManyPlayers = 21,
    MapAndGameIncompatible = 22,
}

impl GameStartError {
    pub const COUNT: usize = 22;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::NoMapSelected),
            2 => Some(Self::NoGameSelected),
            3 => Some(Self::MapLoadFailure),
            4 => Some(Self::MapLoadPrecaching),
            5 => Some(Self::InvalidFilmSelected),
            6 => Some(Self::NoFilmSelected),
            7 => Some(Self::TooManyTeams),
            8 => Some(Self::AllObservers),
            9 => Some(Self::TooManyForLocalCoop),
            10 => Some(Self::TooManyForNetCoop),
            11 => Some(Self::IncompatibleForNetCoop),
            12 => Some(Self::MultiplayerSplitScreen),
            13 => Some(Self::NoLiveInLiveLobby),
            14 => Some(Self::TheaterTooManyPlayers),
            15 => Some(Self::TheaterMustHaveHardDrive),
            16 => Some(Self::TheaterLeaderMustBeHost),
            17 => Some(Self::TheaterAllNotCompatible),
            18 => Some(Self::TooManyPlayersInForge),
            19 => Some(Self::UserContentNotPermitted),
            20 => Some(Self::ControllerNotAttached),
            21 => Some(Self::SurvivalTooManyPlayers),
            22 => Some(Self::MapAndGameIncompatible),
            _ => None,
        }
    }

    /// Exact ASCII string from `HaloSimulation_tag_release.dll` CU4 (`0x8c0d18`),
    /// including the shipped typo `"survival too any players"`.
    pub const fn cu4_string(self) -> &'static str {
        match self {
            Self::NoMapSelected => "no map selected",
            Self::NoGameSelected => "no game selected",
            Self::MapLoadFailure => "map load failure",
            Self::MapLoadPrecaching => "map load precaching",
            Self::InvalidFilmSelected => "invalid film selected",
            Self::NoFilmSelected => "no film selected",
            Self::TooManyTeams => "too many teams",
            Self::AllObservers => "all observers",
            Self::TooManyForLocalCoop => "too many for local coop",
            Self::TooManyForNetCoop => "too many for net coop",
            Self::IncompatibleForNetCoop => "incompatible for net coop",
            Self::MultiplayerSplitScreen => "multiplayer split screen",
            Self::NoLiveInLiveLobby => "no live in live lobby",
            Self::TheaterTooManyPlayers => "theater too many players",
            Self::TheaterMustHaveHardDrive => "theater must have hard drive",
            Self::TheaterLeaderMustBeHost => "theater leader must be host",
            Self::TheaterAllNotCompatible => "theater all not compatible",
            Self::TooManyPlayersInForge => "too many players in forge",
            Self::UserContentNotPermitted => "user content not permitted",
            Self::ControllerNotAttached => "controller not attached",
            Self::SurvivalTooManyPlayers => "survival too any players",
            Self::MapAndGameIncompatible => "map and game incompatible",
        }
    }
}

/// CU4 defaults populated into `g_network_configuration` (`0x12525e0..0x1254000`)
/// by `0x4f21e0` and `0x4f4200`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkConfigDefaults {
    pub default_bandwidth_kbps: u32,
    pub max_bandwidth_kbps: u32,
    pub max_network_coop_players: u32,
    pub max_forge_players: u32,
    pub max_survival_players: u32,
    pub max_theater_players: u32,
    pub max_multiplayer_players: u32,
    pub max_local_coop_players_per_peer: u32,
    pub inactivity_drop_fraction: f32,
    pub inactivity_boot_timeout_ms: u32,
    pub join_timeout_ms: u32,
    pub stall_timeout_ms: u32,
}

/// Traced CU4 runtime defaults from `0x4f21e0` and `0x4f4200`.
pub const CU4_NETWORK_CONFIG: NetworkConfigDefaults = NetworkConfigDefaults {
    default_bandwidth_kbps: 1536,
    max_bandwidth_kbps: 4096,
    max_network_coop_players: 4,
    max_forge_players: 8,
    max_survival_players: 8,
    max_theater_players: 1,
    max_multiplayer_players: 16,
    max_local_coop_players_per_peer: 4,
    inactivity_drop_fraction: 0.25,
    inactivity_boot_timeout_ms: 150_000,
    join_timeout_ms: 30_000,
    stall_timeout_ms: 45_000,
};

/// Lobby snapshot passed into [`validate_game_start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameStartRequest {
    pub mode: UiGameMode,
    pub engine: Option<GameEngineType>,
    pub has_map: bool,
    pub has_film: bool,
    pub film_valid: bool,
    pub leader_is_host: bool,
    pub map_and_game_compatible: bool,
    pub total_players: u32,
    pub max_local_players_on_any_peer: u32,
    pub active_team_count: u32,
    pub variant_max_teams: u32,
}

/// Pure-Rust model of CU4's pre-game start validation (`0x55a2a0..0x55b206`).
pub fn validate_game_start(
    req: &GameStartRequest,
    cfg: &NetworkConfigDefaults,
) -> std::result::Result<(), GameStartError> {
    if req.mode == UiGameMode::Theater {
        if req.total_players > cfg.max_theater_players {
            return Err(GameStartError::TheaterTooManyPlayers);
        }
        if !req.leader_is_host {
            return Err(GameStartError::TheaterLeaderMustBeHost);
        }
        if !req.has_film {
            return Err(GameStartError::NoFilmSelected);
        }
        if !req.film_valid {
            return Err(GameStartError::InvalidFilmSelected);
        }
    }

    if !req.has_map {
        return Err(GameStartError::NoMapSelected);
    }

    if let Some(expected) = req.mode.expected_engine() {
        if req.engine != Some(expected) {
            return Err(GameStartError::NoGameSelected);
        }
    }

    match req.mode {
        UiGameMode::Campaign => {
            if req.max_local_players_on_any_peer > cfg.max_local_coop_players_per_peer {
                return Err(GameStartError::TooManyForLocalCoop);
            }
            if req.total_players > cfg.max_network_coop_players {
                return Err(GameStartError::TooManyForNetCoop);
            }
        }
        UiGameMode::Survival => {
            if req.max_local_players_on_any_peer > cfg.max_local_coop_players_per_peer {
                return Err(GameStartError::TooManyForLocalCoop);
            }
            if req.total_players > cfg.max_survival_players {
                return Err(GameStartError::SurvivalTooManyPlayers);
            }
        }
        UiGameMode::Forge => {
            if req.total_players > cfg.max_forge_players {
                return Err(GameStartError::TooManyPlayersInForge);
            }
        }
        UiGameMode::Multiplayer => {
            let team_limit = if req.variant_max_teams == 0 {
                cfg.max_multiplayer_players
            } else {
                req.variant_max_teams
            };
            if req.active_team_count > team_limit {
                return Err(GameStartError::TooManyTeams);
            }
        }
        UiGameMode::Theater | UiGameMode::MainMenu => {}
    }

    if !req.map_and_game_compatible {
        return Err(GameStartError::MapAndGameIncompatible);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_state_predicates_match_cu4_jump_tables() {
        for raw in 0..SessionState::COUNT as u32 {
            let st = SessionState::from_raw(raw).unwrap();
            assert_eq!(st.is_established(), (4..=10).contains(&raw));
            assert_eq!(st.is_host(), (6..=9).contains(&raw));
            assert_eq!(st.is_active(), (1..=10).contains(&raw));
        }
        assert_eq!(SessionState::from_raw(12), None);
    }

    #[test]
    fn all_cu4_engines_select_distributed_online() {
        for eng in [
            GameEngineType::Sandbox,
            GameEngineType::CustomMegalo,
            GameEngineType::Campaign,
            GameEngineType::Survival,
        ] {
            assert_eq!(
                SimulationProtocol::select_cu4(SessionType::Networked, Some(eng)),
                SimulationProtocol::Distributed
            );
            assert_eq!(
                SimulationProtocol::select_cu4(SessionType::Local, Some(eng)),
                SimulationProtocol::Local
            );
        }
        assert_eq!(
            SimulationProtocol::select_cu4(SessionType::Networked, None),
            SimulationProtocol::Local
        );
    }

    #[test]
    fn game_start_enforces_traced_cu4_caps() {
        let base = GameStartRequest {
            mode: UiGameMode::Campaign,
            engine: Some(GameEngineType::Campaign),
            has_map: true,
            has_film: false,
            film_valid: false,
            leader_is_host: true,
            map_and_game_compatible: true,
            total_players: 4,
            max_local_players_on_any_peer: 2,
            active_team_count: 1,
            variant_max_teams: 8,
        };
        assert_eq!(validate_game_start(&base, &CU4_NETWORK_CONFIG), Ok(()));

        let mut coop5 = base;
        coop5.total_players = 5;
        assert_eq!(
            validate_game_start(&coop5, &CU4_NETWORK_CONFIG),
            Err(GameStartError::TooManyForNetCoop)
        );

        let forge9 = GameStartRequest {
            mode: UiGameMode::Forge,
            engine: Some(GameEngineType::Sandbox),
            total_players: 9,
            ..base
        };
        assert_eq!(
            validate_game_start(&forge9, &CU4_NETWORK_CONFIG),
            Err(GameStartError::TooManyPlayersInForge)
        );

        let survival9 = GameStartRequest {
            mode: UiGameMode::Survival,
            engine: Some(GameEngineType::Survival),
            total_players: 9,
            ..base
        };
        assert_eq!(
            validate_game_start(&survival9, &CU4_NETWORK_CONFIG),
            Err(GameStartError::SurvivalTooManyPlayers)
        );

        let theater2 = GameStartRequest {
            mode: UiGameMode::Theater,
            engine: None,
            has_film: true,
            film_valid: true,
            total_players: 2,
            ..base
        };
        assert_eq!(
            validate_game_start(&theater2, &CU4_NETWORK_CONFIG),
            Err(GameStartError::TheaterTooManyPlayers)
        );
    }
}
