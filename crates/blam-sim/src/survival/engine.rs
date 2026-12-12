//! `c_survival_game_engine` (`g_game_engines[4]`, vtable `0x845388`) model:
//! all 18 Survival-specific vtable overrides, `0x19c`-byte Survival globals
//! offsets, dirty-bit `38`/`39` network replication masks, 15-bit skull mask,
//! and exact respawn-lockout evaluator (`0x2a0760`).

/// Engine index of `c_survival_game_engine` inside `g_game_engines` (`0xbd5210`).
pub const SURVIVAL_ENGINE_INDEX: u8 = 4;

/// Byte size of `c_game_engine_survival_variant` (`0x2c2f710`).
pub const SURVIVAL_VARIANT_SIZE: usize = 0x9d0;

/// Offset inside `c_game_engine_survival_variant` whose bit 0 toggles infinite/shared lives (`0x2a0760`).
pub const SURVIVAL_VARIANT_INFINITE_LIVES_OFFSET: usize = 0x739;

/// Byte size of the Survival runtime globals block at `[TLS+0x38] + 0x1bc`.
pub const SURVIVAL_GLOBALS_SIZE: usize = 0x19c;

/// Maximum team slots in `team_lives[8]` validated by `0x2a0320` (`team <= 7`).
pub const SURVIVAL_MAX_TEAMS: usize = 8;

/// Maximum Firefight level entries allocated by `0x322eff`.
pub const FIREFIGHT_LEVELS_MAX: usize = 64;

/// 15-bit primary/secondary active skulls mask applied to `dll+0x14f7428`.
pub const ACTIVE_SKULLS_MASK: u16 = 0x7fff;

/// Survival replication dirty bit `38` (`0x40_0000_0000`): replicates the `0x28`-byte
/// two-team Generator Defense / Firefight Versus block at `[TLS+0x38] + 0x330`.
pub const SURVIVAL_DIRTY_BIT_TEAM_RECORDS: u64 = 1u64 << 38;

/// Survival replication dirty bit `39` (`0x80_0000_0000`): replicates the `0x70`-byte
/// core Survival state (`team_lives[8]`, wave/round counters, 16-player state,
/// score multiplier, and runtime flags) at `[TLS+0x38] + 0x1bc..+0x22b`.
pub const SURVIVAL_DIRTY_BIT_CORE_STATE: u64 = 1u64 << 39;

/// Number of Survival-specific vtable overrides in `c_survival_game_engine` (`0x845388`).
pub const SURVIVAL_OVERRIDE_COUNT: usize = 18;

/// Verified offsets inside the `0x19c`-byte Survival globals block (`[TLS+0x38] + 0x1bc`).
pub mod survival_globals_offsets {
    /// Base offset of Survival globals inside `game_engine_globals` (`TLS+0x38`).
    pub const BASE_IN_GAME_ENGINE_GLOBALS: usize = 0x1bc;
    /// `[i32; 8]` team lives (`TLS+0x38 + 0x1bc`, dirty bit `39`).
    pub const TEAM_LIVES: usize = 0x000;
    /// `i32` active wave/set index (`-1` init, `TLS+0x38 + 0x1dc`, dirty bit `39`).
    pub const WAVE_INDEX: usize = 0x020;
    /// `i32` secondary round/wave counter (`-1` init, `TLS+0x38 + 0x1e0`, dirty bit `39`).
    pub const ROUND_COUNTER: usize = 0x024;
    /// `[i32; 16]` per-player survival state (`-1` init, `TLS+0x38 + 0x1e4`, dirty bit `39`).
    pub const PLAYER_STATE: usize = 0x028;
    /// `f32` score/set multiplier (`1.0f` init, `TLS+0x38 + 0x224`, dirty bit `39`).
    pub const SCORE_MULTIPLIER: usize = 0x068;
    /// `u32` Survival runtime flags (`0` init, `TLS+0x38 + 0x228`, dirty bit `39`).
    pub const RUNTIME_FLAGS: usize = 0x06c;
    /// Byte length of the dirty-bit `39` replicated slice (`0x000..0x070`).
    pub const CORE_REPLICATED_SIZE: usize = 0x070;
    /// `u8` `all_dead` / game-over lockout flag (`TLS+0x38 + 0x22c`, checked by `0x2a0760`).
    pub const GAME_OVER_FLAG: usize = 0x070;
    /// `[u32; 16]` per-player survival timers/stats (`TLS+0x38 + 0x230`).
    pub const PLAYER_TIMERS: usize = 0x074;
    /// `[[u32; 5]; 2]` two-team Generator Defense / Versus records (`0x28` B at `TLS+0x38 + 0x330`, dirty bit `38`).
    pub const TWO_TEAM_RECORDS: usize = 0x174;
    /// Byte length of the dirty-bit `38` replicated slice (`2 * 20 = 0x28` B).
    pub const TWO_TEAM_RECORDS_SIZE: usize = 0x028;
}

/// Traced descriptor for one Survival-specific vtable override in `0x845388`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurvivalVtableOverride {
    pub slot: usize,
    pub rva: u32,
    pub name: &'static str,
}

impl SurvivalVtableOverride {
    pub const fn vtable_offset(&self) -> usize {
        self.slot * 8
    }
}

/// All 18 Survival-specific vtable overrides traced on `c_survival_game_engine` (`0x845388`).
pub const SURVIVAL_VTABLE_OVERRIDES: [SurvivalVtableOverride; SURVIVAL_OVERRIDE_COUNT] = [
    SurvivalVtableOverride { slot: 0, rva: 0x034870, name: "GetEngineTypeSurvival" },
    SurvivalVtableOverride { slot: 4, rva: 0x29f7c0, name: "InitPlayerTeamSpawnState" },
    SurvivalVtableOverride { slot: 8, rva: 0x29ea50, name: "InitializeForNewMapBindVariant" },
    SurvivalVtableOverride { slot: 9, rva: 0x29ead0, name: "DisposeFromOldMapClearVariant" },
    SurvivalVtableOverride { slot: 10, rva: 0x29eae0, name: "ResetForNewRound" },
    SurvivalVtableOverride { slot: 14, rva: 0x29ed10, name: "OnPlayerJoinedOrInitialized" },
    SurvivalVtableOverride { slot: 17, rva: 0x29ed60, name: "OnRoundBegin" },
    SurvivalVtableOverride { slot: 30, rva: 0x29ed90, name: "UpdatePlayerRespawnState" },
    SurvivalVtableOverride { slot: 32, rva: 0x29edf0, name: "UpdateTickWavesAndScoring" },
    SurvivalVtableOverride { slot: 33, rva: 0x29f3e0, name: "UpdatePostTickObjectives" },
    SurvivalVtableOverride { slot: 53, rva: 0x29fbd0, name: "UpdateScoreAndTeamState" },
    SurvivalVtableOverride { slot: 62, rva: 0x29f990, name: "OnPlayerDeathAndLivesDeduction" },
    SurvivalVtableOverride { slot: 71, rva: 0x29f6b0, name: "EvaluateGameOverOrLockout" },
    SurvivalVtableOverride { slot: 73, rva: 0x29f750, name: "GetSurvivalCapability73" },
    SurvivalVtableOverride { slot: 75, rva: 0x29f740, name: "GetSurvivalCapability75" },
    SurvivalVtableOverride { slot: 86, rva: 0x29fc30, name: "ReplicationBuildCreationData" },
    SurvivalVtableOverride { slot: 87, rva: 0x29fc70, name: "ReplicationBuildUpdateData" },
    SurvivalVtableOverride { slot: 88, rva: 0x29fee0, name: "ReplicationApplyUpdateData" },
];

/// Models the respawn lockout decision in `survival_update_player_respawn_lockout`
/// (`dll+0x02a0760`): returns `true` if a dead player on `team` may respawn
/// (clearing `player+4` lockout bit `0x800000`), or `false` if respawn is locked out.
pub const fn allows_survival_respawn(
    game_over: bool,
    team_lives: i32,
    infinite_lives: bool,
) -> bool {
    !game_over && (infinite_lives || team_lives > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survival_globals_and_dirty_bits_match_trace() {
        assert_eq!(SURVIVAL_DIRTY_BIT_TEAM_RECORDS, 0x0000_0040_0000_0000);
        assert_eq!(SURVIVAL_DIRTY_BIT_CORE_STATE, 0x0000_0080_0000_0000);
        assert_eq!(
            survival_globals_offsets::BASE_IN_GAME_ENGINE_GLOBALS
                + survival_globals_offsets::GAME_OVER_FLAG,
            0x22c
        );
        assert_eq!(
            survival_globals_offsets::BASE_IN_GAME_ENGINE_GLOBALS
                + survival_globals_offsets::TWO_TEAM_RECORDS,
            0x330
        );
        assert_eq!(
            survival_globals_offsets::TWO_TEAM_RECORDS
                + survival_globals_offsets::TWO_TEAM_RECORDS_SIZE,
            SURVIVAL_GLOBALS_SIZE
        );
    }

    #[test]
    fn survival_respawn_lockout_matches_0x2a0760() {
        assert!(allows_survival_respawn(false, 5, false));
        assert!(allows_survival_respawn(false, 0, true));
        assert!(!allows_survival_respawn(false, 0, false));
        assert!(!allows_survival_respawn(false, -1, false));
        assert!(!allows_survival_respawn(true, 10, true));
    }

    #[test]
    fn survival_overrides_are_sorted_and_within_112_slots() {
        assert_eq!(SURVIVAL_VTABLE_OVERRIDES.len(), 18);
        let mut prev = None;
        for ov in &SURVIVAL_VTABLE_OVERRIDES {
            assert!(ov.slot < 112);
            if let Some(p) = prev {
                assert!(ov.slot > p);
            }
            prev = Some(ov.slot);
        }
    }
}
