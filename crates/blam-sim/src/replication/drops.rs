//! Traced CU4 channel close reasons (`0x4cfe10`), simulation view types &
//! modes (`0x50c770`), view kill reasons (`0x50c560`, `0x50d050`, `0x547be0`),
//! adaptive congestion states (`0x8c2ec0`), and world inactivity drop/boot
//! logic (`0x4fae7b..0x4faf0c`).

use crate::multiplayer::CU4_NETWORK_CONFIG;

/// All active `c_network_channel::close` (`0x4cfe10`) reason codes traced in CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ChannelCloseReason {
    None = 0,
    LocalShutdown = 3,
    ConnectTimeout = 4,
    ConnectRefused = 5,
    ConnectReinitiated = 6,
    EstablishTimeout = 7,
    PeerUnreachable = 9,
    RemoteClosed = 10,
    ConnectionLost11 = 11,
    ConnectionLost12 = 12,
    ObserverAddressesExhausted = 13,
    ObserverOwnerReleased = 14,
    ObserverResetWhileConnecting = 15,
    ObserverInactivityTimeout = 16,
    HostLossOrMigration = 17,
    ManagedSessionChanged = 18,
}

impl ChannelCloseReason {
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            3 => Some(Self::LocalShutdown),
            4 => Some(Self::ConnectTimeout),
            5 => Some(Self::ConnectRefused),
            6 => Some(Self::ConnectReinitiated),
            7 => Some(Self::EstablishTimeout),
            9 => Some(Self::PeerUnreachable),
            10 => Some(Self::RemoteClosed),
            11 => Some(Self::ConnectionLost11),
            12 => Some(Self::ConnectionLost12),
            13 => Some(Self::ObserverAddressesExhausted),
            14 => Some(Self::ObserverOwnerReleased),
            15 => Some(Self::ObserverResetWhileConnecting),
            16 => Some(Self::ObserverInactivityTimeout),
            17 => Some(Self::HostLossOrMigration),
            18 => Some(Self::ManagedSessionChanged),
            _ => None,
        }
    }

    /// Mirrors `0x4cfe10`: sends `connect-closed` when connected unless the
    /// reason is `ConnectReinitiated (6)`.
    pub const fn sends_connect_closed(self) -> bool {
        !matches!(self, Self::ConnectReinitiated)
    }
}

/// Adaptive congestion controller states (`0x8c2ec0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CongestionState {
    Stable = 0,
    Initial = 1,
    Fast = 2,
    Slow = 3,
    Balance = 4,
}

impl CongestionState {
    pub const COUNT: usize = 5;

    pub const fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Initial => "initial",
            Self::Fast => "fast",
            Self::Slow => "slow",
            Self::Balance => "balance",
        }
    }
}

/// Simulation view type (`view + 0x04`): encodes protocol and direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SimulationViewType {
    None = 0,
    SynchronousToRemoteAuthority = 1,
    SynchronousToRemoteClient = 2,
    DistributedToRemoteAuthority = 3,
    DistributedToRemoteClient = 4,
}

impl SimulationViewType {
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::SynchronousToRemoteAuthority),
            2 => Some(Self::SynchronousToRemoteClient),
            3 => Some(Self::DistributedToRemoteAuthority),
            4 => Some(Self::DistributedToRemoteClient),
            _ => None,
        }
    }

    pub const fn is_synchronous(self) -> bool {
        matches!(
            self,
            Self::SynchronousToRemoteAuthority | Self::SynchronousToRemoteClient
        )
    }

    pub const fn is_distributed(self) -> bool {
        matches!(
            self,
            Self::DistributedToRemoteAuthority | Self::DistributedToRemoteClient
        )
    }

    /// True for types `2` and `4` (handled by `0x4fcc20` world drop `5 -> 4`).
    pub const fn is_host_to_client(self) -> bool {
        matches!(
            self,
            Self::SynchronousToRemoteClient | Self::DistributedToRemoteClient
        )
    }

    /// True for types `1` and `3` (bitmask `0xa` in `0x547be0` authority change).
    pub const fn is_client_to_host(self) -> bool {
        matches!(
            self,
            Self::SynchronousToRemoteAuthority | Self::DistributedToRemoteAuthority
        )
    }
}

/// Simulation view establishment mode (`view + 0x40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum SimulationViewMode {
    None = 0,
    Unestablished = 1,
    Connected = 2,
    Joining = 3,
    Joined = 4,
    Established = 5,
}

impl SimulationViewMode {
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Unestablished),
            2 => Some(Self::Connected),
            3 => Some(Self::Joining),
            4 => Some(Self::Joined),
            5 => Some(Self::Established),
            _ => None,
        }
    }
}

/// All `c_simulation_view` kill reasons (`view + 0x3c`) that have writers in CU4.
/// Reasons `2, 3, 4, 5, 13, 14` have zero writers in CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ViewKillReason {
    None = 0,
    ChannelClosed = 1,
    PeerDroppedView = 6,
    InvalidEstablishment = 7,
    PlayerAcknowledgeMismatch = 8,
    EntityReplicationFatal = 9,
    EventReplicationFatal = 10,
    GameResultsReplicationFatal = 11,
    AuthorityChanged = 12,
    SynchronousCatchupFailed = 15,
}

impl ViewKillReason {
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::ChannelClosed),
            6 => Some(Self::PeerDroppedView),
            7 => Some(Self::InvalidEstablishment),
            8 => Some(Self::PlayerAcknowledgeMismatch),
            9 => Some(Self::EntityReplicationFatal),
            10 => Some(Self::EventReplicationFatal),
            11 => Some(Self::GameResultsReplicationFatal),
            12 => Some(Self::AuthorityChanged),
            15 => Some(Self::SynchronousCatchupFailed),
            _ => None,
        }
    }
}

/// Pure-Rust reimplementation of `c_simulation_view::set_mode` (`0x50c770`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimulationViewStateMachine {
    pub view_type: SimulationViewType,
    pub mode: SimulationViewMode,
    pub establishment_id: i32,
    pub last_closed_id: i32,
    pub rejected_id: i32,
    pub kill_reason: ViewKillReason,
}

impl SimulationViewStateMachine {
    pub const fn new(view_type: SimulationViewType) -> Self {
        Self {
            view_type,
            mode: SimulationViewMode::Unestablished,
            establishment_id: -1,
            last_closed_id: -1,
            rejected_id: -1,
            kill_reason: ViewKillReason::None,
        }
    }

    /// Applies the exact transition rules from `0x50c770..0x50c813`.
    /// Illegal transitions kill the view with [`ViewKillReason::InvalidEstablishment`].
    pub fn set_mode(&mut self, next_mode: SimulationViewMode, next_id: i32) -> bool {
        let valid = match next_mode {
            SimulationViewMode::None | SimulationViewMode::Unestablished => next_id == -1,
            SimulationViewMode::Connected => next_id >= 0 && next_id != self.rejected_id,
            SimulationViewMode::Joining
            | SimulationViewMode::Joined
            | SimulationViewMode::Established => {
                if self.mode == SimulationViewMode::Established
                    && next_mode == SimulationViewMode::Joined
                {
                    next_id >= 0 && next_id != self.rejected_id
                } else {
                    next_id == self.establishment_id
                        && next_id != self.rejected_id
                        && (next_mode as u32) == (self.mode as u32) + 1
                }
            }
        };

        if !valid {
            if self.kill_reason == ViewKillReason::None {
                self.kill(ViewKillReason::InvalidEstablishment);
            }
            return false;
        }

        if self.mode == next_mode && self.establishment_id == next_id {
            return true;
        }
        if next_mode == SimulationViewMode::None && self.establishment_id != -1 {
            self.last_closed_id = self.establishment_id;
        }
        self.mode = next_mode;
        self.establishment_id = next_id;
        true
    }

    /// Kills the view to `None` with `id = -1` and records the reason if unset.
    pub fn kill(&mut self, reason: ViewKillReason) {
        if self.establishment_id != -1 {
            self.last_closed_id = self.establishment_id;
        }
        self.mode = SimulationViewMode::None;
        self.establishment_id = -1;
        if self.kill_reason == ViewKillReason::None {
            self.kill_reason = reason;
        }
    }
}

/// Outcome of the host's world inactivity check (`0x4fae7b..0x4faf0c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InactivityAction {
    Continue,
    DropViewsToJoining,
    BootInactiveMachines,
}

/// Mirrors `0x4fae7b..0x4faf0c` using CU4's traced `0x1252bdc = 0.25f`
/// threshold (with `-0.0001f` epsilon at `0x4fae9d`) and `0x1252bd8 = 150,000 ms`.
pub fn evaluate_world_inactivity(
    inactive_machines: u32,
    total_machines: u32,
    elapsed_inactive_ms: u32,
) -> InactivityAction {
    if total_machines == 0 || inactive_machines == 0 {
        return InactivityAction::Continue;
    }
    let fraction = (inactive_machines as f32) / (total_machines as f32);
    if (fraction - CU4_NETWORK_CONFIG.inactivity_drop_fraction) > -0.0001_f32 {
        if elapsed_inactive_ms >= CU4_NETWORK_CONFIG.inactivity_boot_timeout_ms {
            InactivityAction::BootInactiveMachines
        } else {
            InactivityAction::DropViewsToJoining
        }
    } else {
        InactivityAction::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_mode_ladder_and_world_drop_match_0x50c770() {
        let mut v = SimulationViewStateMachine::new(SimulationViewType::DistributedToRemoteClient);
        assert!(v.set_mode(SimulationViewMode::Connected, 42));
        assert!(v.set_mode(SimulationViewMode::Joining, 42));
        assert!(v.set_mode(SimulationViewMode::Joined, 42));
        assert!(v.set_mode(SimulationViewMode::Established, 42));
        // World drop 5 -> 4 is explicitly allowed
        assert!(v.set_mode(SimulationViewMode::Joined, 42));
        assert!(v.set_mode(SimulationViewMode::Established, 42));

        // Skipping a step (1 -> 3) kills the view with reason 7
        let mut bad = SimulationViewStateMachine::new(SimulationViewType::DistributedToRemoteAuthority);
        assert!(!bad.set_mode(SimulationViewMode::Joining, 1));
        assert_eq!(bad.mode, SimulationViewMode::None);
        assert_eq!(bad.kill_reason, ViewKillReason::InvalidEstablishment);
    }

    #[test]
    fn inactivity_threshold_explains_5_to_7_player_mass_drop() {
        // 1 of 7 (14.3%) stays healthy
        assert_eq!(evaluate_world_inactivity(1, 7, 1_000), InactivityAction::Continue);
        // 2 of 7 (28.6% >= 25%) immediately drops 5 -> 4
        assert_eq!(
            evaluate_world_inactivity(2, 7, 1_000),
            InactivityAction::DropViewsToJoining
        );
        // 1 of 4 (25.0% >= 25%) also crosses due to -0.0001f epsilon
        assert_eq!(
            evaluate_world_inactivity(1, 4, 5_000),
            InactivityAction::DropViewsToJoining
        );
        // Past 150,000 ms boots inactive machines instead
        assert_eq!(
            evaluate_world_inactivity(2, 7, 150_000),
            InactivityAction::BootInactiveMachines
        );
    }

    #[test]
    fn unused_view_kill_reasons_absent_in_cu4() {
        for unused in [2, 3, 4, 5, 13, 14] {
            assert_eq!(ViewKillReason::from_raw(unused), None);
        }
        assert_eq!(ViewKillReason::from_raw(12), Some(ViewKillReason::AuthorityChanged));
        assert_eq!(ViewKillReason::from_raw(15), Some(ViewKillReason::SynchronousCatchupFailed));
    }
}
