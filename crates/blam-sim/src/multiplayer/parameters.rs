//! Complete CU4 `c_network_session_parameters` catalog (all 37 parameters
//! `0..=36`, wire registration `0x4c4912..0x4c56f1`, binding `0x51b640`).

/// Who may submit a `parameters-request` (message `31`) for a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParameterAccess {
    HostOnly,
    LeaderRequestable,
    PeerRequestable,
}

/// All 37 CU4 session parameter IDs (`0..=36`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SessionParameterId {
    SessionSize = 0,
    LifeCycle = 1,
    PrivacyMode = 2,
    UiGameMode = 3,
    StartMode = 4,
    EndGame = 5,
    Map = 6,
    InitialParticipants = 7,
    GameInstance = 8,
    RandomSeed = 9,
    Language = 10,
    DeterminismVersion = 11,
    SimulationProtocol = 12,
    CampaignDifficulty = 13,
    ActiveSkulls = 14,
    CampaignMetagameScoring = 15,
    CampaignInsertionPoint = 16,
    IsCustomGamesBrowser = 17,
    CgbMinimumDesiredPlayerCount = 18,
    GameVariant = 19,
    MapVariant = 20,
    SavedFilm = 21,
    GameStartStatus = 22,
    CountdownTimer = 23,
    RequestedRemoteJoinData = 24,
    RemoteJoinData = 25,
    MatchmakingHostSelected = 26,
    MatchmakingMessaging = 27,
    SynchronousOutOfSync = 28,
    RequestCampaignQuit = 29,
    SynchronousHaltState = 30,
    SpeculativeMigration = 31,
    ScoreboardQuality = 32,
    MapVariantFileshare = 33,
    GameVariantFileshare = 34,
    RestartGame = 35,
    NetworkQuality = 36,
}

impl SessionParameterId {
    pub const COUNT: usize = 37;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        if (raw as usize) < Self::COUNT {
            Some(SESSION_PARAMETERS[raw as usize].id)
        } else {
            None
        }
    }

    pub const fn spec(self) -> &'static SessionParameterSpec {
        &SESSION_PARAMETERS[self as usize]
    }
}

/// Static CU4 metadata for one session parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionParameterSpec {
    pub id: SessionParameterId,
    pub wire_name: &'static str,
    pub param_offset: usize,
    pub update_wire_size: u32,
    pub request_wire_size: u32,
    pub update_encode_rva: u32,
    pub update_decode_rva: u32,
    pub access: ParameterAccess,
}

impl SessionParameterSpec {
    /// Offset of this parameter object from the start of `c_network_session`.
    pub const fn session_offset(&self) -> usize {
        super::rvas::session::PARAMETERS_OFFSET + self.param_offset
    }
}

use ParameterAccess::{HostOnly as Host, LeaderRequestable as Leader, PeerRequestable as Peer};
use SessionParameterId as P;

/// Complete 37-entry CU4 session parameter catalog (`0..=36`).
pub const SESSION_PARAMETERS: [SessionParameterSpec; SessionParameterId::COUNT] = [
    SessionParameterSpec { id: P::SessionSize, wire_name: "session-size", param_offset: 0x00000, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x5268a0, update_decode_rva: 0x526950, access: Host },
    SessionParameterSpec { id: P::LifeCycle, wire_name: "life-cycle", param_offset: 0x00098, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x526a80, update_decode_rva: 0x526b30, access: Host },
    SessionParameterSpec { id: P::PrivacyMode, wire_name: "privacy-mode", param_offset: 0x00130, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525f50, update_decode_rva: 0x526070, access: Leader },
    SessionParameterSpec { id: P::UiGameMode, wire_name: "ui-game-mode", param_offset: 0x001c0, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x4c1470, update_decode_rva: 0x4c14b0, access: Leader },
    SessionParameterSpec { id: P::StartMode, wire_name: "start-mode", param_offset: 0x021c0, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525be0, update_decode_rva: 0x525c20, access: Leader },
    SessionParameterSpec { id: P::EndGame, wire_name: "end-game", param_offset: 0x558a8, update_wire_size: 1, request_wire_size: 1, update_encode_rva: 0x525e40, update_decode_rva: 0x525e70, access: Leader },
    SessionParameterSpec { id: P::Map, wire_name: "map", param_offset: 0x00250, update_wire_size: 152, request_wire_size: 152, update_encode_rva: 0x524fd0, update_decode_rva: 0x525070, access: Leader },
    SessionParameterSpec { id: P::InitialParticipants, wire_name: "initial-participants", param_offset: 0x00408, update_wire_size: 2936, request_wire_size: 2936, update_encode_rva: 0x525190, update_decode_rva: 0x525430, access: Host },
    SessionParameterSpec { id: P::GameInstance, wire_name: "game-instance", param_offset: 0x01b80, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x5259e0, update_decode_rva: 0x5259f0, access: Leader },
    SessionParameterSpec { id: P::RandomSeed, wire_name: "random-seed", param_offset: 0x01c18, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525a30, update_decode_rva: 0x525a70, access: Host },
    SessionParameterSpec { id: P::Language, wire_name: "language", param_offset: 0x01ca8, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525ac0, update_decode_rva: 0x525b00, access: Host },
    SessionParameterSpec { id: P::DeterminismVersion, wire_name: "determinism-version", param_offset: 0x01d38, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525b50, update_decode_rva: 0x525b90, access: Host },
    SessionParameterSpec { id: P::SimulationProtocol, wire_name: "simulation-protocol", param_offset: 0x01dc8, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525be0, update_decode_rva: 0x525c20, access: Leader },
    SessionParameterSpec { id: P::CampaignDifficulty, wire_name: "campaign-difficulty", param_offset: 0x01e58, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x4c1470, update_decode_rva: 0x525c70, access: Leader },
    SessionParameterSpec { id: P::ActiveSkulls, wire_name: "active-skulls", param_offset: 0x01ee8, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x525cd0, update_decode_rva: 0x525d10, access: Leader },
    SessionParameterSpec { id: P::CampaignMetagameScoring, wire_name: "campaign-metagame-scoring", param_offset: 0x01f80, update_wire_size: 4, request_wire_size: 4, update_encode_rva: 0x525be0, update_decode_rva: 0x525d60, access: Leader },
    SessionParameterSpec { id: P::CampaignInsertionPoint, wire_name: "campaign-insertion-point", param_offset: 0x02010, update_wire_size: 2, request_wire_size: 2, update_encode_rva: 0x525db0, update_decode_rva: 0x525df0, access: Leader },
    SessionParameterSpec { id: P::IsCustomGamesBrowser, wire_name: "is-custom-games-browser", param_offset: 0x020a0, update_wire_size: 1, request_wire_size: 1, update_encode_rva: 0x525e40, update_decode_rva: 0x525e70, access: Leader },
    SessionParameterSpec { id: P::CgbMinimumDesiredPlayerCount, wire_name: "minimum-desired-player-count", param_offset: 0x02130, update_wire_size: 1, request_wire_size: 1, update_encode_rva: 0x525ec0, update_decode_rva: 0x525f00, access: Leader },
    SessionParameterSpec { id: P::GameVariant, wire_name: "game-variant", param_offset: 0x02250, update_wire_size: 536, request_wire_size: 536, update_encode_rva: 0x56e350, update_decode_rva: 0x56e520, access: Leader },
    SessionParameterSpec { id: P::MapVariant, wire_name: "map-variant", param_offset: 0x2bb58, update_wire_size: 536, request_wire_size: 536, update_encode_rva: 0x56e350, update_decode_rva: 0x56e520, access: Leader },
    SessionParameterSpec { id: P::SavedFilm, wire_name: "saved-film", param_offset: 0x54fe0, update_wire_size: 548, request_wire_size: 548, update_encode_rva: 0x56e640, update_decode_rva: 0x56e930, access: Leader },
    SessionParameterSpec { id: P::GameStartStatus, wire_name: "game-start-status", param_offset: 0x554b0, update_wire_size: 12, request_wire_size: 12, update_encode_rva: 0x5249a0, update_decode_rva: 0x524ad0, access: Host },
    SessionParameterSpec { id: P::CountdownTimer, wire_name: "countdown-timer", param_offset: 0x55550, update_wire_size: 24, request_wire_size: 24, update_encode_rva: 0x524e10, update_decode_rva: 0x524f30, access: Peer },
    SessionParameterSpec { id: P::RequestedRemoteJoinData, wire_name: "requested-remote-join-data", param_offset: 0x55608, update_wire_size: 64, request_wire_size: 64, update_encode_rva: 0x526460, update_decode_rva: 0x5266c0, access: Leader },
    SessionParameterSpec { id: P::RemoteJoinData, wire_name: "remote-join-data", param_offset: 0x55710, update_wire_size: 64, request_wire_size: 64, update_encode_rva: 0x526460, update_decode_rva: 0x5266c0, access: Host },
    SessionParameterSpec { id: P::MatchmakingHostSelected, wire_name: "host-selected", param_offset: 0x55818, update_wire_size: 1, request_wire_size: 1, update_encode_rva: 0x525e40, update_decode_rva: 0x525e70, access: Host },
    SessionParameterSpec { id: P::MatchmakingMessaging, wire_name: "matchmaking-messaging", param_offset: 0x55a58, update_wire_size: 12, request_wire_size: 12, update_encode_rva: 0x526cc0, update_decode_rva: 0x526db0, access: Host },
    SessionParameterSpec { id: P::SynchronousOutOfSync, wire_name: "synchronous-out-of-sync", param_offset: 0x559c8, update_wire_size: 2, request_wire_size: 2, update_encode_rva: 0x5260f0, update_decode_rva: 0x526180, access: Peer },
    SessionParameterSpec { id: P::RequestCampaignQuit, wire_name: "request-campaign-quit", param_offset: 0x55af8, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x5261e0, update_decode_rva: 0x5262a0, access: Peer },
    SessionParameterSpec { id: P::SynchronousHaltState, wire_name: "synchronous-halt-state", param_offset: 0x55b90, update_wire_size: 76, request_wire_size: 76, update_encode_rva: 0x526300, update_decode_rva: 0x5263e0, access: Host },
    SessionParameterSpec { id: P::SpeculativeMigration, wire_name: "speculative-migration", param_offset: 0x55cb0, update_wire_size: 8, request_wire_size: 8, update_encode_rva: 0x526c90, update_decode_rva: 0x526ca0, access: Host },
    SessionParameterSpec { id: P::ScoreboardQuality, wire_name: "scoreboard-quality", param_offset: 0x55d48, update_wire_size: 64, request_wire_size: 64, update_encode_rva: 0x528820, update_decode_rva: 0x528910, access: Host },
    SessionParameterSpec { id: P::MapVariantFileshare, wire_name: "map-variant-fileshare", param_offset: 0x55e50, update_wire_size: 1032, request_wire_size: 1032, update_encode_rva: 0x5326a0, update_decode_rva: 0x532700, access: Leader },
    SessionParameterSpec { id: P::GameVariantFileshare, wire_name: "game-variant-fileshare", param_offset: 0x566e8, update_wire_size: 1032, request_wire_size: 1032, update_encode_rva: 0x5326a0, update_decode_rva: 0x532700, access: Leader },
    SessionParameterSpec { id: P::RestartGame, wire_name: "restart-game", param_offset: 0x55938, update_wire_size: 1, request_wire_size: 1, update_encode_rva: 0x525e40, update_decode_rva: 0x525e70, access: Leader },
    SessionParameterSpec { id: P::NetworkQuality, wire_name: "network_quality", param_offset: 0x56f80, update_wire_size: 272, request_wire_size: 20, update_encode_rva: 0x528450, update_decode_rva: 0x528600, access: Peer },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_table_indices_and_offsets_match_cu4() {
        for (idx, spec) in SESSION_PARAMETERS.iter().enumerate() {
            assert_eq!(spec.id as usize, idx);
            assert_eq!(SessionParameterId::from_raw(idx as u8), Some(spec.id));
            assert!(spec.update_wire_size >= 1);
            assert!(spec.request_wire_size >= 1);
        }
        assert_eq!(SessionParameterId::from_raw(37), None);
        assert_eq!(P::GameStartStatus.spec().session_offset(), 0x595a0);
        assert_eq!(P::SimulationProtocol.spec().session_offset(), 0x5eb8);
        assert_eq!(P::IsCustomGamesBrowser.spec().session_offset(), 0x6190);
        assert_eq!(P::MatchmakingMessaging.spec().session_offset(), 0x59b48);
        assert_eq!(P::SpeculativeMigration.spec().session_offset(), 0x59da0);
    }
}
