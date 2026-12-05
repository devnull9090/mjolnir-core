//! Verified CU4 RVAs in `HaloSimulation_tag_release.dll` ([`crate::build_pin::CU4`])
//! for `c_survival_game_engine` (`g_game_engines[4]`), Survival runtime globals,
//! active skulls, and multiplayer AI placement/allegiance/team gates.

/// Survival (Firefight) engine singletons, globals, and core functions.
pub mod engine {
    /// `c_survival_game_engine` singleton (`g_game_engines[4]`).
    pub const SURVIVAL_ENGINE_SINGLETON: u32 = 0x09b1f78;
    /// `c_survival_game_engine` 112-slot vtable.
    pub const SURVIVAL_ENGINE_VTABLE: u32 = 0x0845388;
    /// Global pointer to active `c_game_engine_survival_variant` (`0x9d0` B), bound in slot 8.
    pub const G_ACTIVE_SURVIVAL_VARIANT: u32 = 0x2c2f710;
    /// Active Firefight / Campaign skulls bitmask (`u16`, 15 skulls masked by `0x7fff`).
    pub const G_ACTIVE_SKULLS_MASK: u32 = 0x14f7428;
    /// `game_engine_variant_initialize(&variant, engine_type)` (`engine_type == 4` constructs Survival).
    pub const VARIANT_INITIALIZE_DEFAULT: u32 = 0x021c4f0;
    /// `survival_reset_globals`: zeroes `[TLS+0x38]+0x1bc` (`0x19c` B) and refreshes `0x14f7428`.
    pub const SURVIVAL_RESET_GLOBALS: u32 = 0x029eb00;
    /// `survival_globals_get()`: returns `[TLS+0x38] + 0x1bc`.
    pub const SURVIVAL_GLOBALS_GET: u32 = 0x02a0830;
    /// `survival_team_lives_get(team)`: validates `team <= 7` and returns `team_lives[team]`.
    pub const SURVIVAL_TEAM_LIVES_GET: u32 = 0x02a0320;
    /// `survival_update_player_respawn_lockout(player)`: toggles `player+4` bits `0x8000` / `0x800000`.
    pub const SURVIVAL_UPDATE_PLAYER_RESPAWN_LOCKOUT: u32 = 0x02a0760;
    /// Survival slot 87 inner replication serializer (dirty bits `38` and `39`).
    pub const SURVIVAL_REPL_ENCODE_INNER: u32 = 0x029fc7b;
    /// Survival slot 88 inner replication deserializer.
    pub const SURVIVAL_REPL_DECODE_INNER: u32 = 0x029fee8;
    /// Base game-engine 38-bit replication serializer extended by Survival (`slot 84`).
    pub const GAME_ENGINE_BASE_REPL_ENCODE: u32 = 0x03f3120;
    /// `fire team` data array constructor (`0xd4` B × 16 at `TLS+0x138`).
    pub const FIRE_TEAM_SUBSYSTEM_INIT: u32 = 0x02a2260;
    /// `firefight levels` data array allocation (`0x274` B × 64).
    pub const FIREFIGHT_LEVELS_ARRAY_INIT: u32 = 0x0322eff;
}

/// Multiplayer AI placement, allegiance, team-pair, and perception RVAs.
pub mod ai {
    /// `ai_place_internal`: allows `mode == 1` (Campaign) or `mode == 2` (Survival); blocks `mode == 3`.
    pub const AI_PLACE_INTERNAL: u32 = 0x00fd810;
    /// Branch inside `ai_place_internal` (`74 22 -> eb 22`) patched to allow `ai_place` in Megalo (`mode == 3`).
    pub const AI_PLACE_MODE_GATE_JE: u32 = 0x00fd83d;
    /// `ai_allegiance` evaluator: shares the exact same `mode == 1 || mode == 2` gate.
    pub const AI_ALLEGIANCE_EVAL: u32 = 0x01c3790;
    /// Scenario AI init that dereferences `ai user hint data[0]` unchecked.
    pub const AI_USER_HINT_DATA_INIT: u32 = 0x016d020;
    /// Player-controlled unit team-pair copy (`player+0xac/+0xad -> unit+0x1ba`).
    pub const UNIT_COPY_PLAYER_TEAMS: u32 = 0x05f6c60;
    /// AI unit tick team-pair write: writes `unit+0x1ba = (actor+0x2c) | 0xff00` every tick.
    pub const UNIT_WRITE_AI_TEAM_PAIR: u32 = 0x05f87bf;
    /// AI perception record updater (`0xb0` B at `TLS+0x70`); reads only `campaign_team`.
    pub const AI_PERCEPTION_UPDATE: u32 = 0x007ade0;
    /// Campaign-team hostility test reading `[TLS+0x130]+0x144` (friend) and `+0x184` (allied) 16×16 bit matrices.
    pub const CAMPAIGN_TEAM_HOSTILITY_TEST: u32 = 0x026b920;
    /// Global friend/enemy team tests delegating to engine `vtable[+0x1b8]` (`0x3ff050` in Megalo) when `mp_team != -1`.
    pub const GLOBAL_TEAM_IS_FRIEND: u32 = 0x026b670;
    pub const GLOBAL_TEAM_IS_ENEMY: u32 = 0x026b710;
    /// AI stance logic (`crouchable` `0x400` pathfinding sector flags are never read here).
    pub const AI_STANCE_UPDATE: u32 = 0x009bb40;
}
