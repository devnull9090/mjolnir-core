//! 13-state launch state machine (`dll+0x13574e0`, table `0x839828`) and
//! `switch_zone_set` (`dll+0x1b0060`) validation rules.

/// All 13 launch states tracked at `g_launch_state` (`dll+0x13574e0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum LaunchState {
    Idle = 0,
    ReadyFrontend = 1,
    PendingHandshake = 2,
    SessionPreCheck = 3,
    MainGameLaunchUpdate = 4,
    JoiningRemoteSession = 5,
    SessionModeSetup = 6,
    PushGameOptions = 7,
    Running = 8,
    ReenterSessionSetup = 9,
    FinalizeJoin = 10,
    HostEstablishWait = 11,
    LaunchError = 12,
}

impl LaunchState {
    pub const fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Idle),
            1 => Some(Self::ReadyFrontend),
            2 => Some(Self::PendingHandshake),
            3 => Some(Self::SessionPreCheck),
            4 => Some(Self::MainGameLaunchUpdate),
            5 => Some(Self::JoiningRemoteSession),
            6 => Some(Self::SessionModeSetup),
            7 => Some(Self::PushGameOptions),
            8 => Some(Self::Running),
            9 => Some(Self::ReenterSessionSetup),
            10 => Some(Self::FinalizeJoin),
            11 => Some(Self::HostEstablishWait),
            12 => Some(Self::LaunchError),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static LaunchStateSpec {
        &LAUNCH_STATE_SPECS[self as usize]
    }
}

/// One 24-byte row in `g_launch_state_table` (`dll+0x839828`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchStateSpec {
    pub state: LaunchState,
    pub exit_fn: Option<u32>,
    pub update_fn: Option<u32>,
    pub enter_fn: Option<u32>,
}

/// All 13 launch state callbacks traced verbatim from `dll+0x839828`.
pub const LAUNCH_STATE_SPECS: [LaunchStateSpec; 13] = [
    LaunchStateSpec { state: LaunchState::Idle, exit_fn: None, update_fn: None, enter_fn: None },
    LaunchStateSpec { state: LaunchState::ReadyFrontend, exit_fn: None, update_fn: Some(0x006130), enter_fn: None },
    LaunchStateSpec { state: LaunchState::PendingHandshake, exit_fn: None, update_fn: Some(0x006130), enter_fn: None },
    LaunchStateSpec { state: LaunchState::SessionPreCheck, exit_fn: None, update_fn: Some(0x205cc0), enter_fn: Some(0x006130) },
    LaunchStateSpec { state: LaunchState::MainGameLaunchUpdate, exit_fn: Some(0x006130), update_fn: Some(0x205e50), enter_fn: None },
    LaunchStateSpec { state: LaunchState::JoiningRemoteSession, exit_fn: None, update_fn: Some(0x206080), enter_fn: None },
    LaunchStateSpec { state: LaunchState::SessionModeSetup, exit_fn: None, update_fn: Some(0x2060f0), enter_fn: None },
    LaunchStateSpec { state: LaunchState::PushGameOptions, exit_fn: None, update_fn: Some(0x2062c0), enter_fn: None },
    LaunchStateSpec { state: LaunchState::Running, exit_fn: None, update_fn: Some(0x006130), enter_fn: None },
    LaunchStateSpec { state: LaunchState::ReenterSessionSetup, exit_fn: None, update_fn: Some(0x206380), enter_fn: None },
    LaunchStateSpec { state: LaunchState::FinalizeJoin, exit_fn: None, update_fn: Some(0x2063e0), enter_fn: None },
    LaunchStateSpec { state: LaunchState::HostEstablishWait, exit_fn: None, update_fn: Some(0x206450), enter_fn: None },
    LaunchStateSpec { state: LaunchState::LaunchError, exit_fn: None, update_fn: None, enter_fn: None },
];

/// Outcomes of `switch_zone_set` validation (`dll+0x1b0060`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneSetSwitchError {
    /// No scenario loaded (`g_scenario_definition == null`).
    NoScenarioLoaded,
    /// `target < 0` or `target >= scenario.zone_set_count` (`[scnr + 0xd0]`).
    InvalidZoneSet(i32),
    /// Target is already the current zone set and no switch was pending.
    AlreadyCurrent(i32),
}

/// Pure-Rust model of `switch_zone_set` (`dll+0x1b0060`):
/// returns `Ok(Some(idx))` when a new pending switch is queued,
/// `Ok(None)` when switching back to the current zone set cancels a pending switch,
/// or `Err(...)` matching the three diagnostic strings at `0x7e2c68..0x7e2cc0`.
pub const fn validate_zone_set_switch(
    scenario_zone_set_count: Option<i32>,
    current_zone_set: i32,
    switch_pending: bool,
    target_zone_set: i32,
) -> Result<Option<i32>, ZoneSetSwitchError> {
    let Some(count) = scenario_zone_set_count else {
        return Err(ZoneSetSwitchError::NoScenarioLoaded);
    };
    if target_zone_set < 0 || target_zone_set >= count {
        return Err(ZoneSetSwitchError::InvalidZoneSet(target_zone_set));
    }
    if target_zone_set == current_zone_set {
        if switch_pending {
            Ok(None)
        } else {
            Err(ZoneSetSwitchError::AlreadyCurrent(target_zone_set))
        }
    } else {
        Ok(Some(target_zone_set))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_state_table_matches_cu4() {
        assert_eq!(LAUNCH_STATE_SPECS.len(), 13);
        for (i, spec) in LAUNCH_STATE_SPECS.iter().enumerate() {
            assert_eq!(LaunchState::from_u32(i as u32), Some(spec.state));
            assert_eq!(spec.state.spec(), spec);
        }
        assert_eq!(LaunchState::from_u32(13), None);
        assert_eq!(
            LaunchState::MainGameLaunchUpdate.spec().update_fn,
            Some(0x205e50)
        );
        assert_eq!(
            LaunchState::SessionModeSetup.spec().update_fn,
            Some(0x2060f0)
        );
    }

    #[test]
    fn zone_set_switch_rules_match_1b0060() {
        assert_eq!(
            validate_zone_set_switch(None, 0, false, 0),
            Err(ZoneSetSwitchError::NoScenarioLoaded)
        );
        assert_eq!(
            validate_zone_set_switch(Some(4), 0, false, -1),
            Err(ZoneSetSwitchError::InvalidZoneSet(-1))
        );
        assert_eq!(
            validate_zone_set_switch(Some(4), 0, false, 4),
            Err(ZoneSetSwitchError::InvalidZoneSet(4))
        );
        assert_eq!(
            validate_zone_set_switch(Some(4), 1, false, 1),
            Err(ZoneSetSwitchError::AlreadyCurrent(1))
        );
        assert_eq!(validate_zone_set_switch(Some(4), 1, true, 1), Ok(None));
        assert_eq!(validate_zone_set_switch(Some(4), 1, false, 2), Ok(Some(2)));
    }
}
