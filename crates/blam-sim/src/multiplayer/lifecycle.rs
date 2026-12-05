//! CU4 9-state `c_life_cycle_state_manager` (`0xca3428`) catalog and directed
//! transition machine (`0x559770`).

use super::rvas::lifecycle as rv;

/// All 9 CU4 life-cycle states (`0..=8`). Legacy Reach hopper matchmaking
/// states do not exist in CU4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LifeCycleState {
    None = 0,
    PreGame = 1,
    StartGame = 2,
    InGame = 3,
    EndGameWriteStats = 4,
    Leaving = 5,
    Joining = 6,
    HostDisconnected = 7,
    BetweenGame = 8,
}

impl LifeCycleState {
    pub const COUNT: usize = 9;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::PreGame),
            2 => Some(Self::StartGame),
            3 => Some(Self::InGame),
            4 => Some(Self::EndGameWriteStats),
            5 => Some(Self::Leaving),
            6 => Some(Self::Joining),
            7 => Some(Self::HostDisconnected),
            8 => Some(Self::BetweenGame),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static LifeCycleStateSpec {
        &LIFE_CYCLE_STATES[self as usize]
    }

    /// Whether this state is considered an active squad-session state in CU4
    /// (matches `0x4b70b3..0x4b70d3`: `PreGame`, `StartGame`, `InGame`,
    /// `EndGameWriteStats`, and `BetweenGame`).
    pub const fn is_active_session_state(self) -> bool {
        matches!(
            self,
            Self::PreGame
                | Self::StartGame
                | Self::InGame
                | Self::EndGameWriteStats
                | Self::BetweenGame
        )
    }

    /// Outgoing handler-driven transitions observed via `0x559770`
    /// (`c_life_cycle_state_manager::request_state_change`).
    pub const fn handler_transitions(self) -> &'static [Self] {
        match self {
            Self::None => &[Self::PreGame],
            Self::PreGame => &[Self::StartGame, Self::BetweenGame],
            Self::StartGame => &[Self::InGame],
            Self::InGame => &[Self::EndGameWriteStats],
            Self::EndGameWriteStats => &[Self::PreGame],
            Self::Leaving => &[Self::None],
            Self::Joining => &[Self::PreGame],
            Self::HostDisconnected => &[],
            Self::BetweenGame => &[Self::StartGame, Self::EndGameWriteStats],
        }
    }
}

/// Static CU4 metadata for one life-cycle handler singleton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifeCycleStateSpec {
    pub state: LifeCycleState,
    pub name: &'static str,
    pub singleton_rva: u32,
    pub vtable_rva: u32,
    pub update_rva: u32,
    pub transitions_rva: u32,
    pub enter_rva: u32,
    pub exit_rva: u32,
}

/// Complete 9-entry CU4 life-cycle state table (`0..=8`).
pub const LIFE_CYCLE_STATES: [LifeCycleStateSpec; LifeCycleState::COUNT] = [
    LifeCycleStateSpec { state: LifeCycleState::None, name: "none", singleton_rva: 0xca34d0, vtable_rva: rv::VTABLE_NONE, update_rva: 0x559a10, transitions_rva: 0x006970, enter_rva: 0x559ad0, exit_rva: 0x006130 },
    LifeCycleStateSpec { state: LifeCycleState::PreGame, name: "pre-game", singleton_rva: 0xca3518, vtable_rva: rv::VTABLE_PRE_GAME, update_rva: 0x559b40, transitions_rva: 0x55a010, enter_rva: 0x55a1d0, exit_rva: 0x55a250 },
    LifeCycleStateSpec { state: LifeCycleState::StartGame, name: "start-game", singleton_rva: 0xca3570, vtable_rva: rv::VTABLE_START_GAME, update_rva: 0x55b2c0, transitions_rva: 0x55c5d0, enter_rva: 0x55c680, exit_rva: 0x006130 },
    LifeCycleStateSpec { state: LifeCycleState::InGame, name: "in-game", singleton_rva: 0xca35c0, vtable_rva: rv::VTABLE_IN_GAME, update_rva: 0x55c730, transitions_rva: 0x55dde0, enter_rva: 0x55dec0, exit_rva: 0x55df50 },
    LifeCycleStateSpec { state: LifeCycleState::EndGameWriteStats, name: "end-game-write-stats", singleton_rva: 0xca3678, vtable_rva: rv::VTABLE_END_GAME_WRITE_STATS, update_rva: 0x55f610, transitions_rva: 0x55fad0, enter_rva: 0x55fb80, exit_rva: 0x55fbf0 },
    LifeCycleStateSpec { state: LifeCycleState::Leaving, name: "leaving", singleton_rva: 0xca36c8, vtable_rva: rv::VTABLE_LEAVING, update_rva: 0x55fc50, transitions_rva: 0x55fd00, enter_rva: 0x55fd70, exit_rva: 0x55fbf0 },
    LifeCycleStateSpec { state: LifeCycleState::Joining, name: "joining", singleton_rva: 0xca3718, vtable_rva: rv::VTABLE_JOINING, update_rva: 0x55fdf0, transitions_rva: 0x55ffc0, enter_rva: 0x560020, exit_rva: 0x006130 },
    LifeCycleStateSpec { state: LifeCycleState::HostDisconnected, name: "host_disconnected", singleton_rva: 0xca3768, vtable_rva: rv::VTABLE_HOST_DISCONNECTED, update_rva: 0x006130, transitions_rva: 0x006970, enter_rva: 0x006130, exit_rva: 0x006130 },
    LifeCycleStateSpec { state: LifeCycleState::BetweenGame, name: "between-game", singleton_rva: 0xca3628, vtable_rva: rv::VTABLE_BETWEEN_GAME, update_rva: 0x55f140, transitions_rva: 0x55f360, enter_rva: 0x55f470, exit_rva: 0x55f520 },
];

/// Executable model of `c_life_cycle_state_manager` (`0xca3428`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifeCycleStateMachine {
    current: LifeCycleState,
    pending: Option<LifeCycleState>,
}

impl Default for LifeCycleStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl LifeCycleStateMachine {
    pub const fn new() -> Self {
        Self {
            current: LifeCycleState::None,
            pending: None,
        }
    }

    pub const fn current(&self) -> LifeCycleState {
        self.current
    }

    pub const fn pending(&self) -> Option<LifeCycleState> {
        self.pending
    }

    /// Requests a handler-driven transition if permitted by the traced graph.
    pub fn request_handler_transition(&mut self, next: LifeCycleState) -> bool {
        if self.current.handler_transitions().contains(&next) {
            self.pending = Some(next);
            true
        } else {
            false
        }
    }

    /// Forces an external life-cycle state change (join/leave/host-disconnect).
    pub fn force_external_transition(&mut self, next: LifeCycleState) {
        self.pending = Some(next);
    }

    /// Commits any pending transition (mirrors `0x559591 -> 0x5597e0`).
    pub fn commit(&mut self) -> Option<(LifeCycleState, LifeCycleState)> {
        let next = self.pending.take()?;
        let prev = self.current;
        self.current = next;
        Some((prev, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_match_loop_transitions() {
        let mut lc = LifeCycleStateMachine::new();
        assert!(lc.request_handler_transition(LifeCycleState::PreGame));
        assert_eq!(lc.commit(), Some((LifeCycleState::None, LifeCycleState::PreGame)));
        assert!(lc.current().is_active_session_state());

        assert!(lc.request_handler_transition(LifeCycleState::StartGame));
        lc.commit();
        assert!(lc.request_handler_transition(LifeCycleState::InGame));
        lc.commit();
        assert!(lc.request_handler_transition(LifeCycleState::EndGameWriteStats));
        lc.commit();
        assert!(lc.request_handler_transition(LifeCycleState::PreGame));
        lc.commit();
        assert_eq!(lc.current(), LifeCycleState::PreGame);
    }

    #[test]
    fn illegal_handler_transition_rejected() {
        let mut lc = LifeCycleStateMachine::new();
        assert!(!lc.request_handler_transition(LifeCycleState::InGame));
        assert_eq!(lc.pending(), None);
    }
}
