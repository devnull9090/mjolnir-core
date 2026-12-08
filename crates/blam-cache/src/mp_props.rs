//! Cross-game multiplayer object property & teleporter-channel decoders (`h3`, `reach`, `h4`).
//!
//! Verified on live MCC Halo 3, Halo: Reach (`20_sword_slayer.map`, `forge_halo.map`,
//! `cex_beaver_creek.map`), Halo 4 (`z11_valhalla.map`, `ca_canyon.map`), and
//! Halo 2: Anniversary MP (`ca_lockout.map`, `ca_warlock.map`, `ca_coagulation.map`) caches:
//!
//! - **Halo: Reach** (`reach::CacheFile`):
//!   - Object tag `multiplayer_object_block` at `object + 0x140` (stride `0x3C`):
//!     `game_engine_flags: u8 @ 0x00`, `type: u8 @ 0x01` (`0..=27`),
//!     `teleporter_passability: u8 @ 0x02`, `boundary_extents: [f32; 4] @ 0x04..0x14`,
//!     `boundary_shape: u8 @ 0x14`, `spawn_timer_type: u8 @ 0x15`,
//!     `default_spawn_time: i16 @ 0x16`, `default_abandon_time: u16 @ 0x18`,
//!     `flags: u16 @ 0x1A`.
//!   - Scenario placement `multiplayer_data` (`0x58` bytes at `stride - 0x58`) across
//!     `scen` (`0x0FC`/`0xDC`), `vehi` (`0x12C`/`0xD0`), `eqip` (`0x144`/`0xB4`),
//!     `weap` (`0x15C`/`0xD0`), `mach` (`0x180`/`0xE4`), `ctrl` (`0x1B0`/`0xDC`),
//!     `bloc` (`0x600`/`0xD8`) with `0x20`-byte palettes:
//!     `megalo_label: [u8; 32] @ 0x00`, `symmetry: i32 @ 0x20`, `game_engine_flags: u8 @ 0x24`,
//!     `owner_team: u8 @ 0x25`, `spawn_order: i8 @ 0x28`, `min_count: u8 @ 0x29`,
//!     `max_count: i8 @ 0x2A`, `spawn_flags: u8 @ 0x2B`, `spawn_time: i16 @ 0x2C`,
//!     `abandon_time: u16 @ 0x2E`, `area_extents: [f32; 4] @ 0x30..0x40`,
//!     `area_shape: u8 @ 0x40`, `remapping_policy: u8 @ 0x41`,
//!     `teleporter_channel: u8 @ 0x42`, `teleporter_passability: u8 @ 0x43`,
//!     `location_name_sid: u32 @ 0x44`.
//!
//! - **Gen 4 (`Halo 4` & `H2A MP` / `groundhog`)** (`h4::CacheFile`):
//!   - Object tag `multiplayer_object_block` at `object + 0x154` (stride `0x48`):
//!     `game_engine_flags: u8 @ 0x00`, `type: u8 @ 0x01` (`0..=35`, teleporters `13/14/15`,
//!     spawn `16`, respawn_zone `17`, objective `19`), `teleporter_passability: u8 @ 0x02`,
//!     `boundary_extents: [f32; 4] @ 0x04..0x14`, `boundary_shape: u8 @ 0x14`,
//!     `spawn_timer_type: u8 @ 0x15`, `default_spawn_time: i16 @ 0x18`,
//!     `default_abandon_time: u16 @ 0x1A`, `flags: u16 @ 0x1C`.
//!   - Scenario placement `multiplayer_data` (`0xB4` bytes in Halo 4, `0xB8` bytes in H2A MP)
//!     at verified per-group offsets (`scen + 0xC8`, `vehi + 0xBC`, `eqip + 0xA0`,
//!     `weap + 0xBC`, `mach + 0xD0`, `ctrl + 0xC8`, `bloc + 0xC4`; `bloc` list at
//!     `scnr + 0x638` / palette `scnr + 0x644`, H2A adds `+4` to placement strides):
//!     `megalo_labels: 4 × [u8; 32] @ 0x00..0x80`, `symmetry: u8 @ 0x80`,
//!     `game_engine_flags: u8 @ 0x81`, `owner_team: u8 @ 0x82`, `spawn_flags: u8 @ 0x83`,
//!     `min_count: u8 @ 0x84`, `max_count: i8 @ 0x85`, `teleporter_passability: u8 @ 0x86`,
//!     `teleporter_channel: u8 @ 0x87`, `remapping_policy: u8 @ 0x88`,
//!     `spawn_order: i8 @ 0x89`, `area_extents: [f32; 4] @ 0x8C..0x9C`,
//!     `area_shape: u8 @ 0x9C`, `spawn_time: i16 @ 0xA0`, `abandon_time: u16 @ 0xA2`,
//!     `location_name_sid: u32 @ 0xA4`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::detect::Game;
use crate::h2::Group;
use crate::h4::CacheFile as Gen4CacheFile;
use crate::ir::MpObjectFilterIr;
use crate::reach::CacheFile as ReachCacheFile;

/// Halo 3 / normalized multiplayer game-mode bitmask table (`0x1FF` = all 9 modes).
pub const H3_GAME_MODES: [(&str, u16); 9] = [
    ("Ctf", 1 << 0),
    ("Slayer", 1 << 1),
    ("Oddball", 1 << 2),
    ("King", 1 << 3),
    ("Juggernaut", 1 << 4),
    ("Territories", 1 << 5),
    ("Assault", 1 << 6),
    ("Vip", 1 << 7),
    ("Infection", 1 << 8),
];

const TELEPORTER_CHANNEL_NAMES: [&str; 26] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
    "kilo", "lima", "mike", "november", "oscar", "papa", "quebec", "romeo", "sierra", "tango",
    "uniform", "victor", "whiskey", "xray", "yankee", "zulu",
];

/// Decode a Halo 3 / normalized `game_flags` bitmask into mode names.
///
/// `0` or `0x1FF` (all 9 mode bits set) returns `["AllGames"]`.
pub fn decode_h3_game_modes(flags: u16) -> Vec<&'static str> {
    let masked = flags & 0x1FF;
    if masked == 0 || masked == 0x1FF {
        return vec!["AllGames"];
    }
    H3_GAME_MODES
        .iter()
        .filter_map(|&(name, bit)| (masked & bit != 0).then_some(name))
        .collect()
}

/// Encode mode names (case-insensitive) into a `game_flags` bitmask (`"AllGames"` -> `0`).
pub fn encode_h3_game_modes(modes: &[&str]) -> u16 {
    let mut mask = 0u16;
    for mode in modes {
        let low = mode.trim().to_ascii_lowercase();
        if low == "all" || low == "allgames" || low == "all_games" {
            return 0;
        }
        for &(name, bit) in &H3_GAME_MODES {
            if low == name.to_ascii_lowercase() {
                mask |= bit;
            }
        }
    }
    mask
}

/// Derive a normalized `game_flags` bitmask from Reach/Gen 4 Megalo object labels.
///
/// Negative/exclusion labels (`*_delete`, `no_*`, `race_delete`) do not set positive
/// mode bits; when no mode-specific label matches, returns `0` (`AllGames`).
pub fn megalo_labels_game_flags(labels: &[String]) -> u16 {
    let mut mask = 0u16;
    for raw in labels {
        let low = raw.trim().to_ascii_lowercase();
        if low.is_empty()
            || low.ends_with("_delete")
            || low.ends_with("_del")
            || low.starts_with("no_")
        {
            continue;
        }
        if low == "ctf" || low.starts_with("ctf_") {
            mask |= 1 << 0;
        }
        if low == "slayer" || low.contains("slayer") {
            mask |= 1 << 1;
        }
        if low == "oddball" || low.starts_with("oddball_") || low == "all_ball" {
            mask |= 1 << 2;
        }
        if low == "koth" || low.starts_with("koth_") {
            mask |= 1 << 3;
        }
        if low == "jugg" || low.starts_with("jugg") {
            mask |= 1 << 4;
        }
        if low == "terr_object" || low.starts_with("terr_") || low == "territories" {
            mask |= 1 << 5;
        }
        if low == "assault" || low.starts_with("as_") || low.starts_with("assault_") {
            mask |= 1 << 6;
        }
        if low == "vip" || low.starts_with("vip_") {
            mask |= 1 << 7;
        }
        if low == "infection" || low.starts_with("inf_") || low.starts_with("infection_") {
            mask |= 1 << 8;
        }
    }
    mask
}

/// Human-readable label for a placement symmetry value (`0=Both`, `1=Symmetric`, `2=Asymmetric`).
pub fn symmetry_name(symmetry: i32) -> &'static str {
    match symmetry {
        1 => "Symmetric",
        2 => "Asymmetric",
        _ => "Both",
    }
}

/// Human-readable label for a boundary `area_shape` enum (`0..=3`).
pub fn area_shape_name(shape: u8) -> &'static str {
    match shape {
        1 => "Sphere",
        2 => "Cylinder",
        3 => "Box",
        _ => "None",
    }
}

/// NATO phonetic teleporter channel name (`0 => "alpha"` .. `25 => "zulu"`).
pub fn teleporter_channel_name(channel: u8) -> &'static str {
    TELEPORTER_CHANNEL_NAMES
        .get(usize::from(channel))
        .copied()
        .unwrap_or("unknown")
}

/// Role of a placed multiplayer teleporter pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeleporterRole {
    TwoWay,
    Sender,
    Receiver,
}

impl TeleporterRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TwoWay => "two_way",
            Self::Sender => "sender",
            Self::Receiver => "receiver",
        }
    }
}

/// One placed teleporter endpoint participating in channel validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeleporterEndpoint {
    pub asset: String,
    pub role: TeleporterRole,
    pub channel: u8,
    pub team: u16,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
}

/// Paired teleporter channel descriptor emitted by [`validate_teleporter_channels`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeleporterPairDescriptor {
    pub channel: u8,
    pub channel_name: String,
    pub kind: String,
    pub endpoints: Vec<TeleporterEndpoint>,
    pub valid: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

/// Group teleporter endpoints by channel and validate two-way & sender->receiver pairing.
pub fn validate_teleporter_channels(
    endpoints: &[TeleporterEndpoint],
) -> (Vec<TeleporterPairDescriptor>, Vec<String>) {
    let mut by_channel: BTreeMap<u8, Vec<TeleporterEndpoint>> = BTreeMap::new();
    for ep in endpoints {
        by_channel.entry(ep.channel).or_default().push(ep.clone());
    }

    let mut pairs = Vec::with_capacity(by_channel.len());
    let mut warnings = Vec::new();
    for (channel, eps) in by_channel {
        let two_way_cnt = eps.iter().filter(|e| e.role == TeleporterRole::TwoWay).count();
        let sender_cnt = eps.iter().filter(|e| e.role == TeleporterRole::Sender).count();
        let receiver_cnt = eps.iter().filter(|e| e.role == TeleporterRole::Receiver).count();
        let ch_name = teleporter_channel_name(channel).to_string();

        let (kind, valid, issue) = if two_way_cnt > 0 && (sender_cnt > 0 || receiver_cnt > 0) {
            (
                "mixed",
                false,
                Some(format!(
                    "teleporter channel {channel} ({ch_name}) mixes {two_way_cnt} two-way and {sender_cnt}/{receiver_cnt} sender/receiver endpoints"
                )),
            )
        } else if two_way_cnt > 0 {
            if two_way_cnt >= 2 {
                ("two_way", true, None)
            } else {
                (
                    "two_way",
                    false,
                    Some(format!(
                        "teleporter channel {channel} ({ch_name}) has only {two_way_cnt} two-way endpoint; requires >= 2"
                    )),
                )
            }
        } else if sender_cnt > 0 && receiver_cnt > 0 {
            ("one_way", true, None)
        } else if sender_cnt > 0 {
            (
                "one_way",
                false,
                Some(format!(
                    "teleporter channel {channel} ({ch_name}) has {sender_cnt} sender(s) and 0 receivers"
                )),
            )
        } else {
            (
                "one_way",
                false,
                Some(format!(
                    "teleporter channel {channel} ({ch_name}) has {receiver_cnt} receiver(s) and 0 senders"
                )),
            )
        };

        if let Some(ref msg) = issue {
            warnings.push(msg.clone());
        }
        pairs.push(TeleporterPairDescriptor {
            channel,
            channel_name: ch_name,
            kind: kind.to_string(),
            endpoints: eps,
            valid,
            issue,
        });
    }
    (pairs, warnings)
}

/// Complete normalized multiplayer object properties decoded from a scenario placement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MpPlacementProps {
    pub group: String,
    pub asset: String,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: f32,
    pub role: String,
    pub object_type: u8,
    pub megalo_labels: Vec<String>,
    pub symmetry: i32,
    pub game_flags: u16,
    pub game_engine_flags: u8,
    pub team: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teleporter_channel: Option<u8>,
    pub teleporter_passability: u8,
    pub spawn_order: i8,
    pub min_count: u8,
    pub max_count: i8,
    pub spawn_flags: u8,
    pub spawn_time: i16,
    pub abandon_time: u16,
    pub area_shape: String,
    pub area_extents: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location_name: Option<String>,
}

impl MpPlacementProps {
    /// Convert into the cross-game [`MpObjectFilterIr`] record stored in `stage_ir.json`.
    pub fn to_ir(&self) -> MpObjectFilterIr {
        MpObjectFilterIr {
            asset: self.asset.clone(),
            role: self.role.clone(),
            symmetry: self.symmetry,
            game_flags: self.game_flags,
            team: self.team,
            teleporter_channel: self.teleporter_channel,
            spawn_order: self.spawn_order,
        }
    }

    /// Serialize into the normalized `placement.json` `"mp_filter"` JSON object.
    pub fn to_mp_filter_json(&self) -> Value {
        json!({
            "role": self.role,
            "object_type": self.object_type,
            "megalo_labels": self.megalo_labels,
            "symmetry": self.symmetry,
            "game_flags": self.game_flags,
            "game_modes": decode_h3_game_modes(self.game_flags),
            "game_engine_flags": self.game_engine_flags,
            "team": self.team,
            "teleporter_channel": self.teleporter_channel,
            "teleporter_passability": self.teleporter_passability,
            "spawn_order": self.spawn_order,
            "min_count": self.min_count,
            "max_count": self.max_count,
            "spawn_flags": self.spawn_flags,
            "spawn_time": self.spawn_time,
            "abandon_time": self.abandon_time,
            "area_shape": self.area_shape,
            "area_extents": {
                "width": self.area_extents[0],
                "length": self.area_extents[1],
                "height": self.area_extents[2],
                "depth": self.area_extents[3],
            },
            "location_name": self.location_name,
        })
    }

    fn teleporter_endpoint(&self) -> Option<TeleporterEndpoint> {
        let role = match self.role.as_str() {
            "two_way" => TeleporterRole::TwoWay,
            "sender" => TeleporterRole::Sender,
            "receiver" => TeleporterRole::Receiver,
            _ => return None,
        };
        Some(TeleporterEndpoint {
            asset: self.asset.clone(),
            role,
            channel: self.teleporter_channel.unwrap_or(0),
            team: self.team,
            pos: self.pos,
            rot: self.rot,
        })
    }
}

/// Summary of decoded multiplayer placement properties and teleporter channels for a scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MpScenarioSummary {
    pub placements: Vec<MpPlacementProps>,
    pub filters: Vec<MpObjectFilterIr>,
    pub teleporter_pairs: Vec<TeleporterPairDescriptor>,
    pub warnings: Vec<String>,
}

impl MpScenarioSummary {
    /// Emit CE-compatible `TeleportFrom` / `TeleportTo` `netgame_flags` entries
    /// (with `mp_filter` attached) from decoded Reach / Gen 4 teleporters.
    pub fn teleporter_netgame_flags(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for p in &self.placements {
            let kinds: &[&str] = match p.role.as_str() {
                "two_way" => &["TeleportFrom", "TeleportTo"],
                "sender" => &["TeleportFrom"],
                "receiver" => &["TeleportTo"],
                _ => continue,
            };
            let Some(ch) = p.teleporter_channel else { continue };
            let mp = p.to_mp_filter_json();
            for &ty in kinds {
                out.push(json!({
                    "type": ty,
                    "pos": p.pos,
                    "facing": p.rot[0],
                    "channel": u16::from(ch),
                    "team_index": u16::from(ch),
                    "source": p.asset,
                    "mp_filter": mp,
                }));
            }
        }
        out
    }

    /// Emit CE-compatible `netgame_flags` for teleporters plus Megalo/Forge
    /// multiplayer objectives (`CtfFlag`, `OddballSpawn`, 4-corner `HillFlag`,
    /// and ordered `RaceTrack`), setting both `"team"` (`gen_ce_level.py`
    /// objective contract) and `"team_index"`.
    pub fn all_netgame_flags(&self) -> Vec<Value> {
        let mut out = self.teleporter_netgame_flags();
        let make_flag = |ty: &str, p: &MpPlacementProps, team: u16, pos: [f32; 3]| {
            json!({
                "type": ty,
                "pos": pos,
                "facing": p.rot[0],
                "team": team,
                "team_index": team,
                "source": p.asset,
                "mp_filter": p.to_mp_filter_json(),
            })
        };

        for team in [0u16, 1u16] {
            let chosen = self
                .placements
                .iter()
                .find(|p| p.role == "flag" && p.team == team)
                .or_else(|| {
                    self.placements
                        .iter()
                        .find(|p| p.role == "flag_return" && p.team == team)
                });
            if let Some(p) = chosen {
                out.push(make_flag("CtfFlag", p, team, p.pos));
            }
        }

        for p in &self.placements {
            if p.role == "oddball" {
                out.push(make_flag("OddballSpawn", p, p.team, p.pos));
            }
        }

        let mut hill_idx = 0u16;
        for p in &self.placements {
            if p.role != "hill" {
                continue;
            }
            if hill_idx >= 8 {
                break;
            }
            let hw = if p.area_extents[0].is_finite() && p.area_extents[0] > 0.1 {
                p.area_extents[0]
            } else {
                1.5
            };
            let hl = if p.area_extents[1].is_finite() && p.area_extents[1] > 0.1 {
                p.area_extents[1]
            } else {
                hw
            };
            let (s, c) = p.rot[0].sin_cos();
            for &(lx, ly) in &[(hw, hl), (-hw, hl), (-hw, -hl), (hw, -hl)] {
                let corner = [p.pos[0] + lx * c - ly * s, p.pos[1] + lx * s + ly * c, p.pos[2]];
                out.push(make_flag("HillFlag", p, hill_idx, corner));
            }
            hill_idx += 1;
        }

        let mut race_pts: Vec<(i8, usize, &MpPlacementProps)> = self
            .placements
            .iter()
            .enumerate()
            .filter(|(_, p)| p.role == "race")
            .map(|(idx, p)| (p.spawn_order, idx, p))
            .collect();
        race_pts.sort_by_key(|&(order, idx, _)| (order, idx));
        for (i, &(_, _, p)) in race_pts.iter().enumerate() {
            out.push(make_flag("RaceTrack", p, i as u16, p.pos));
        }

        out
    }
}

fn u8_at(b: &[u8], off: usize) -> Option<u8> {
    b.get(off).copied()
}

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn i16_at(b: &[u8], off: usize) -> Option<i16> {
    u16_at(b, off).map(|v| v as i16)
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i32_at(b: &[u8], off: usize) -> Option<i32> {
    u32_at(b, off).map(|v| v as i32)
}

fn f32_at(b: &[u8], off: usize) -> Option<f32> {
    u32_at(b, off).map(f32::from_bits)
}

fn fixed_cstr(b: &[u8], off: usize, max: usize) -> String {
    let Some(slice) = b.get(off..off.saturating_add(max).min(b.len())) else {
        return String::new();
    };
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn finite3(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite() && c.abs() < 1.0e5)
}

fn clean_extents(v: [f32; 4]) -> [f32; 4] {
    v.map(|x| if x.is_finite() { x } else { 0.0 })
}

fn normalize_team(raw: u8) -> u16 {
    if raw <= 8 {
        u16::from(raw)
    } else {
        8
    }
}

fn role_from_megalo_labels(labels: &[String]) -> Option<&'static str> {
    for raw in labels {
        let low = raw.trim().to_ascii_lowercase();
        if low.is_empty() || low.ends_with("_delete") || low.ends_with("_del") {
            continue;
        }
        if low == "as_bomb" || low == "assault_bomb" {
            return Some("bomb");
        }
        if low == "as_goal" || low == "assault_goal" {
            return Some("bomb_goal");
        }
        if low == "ctf_flag_return" || low == "mon_ctf_flag_return" || low == "flag_return" {
            return Some("flag_return");
        }
        if low == "ctf_flag" || low == "ctf_flag_spawn" {
            return Some("flag");
        }
        if low == "koth_hill" || low == "_hill" {
            return Some("hill");
        }
        if low == "terr_object" || low == "territory" {
            return Some("territory");
        }
        if low == "oddball_ball" || low == "all_ball" {
            return Some("oddball");
        }
        if low == "inf_haven" {
            return Some("infection");
        }
        if low == "vip_zone" || low == "vip_goal" {
            return Some("vip");
        }
        if low == "race_flag" || low == "race_checkpoint" {
            return Some("race");
        }
    }
    None
}

fn default_group_role(group: &str) -> &'static str {
    match group {
        "bloc" => "crate",
        "mach" => "machine",
        "ctrl" => "control",
        "vehi" => "vehicle",
        "weap" => "weapon",
        "eqip" => "equipment",
        _ => "scenery",
    }
}

fn reach_role(object_type: u8, labels: &[String], group: &str) -> String {
    match object_type {
        1 => "weapon".into(),
        2 => "grenade".into(),
        3 => "projectile".into(),
        4 => "powerup".into(),
        5 => "equipment".into(),
        6 => "ammo_pack".into(),
        7 => "land_vehicle".into(),
        8 => "heavy_vehicle".into(),
        9 => "flying_vehicle".into(),
        10 => "turret".into(),
        11 => "device".into(),
        12 => "two_way".into(),
        13 => "sender".into(),
        14 => "receiver".into(),
        15 => "spawn".into(),
        16 => "respawn_zone".into(),
        17 => role_from_megalo_labels(labels)
            .unwrap_or("secondary_objective")
            .into(),
        18 => role_from_megalo_labels(labels)
            .unwrap_or("primary_objective")
            .into(),
        19 => "named_location".into(),
        20 => "danger_zone".into(),
        21..=24 => "fireteam_respawn_zone".into(),
        25 => "safe_volume".into(),
        26 => "kill_volume".into(),
        27 => "camera".into(),
        _ => role_from_megalo_labels(labels)
            .unwrap_or_else(|| default_group_role(group))
            .into(),
    }
}

fn gen4_role(object_type: u8, labels: &[String], group: &str) -> String {
    match object_type {
        1 => "weapon".into(),
        2 => "grenade".into(),
        3 => "projectile".into(),
        4 => "powerup".into(),
        5 => "equipment".into(),
        6 => "ammo_pack".into(),
        7 => "land_vehicle".into(),
        8 => "heavy_vehicle".into(),
        9 => "flying_vehicle".into(),
        10 => "turret".into(),
        11 => "device".into(),
        13 => "two_way".into(),
        14 => "sender".into(),
        15 => "receiver".into(),
        16 => "spawn".into(),
        17 => "respawn_zone".into(),
        18 => role_from_megalo_labels(labels)
            .unwrap_or("secondary_objective")
            .into(),
        19 => role_from_megalo_labels(labels)
            .unwrap_or("primary_objective")
            .into(),
        20 => "named_location".into(),
        21 => "danger_zone".into(),
        26 => "safe_volume".into(),
        27 => "kill_volume".into(),
        28 => "camera".into(),
        30 | 32..=35 => "ordnance_drop".into(),
        31 => "trait_zone".into(),
        _ => role_from_megalo_labels(labels)
            .unwrap_or_else(|| default_group_role(group))
            .into(),
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct TagMpDefaults {
    game_engine_flags: u8,
    object_type: u8,
    teleporter_passability: u8,
    boundary_extents: [f32; 4],
    boundary_shape: u8,
    default_spawn_time: i16,
    default_abandon_time: u16,
}

fn read_reach_tag_mp(map: &ReachCacheFile, obj_datum: u32) -> Option<TagMpDefaults> {
    let off = map.entry(obj_datum)?.offset?;
    let (cnt, at) = map.block(off.checked_add(0x140)?, 0x3C);
    if cnt == 0 {
        return None;
    }
    let b = map.data.get(at..at.checked_add(0x3C)?)?;
    Some(TagMpDefaults {
        game_engine_flags: b[0x00],
        object_type: b[0x01],
        teleporter_passability: b[0x02],
        boundary_extents: clean_extents([
            f32_at(b, 0x04).unwrap_or(0.0),
            f32_at(b, 0x08).unwrap_or(0.0),
            f32_at(b, 0x0C).unwrap_or(0.0),
            f32_at(b, 0x10).unwrap_or(0.0),
        ]),
        boundary_shape: b[0x14],
        default_spawn_time: i16_at(b, 0x16).unwrap_or(0),
        default_abandon_time: u16_at(b, 0x18).unwrap_or(0),
    })
}

fn read_gen4_tag_mp(map: &Gen4CacheFile, obj_datum: u32) -> Option<TagMpDefaults> {
    let off = map.tag_offset(obj_datum)?;
    let (cnt, at) = map.block_checked(off.checked_add(0x154)?, 0x48)?;
    if cnt == 0 {
        return None;
    }
    let b = map.slice(at, 0x48)?;
    Some(TagMpDefaults {
        game_engine_flags: b[0x00],
        object_type: b[0x01],
        teleporter_passability: b[0x02],
        boundary_extents: clean_extents([
            f32_at(b, 0x04).unwrap_or(0.0),
            f32_at(b, 0x08).unwrap_or(0.0),
            f32_at(b, 0x0C).unwrap_or(0.0),
            f32_at(b, 0x10).unwrap_or(0.0),
        ]),
        boundary_shape: b[0x14],
        default_spawn_time: i16_at(b, 0x18).unwrap_or(0),
        default_abandon_time: u16_at(b, 0x1A).unwrap_or(0),
    })
}

/// Decode all placed objects' multiplayer properties from an MCC Halo: Reach cache.
pub fn read_reach_mp_props(map: &ReachCacheFile) -> Vec<MpPlacementProps> {
    let Some(scnr) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };
    const BLOCKS: &[(&str, usize, usize, usize)] = &[
        ("scen", 0x0FC, 0xDC, 0x108),
        ("vehi", 0x12C, 0xD0, 0x138),
        ("eqip", 0x144, 0xB4, 0x150),
        ("weap", 0x15C, 0xD0, 0x168),
        ("mach", 0x180, 0xE4, 0x18C),
        ("ctrl", 0x1B0, 0xDC, 0x1BC),
        ("bloc", 0x600, 0xD8, 0x60C),
    ];

    let mut out = Vec::new();
    for &(group, list_off, stride, pal_off) in BLOCKS {
        let (pn, pat) = map.block(scnr.saturating_add(pal_off), 0x20);
        let palette: Vec<Option<(u32, String, Option<TagMpDefaults>)>> = (0..pn)
            .map(|i| {
                let (_, d) = map.tagref(pat + i * 0x20)?;
                let name = map.entry(d)?.name.clone();
                let defs = read_reach_tag_mp(map, d);
                Some((d, name, defs))
            })
            .collect();

        let (n, at) = map.block(scnr.saturating_add(list_off), stride);
        let mp_off = stride - 0x58;
        for i in 0..n {
            let e = at + i * stride;
            let Ok(pi) = usize::try_from(i16_at(&map.data, e).unwrap_or(-1)) else {
                continue;
            };
            let Some(Some((_, asset, tag_def))) = palette.get(pi) else {
                continue;
            };
            if asset.is_empty() {
                continue;
            }
            let pos = [
                f32_at(&map.data, e + 0x08).unwrap_or(0.0),
                f32_at(&map.data, e + 0x0C).unwrap_or(0.0),
                f32_at(&map.data, e + 0x10).unwrap_or(0.0),
            ];
            let rot = [
                f32_at(&map.data, e + 0x14).unwrap_or(0.0),
                f32_at(&map.data, e + 0x18).unwrap_or(0.0),
                f32_at(&map.data, e + 0x1C).unwrap_or(0.0),
            ];
            if !finite3(pos) || !finite3(rot) {
                continue;
            }
            let raw_scale = f32_at(&map.data, e + 0x20).unwrap_or(1.0);
            let scale = if raw_scale.is_finite() && raw_scale > 0.01 && raw_scale < 100.0 {
                raw_scale
            } else {
                1.0
            };

            let Some(mp) = map.data.get(e + mp_off..e + stride) else {
                continue;
            };
            let def = tag_def.unwrap_or_default();
            let label = fixed_cstr(mp, 0x00, 32);
            let megalo_labels = if label.is_empty() {
                Vec::new()
            } else {
                vec![label]
            };
            let symmetry = i32_at(mp, 0x20).unwrap_or(0);
            let ge_flags = if mp[0x24] != 0 {
                mp[0x24]
            } else {
                def.game_engine_flags
            };
            let team = normalize_team(mp[0x25]);
            let spawn_order = mp[0x28] as i8;
            let min_count = mp[0x29];
            let max_count = mp[0x2A] as i8;
            let spawn_flags = mp[0x2B];
            let own_spawn_time = i16_at(mp, 0x2C).unwrap_or(0);
            let spawn_time = if own_spawn_time != 0 {
                own_spawn_time
            } else {
                def.default_spawn_time
            };
            let own_abandon = u16_at(mp, 0x2E).unwrap_or(0);
            let abandon_time = if own_abandon != 0 {
                own_abandon
            } else {
                def.default_abandon_time
            };
            let own_extents = clean_extents([
                f32_at(mp, 0x30).unwrap_or(0.0),
                f32_at(mp, 0x34).unwrap_or(0.0),
                f32_at(mp, 0x38).unwrap_or(0.0),
                f32_at(mp, 0x3C).unwrap_or(0.0),
            ]);
            let own_shape = mp[0x40];
            let (area_shape, area_extents) =
                if own_shape != 0 || own_extents.iter().any(|&v| v != 0.0) {
                    (own_shape, own_extents)
                } else {
                    (def.boundary_shape, def.boundary_extents)
                };
            let is_teleporter = matches!(def.object_type, 12..=14);
            let teleporter_channel = is_teleporter.then_some(mp[0x42]);
            let teleporter_passability = if mp[0x43] != 0 {
                mp[0x43]
            } else {
                def.teleporter_passability
            };
            let loc_sid = u32_at(mp, 0x44).unwrap_or(0);
            let loc = if loc_sid != 0 && loc_sid != u32::MAX {
                let s = map.string(loc_sid);
                (!s.is_empty()).then(|| s.to_string())
            } else {
                None
            };

            let role = reach_role(def.object_type, &megalo_labels, group);
            let game_flags = megalo_labels_game_flags(&megalo_labels);

            out.push(MpPlacementProps {
                group: group.to_string(),
                asset: asset.clone(),
                pos,
                rot,
                scale,
                role,
                object_type: def.object_type,
                megalo_labels,
                symmetry,
                game_flags,
                game_engine_flags: ge_flags,
                team,
                teleporter_channel,
                teleporter_passability,
                spawn_order,
                min_count,
                max_count,
                spawn_flags,
                spawn_time,
                abandon_time,
                area_shape: area_shape_name(area_shape).to_string(),
                area_extents,
                location_name: loc,
            });
        }
    }
    out
}

/// Decode all placed objects' multiplayer properties from a Gen 4 (`Halo 4` / `H2A MP`) cache.
pub fn read_gen4_mp_props(map: &Gen4CacheFile) -> Vec<MpPlacementProps> {
    let Some(scnr) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) else {
        return Vec::new();
    };
    let delta: usize = match map.game {
        Game::Halo2Anniversary => 4,
        _ => 0,
    };
    let blocks: [(&str, usize, usize, usize, usize); 7] = [
        ("scen", 0x150, 0x17C + delta, 0x15C, 0xC8),
        ("vehi", 0x180, 0x180 + delta, 0x18C, 0xBC),
        ("eqip", 0x198, 0x154 + delta, 0x1A4, 0xA0),
        ("weap", 0x1B0, 0x170 + delta, 0x1BC, 0xBC),
        ("mach", 0x1D4, 0x184 + delta, 0x1E0, 0xD0),
        ("ctrl", 0x204, 0x17C + delta, 0x210, 0xC8),
        ("bloc", 0x638, 0x178 + delta, 0x644, 0xC4),
    ];

    let mut out = Vec::new();
    for (group, list_off, stride, pal_off, mp_off) in blocks {
        let Some((pn, pat)) = map.block_checked(scnr.saturating_add(pal_off), 0x10) else {
            continue;
        };
        let palette: Vec<Option<(u32, String, Option<TagMpDefaults>)>> = (0..pn)
            .map(|i| {
                let (_, d) = map.tagref(pat + i * 0x10)?;
                let name = map.tag_name(d).to_string();
                (!name.is_empty()).then(|| (d, name, read_gen4_tag_mp(map, d)))
            })
            .collect();

        let Some((n, at)) = map.block_checked(scnr.saturating_add(list_off), stride) else {
            continue;
        };
        for i in 0..n {
            let e = at + i * stride;
            let Ok(pi) = usize::try_from(i16_at(&map.data, e).unwrap_or(-1)) else {
                continue;
            };
            let Some(Some((_, asset, tag_def))) = palette.get(pi) else {
                continue;
            };
            let pos = [
                f32_at(&map.data, e + 0x08).unwrap_or(0.0),
                f32_at(&map.data, e + 0x0C).unwrap_or(0.0),
                f32_at(&map.data, e + 0x10).unwrap_or(0.0),
            ];
            let rot = [
                f32_at(&map.data, e + 0x14).unwrap_or(0.0),
                f32_at(&map.data, e + 0x18).unwrap_or(0.0),
                f32_at(&map.data, e + 0x1C).unwrap_or(0.0),
            ];
            if !finite3(pos) || !finite3(rot) {
                continue;
            }
            let raw_scale = f32_at(&map.data, e + 0x20).unwrap_or(1.0);
            let scale = if raw_scale.is_finite() && raw_scale > 0.01 && raw_scale < 100.0 {
                raw_scale
            } else {
                1.0
            };

            let Some(mp) = map.slice(e + mp_off, 0xB4) else {
                continue;
            };
            let def = tag_def.unwrap_or_default();
            let megalo_labels: Vec<String> = (0..4)
                .map(|k| fixed_cstr(mp, k * 32, 32))
                .filter(|s| !s.is_empty())
                .collect();
            let symmetry = i32::from(u8_at(mp, 0x80).unwrap_or(0));
            let ge_flags = if mp[0x81] != 0 {
                mp[0x81]
            } else {
                def.game_engine_flags
            };
            let team = normalize_team(mp[0x82]);
            let spawn_flags = mp[0x83];
            let min_count = mp[0x84];
            let max_count = mp[0x85] as i8;
            let teleporter_passability = if mp[0x86] != 0 {
                mp[0x86]
            } else {
                def.teleporter_passability
            };
            let is_teleporter = matches!(def.object_type, 13..=15);
            let teleporter_channel = is_teleporter.then_some(mp[0x87]);
            let spawn_order = mp[0x89] as i8;
            let own_extents = clean_extents([
                f32_at(mp, 0x8C).unwrap_or(0.0),
                f32_at(mp, 0x90).unwrap_or(0.0),
                f32_at(mp, 0x94).unwrap_or(0.0),
                f32_at(mp, 0x98).unwrap_or(0.0),
            ]);
            let own_shape = mp[0x9C];
            let (area_shape, area_extents) =
                if own_shape != 0 || own_extents.iter().any(|&v| v != 0.0) {
                    (own_shape, own_extents)
                } else {
                    (def.boundary_shape, def.boundary_extents)
                };
            let own_spawn_time = i16_at(mp, 0xA0).unwrap_or(0);
            let spawn_time = if own_spawn_time != 0 {
                own_spawn_time
            } else {
                def.default_spawn_time
            };
            let own_abandon = u16_at(mp, 0xA2).unwrap_or(0);
            let abandon_time = if own_abandon != 0 {
                own_abandon
            } else {
                def.default_abandon_time
            };
            let loc_sid = u32_at(mp, 0xA4).unwrap_or(0);
            let location_name = map.string_id(loc_sid).filter(|s| !s.is_empty());

            let role = gen4_role(def.object_type, &megalo_labels, group);
            let game_flags = megalo_labels_game_flags(&megalo_labels);

            out.push(MpPlacementProps {
                group: group.to_string(),
                asset: asset.clone(),
                pos,
                rot,
                scale,
                role,
                object_type: def.object_type,
                megalo_labels,
                symmetry,
                game_flags,
                game_engine_flags: ge_flags,
                team,
                teleporter_channel,
                teleporter_passability,
                spawn_order,
                min_count,
                max_count,
                spawn_flags,
                spawn_time,
                abandon_time,
                area_shape: area_shape_name(area_shape).to_string(),
                area_extents,
                location_name,
            });
        }
    }
    out
}

fn summarize(placements: Vec<MpPlacementProps>) -> MpScenarioSummary {
    let filters = placements.iter().map(MpPlacementProps::to_ir).collect();
    let endpoints: Vec<TeleporterEndpoint> = placements
        .iter()
        .filter_map(MpPlacementProps::teleporter_endpoint)
        .collect();
    let (teleporter_pairs, warnings) = validate_teleporter_channels(&endpoints);
    MpScenarioSummary {
        placements,
        filters,
        teleporter_pairs,
        warnings,
    }
}

/// Extract normalized [`MpObjectFilterIr`] records from an MCC Halo: Reach cache.
pub fn extract_reach_mp_filters(map: &ReachCacheFile) -> Vec<MpObjectFilterIr> {
    read_reach_mp_props(map)
        .iter()
        .map(MpPlacementProps::to_ir)
        .collect()
}

/// Extract normalized [`MpObjectFilterIr`] records from a Gen 4 (`Halo 4` / `H2A MP`) cache.
pub fn extract_gen4_mp_filters(map: &Gen4CacheFile) -> Vec<MpObjectFilterIr> {
    read_gen4_mp_props(map)
        .iter()
        .map(MpPlacementProps::to_ir)
        .collect()
}

/// Full Reach multiplayer object property + teleporter pairing summary.
pub fn reach_mp_summary(map: &ReachCacheFile) -> MpScenarioSummary {
    summarize(read_reach_mp_props(map))
}

/// Full Gen 4 (`Halo 4` / `H2A MP`) multiplayer object property + teleporter pairing summary.
pub fn gen4_mp_summary(map: &Gen4CacheFile) -> MpScenarioSummary {
    summarize(read_gen4_mp_props(map))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mode_bitmask_roundtrips_and_decodes_all_games() {
        assert_eq!(decode_h3_game_modes(0), vec!["AllGames"]);
        assert_eq!(decode_h3_game_modes(0x1FF), vec!["AllGames"]);
        assert_eq!(
            decode_h3_game_modes(0x155),
            vec!["Ctf", "Oddball", "Juggernaut", "Assault", "Infection"]
        );
        assert_eq!(
            encode_h3_game_modes(&["ctf", "Slayer", "Infection"]),
            (1 << 0) | (1 << 1) | (1 << 8)
        );
        assert_eq!(encode_h3_game_modes(&["AllGames"]), 0);
    }

    #[test]
    fn megalo_labels_map_positive_modes_and_skip_delete_labels() {
        let labels = vec![
            "ctf_flag_return".to_string(),
            "race_delete".to_string(),
            "koth_hill".to_string(),
            "infection_delete".to_string(),
        ];
        assert_eq!(megalo_labels_game_flags(&labels), (1 << 0) | (1 << 3));
        assert_eq!(
            megalo_labels_game_flags(&["team_only".into(), "ctf_delete".into()]),
            0
        );
    }

    #[test]
    fn teleporter_validation_detects_paired_and_broken_channels() {
        let ep = |role: TeleporterRole, channel: u8| TeleporterEndpoint {
            asset: "teleporter".into(),
            role,
            channel,
            team: 8,
            pos: [0.0, 0.0, 0.0],
            rot: [0.0, 0.0, 0.0],
        };
        let (pairs, warnings) = validate_teleporter_channels(&[
            ep(TeleporterRole::TwoWay, 25),
            ep(TeleporterRole::TwoWay, 25),
            ep(TeleporterRole::Sender, 0),
            ep(TeleporterRole::Receiver, 0),
            ep(TeleporterRole::Sender, 1),
            ep(TeleporterRole::TwoWay, 2),
        ]);
        assert_eq!(pairs.len(), 4);
        assert!(pairs.iter().find(|p| p.channel == 0).unwrap().valid);
        assert!(pairs.iter().find(|p| p.channel == 25).unwrap().valid);
        assert!(!pairs.iter().find(|p| p.channel == 1).unwrap().valid);
        assert!(!pairs.iter().find(|p| p.channel == 2).unwrap().valid);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn all_netgame_flags_emits_ctf_oddball_hill_race_and_teleporters() {
        let mk = |role: &str, team: u16, pos: [f32; 3], spawn_order: i8, ch: Option<u8>| MpPlacementProps {
            group: "bloc".into(),
            asset: role.into(),
            pos,
            rot: [0.0, 0.0, 0.0],
            scale: 1.0,
            role: role.into(),
            object_type: 19,
            megalo_labels: vec![role.into()],
            symmetry: 0,
            game_flags: 0,
            game_engine_flags: 0,
            team,
            teleporter_channel: ch,
            teleporter_passability: 0,
            spawn_order,
            min_count: 0,
            max_count: 0,
            spawn_flags: 0,
            spawn_time: 0,
            abandon_time: 0,
            area_shape: "box".into(),
            area_extents: [2.0, 3.0, 1.0, 0.0],
            location_name: None,
        };
        let summary = summarize(vec![
            mk("two_way", 8, [0.0, 0.0, 0.0], 0, Some(0)),
            mk("flag", 0, [10.0, 0.0, 0.0], 0, None),
            mk("flag_return", 1, [-10.0, 0.0, 0.0], 0, None),
            mk("oddball", 8, [0.0, 5.0, 0.0], 0, None),
            mk("hill", 8, [1.0, 2.0, 0.0], 0, None),
            mk("race", 8, [20.0, 0.0, 0.0], 2, None),
            mk("race", 8, [15.0, 0.0, 0.0], 1, None),
        ]);
        let flags = summary.all_netgame_flags();
        let count_ty = |t: &str| flags.iter().filter(|f| f["type"].as_str() == Some(t)).count();
        assert_eq!(count_ty("TeleportFrom"), 1);
        assert_eq!(count_ty("TeleportTo"), 1);
        let tp_from = flags.iter().find(|f| f["type"].as_str() == Some("TeleportFrom")).unwrap();
        assert_eq!(tp_from["channel"].as_u64(), Some(0));
        assert_eq!(tp_from["team_index"].as_u64(), Some(0));
        assert_eq!(count_ty("CtfFlag"), 2);
        assert_eq!(count_ty("OddballSpawn"), 1);
        assert_eq!(count_ty("HillFlag"), 4);
        assert_eq!(count_ty("RaceTrack"), 2);
        let ctf_teams: Vec<u64> = flags
            .iter()
            .filter(|f| f["type"].as_str() == Some("CtfFlag"))
            .map(|f| f["team"].as_u64().unwrap())
            .collect();
        assert_eq!(ctf_teams, vec![0, 1]);
        let first_race = flags.iter().find(|f| f["type"].as_str() == Some("RaceTrack")).unwrap();
        assert_eq!(first_race["pos"][0].as_f64().unwrap(), 15.0);
        assert_eq!(first_race["team"].as_u64().unwrap(), 0);
    }
}
