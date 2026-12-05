//! Multiplayer AI placement/allegiance gates (`0xfd810`, `0x1c3790`), unit
//! dual-team pair (`unit+0x1ba`, `0x5f87bf`), campaign-team perception
//! hostility (`0x7ade0`, `0x26b920`), and `havok proxies` 16-slot budget
//! (`TLS+0x268`).

/// `game_options.mode` values evaluated by `ai_place` (`0xfd810`) and `ai_allegiance` (`0x1c3790`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GameOptionsMode {
    Campaign = 1,
    Survival = 2,
    Multiplayer = 3,
}

/// Maximum number of campaign teams represented in the 16×16 allegiance bit
/// matrices at `[TLS+0x130] + 0x144` (friend) and `+0x184` (allied).
pub const MAX_CAMPAIGN_TEAMS: usize = 16;

/// Hard capacity of the `havok proxies` TLS array (`TLS+0x268`, `0x50` B stride, `0x37555b`).
pub const HAVOK_PROXIES_MAX_COUNT: usize = 16;

/// Models the exact mode gate inside `ai_place_internal` (`0xfd810`) and
/// `ai_allegiance` (`0x1c3790`) in an unpatched CU4 simulation DLL:
///
/// - `Campaign` (`1`): always allowed.
/// - `Survival` (`2`): allowed when either `game_options.flag0 != 0` or `game_options.flag1 != 0`.
/// - `Multiplayer` (`3`, Megalo/Forge): blocked unless `0xfd83d` (`74 22 -> eb 22`) is patched.
pub const fn allows_ai_place_in_stock_cu4(
    mode: GameOptionsMode,
    game_options_flag0: u8,
    game_options_flag1: u8,
) -> bool {
    match mode {
        GameOptionsMode::Campaign => true,
        GameOptionsMode::Survival => game_options_flag0 != 0 || game_options_flag1 != 0,
        GameOptionsMode::Multiplayer => false,
    }
}

/// Exact two-byte team pair stored at `unit_datum + 0x1ba` (and mirrored at
/// `player_datum + 0xac/+0xad`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct UnitTeamPair {
    /// `+0x00` (`unit+0x1ba`): campaign/AI team (`0..=15`, or `-1` none).
    pub campaign_team: i8,
    /// `+0x01` (`unit+0x1bb`): multiplayer team (`0..=7`, `8` neutral, or `-1` none).
    pub multiplayer_team: i8,
}

impl UnitTeamPair {
    /// Produces the exact word written every tick by `0x5f87bf` for every AI unit:
    /// `unit+0x1ba = (actor+0x2c) | 0xff00` (`multiplayer_team = -1`).
    pub const fn from_stock_ai_actor(actor_campaign_team: i8) -> Self {
        Self {
            campaign_team: actor_campaign_team,
            multiplayer_team: -1,
        }
    }

    /// Produces a player's default stock Megalo team pair (`campaign_team = -1`).
    pub const fn from_stock_megalo_player(mp_team: i8) -> Self {
        Self {
            campaign_team: -1,
            multiplayer_team: mp_team,
        }
    }

    /// Encodes this pair into the little-endian `u16` written at `unit+0x1ba`.
    pub const fn to_le_u16(self) -> u16 {
        ((self.multiplayer_team as u8 as u16) << 8) | (self.campaign_team as u8 as u16)
    }
}

/// Models AI target perception hostility (`0x7ade0` / `0x26b920`):
/// reads **only** `campaign_team` (ignoring `multiplayer_team`), treats `-1`
/// or out-of-range teams as universally hostile, treats identical non-negative
/// campaign teams as friendly, and otherwise checks the 16×16 friend/allied
/// bit matrices at `[TLS+0x130] + 0x144` / `+0x184`.
pub const fn evaluate_ai_perception_hostility(
    observer: UnitTeamPair,
    target: UnitTeamPair,
    friend_matrix: &[u16; MAX_CAMPAIGN_TEAMS],
    allied_matrix: &[u16; MAX_CAMPAIGN_TEAMS],
) -> bool {
    if observer.campaign_team < 0 || target.campaign_team < 0 {
        return true;
    }
    let a = observer.campaign_team as usize;
    let b = target.campaign_team as usize;
    if a >= MAX_CAMPAIGN_TEAMS || b >= MAX_CAMPAIGN_TEAMS {
        return true;
    }
    if a == b {
        return false;
    }
    let bit = 1u16 << b;
    let friendly = (friend_matrix[a] & bit) != 0 || (allied_matrix[a] & bit) != 0;
    !friendly
}

/// Computes how many live AI bipeds can safely hold Havok proxies given active
/// player bipeds and vehicles, staying within `HAVOK_PROXIES_MAX_COUNT` (16).
pub const fn remaining_ai_havok_proxy_budget(
    active_players: usize,
    active_vehicles: usize,
) -> usize {
    HAVOK_PROXIES_MAX_COUNT.saturating_sub(active_players.saturating_add(active_vehicles))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn ai_place_stock_gate_matches_0xfd810() {
        assert!(allows_ai_place_in_stock_cu4(GameOptionsMode::Campaign, 0, 0));
        assert!(allows_ai_place_in_stock_cu4(GameOptionsMode::Survival, 1, 0));
        assert!(allows_ai_place_in_stock_cu4(GameOptionsMode::Survival, 0, 1));
        assert!(!allows_ai_place_in_stock_cu4(GameOptionsMode::Survival, 0, 0));
        assert!(!allows_ai_place_in_stock_cu4(GameOptionsMode::Multiplayer, 1, 1));
    }

    #[test]
    fn unit_team_pair_layout_and_perception_match_trace() {
        assert_eq!(size_of::<UnitTeamPair>(), 2);
        assert_eq!(offset_of!(UnitTeamPair, campaign_team), 0);
        assert_eq!(offset_of!(UnitTeamPair, multiplayer_team), 1);

        let ai = UnitTeamPair::from_stock_ai_actor(2);
        assert_eq!(ai.to_le_u16(), 0xff02);

        let stock_player = UnitTeamPair::from_stock_megalo_player(0);
        let zero_mat = [0u16; MAX_CAMPAIGN_TEAMS];
        // Stock Megalo player has campaign_team = -1 -> universally hostile to AI!
        assert!(evaluate_ai_perception_hostility(ai, stock_player, &zero_mat, &zero_mat));

        // Same campaign_team -> friendly
        let synced_player = UnitTeamPair { campaign_team: 2, multiplayer_team: 0 };
        assert!(!evaluate_ai_perception_hostility(ai, synced_player, &zero_mat, &zero_mat));

        // Distinct campaign_team becomes friendly when allegiance bit is set
        let other = UnitTeamPair { campaign_team: 3, multiplayer_team: 0 };
        assert!(evaluate_ai_perception_hostility(ai, other, &zero_mat, &zero_mat));
        let mut allied = zero_mat;
        allied[2] |= 1u16 << 3;
        assert!(!evaluate_ai_perception_hostility(ai, other, &zero_mat, &allied));
    }

    #[test]
    fn havok_proxy_budget_enforces_16_cap() {
        assert_eq!(remaining_ai_havok_proxy_budget(4, 2), 10);
        assert_eq!(remaining_ai_havok_proxy_budget(16, 0), 0);
        assert_eq!(remaining_ai_havok_proxy_budget(12, 8), 0);
    }
}
