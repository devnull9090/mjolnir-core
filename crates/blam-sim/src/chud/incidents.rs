//! Incident and medal evaluator (`0x406560..0x406fe0`, `ingd`/`gmeg`/`igpd`)
//! and the 4-slot `0x14`-byte FIFO medal banner queue (`0x467630`).

use crate::survival::GameOptionsMode;

/// Total incident definitions in shipped CU4 `incident_globals_definition` (`ingd`).
pub const INGD_INCIDENT_COUNT: usize = 418;

/// Multiplayer medal incidents inside `ingd`.
pub const INGD_MP_MEDAL_COUNT: usize = 100;

/// Total medal definitions in shipped CU4 `game_medal_globals` (`gmeg`).
pub const GMEG_MEDAL_COUNT: usize = 116;

/// Number of medal classes in `gmeg`.
pub const MEDAL_CLASS_COUNT: usize = 7;

/// Capacity of Blam's per-player CHUD medal banner FIFO (`0x4068cf..0x406938`).
pub const MEDAL_BANNER_FIFO_CAPACITY: usize = 4;

/// Exact byte stride of one medal banner FIFO entry (`0x40693d`: `20` B).
pub const MEDAL_BANNER_ENTRY_SIZE: usize = 0x14;

/// Default CHUD medal banner duration in seconds (`0x4066d0`, `0x8f2cd8`).
pub const MEDAL_BANNER_DURATION_SECS: f32 = 5.0;

/// All 7 medal classes in `game_medal_globals` (`gmeg`, `docs/re/medals.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MedalClass {
    Special = 0,
    RoleSpree = 1,
    Spree = 2,
    Multikill = 3,
    Objectives = 4,
    Circumstance = 5,
    Finesse = 6,
}

impl MedalClass {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Special),
            1 => Some(Self::RoleSpree),
            2 => Some(Self::Spree),
            3 => Some(Self::Multikill),
            4 => Some(Self::Objectives),
            5 => Some(Self::Circumstance),
            6 => Some(Self::Finesse),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Special => "special",
            Self::RoleSpree => "role spree",
            Self::Spree => "spree",
            Self::Multikill => "multikill",
            Self::Objectives => "objectives",
            Self::Circumstance => "circumstance",
            Self::Finesse => "finesse",
        }
    }
}

/// Global incident tuning parameters from `incident_global_properties_definition` (`igpd`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IncidentGlobalProperties {
    pub mp_multikill_window_secs: f32,
    pub campaign_firefight_multikill_window_secs: f32,
    pub low_health_threshold: f32,
    pub lifesaver_damage_threshold: f32,
    pub avenger_dead_time_secs: f32,
}

impl Default for IncidentGlobalProperties {
    fn default() -> Self {
        Self {
            mp_multikill_window_secs: 4.0,
            campaign_firefight_multikill_window_secs: 1.5,
            low_health_threshold: 0.3,
            lifesaver_damage_threshold: 1.7,
            avenger_dead_time_secs: 2.0,
        }
    }
}

/// Mode bitmask at `ingd_response + 0x00` checked by `incident_check_mode_and_difficulty` (`0x406b00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IncidentModeFlags(pub u8);

impl IncidentModeFlags {
    /// Bit 0 (`0x01`): Campaign (`game_options+0x10 == 1`).
    pub const CAMPAIGN: u8 = 0x01;
    /// Bit 1 (`0x02`): Survival / Firefight (`game_options+0x10 == 2` with `flag0 != 0 || flag1 != 0`).
    pub const SURVIVAL: u8 = 0x02;
    /// Bit 2 (`0x04`): Multiplayer (`game_options+0x10 == 3`).
    pub const MULTIPLAYER: u8 = 0x04;

    /// Evaluates `0x406b1f..0x406b76`: if bits `0..=2` are all zero, the response
    /// applies to every mode; otherwise `mode` (`GameOptionsMode`) must have its
    /// matching bit set (with Survival gated on `survival_active`, i.e., `flag0 != 0 || flag1 != 0`).
    pub const fn allows_mode(self, mode: GameOptionsMode, survival_active: bool) -> bool {
        let mask = self.0 & 0x07;
        if mask == 0 {
            return true;
        }
        match mode {
            GameOptionsMode::Campaign => (mask & Self::CAMPAIGN) != 0,
            GameOptionsMode::Survival => {
                if survival_active {
                    (mask & Self::SURVIVAL) != 0
                } else {
                    true
                }
            }
            GameOptionsMode::Multiplayer => (mask & Self::MULTIPLAYER) != 0,
        }
    }
}

/// Five-way player relationship resolved by `incident_get_audience_response` (`0x406ee0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IncidentAudienceRole {
    CausePlayer = 0,
    CauseTeam = 1,
    EffectPlayer = 2,
    EffectTeam = 3,
    Other = 4,
}

/// Resolves a listener's relationship to an incident (`0x406f31..0x406fc4`).
pub const fn resolve_audience_role(
    listener_player: i32,
    listener_team: i8,
    cause_player: i32,
    cause_team: i8,
    effect_player: i32,
    effect_team: i8,
) -> IncidentAudienceRole {
    if listener_player == cause_player && cause_player != -1 {
        IncidentAudienceRole::CausePlayer
    } else if listener_player == effect_player && effect_player != -1 {
        IncidentAudienceRole::EffectPlayer
    } else if listener_team == cause_team && cause_team >= 0 {
        IncidentAudienceRole::CauseTeam
    } else if listener_team == effect_team && effect_team >= 0 {
        IncidentAudienceRole::EffectTeam
    } else {
        IncidentAudienceRole::Other
    }
}

/// Exact `0x14`-byte entry in Blam's 4-slot CHUD medal FIFO (`0x40693d..0x406972`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct MedalBannerEntry {
    /// `+0x00`: Non-zero when slot holds an active medal banner.
    pub active: u8,
    pub _pad01: [u8; 3],
    /// `+0x04`: Medal index from `ingd_response + 0x0c`.
    pub medal_id: i32,
    /// `+0x08`: Simulation tick when awarded (`[TLS+0x98]+0x0c`).
    pub start_tick: u32,
    /// `+0x0c`: Display duration in ticks (`ticks(5.0f)` = `300` at 60 Hz).
    pub duration_ticks: u32,
    /// `+0x10`: Runtime display flags (initialized to `0`).
    pub flags: u32,
}

/// Clean-room 4-slot FIFO medal banner queue matching `0x4068cd..0x406972`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MedalBannerQueue {
    pub slots: [MedalBannerEntry; MEDAL_BANNER_FIFO_CAPACITY],
}

impl MedalBannerQueue {
    /// Pushes a medal into the first inactive slot; if all 4 slots are active,
    /// evicts slot `0` and shifts slots `1..=3` left by one (`0x4068f8..0x406938`).
    pub fn push(&mut self, medal_id: i32, current_tick: u32, tick_rate_hz: u32) {
        let idx = if let Some(free) = self.slots.iter().position(|s| s.active == 0) {
            free
        } else {
            self.slots[0] = self.slots[1];
            self.slots[1] = self.slots[2];
            self.slots[2] = self.slots[3];
            self.slots[3] = MedalBannerEntry::default();
            MEDAL_BANNER_FIFO_CAPACITY - 1
        };
        self.slots[idx] = MedalBannerEntry {
            active: 1,
            _pad01: [0; 3],
            medal_id,
            start_tick: current_tick,
            duration_ticks: (MEDAL_BANNER_DURATION_SECS * tick_rate_hz as f32).round() as u32,
            flags: 0,
        };
    }

    /// Expires any banners whose `start_tick + duration_ticks <= current_tick`.
    pub fn expire(&mut self, current_tick: u32) {
        for slot in &mut self.slots {
            if slot.active != 0
                && current_tick.saturating_sub(slot.start_tick) >= slot.duration_ticks
            {
                slot.active = 0;
            }
        }
    }

    /// Returns currently active medal IDs in display order.
    pub fn active_medals(&self) -> Vec<i32> {
        self.slots
            .iter()
            .filter(|s| s.active != 0)
            .map(|s| s.medal_id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn medal_entry_layout_and_fifo_eviction() {
        assert_eq!(size_of::<MedalBannerEntry>(), MEDAL_BANNER_ENTRY_SIZE);
        assert_eq!(offset_of!(MedalBannerEntry, active), 0x00);
        assert_eq!(offset_of!(MedalBannerEntry, medal_id), 0x04);
        assert_eq!(offset_of!(MedalBannerEntry, start_tick), 0x08);
        assert_eq!(offset_of!(MedalBannerEntry, duration_ticks), 0x0c);
        assert_eq!(offset_of!(MedalBannerEntry, flags), 0x10);

        let mut q = MedalBannerQueue::default();
        for id in [10, 20, 30, 40, 50] {
            q.push(id, 100, 60);
        }
        // Slot 0 (10) evicted when 50 arrived
        assert_eq!(q.active_medals(), vec![20, 30, 40, 50]);
        assert_eq!(q.slots[0].duration_ticks, 300);

        q.expire(399);
        assert_eq!(q.active_medals().len(), 4);
        q.expire(400);
        assert!(q.active_medals().is_empty());
    }

    #[test]
    fn mode_gates_and_audience_roles() {
        let mp_only = IncidentModeFlags(IncidentModeFlags::MULTIPLAYER);
        assert!(!mp_only.allows_mode(GameOptionsMode::Campaign, false));
        assert!(!mp_only.allows_mode(GameOptionsMode::Survival, true));
        assert!(mp_only.allows_mode(GameOptionsMode::Multiplayer, false));
        assert!(IncidentModeFlags(0).allows_mode(GameOptionsMode::Campaign, false));
        let ff_only = IncidentModeFlags(IncidentModeFlags::SURVIVAL);
        assert!(ff_only.allows_mode(GameOptionsMode::Survival, true));
        assert!(!ff_only.allows_mode(GameOptionsMode::Multiplayer, false));

        assert_eq!(
            resolve_audience_role(0, 0, 0, 0, 1, 1),
            IncidentAudienceRole::CausePlayer
        );
        assert_eq!(
            resolve_audience_role(2, 0, 0, 0, 1, 1),
            IncidentAudienceRole::CauseTeam
        );
        assert_eq!(
            resolve_audience_role(1, 1, 0, 0, 1, 1),
            IncidentAudienceRole::EffectPlayer
        );
        assert_eq!(
            resolve_audience_role(3, 1, 0, 0, 1, 1),
            IncidentAudienceRole::EffectTeam
        );
        assert_eq!(
            resolve_audience_role(4, 2, 0, 0, 1, 1),
            IncidentAudienceRole::Other
        );
    }
}
