//! Clean-room model of `Host[45]` (`exe+0xc14f6d8`) — UE5's Match Telemetry
//! & Post-Game Carnage Report (PGCR) snapshot interface, fed by
//! `dll+0x010420` (`snapshot_match_state`, 3,115 B machine code) and
//! `dll+0x055df50` (`match_end`).

use serde::{Deserialize, Serialize};

/// Exact stack struct size built by `dll+0x010420` and passed to
/// `Host[45]->slot_0` (`exe+0x7ba1a50`).
pub const MATCH_STATE_PAYLOAD_BYTES: usize = 0x1f7d8;

/// Maximum active skulls packed in `Host[45]->slot_0` (`+0x70`).
pub const MAX_ACTIVE_SKULLS: usize = 0x38; // 56

/// Maximum local/tracked players in the PGCR block (`+0x420`).
pub const MATCH_REPORT_PLAYER_COUNT: usize = 4;

/// Stride of one player's PGCR stats block inside `Host[45]->slot_0` (`+0x420`).
pub const MATCH_REPORT_PLAYER_STRIDE: usize = 0x2e80;

/// Number of general player stats per player (`0x14`).
pub const PLAYER_GENERAL_STAT_COUNT: usize = 20;

/// Number of weapon / damage-source entries per player (`0x54`).
pub const DAMAGE_SOURCE_COUNT: usize = 84;

/// Number of AI race entries per player (`0x26`).
pub const AI_RACE_COUNT: usize = 38;

/// Number of AI rank entries per AI race.
pub const AI_RANK_COUNT: usize = 8;

/// `Host[45]` (`exe+0xc14f6d8`) active Blam→UE5 virtual slots (`0..=2`; slots
/// `3..=63` are inherited UE5 `UObject` virtuals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host45SlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub exe_rva: u32,
    pub name: &'static str,
    pub summary: &'static str,
}

/// Active Blam callback slots on `Host[45]` (`exe+0xc14f6d8`).
pub const HOST45_ACTIVE_SLOTS: [Host45SlotSpec; 3] = [
    Host45SlotSpec {
        slot: 0,
        vtable_offset: 0x00,
        exe_rva: 0x7ba1a50,
        name: "PublishMatchStatsSnapshot",
        summary: "Consumes 0x1f7d8-byte PGCR/skull/weapon/AI carnage report from dll+0x10420",
    },
    Host45SlotSpec {
        slot: 1,
        vtable_offset: 0x08,
        exe_rva: 0x7ba3480,
        name: "NotifyMatchCompleted",
        summary: "Receives uint64 match ID / -1 on match end from dll+0x55df50",
    },
    Host45SlotSpec {
        slot: 2,
        vtable_offset: 0x10,
        exe_rva: 0x6ef76a0,
        name: "Destroy",
        summary: "UE5 UObject deleting destructor",
    },
];

/// Game mode string indices (`dll+0x7b16e0`, indexed by `0x14ddaec`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MatchModeName {
    None = 0,
    Campaign = 1,
    Survival = 2,
    Multiplayer = 3,
    UIShell = 4,
    Tool = 5,
}

impl MatchModeName {
    pub const fn as_str(self) -> &'static str {
        MATCH_MODE_STRINGS[self as usize]
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Campaign),
            2 => Some(Self::Survival),
            3 => Some(Self::Multiplayer),
            4 => Some(Self::UIShell),
            5 => Some(Self::Tool),
            _ => None,
        }
    }
}

pub const MATCH_MODE_STRINGS: [&str; 6] = [
    "None",
    "Campaign",
    "Survival",
    "Multiplayer",
    "UIShell",
    "Tool",
];

/// Difficulty string indices (`dll+0x7b16c0`, indexed by `0x14ddaf0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MatchDifficultyName {
    Easy = 0,
    Normal = 1,
    Hard = 2,
    Impossible = 3,
}

impl MatchDifficultyName {
    pub const fn as_str(self) -> &'static str {
        MATCH_DIFFICULTY_STRINGS[self as usize]
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Easy),
            1 => Some(Self::Normal),
            2 => Some(Self::Hard),
            3 => Some(Self::Impossible),
            _ => None,
        }
    }
}

pub const MATCH_DIFFICULTY_STRINGS: [&str; 4] = ["Easy", "Normal", "Hard", "Impossible"];

/// Match end reason indices (`dll+0x7b1650`, indexed by `0x14ddac5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MatchEndReasonName {
    None = 0,
    SaveAndQuit = 1,
    LeaderEnded = 2,
    LeaderRestarted = 3,
    NotEnoughTeams = 4,
    GameFinished = 5,
    ExitingInGame = 6,
    FailedToFindNextLevel = 7,
}

impl MatchEndReasonName {
    pub const fn as_str(self) -> &'static str {
        MATCH_END_REASON_STRINGS[self as usize]
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::SaveAndQuit),
            2 => Some(Self::LeaderEnded),
            3 => Some(Self::LeaderRestarted),
            4 => Some(Self::NotEnoughTeams),
            5 => Some(Self::GameFinished),
            6 => Some(Self::ExitingInGame),
            7 => Some(Self::FailedToFindNextLevel),
            _ => None,
        }
    }
}

pub const MATCH_END_REASON_STRINGS: [&str; 8] = [
    "None",
    "SaveAndQuit",
    "LeaderEnded",
    "LeaderRestarted",
    "NotEnoughTeams",
    "GameFinished",
    "ExitingInGame",
    "FailedToFindNextLevel",
];

/// Network session protocol strings (`dll+0x7b1620`, indexed by `[TLS+0x60]+0x11`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MatchNetworkKind {
    None = 0,
    Local = 1,
    SynchronousClient = 2,
    SynchronousServer = 3,
    DistributedClient = 4,
    DistributedServer = 5,
}

impl MatchNetworkKind {
    pub const fn as_str(self) -> &'static str {
        MATCH_NETWORK_KIND_STRINGS[self as usize]
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::Local),
            2 => Some(Self::SynchronousClient),
            3 => Some(Self::SynchronousServer),
            4 => Some(Self::DistributedClient),
            5 => Some(Self::DistributedServer),
            _ => None,
        }
    }
}

pub const MATCH_NETWORK_KIND_STRINGS: [&str; 6] = [
    "None",
    "Local",
    "SynchronousClient",
    "SynchronousServer",
    "DistributedClient",
    "DistributedServer",
];

/// All 20 player PGCR general stat names serialized in `dll+0x010420` (`& 0x7fff` masked).
pub const PLAYER_GENERAL_STAT_NAMES: [&str; PLAYER_GENERAL_STAT_COUNT] = [
    "GamesPlayed",
    "GamesCompleted",
    "GamesWon",
    "GamesTied",
    "RoundsCompleted",
    "RoundsWon",
    "InRoundScore",
    "InGameTotalScore",
    "Kills",
    "Assists",
    "Deaths",
    "Betrayals",
    "Suicides",
    "MostKillsInARow",
    "SecondsAlive",
    "Custom1",
    "Custom2",
    "Custom3",
    "Custom4",
    "FirefightGeneratorsDestroyed",
];

/// All 84 weapon / damage-source names (`dll+0x7b12e0`).
pub const DAMAGE_SOURCE_NAMES: [&str; DAMAGE_SOURCE_COUNT] = [
    "Invalid",
    "KnownGuardians",
    "Scripting",
    "AISuicide",
    "MagnumPistol",
    "AssaultRifle",
    "Marksman_rifle",
    "Shotgun",
    "SniperRifle",
    "RocketLauncher",
    "SpartanLaser",
    "FragGrenade",
    "GrenadeLauncher",
    "PlasmaPistol",
    "Needler",
    "PlasmaRifle",
    "PlasmaRepeater",
    "NeedleRifle",
    "SpikeRifle",
    "PlasmaLauncher",
    "GravityHammer",
    "EnergyBlade",
    "PlasmaGrenade",
    "PlasmaShot",
    "Ghost",
    "RevenantDriver",
    "RevenantGunner",
    "Wraith",
    "WraithAntiinfantry",
    "Banshee",
    "BansheeBomb",
    "Seraph",
    "Mongoose",
    "WarthogDriver",
    "WarthogGunner",
    "WarthogGunnerGauss",
    "WarthogGunnerRocket",
    "Scorpion",
    "ScorpionGunner",
    "FalconDriver",
    "FalconGunner",
    "FallingDamage",
    "CollisionDamage",
    "Melee",
    "Explosion",
    "BirthdayPartyExplosion",
    "Flag",
    "Bomb",
    "BombExplosion",
    "Ball",
    "Teleporter",
    "TransferDamage",
    "ArmorLockCrush",
    "Airstrike",
    "HumanTurret",
    "PlasmaCannon",
    "PlasmaMortar",
    "PlasmaTurret",
    "ShadeTurret",
    "Excavator",
    "Smg",
    "BattleRifle",
    "Carbine",
    "BeamRifle",
    "FlakCannon",
    "MissleLauncher",
    "BruteShot",
    "FlameThrower",
    "SentinalGun",
    "ClaymoreGrenade",
    "FirebombGrenade",
    "ElephantTurret",
    "SpectreDriver",
    "SpectreGunner",
    "Tank",
    "Chopper",
    "Hornet",
    "Mantis",
    "Mauler",
    "SentinelBeam",
    "SentinelRPG",
    "ProximityMine",
    "Forklift",
    "Sabre",
];

/// All 38 AI race names (`dll+0x7b1160`).
pub const AI_RACE_NAMES: [&str; AI_RACE_COUNT] = [
    "Brute",
    "Grunt",
    "Jackel",
    "Skirmisher",
    "Marine",
    "Spartan",
    "Bugger",
    "Hunter",
    "FloodInfection",
    "FloodCarrier",
    "FloodCombat",
    "FloodPure",
    "Sentinel",
    "Elite",
    "Engineer",
    "Mule",
    "Turret",
    "Mongoose",
    "Warthog",
    "Scorpion",
    "Hornet",
    "Pelican",
    "Revenant",
    "Seraph",
    "Shade",
    "Watchtower",
    "Ghost",
    "Chopper",
    "Mauler",
    "Wraith",
    "Banshee",
    "Phantom",
    "Scarab",
    "Guntower",
    "TuningFork",
    "PelicanChinGun",
    "Sabre",
    "SpaceBanshee",
];

/// All 8 AI rank names (`dll+0x7b1120`).
pub const AI_RANK_NAMES: [&str; AI_RANK_COUNT] = [
    "Infantry",
    "Leader",
    "Hero",
    "Specialist",
    "LightVehicle",
    "HeavyVehicle",
    "GiantVehicle",
    "StandardVehicle",
];

/// Per-damage-source carnage breakdown for one player (`0x88` B serialized record).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DamageSourceStats {
    pub kills: u16,
    pub deaths: u16,
    pub betrayals: u16,
    pub suicides: u16,
    pub headshots: u16,
}

/// Per-AI-race/rank carnage pair (`dll+0x14f4ba8`, masked to 15 bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AiCarnageCounts {
    pub kills: u16,
    pub betrayals: u16,
}

/// One player's PGCR counters (`4` players max in `Host[45]->slot_0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerMatchReport {
    pub xuid: u64,
    /// Masked with `0x7fff` per `dll+0x010420`.
    pub general_stats: [u16; PLAYER_GENERAL_STAT_COUNT],
    pub damage_sources: Vec<DamageSourceStats>,
    /// `AI_RACE_COUNT * AI_RANK_COUNT` (`38 * 8 = 304`) entries.
    pub ai_carnage: Vec<AiCarnageCounts>,
}

impl Default for PlayerMatchReport {
    fn default() -> Self {
        Self {
            xuid: 0,
            general_stats: [0; PLAYER_GENERAL_STAT_COUNT],
            damage_sources: vec![DamageSourceStats::default(); DAMAGE_SOURCE_COUNT],
            ai_carnage: vec![AiCarnageCounts::default(); AI_RACE_COUNT * AI_RANK_COUNT],
        }
    }
}

/// Clean-room typed representation of the `Host[45]->slot_0` (`dll+0x010420` →
/// `exe+0x7ba1a50`) telemetry & PGCR snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchStateSnapshot {
    pub current_tick_or_id: u64,
    pub previous_tick_or_id: u64,
    pub map_or_variant_name: String,
    pub display_name: String,
    pub elapsed_seconds: u32,
    pub mode: MatchModeName,
    pub difficulty: MatchDifficultyName,
    pub end_reason: MatchEndReasonName,
    pub network_kind: MatchNetworkKind,
    /// Active 56-bit skull mask (`dll+0x14ed780`).
    pub active_skull_mask: u64,
    pub players: [PlayerMatchReport; MATCH_REPORT_PLAYER_COUNT],
}

impl Default for MatchStateSnapshot {
    fn default() -> Self {
        Self {
            current_tick_or_id: 0,
            previous_tick_or_id: 0,
            map_or_variant_name: String::new(),
            display_name: String::new(),
            elapsed_seconds: 0,
            mode: MatchModeName::None,
            difficulty: MatchDifficultyName::Normal,
            end_reason: MatchEndReasonName::None,
            network_kind: MatchNetworkKind::Local,
            active_skull_mask: 0,
            players: std::array::from_fn(|_| PlayerMatchReport::default()),
        }
    }
}

impl MatchStateSnapshot {
    /// Returns the number of active skulls inside `active_skull_mask` (clamped
    /// to the 56-skull table `0..=55`).
    pub fn active_skull_indices(&self) -> Vec<usize> {
        (0..MAX_ACTIVE_SKULLS)
            .filter(|&bit| (self.active_skull_mask >> bit) & 1 != 0)
            .collect()
    }

    /// Serializes into a compact deterministic clean-room binary frame for
    /// cross-process IPC / CLI inspection.
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        out.extend_from_slice(b"BM45");
        out.extend_from_slice(&self.current_tick_or_id.to_le_bytes());
        out.extend_from_slice(&self.previous_tick_or_id.to_le_bytes());
        write_len_str(&mut out, &self.map_or_variant_name);
        write_len_str(&mut out, &self.display_name);
        out.extend_from_slice(&self.elapsed_seconds.to_le_bytes());
        out.push(self.mode as u8);
        out.push(self.difficulty as u8);
        out.push(self.end_reason as u8);
        out.push(self.network_kind as u8);
        out.extend_from_slice(&self.active_skull_mask.to_le_bytes());
        for p in &self.players {
            out.extend_from_slice(&p.xuid.to_le_bytes());
            for &s in &p.general_stats {
                out.extend_from_slice(&(s & 0x7fff).to_le_bytes());
            }
            for i in 0..DAMAGE_SOURCE_COUNT {
                let d = p.damage_sources.get(i).copied().unwrap_or_default();
                out.extend_from_slice(&(d.kills & 0x7fff).to_le_bytes());
                out.extend_from_slice(&(d.deaths & 0x7fff).to_le_bytes());
                out.extend_from_slice(&(d.betrayals & 0x7fff).to_le_bytes());
                out.extend_from_slice(&(d.suicides & 0x7fff).to_le_bytes());
                out.extend_from_slice(&(d.headshots & 0x7fff).to_le_bytes());
            }
            for i in 0..(AI_RACE_COUNT * AI_RANK_COUNT) {
                let a = p.ai_carnage.get(i).copied().unwrap_or_default();
                out.extend_from_slice(&(a.kills & 0x7fff).to_le_bytes());
                out.extend_from_slice(&(a.betrayals & 0x7fff).to_le_bytes());
            }
        }
        out
    }

    /// Parses a binary frame produced by [`Self::to_wire_bytes`].
    pub fn from_wire_bytes(bytes: &[u8]) -> Option<Self> {
        let mut cur = bytes;
        if cur.len() < 4 || &cur[..4] != b"BM45" {
            return None;
        }
        cur = &cur[4..];
        let current_tick_or_id = read_u64(&mut cur)?;
        let previous_tick_or_id = read_u64(&mut cur)?;
        let map_or_variant_name = read_len_str(&mut cur)?;
        let display_name = read_len_str(&mut cur)?;
        let elapsed_seconds = read_u32(&mut cur)?;
        if cur.len() < 4 {
            return None;
        }
        let mode = MatchModeName::from_u8(cur[0])?;
        let difficulty = MatchDifficultyName::from_u8(cur[1])?;
        let end_reason = MatchEndReasonName::from_u8(cur[2])?;
        let network_kind = MatchNetworkKind::from_u8(cur[3])?;
        cur = &cur[4..];
        let active_skull_mask = read_u64(&mut cur)?;

        let mut players: [PlayerMatchReport; MATCH_REPORT_PLAYER_COUNT] =
            std::array::from_fn(|_| PlayerMatchReport::default());
        for p in &mut players {
            p.xuid = read_u64(&mut cur)?;
            for s in &mut p.general_stats {
                *s = read_u16(&mut cur)? & 0x7fff;
            }
            for d in &mut p.damage_sources {
                d.kills = read_u16(&mut cur)? & 0x7fff;
                d.deaths = read_u16(&mut cur)? & 0x7fff;
                d.betrayals = read_u16(&mut cur)? & 0x7fff;
                d.suicides = read_u16(&mut cur)? & 0x7fff;
                d.headshots = read_u16(&mut cur)? & 0x7fff;
            }
            for a in &mut p.ai_carnage {
                a.kills = read_u16(&mut cur)? & 0x7fff;
                a.betrayals = read_u16(&mut cur)? & 0x7fff;
            }
        }

        if !cur.is_empty() {
            return None;
        }

        Some(Self {
            current_tick_or_id,
            previous_tick_or_id,
            map_or_variant_name,
            display_name,
            elapsed_seconds,
            mode,
            difficulty,
            end_reason,
            network_kind,
            active_skull_mask,
            players,
        })
    }
}

fn write_len_str(out: &mut Vec<u8>, s: &str) {
    let mut len = s.len().min(u16::MAX as usize);
    while !s.is_char_boundary(len) {
        len -= 1;
    }
    let bytes = &s.as_bytes()[..len];
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn read_u16(cur: &mut &[u8]) -> Option<u16> {
    if cur.len() < 2 {
        return None;
    }
    let val = u16::from_le_bytes([cur[0], cur[1]]);
    *cur = &cur[2..];
    Some(val)
}

fn read_u32(cur: &mut &[u8]) -> Option<u32> {
    if cur.len() < 4 {
        return None;
    }
    let val = u32::from_le_bytes([cur[0], cur[1], cur[2], cur[3]]);
    *cur = &cur[4..];
    Some(val)
}

fn read_u64(cur: &mut &[u8]) -> Option<u64> {
    if cur.len() < 8 {
        return None;
    }
    let val = u64::from_le_bytes(cur[..8].try_into().ok()?);
    *cur = &cur[8..];
    Some(val)
}

fn read_len_str(cur: &mut &[u8]) -> Option<String> {
    let len = read_u16(cur)? as usize;
    if cur.len() < len {
        return None;
    }
    let s = std::str::from_utf8(&cur[..len]).ok()?.to_string();
    *cur = &cur[len..];
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host45_constants_and_tables_match_cu4() {
        assert_eq!(MATCH_STATE_PAYLOAD_BYTES, 0x1f7d8);
        assert_eq!(PLAYER_GENERAL_STAT_NAMES.len(), 20);
        assert_eq!(DAMAGE_SOURCE_NAMES.len(), 84);
        assert_eq!(AI_RACE_NAMES.len(), 38);
        assert_eq!(AI_RANK_NAMES.len(), 8);
        assert_eq!(HOST45_ACTIVE_SLOTS[0].exe_rva, 0x7ba1a50);
        assert_eq!(HOST45_ACTIVE_SLOTS[1].exe_rva, 0x7ba3480);
        assert_eq!(HOST45_ACTIVE_SLOTS[2].exe_rva, 0x6ef76a0);
        assert_eq!(DAMAGE_SOURCE_NAMES[0], "Invalid");
        assert_eq!(DAMAGE_SOURCE_NAMES[83], "Sabre");
        assert_eq!(AI_RACE_NAMES[0], "Brute");
        assert_eq!(AI_RACE_NAMES[37], "SpaceBanshee");
    }

    #[test]
    fn match_state_wire_roundtrip_and_15bit_mask() {
        let mut snap = MatchStateSnapshot {
            current_tick_or_id: 0x1122_3344_5566_7788,
            previous_tick_or_id: 0x0102_0304_0506_0708,
            map_or_variant_name: "bloodgulch".to_string(),
            display_name: "Blood Gulch".to_string(),
            elapsed_seconds: 420,
            mode: MatchModeName::Multiplayer,
            difficulty: MatchDifficultyName::Hard,
            end_reason: MatchEndReasonName::GameFinished,
            network_kind: MatchNetworkKind::DistributedServer,
            active_skull_mask: (1u64 << 0) | (1u64 << 14),
            players: std::array::from_fn(|_| PlayerMatchReport::default()),
        };
        snap.players[0].xuid = 0xDEAD_BEEF_CAFE_0001;
        snap.players[0].general_stats[8] = 0x8019; // masked to 0x0019 (25 Kills)
        snap.players[0].damage_sources[6].headshots = 0xffff; // masked to 0x7fff
        snap.players[0].ai_carnage[13 * AI_RANK_COUNT + 2].kills = 7; // Elite Hero

        let mut wire = snap.to_wire_bytes();
        let decoded = MatchStateSnapshot::from_wire_bytes(&wire).expect("decode match state");
        assert_eq!(decoded.players[0].general_stats[8], 25);
        assert_eq!(decoded.players[0].damage_sources[6].headshots, 0x7fff);
        assert_eq!(decoded.players[0].ai_carnage[13 * AI_RANK_COUNT + 2].kills, 7);
        assert_eq!(decoded.active_skull_indices(), vec![0, 14]);

        // Trailing bytes must be rejected.
        wire.push(0);
        assert!(MatchStateSnapshot::from_wire_bytes(&wire).is_none());

        // Overlong (>65535 B) strings truncate safely without corrupting wire framing.
        let long_snap = MatchStateSnapshot {
            map_or_variant_name: "a".repeat(70_000),
            ..Default::default()
        };
        let long_wire = long_snap.to_wire_bytes();
        let long_decoded = MatchStateSnapshot::from_wire_bytes(&long_wire).expect("long string");
        assert_eq!(long_decoded.map_or_variant_name.len(), u16::MAX as usize);
    }
}
