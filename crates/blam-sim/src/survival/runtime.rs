//! Executable clean-room Survival (Firefight) wave, lives, skull, respawn-lockout,
//! and dirty-bit `38`/`39` state machine (`docs/engine_survival_and_ai.md`).

use crate::bitstream::{BitReader, BitWriter};
use crate::survival::{
    allows_survival_respawn, ACTIVE_SKULLS_MASK, SURVIVAL_DIRTY_BIT_CORE_STATE,
    SURVIVAL_DIRTY_BIT_TEAM_RECORDS, SURVIVAL_MAX_TEAMS,
};
use crate::{Result, SimError};

/// Individual skull bits inside CU4's 15-bit active skull bitmask (`0x14f7428`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SurvivalSkull {
    Iron = 1 << 0,
    BlackEye = 1 << 1,
    ToughLuck = 1 << 2,
    Catch = 1 << 3,
    Fog = 1 << 4,
    Famine = 1 << 5,
    Thunderstorm = 1 << 6,
    Tilt = 1 << 7,
    Mythic = 1 << 8,
    Assassin = 1 << 9,
    Blind = 1 << 10,
    Superman = 1 << 11,
    BirthdayParty = 1 << 12,
    Daddy = 1 << 13,
    Cowbell = 1 << 14,
}

/// Phase of a live Firefight match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FirefightPhase {
    InWave = 0,
    BetweenWaves = 1,
    BonusRound = 2,
    Victory = 3,
    GameOver = 4,
}

/// Configuration for a Firefight session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirefightConfig {
    pub sets_total: u32,
    pub rounds_per_set: u32,
    pub waves_per_round: u32,
    pub enemies_per_wave: u32,
    pub starting_team_lives: i32,
    pub bonus_lives_per_round: i32,
    pub infinite_lives: bool,
    pub inter_wave_delay_ticks: u32,
    pub bonus_round_ticks: u32,
    pub active_skulls: u32,
}

impl Default for FirefightConfig {
    fn default() -> Self {
        Self {
            sets_total: 1,
            rounds_per_set: 3,
            waves_per_round: 5,
            enemies_per_wave: 6,
            starting_team_lives: 7,
            bonus_lives_per_round: 2,
            infinite_lives: false,
            inter_wave_delay_ticks: 180, // 3 s at 60 Hz
            bonus_round_ticks: 3600,     // 60 s at 60 Hz
            active_skulls: 0,
        }
    }
}

/// Executable clean-room Survival / Firefight runtime mirroring `c_survival_game_engine`
/// (`g_game_engines[4]`, `TLS+0x38 + 0x1bc`, dirty bits `38` and `39`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirefightRuntime {
    pub config: FirefightConfig,
    pub phase: FirefightPhase,
    pub current_set: u32,
    pub current_round: u32,
    pub current_wave: u32,
    pub enemies_remaining: u32,
    pub total_kills: u32,
    pub total_score: i32,
    pub team_lives: [i32; SURVIVAL_MAX_TEAMS],
    pub team_scores: [i32; 2],
    pub phase_ticks_remaining: u32,
    pub active_skulls: u32,
    /// Dirty replication bitmask (`SURVIVAL_DIRTY_BIT_CORE_STATE` bit 39,
    /// `SURVIVAL_DIRTY_BIT_TEAM_RECORDS` bit 38).
    pub replication_dirty_mask: u64,
}

/// CU4 Survival (Firefight) boot configuration traced from `dll+0x21c4f0`
/// (variant ctor mode `4` -> variant type `4`, `0x206` flags, size `0x9d0` B),
/// `dll+0x29ea50` (survival TLS variable bind), and `dll+0x375470` (`havok proxies`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurvivalBootConfig {
    pub game_options_mode: u8,
    pub variant_type: u8,
    pub variant_header_flags: u16,
    pub variant_size_bytes: usize,
    pub havok_proxies_header_bytes: usize,
    pub enable_multiplayer_ai: bool,
    pub firefight: FirefightConfig,
}

impl Default for SurvivalBootConfig {
    fn default() -> Self {
        Self {
            game_options_mode: 2, // Multiplayer-derived Survival options in CU4
            variant_type: 4,
            variant_header_flags: 0x0206,
            variant_size_bytes: 0x9d0,
            havok_proxies_header_bytes: 0x574,
            enable_multiplayer_ai: false,
            firefight: FirefightConfig::default(),
        }
    }
}

impl SurvivalBootConfig {
    /// Validates CU4 boot alignment (`variant_type == 4`, `variant_size == 0x9d0`)
    /// and returns an initialized [`FirefightRuntime`].
    pub fn boot(&self) -> crate::Result<FirefightRuntime> {
        if self.variant_type != 4 {
            return Err(crate::SimError::InvalidPacketField {
                field: "survival.variant_type",
                value: u64::from(self.variant_type),
            });
        }
        if self.variant_size_bytes != crate::survival::SURVIVAL_VARIANT_SIZE {
            return Err(crate::SimError::InvalidPacketField {
                field: "survival.variant_size_bytes",
                value: self.variant_size_bytes as u64,
            });
        }
        Ok(FirefightRuntime::new(self.firefight))
    }
}

impl FirefightRuntime {
    pub fn new(config: FirefightConfig) -> Self {
        let mut team_lives = [0i32; SURVIVAL_MAX_TEAMS];
        team_lives[0] = config.starting_team_lives.max(0);
        Self {
            active_skulls: config.active_skulls & u32::from(ACTIVE_SKULLS_MASK),
            enemies_remaining: config.enemies_per_wave.max(1),
            team_lives,
            team_scores: [0; 2],
            phase: FirefightPhase::InWave,
            current_set: 1,
            current_round: 1,
            current_wave: 1,
            total_kills: 0,
            total_score: 0,
            phase_ticks_remaining: 0,
            replication_dirty_mask: SURVIVAL_DIRTY_BIT_CORE_STATE | SURVIVAL_DIRTY_BIT_TEAM_RECORDS,
            config,
        }
    }

    /// Returns `true` if `skull` is currently active in the 15-bit CU4 skull mask.
    pub const fn has_skull(&self, skull: SurvivalSkull) -> bool {
        (self.active_skulls & (skull as u32)) != 0
    }

    /// AI body/shield vitality multiplier (`2.0x` when Mythic skull is active).
    pub const fn ai_vitality_multiplier(&self) -> f32 {
        if self.has_skull(SurvivalSkull::Mythic) {
            2.0
        } else {
            1.0
        }
    }

    /// Returns `true` when passive shield recharge is allowed (disabled by Black Eye skull).
    pub const fn allows_passive_shield_recharge(&self) -> bool {
        !self.has_skull(SurvivalSkull::BlackEye)
    }

    /// Evaluates CU4's `survival_update_player_respawn_lockout` (`0x2a0760`).
    pub fn can_player_respawn(&self, team: usize) -> bool {
        if team >= SURVIVAL_MAX_TEAMS {
            return false;
        }
        let game_over = matches!(self.phase, FirefightPhase::GameOver | FirefightPhase::Victory);
        allows_survival_respawn(game_over, self.team_lives[team], self.config.infinite_lives)
    }

    /// Records a player death on `team`: checks respawn availability *before*
    /// consuming a shared life (so `team_lives == 1` pays that final life to respawn,
    /// leaving `0`), and transitions to `GameOver` when `alive_teammates == 0` and
    /// respawn was unavailable (or `Iron` skull triggers instant wipe).
    pub fn on_player_death(&mut self, team: usize, alive_teammates: usize) {
        if team >= SURVIVAL_MAX_TEAMS
            || matches!(self.phase, FirefightPhase::GameOver | FirefightPhase::Victory)
        {
            return;
        }
        let had_respawn = self.can_player_respawn(team);
        if had_respawn && !self.config.infinite_lives && self.team_lives[team] > 0 {
            self.team_lives[team] -= 1;
            self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_CORE_STATE;
        }
        if alive_teammates == 0 && (!had_respawn || self.has_skull(SurvivalSkull::Iron)) {
            self.phase = FirefightPhase::GameOver;
            self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_CORE_STATE;
        }
    }

    /// Records an enemy kill, awards points (with skull score bonus), and advances
    /// wave → round → set → bonus round / victory on wave clear.
    pub fn on_enemy_killed(&mut self, base_points: i32, killer_team: usize) {
        if !matches!(self.phase, FirefightPhase::InWave | FirefightPhase::BonusRound) {
            return;
        }
        let skull_count = self.active_skulls.count_ones() as i32;
        let pts = base_points.saturating_mul(100 + skull_count * 10) / 100;
        self.total_kills = self.total_kills.saturating_add(1);
        self.total_score = self.total_score.saturating_add(pts);
        if killer_team < self.team_scores.len() {
            self.team_scores[killer_team] = self.team_scores[killer_team].saturating_add(pts);
            self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_TEAM_RECORDS;
        }
        self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_CORE_STATE;

        if self.phase == FirefightPhase::InWave && self.enemies_remaining > 0 {
            self.enemies_remaining -= 1;
            if self.enemies_remaining == 0 {
                self.advance_after_wave_clear();
            }
        }
    }

    fn advance_after_wave_clear(&mut self) {
        let waves_per_round = self.config.waves_per_round.max(1);
        let rounds_per_set = self.config.rounds_per_set.max(1);
        let sets_total = self.config.sets_total.max(1);

        if self.current_wave < waves_per_round {
            self.current_wave += 1;
            self.phase = FirefightPhase::BetweenWaves;
            self.phase_ticks_remaining = self.config.inter_wave_delay_ticks;
        } else if self.current_round < rounds_per_set {
            self.current_round += 1;
            self.current_wave = 1;
            if !self.config.infinite_lives {
                self.team_lives[0] = self.team_lives[0].saturating_add(self.config.bonus_lives_per_round.max(0));
            }
            self.phase = FirefightPhase::BetweenWaves;
            self.phase_ticks_remaining = self.config.inter_wave_delay_ticks;
        } else if self.current_set < sets_total {
            self.current_set += 1;
            self.current_round = 1;
            self.current_wave = 1;
            if !self.config.infinite_lives {
                self.team_lives[0] = self.team_lives[0].saturating_add(self.config.bonus_lives_per_round.max(0));
            }
            if self.config.bonus_round_ticks > 0 {
                self.phase = FirefightPhase::BonusRound;
                self.phase_ticks_remaining = self.config.bonus_round_ticks;
            } else {
                self.phase = FirefightPhase::BetweenWaves;
                self.phase_ticks_remaining = self.config.inter_wave_delay_ticks;
            }
        } else {
            self.phase = FirefightPhase::Victory;
            self.phase_ticks_remaining = 0;
        }
        self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_CORE_STATE;
    }

    /// Advances inter-wave and bonus-round countdown timers by one 60 Hz tick.
    pub fn tick(&mut self) {
        match self.phase {
            FirefightPhase::BetweenWaves | FirefightPhase::BonusRound => {
                if self.phase_ticks_remaining > 0 {
                    self.phase_ticks_remaining -= 1;
                }
                if self.phase_ticks_remaining == 0 {
                    self.phase = FirefightPhase::InWave;
                    self.enemies_remaining = self.config.enemies_per_wave.max(1);
                    self.replication_dirty_mask |= SURVIVAL_DIRTY_BIT_CORE_STATE;
                }
            }
            _ => {}
        }
    }

    /// Encodes the dirty-bit `39` + `38` Firefight state slice via CU4's MSB-first [`BitWriter`].
    pub fn encode_replicated_state(&self, w: &mut BitWriter) -> Result<()> {
        w.write_u32(self.phase as u32, 3)?;
        w.write_u32(self.current_set.min(u32::from(u8::MAX)), 8)?;
        w.write_u32(self.current_round.min(u32::from(u8::MAX)), 8)?;
        w.write_u32(self.current_wave.min(u32::from(u8::MAX)), 8)?;
        w.write_u32(self.enemies_remaining.min(u32::from(u16::MAX)), 16)?;
        w.write_u32(self.active_skulls & u32::from(ACTIVE_SKULLS_MASK), 15)?;
        for &lives in &self.team_lives {
            w.write_u32(lives.clamp(0, i32::from(u16::MAX)) as u32, 16)?;
        }
        w.write_u32(self.team_scores[0] as u32, 32)?;
        w.write_u32(self.team_scores[1] as u32, 32)?;
        Ok(())
    }

    /// Decodes a replicated Firefight state slice into this runtime (client apply, `0x29fee0`).
    pub fn apply_replicated_state(&mut self, r: &mut BitReader<'_>) -> Result<()> {
        let phase_raw = r.read_u32(3)?;
        self.phase = match phase_raw {
            0 => FirefightPhase::InWave,
            1 => FirefightPhase::BetweenWaves,
            2 => FirefightPhase::BonusRound,
            3 => FirefightPhase::Victory,
            4 => FirefightPhase::GameOver,
            v => {
                return Err(SimError::InvalidPacketField {
                    field: "firefight_phase",
                    value: u64::from(v),
                })
            }
        };
        self.current_set = r.read_u32(8)?;
        self.current_round = r.read_u32(8)?;
        self.current_wave = r.read_u32(8)?;
        self.enemies_remaining = r.read_u32(16)?;
        self.active_skulls = r.read_u32(15)? & u32::from(ACTIVE_SKULLS_MASK);
        for slot in &mut self.team_lives {
            *slot = r.read_u32(16)? as i32;
        }
        self.team_scores[0] = r.read_u32(32)? as i32;
        self.team_scores[1] = r.read_u32(32)? as i32;
        self.replication_dirty_mask = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firefight_wave_round_lives_skulls_and_bitstream_sync() {
        let cfg = FirefightConfig {
            sets_total: 1,
            rounds_per_set: 2,
            waves_per_round: 2,
            enemies_per_wave: 2,
            starting_team_lives: 2,
            bonus_lives_per_round: 1,
            infinite_lives: false,
            inter_wave_delay_ticks: 2,
            bonus_round_ticks: 0,
            active_skulls: (SurvivalSkull::Mythic as u32) | (SurvivalSkull::BlackEye as u32),
        };
        let mut host_ff = FirefightRuntime::new(cfg);
        assert_eq!(host_ff.ai_vitality_multiplier(), 2.0);
        assert!(!host_ff.allows_passive_shield_recharge());
        assert!(host_ff.can_player_respawn(0));

        // Clear Wave 1 (2 enemies) -> BetweenWaves -> tick x2 -> Wave 2
        host_ff.on_enemy_killed(100, 0);
        host_ff.on_enemy_killed(100, 0);
        assert_eq!(host_ff.phase, FirefightPhase::BetweenWaves);
        assert_eq!(host_ff.current_wave, 2);
        host_ff.tick();
        host_ff.tick();
        assert_eq!(host_ff.phase, FirefightPhase::InWave);

        // Clear Wave 2 -> Round 2 + bonus life (+1 -> 3 lives)
        host_ff.on_enemy_killed(100, 0);
        host_ff.on_enemy_killed(100, 0);
        assert_eq!(host_ff.current_round, 2);
        assert_eq!(host_ff.team_lives[0], 3);

        // Round-trip bit-packed replication to a client instance
        let mut w = BitWriter::new();
        host_ff.encode_replicated_state(&mut w).unwrap();
        let bytes = w.as_bytes().to_vec();
        let mut client_ff = FirefightRuntime::new(FirefightConfig::default());
        let mut r = BitReader::new(&bytes);
        client_ff.apply_replicated_state(&mut r).unwrap();
        assert_eq!(client_ff.current_round, 2);
        assert_eq!(client_ff.team_lives[0], 3);
        assert_eq!(client_ff.phase, FirefightPhase::BetweenWaves);
        assert_eq!(client_ff.team_scores[0], host_ff.team_scores[0]);

        // Enter Round 2 Wave 1, then burn all 3 spare lives (3 -> 2 -> 1 -> 0); final death at 0 lives triggers GameOver
        host_ff.tick();
        host_ff.tick();
        assert_eq!(host_ff.phase, FirefightPhase::InWave);
        host_ff.on_player_death(0, 1);
        host_ff.on_player_death(0, 1);
        host_ff.on_player_death(0, 0); // spends last life (1 -> 0) and still respawns!
        assert_eq!(host_ff.team_lives[0], 0);
        assert_eq!(host_ff.phase, FirefightPhase::InWave);
        assert!(!host_ff.can_player_respawn(0));
        host_ff.on_player_death(0, 0); // dying with 0 lives & 0 teammates -> GameOver
        assert_eq!(host_ff.phase, FirefightPhase::GameOver);
    }
}
