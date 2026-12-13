//! Clean-room CU4 `.film` binary container, Bob Jenkins `lookup3` gamestate
//! hash (`dll+0x2f0d10`), `c_simulation_update` (`0x510ca0`/`0x511170`),
//! `player_action` (`0x50fca0`/`0x5122c0`/`0x27b470`), and `c_simulation_queue`
//! (`0x500858`) codecs.
//!
//! Every offset, chunk tag, bit width, and quantization constant is derived
//! from static analysis of `HaloSimulation_tag_release.dll` (CU4) and
//! implemented without proprietary binaries or runtime dependencies.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::theater::film::{
    GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET, GAME_OPTIONS_SAVED_FILM_MODE_OFFSET,
    SAVED_FILM_GAME_OPTIONS_BYTES, SAVED_FILM_GAME_OPTIONS_OFFSET, SAVED_FILM_HEADER_BYTES,
};
use crate::{Result, SimError};

/// BLF envelope FourCC chunks present at fixed offsets inside CU4 `.film` headers.
pub const CHUNK_BLF: &[u8; 4] = b"_blf";
pub const CHUNK_CHDR: &[u8; 4] = b"chdr";
pub const CHUNK_ATHR: &[u8; 4] = b"athr";
pub const CHUNK_FLMH: &[u8; 4] = b"flmh";
pub const CHUNK_SSIG: &[u8; 4] = b"ssig";
pub const CHUNK_FLMD: &[u8; 4] = b"flmd";
pub const CHUNK_EOF: &[u8; 4] = b"_eof";

/// Exact byte offsets of BLF envelope chunks inside the `0x1f9b8`-byte CU4 `.film` header.
pub const OFFSET_BLF: usize = 0x0000;
pub const OFFSET_CHDR: usize = 0x0030;
pub const OFFSET_ATHR: usize = 0x02f0;
pub const OFFSET_FLMH: usize = 0x0340;
pub const OFFSET_SSIG: usize = 0x1f970;
pub const OFFSET_FLMD: usize = 0x1f9a8;

/// Maximum number of embedded chapter markers inside `flmh` (`0x0464..0x08e4`).
pub const MAX_FLMH_MARKERS: usize = 32;
/// Fixed stride of one `flmh` marker slot (`0x24` bytes).
pub const FLMH_MARKER_STRIDE: usize = 0x24;

/// Maximum single `SimulationUpdate` record payload accepted by `0x385b60` (`64 KiB`).
pub const MAX_SIM_UPDATE_BYTES: usize = 0x10000;
/// Maximum queued elements per `c_simulation_queue` (`0x511b77`, `4,096`).
pub const MAX_QUEUE_ELEMENTS: usize = 0x1000;
/// Maximum tracked byte budget per `c_simulation_queue` (`0x511b83`, `128 KiB`).
pub const MAX_QUEUE_BYTES: usize = 0x20000;
/// Per-element runtime header overhead counted in queue `total_size` (`0x511cae` / `0x511e94`).
pub const QUEUE_ELEMENT_HEADER_OVERHEAD: usize = 0x18;

/// Size of the `GamestateHeader` (`type == 1`) descriptor payload (`0x386ea1`).
pub const GAMESTATE_HEADER_RECORD_BYTES: usize = 0x0c;
/// Size of the `GamestateFooter` (`type == 2`) descriptor payload (`0x386f36`).
pub const GAMESTATE_FOOTER_RECORD_BYTES: usize = 0x1c;
/// Initializer constant passed to [`jenkins_hashlittle`] by `0x386eb9` / `0x385d90`.
pub const GAMESTATE_HASH_INITVAL: u32 = 0xffff_ffff;

/// Fixed-point 13-bit yaw step `(2 * PI) / 8192` (`dll+0x8f25d8`).
pub const YAW_13BIT_STEP: f32 = f32::from_bits(0x3a49_0fdb);
/// Fixed-point 12-bit pitch step `(2 * PI) / 4096` (`dll+0x8f2614`).
pub const PITCH_12BIT_STEP: f32 = f32::from_bits(0x3ac9_0fdb);
/// Fixed-point 12-bit pitch offset `-PI + step/2` (`dll+0x8f318c`).
pub const PITCH_12BIT_OFFSET: f32 = f32::from_bits(0xc049_034a);
/// Fixed-point 5-bit throttle interior step `2.0 / 29.0` (`dll+0x8f2754`).
pub const THROTTLE_5BIT_STEP: f32 = f32::from_bits(0x3d8d_3dcb);
/// Fixed-point 5-bit throttle interior offset `-28.0 / 29.0` (`dll+0x8f3110`).
pub const THROTTLE_5BIT_OFFSET: f32 = f32::from_bits(0xbf77_2c23);
/// Fixed-point 5-bit unsigned unit step `1.0 / 30.0` (`dll+0x8f2700`).
pub const UNIT_5BIT_STEP: f32 = f32::from_bits(0x3d08_8889);
/// Fixed-point 5-bit look velocity step `2.0 / 31.0` (`dll+0x8f2740`).
pub const LOOK_VEL_5BIT_STEP: f32 = f32::from_bits(0x3d84_2108);
/// Fixed-point 5-bit look velocity offset `-30.0 / 31.0` (`dll+0x8f3118`).
pub const LOOK_VEL_5BIT_OFFSET: f32 = f32::from_bits(0xbf77_bdf0);

/// Clean-room bit positions inside `PlayerAction::control_flags` (51-bit wire field,
/// width `[traced]` in `0x50fdbf`, bit assignments `[inferred]` for clean-room sim).
pub mod player_control_flag {
    pub const JUMP: u64 = 1 << 0;
    pub const CROUCH: u64 = 1 << 1;
    pub const FIRE_PRIMARY: u64 = 1 << 2;
    pub const FIRE_SECONDARY: u64 = 1 << 3;
    pub const MELEE: u64 = 1 << 4;
    pub const GRENADE: u64 = 1 << 5;
    pub const RELOAD: u64 = 1 << 6;
    pub const EQUIPMENT: u64 = 1 << 7;
    pub const ACTION: u64 = 1 << 8;
    pub const MASK_51BIT: u64 = (1u64 << 51) - 1;
}

/// Computes Bob Jenkins `lookup3::hashlittle` matching CU4 `dll+0x2f0d10`.
///
/// CU4 `.film` files hash each `GamestateHeader` payload with `initval = 0xffff_ffff`.
pub fn jenkins_hashlittle(data: &[u8], initval: u32) -> u32 {
    let mut a = 0xdead_beefu32
        .wrapping_add(data.len() as u32)
        .wrapping_add(initval);
    let mut b = a;
    let mut c = a;

    let mut rem = data;
    while rem.len() > 12 {
        let (chunk, rest) = rem.split_at(12);
        rem = rest;

        let k0 = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let k1 = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let k2 = u32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);

        a = a.wrapping_add(k0);
        b = b.wrapping_add(k1);
        c = c.wrapping_add(k2);

        // Jenkins lookup3 mix(a, b, c)
        a = a.wrapping_sub(c);
        a ^= c.rotate_left(4);
        c = c.wrapping_add(b);
        b = b.wrapping_sub(a);
        b ^= a.rotate_left(6);
        a = a.wrapping_add(c);
        c = c.wrapping_sub(b);
        c ^= b.rotate_left(8);
        b = b.wrapping_add(a);
        a = a.wrapping_sub(c);
        a ^= c.rotate_left(16);
        c = c.wrapping_add(b);
        b = b.wrapping_sub(a);
        b ^= a.rotate_left(19);
        a = a.wrapping_add(c);
        c = c.wrapping_sub(b);
        c ^= b.rotate_left(4);
        b = b.wrapping_add(a);
    }

    if rem.is_empty() {
        return c;
    }

    let mut padded = [0u8; 12];
    padded[..rem.len()].copy_from_slice(rem);
    a = a.wrapping_add(u32::from_le_bytes([padded[0], padded[1], padded[2], padded[3]]));
    b = b.wrapping_add(u32::from_le_bytes([padded[4], padded[5], padded[6], padded[7]]));
    c = c.wrapping_add(u32::from_le_bytes([padded[8], padded[9], padded[10], padded[11]]));

    // Jenkins lookup3 final(a, b, c)
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(14));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(11));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(25));
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(16));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(4));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(14));
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(24));
    c
}

#[inline]
pub fn quantize_yaw_13(yaw_rad: f32) -> u32 {
    if !yaw_rad.is_finite() {
        return 0;
    }
    let wrapped = yaw_rad.rem_euclid(TAU);
    ((wrapped / YAW_13BIT_STEP) - 0.5)
        .round()
        .clamp(0.0, 8191.0) as u32
}

#[inline]
pub fn dequantize_yaw_13(raw: u32) -> f32 {
    ((raw & 0x1fff) as f32 + 0.5) * YAW_13BIT_STEP
}

#[inline]
pub fn quantize_pitch_12(pitch_rad: f32) -> u32 {
    if !pitch_rad.is_finite() {
        return 2048;
    }
    let clamped = pitch_rad.clamp(-PI, PI);
    ((clamped - PITCH_12BIT_OFFSET) / PITCH_12BIT_STEP)
        .round()
        .clamp(0.0, 4095.0) as u32
}

#[inline]
pub fn dequantize_pitch_12(raw: u32) -> f32 {
    ((raw & 0x0fff) as f32) * PITCH_12BIT_STEP + PITCH_12BIT_OFFSET
}

/// Decodes a 5-bit quantized throttle component (`0 -> -1.0`, `15 -> 0.0`, `30 -> +1.0`),
/// matching `dll+0x5122c0`.
#[inline]
pub fn dequantize_throttle_5(raw: u32) -> f32 {
    let v = raw & 0x1f;
    if v == 0 {
        -1.0
    } else if v >= 30 {
        1.0
    } else if v == 15 {
        0.0
    } else {
        ((v - 1) as f32) * THROTTLE_5BIT_STEP + THROTTLE_5BIT_OFFSET
    }
}

#[inline]
pub fn quantize_throttle_5(val: f32) -> u32 {
    if !val.is_finite() || val.abs() < 1e-4 {
        return 15;
    }
    let c = val.clamp(-1.0, 1.0);
    if c <= -0.999 {
        0
    } else if c >= 0.999 {
        30
    } else {
        (((c - THROTTLE_5BIT_OFFSET) / THROTTLE_5BIT_STEP).round() as i32 + 1).clamp(1, 29)
            as u32
    }
}

/// Decodes a 5-bit `[0.0, 1.0]` analog scalar (`0 -> 0.0`, `31 -> 1.0`), matching `0x50ff50` / `0x5123af`.
#[inline]
pub fn dequantize_unit_5(raw: u32) -> f32 {
    let v = raw & 0x1f;
    if v == 0 {
        0.0
    } else if v >= 31 {
        1.0
    } else {
        ((v - 1) as f32 + 0.5) * UNIT_5BIT_STEP
    }
}

#[inline]
pub fn quantize_unit_5(val: f32) -> u32 {
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    if val >= 1.0 {
        return 31;
    }
    (((val / UNIT_5BIT_STEP) - 0.5).round() as i32 + 1).clamp(1, 30) as u32
}

/// Decodes a 5-bit look velocity scalar (`15 -> 0.0`), matching `0x50feac`.
#[inline]
pub fn dequantize_look_vel_5(raw: u32) -> f32 {
    let v = raw & 0x1f;
    if v == 15 {
        0.0
    } else {
        (v as f32) * LOOK_VEL_5BIT_STEP + LOOK_VEL_5BIT_OFFSET
    }
}

#[inline]
pub fn quantize_look_vel_5(val: f32) -> u32 {
    if !val.is_finite() || val.abs() < 1e-4 {
        return 15;
    }
    ((val.clamp(-1.0, 1.0) - LOOK_VEL_5BIT_OFFSET) / LOOK_VEL_5BIT_STEP)
        .round()
        .clamp(0.0, 31.0) as u32
}

/// One `0x24`-byte marker entry embedded in `flmh` (`0x0464..0x08e4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilmMarker {
    pub slot_index: usize,
    pub enabled: bool,
    pub tick: u32,
    pub raw_bytes: Vec<u8>,
}

/// Decoded header telemetry from the fixed `0x1f9b8`-byte CU4 BLF `.film` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilmHeader {
    pub format_name: String,
    pub content_type: u8,
    pub chdr_file_length: u32,
    pub chdr_game_engine: u8,
    pub chdr_map_id: i32,
    pub duration_seconds: u32,
    pub build_name: String,
    pub flmh_state: u32,
    pub is_networked: bool,
    pub has_gamestate: bool,
    pub is_snippet: bool,
    pub session_id: String,
    pub start_epoch: u64,
    pub length_in_ticks: i32,
    pub snippet_start_tick: i32,
    pub marker_count: u32,
    pub markers: Vec<SavedFilmMarker>,
    pub game_mode: u8,
    pub game_simulation: u8,
    pub tick_rate: u16,
    pub options_map_id: i32,
    pub scenario_path: String,
    pub saved_film_mode: u8,
    pub saved_film_active: bool,
    pub game_engine: u32,
    pub flmd_stream_length: u32,
    #[serde(default)]
    pub header_players: Vec<SavedFilmPlayerInfo>,
}

/// Player identity & team metadata decoded from BLF header slot 0 or `SimulationQueueKind::PlayerConfiguration` (`9`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilmPlayerInfo {
    pub slot: u8,
    pub gamertag: String,
    pub display_name: Option<String>,
    pub service_tag: Option<String>,
    pub team: i8,
    pub xuid: u64,
    pub player_identifier: u64,
    pub machine_id: Option<[u8; 6]>,
    pub primary_color: Option<i8>,
    pub secondary_color: Option<i8>,
    pub tertiary_color: Option<i8>,
    pub is_bot_or_left: bool,
    pub first_seen_tick: u32,
    pub source: String,
}

impl SavedFilmPlayerInfo {
    /// Prefers `display_name` when `gamertag` is empty or `/dev/null` (CU4 offline/server builds).
    pub fn effective_name(&self) -> &str {
        if self.gamertag.is_empty() || self.gamertag == "/dev/null" {
            if let Some(dn) = self.display_name.as_deref().filter(|s| !s.is_empty()) {
                return dn;
            }
        }
        &self.gamertag
    }
}

impl Default for SavedFilmHeader {
    fn default() -> Self {
        Self {
            format_name: "reach saved film".into(),
            content_type: 3,
            chdr_file_length: SAVED_FILM_HEADER_BYTES as u32,
            chdr_game_engine: 3,
            chdr_map_id: 0,
            duration_seconds: 0,
            build_name: "CU4_CLEANROOM".into(),
            flmh_state: 0,
            is_networked: false,
            has_gamestate: false,
            is_snippet: false,
            session_id: "UNINIT_SESSIONID".into(),
            start_epoch: 0,
            length_in_ticks: 0,
            snippet_start_tick: -1,
            marker_count: 0,
            markers: Vec::new(),
            game_mode: 2,
            game_simulation: 2,
            tick_rate: 60,
            options_map_id: 0,
            scenario_path: "levels\\multi\\bloodgulch\\bloodgulch".into(),
            saved_film_mode: 3,
            saved_film_active: true,
            game_engine: 1,
            flmd_stream_length: 0x0c,
            header_players: Vec::new(),
        }
    }
}

fn read_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn write_cstr(dst: &mut [u8], s: &str) {
    dst.fill(0);
    let max_copy = dst.len().saturating_sub(1);
    let bytes = s.as_bytes();
    let n = bytes.len().min(max_copy);
    dst[..n].copy_from_slice(&bytes[..n]);
}

fn read_u32_le_at(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_i32_le_at(bytes: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_u64_le_at(bytes: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
        bytes[off + 4],
        bytes[off + 5],
        bytes[off + 6],
        bytes[off + 7],
    ])
}

fn read_utf16le_z(slice: &[u8]) -> String {
    let mut units = Vec::new();
    for pair in slice.chunks_exact(2) {
        let u = u16::from_le_bytes([pair[0], pair[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn parse_header_slot0_player(bytes: &[u8], go: usize) -> Vec<SavedFilmPlayerInfo> {
    let player_count = read_u32_le_at(bytes, go + 0x2d0);
    let slot_base = go + 0x2d8;
    if player_count == 0 || bytes.len() < slot_base + 0xa8 {
        return Vec::new();
    }
    let gamertag = read_utf16le_z(&bytes[slot_base + 0x18..slot_base + 0x38]);
    let display_raw = read_utf16le_z(&bytes[slot_base + 0x80..slot_base + 0xa0]);
    let service_raw = read_utf16le_z(&bytes[slot_base + 0x70..slot_base + 0x7a]);
    let xuid = read_u64_le_at(bytes, slot_base + 0x38);
    let player_identifier = read_u64_le_at(bytes, slot_base + 0x0a);
    let mut machine_id = [0u8; 6];
    machine_id.copy_from_slice(&bytes[slot_base + 0x04..slot_base + 0x0a]);
    let team = bytes[slot_base + 0xa0] as i8;
    if gamertag.is_empty() && display_raw.is_empty() && xuid == 0 && player_identifier == 0 {
        return Vec::new();
    }
    vec![SavedFilmPlayerInfo {
        slot: 0,
        gamertag: if gamertag.is_empty() {
            display_raw.clone()
        } else {
            gamertag
        },
        display_name: (!display_raw.is_empty()).then_some(display_raw),
        service_tag: (!service_raw.is_empty()).then_some(service_raw),
        team,
        xuid,
        player_identifier,
        machine_id: (machine_id != [0u8; 6]).then_some(machine_id),
        primary_color: None,
        secondary_color: None,
        tertiary_color: None,
        is_bot_or_left: false,
        first_seen_tick: 0,
        source: "header".to_string(),
    }]
}

impl SavedFilmHeader {
    /// Parses the fixed `0x1f9b8`-byte CU4 `.film` BLF header.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < SAVED_FILM_HEADER_BYTES {
            return Err(SimError::InvalidPacketField {
                field: "saved_film_header_bytes",
                value: bytes.len() as u64,
            });
        }
        if &bytes[OFFSET_BLF..OFFSET_BLF + 4] != CHUNK_BLF {
            return Err(SimError::InvalidPacketField {
                field: "blf_magic",
                value: u64::from(read_u32_le_at(bytes, OFFSET_BLF)),
            });
        }
        if &bytes[OFFSET_FLMH..OFFSET_FLMH + 4] != CHUNK_FLMH
            || &bytes[OFFSET_FLMD..OFFSET_FLMD + 4] != CHUNK_FLMD
        {
            return Err(SimError::InvalidPacketField {
                field: "flmh_or_flmd_magic",
                value: u64::from(read_u32_le_at(bytes, OFFSET_FLMH)),
            });
        }

        let mut markers = Vec::new();
        for idx in 0..MAX_FLMH_MARKERS {
            let off = 0x0464 + idx * FLMH_MARKER_STRIDE;
            let raw_bytes = bytes[off..off + FLMH_MARKER_STRIDE].to_vec();
            let enabled = raw_bytes[0] != 0;
            let tick = read_u32_le_at(&raw_bytes, 4);
            if enabled {
                markers.push(SavedFilmMarker {
                    slot_index: idx,
                    enabled,
                    tick,
                    raw_bytes,
                });
            }
        }

        let go = SAVED_FILM_GAME_OPTIONS_OFFSET;
        let header_players = parse_header_slot0_player(bytes, go);
        Ok(Self {
            format_name: read_cstr(&bytes[0x000e..0x002e]),
            content_type: bytes[0x0040],
            chdr_file_length: read_u32_le_at(bytes, 0x0044),
            chdr_game_engine: bytes[0x006a],
            chdr_map_id: read_i32_le_at(bytes, 0x006c),
            duration_seconds: read_u32_le_at(bytes, 0x02c0),
            build_name: read_cstr(&bytes[0x0350..0x0370]),
            flmh_state: read_u32_le_at(bytes, 0x0370),
            is_networked: bytes[0x03d0] != 0,
            has_gamestate: bytes[0x03d1] != 0,
            is_snippet: bytes[0x03d2] != 0,
            session_id: read_cstr(&bytes[0x03d4..0x0454]),
            start_epoch: read_u64_le_at(bytes, 0x0454),
            length_in_ticks: read_i32_le_at(bytes, 0x045c),
            snippet_start_tick: read_i32_le_at(bytes, 0x0460),
            marker_count: read_u32_le_at(bytes, 0x08e4),
            markers,
            game_mode: bytes[go],
            game_simulation: bytes[go + 1],
            tick_rate: u16::from_le_bytes([bytes[go + 6], bytes[go + 7]]),
            options_map_id: read_i32_le_at(bytes, go + 0x40),
            scenario_path: read_cstr(&bytes[go + 0x44..go + 0x148]),
            saved_film_mode: bytes[go + GAME_OPTIONS_SAVED_FILM_MODE_OFFSET],
            saved_film_active: bytes[go + GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET] != 0,
            game_engine: read_u32_le_at(bytes, go + 0x15e0),
            flmd_stream_length: read_u32_le_at(bytes, OFFSET_FLMD + 4),
            header_players,
        })
    }

    /// Serializes this header into an exact `0x1f9b8`-byte CU4 `.film` BLF header.
    pub fn encode(&self, stream_bytes: usize) -> Vec<u8> {
        let mut buf = vec![0u8; SAVED_FILM_HEADER_BYTES];

        // `_blf` (0x0000..0x0030)
        buf[0x0000..0x0004].copy_from_slice(CHUNK_BLF);
        buf[0x0004..0x0008].copy_from_slice(&0x30u32.to_be_bytes());
        buf[0x0008..0x000a].copy_from_slice(&1u16.to_be_bytes());
        buf[0x000a..0x000c].copy_from_slice(&2u16.to_be_bytes());
        buf[0x000c..0x000e].copy_from_slice(&0xfeffu16.to_le_bytes());
        write_cstr(&mut buf[0x000e..0x002e], &self.format_name);

        // `chdr` (0x0030..0x02f0)
        buf[OFFSET_CHDR..OFFSET_CHDR + 4].copy_from_slice(CHUNK_CHDR);
        buf[OFFSET_CHDR + 4..OFFSET_CHDR + 8].copy_from_slice(&0x02c0u32.to_be_bytes());
        buf[OFFSET_CHDR + 8..OFFSET_CHDR + 10].copy_from_slice(&10u16.to_be_bytes());
        buf[OFFSET_CHDR + 10..OFFSET_CHDR + 12].copy_from_slice(&2u16.to_be_bytes());
        buf[0x003c] = 0xff;
        buf[0x003d] = 0xff;
        buf[0x003e] = 0xff;
        buf[0x003f] = 0xff;
        buf[0x0040] = self.content_type;
        let chdr_len = if self.chdr_file_length >= SAVED_FILM_HEADER_BYTES as u32 {
            self.chdr_file_length
        } else {
            (SAVED_FILM_HEADER_BYTES + stream_bytes) as u32
        };
        buf[0x0044..0x0048].copy_from_slice(&chdr_len.to_le_bytes());
        buf[0x0060..0x0064].copy_from_slice(&(-1i32).to_le_bytes());
        buf[0x0068] = 0xff;
        buf[0x006a] = self.chdr_game_engine;
        buf[0x006c..0x0070].copy_from_slice(&self.chdr_map_id.to_le_bytes());
        buf[0x02c0..0x02c4].copy_from_slice(&self.duration_seconds.to_le_bytes());

        // `athr` (0x02f0..0x0340)
        buf[OFFSET_ATHR..OFFSET_ATHR + 4].copy_from_slice(CHUNK_ATHR);
        buf[OFFSET_ATHR + 4..OFFSET_ATHR + 8].copy_from_slice(&0x50u32.to_be_bytes());
        buf[OFFSET_ATHR + 8..OFFSET_ATHR + 10].copy_from_slice(&3u16.to_be_bytes());
        buf[OFFSET_ATHR + 10..OFFSET_ATHR + 12].copy_from_slice(&1u16.to_be_bytes());

        // `flmh` (0x0340..0x1f970)
        buf[OFFSET_FLMH..OFFSET_FLMH + 4].copy_from_slice(CHUNK_FLMH);
        buf[OFFSET_FLMH + 4..OFFSET_FLMH + 8].copy_from_slice(&0x0001_f630u32.to_be_bytes());
        buf[OFFSET_FLMH + 8..OFFSET_FLMH + 12].copy_from_slice(&0x0200_0e36u32.to_le_bytes());
        write_cstr(&mut buf[0x0350..0x0370], &self.build_name);
        buf[0x0370..0x0374].copy_from_slice(&self.flmh_state.to_le_bytes());
        buf[0x0380..0x0384].copy_from_slice(&(-1i32).to_le_bytes());
        buf[0x03d0] = u8::from(self.is_networked);
        buf[0x03d1] = u8::from(self.has_gamestate);
        buf[0x03d2] = u8::from(self.is_snippet);
        write_cstr(&mut buf[0x03d4..0x0454], &self.session_id);
        buf[0x0454..0x045c].copy_from_slice(&self.start_epoch.to_le_bytes());
        buf[0x045c..0x0460].copy_from_slice(&self.length_in_ticks.to_le_bytes());
        buf[0x0460..0x0464].copy_from_slice(&self.snippet_start_tick.to_le_bytes());
        for m in &self.markers {
            if m.slot_index < MAX_FLMH_MARKERS {
                let off = 0x0464 + m.slot_index * FLMH_MARKER_STRIDE;
                let copy_len = m.raw_bytes.len().min(FLMH_MARKER_STRIDE);
                buf[off..off + copy_len].copy_from_slice(&m.raw_bytes[..copy_len]);
            }
        }
        buf[0x08e4..0x08e8].copy_from_slice(&self.marker_count.to_le_bytes());

        // Embedded `game_options` (`0x1ebb0` B at `0x08e8`)
        let go = SAVED_FILM_GAME_OPTIONS_OFFSET;
        buf[go] = self.game_mode;
        buf[go + 1] = self.game_simulation;
        buf[go + 3] = 0;
        buf[go + 6..go + 8].copy_from_slice(&self.tick_rate.to_le_bytes());
        buf[go + 0x18..go + 0x1c].copy_from_slice(&self.chdr_map_id.to_le_bytes());
        buf[go + 0x40..go + 0x44].copy_from_slice(&self.options_map_id.to_le_bytes());
        write_cstr(&mut buf[go + 0x44..go + 0x148], &self.scenario_path);
        buf[go + GAME_OPTIONS_SAVED_FILM_MODE_OFFSET] = self.saved_film_mode;
        buf[go + 0x15e0..go + 0x15e4].copy_from_slice(&self.game_engine.to_le_bytes());
        buf[go + GAME_OPTIONS_SAVED_FILM_ACTIVE_OFFSET] = u8::from(self.saved_film_active);
        debug_assert_eq!(go + SAVED_FILM_GAME_OPTIONS_BYTES, 0x1f498);

        // `ssig` (0x1f970..0x1f9a8)
        buf[OFFSET_SSIG..OFFSET_SSIG + 4].copy_from_slice(CHUNK_SSIG);
        buf[OFFSET_SSIG + 4..OFFSET_SSIG + 8].copy_from_slice(&0x38u32.to_be_bytes());
        buf[OFFSET_SSIG + 8..OFFSET_SSIG + 10].copy_from_slice(&1u16.to_be_bytes());
        buf[OFFSET_SSIG + 10..OFFSET_SSIG + 12].copy_from_slice(&1u16.to_be_bytes());

        // `flmd` (0x1f9a8..0x1f9b8): CU4 stores `stream_bytes + 0x0c` as LE `u32`
        buf[OFFSET_FLMD..OFFSET_FLMD + 4].copy_from_slice(CHUNK_FLMD);
        let flmd_len = (stream_bytes as u32).saturating_add(0x0c);
        buf[OFFSET_FLMD + 4..OFFSET_FLMD + 8].copy_from_slice(&flmd_len.to_le_bytes());
        buf[OFFSET_FLMD + 8..OFFSET_FLMD + 12].copy_from_slice(&0x0100_0100u32.to_le_bytes());
        buf[OFFSET_FLMD + 12..OFFSET_FLMD + 16].copy_from_slice(&0u32.to_le_bytes());

        buf
    }
}

/// Optional per-player action request slot (`0x510222`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerActionRequest {
    pub kind: u8,
    pub object_handle: u32,
    pub seat_or_slot: Option<u8>,
}

/// One player's per-tick input frame decoded from `SimulationUpdate` (`0x50fca0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerAction {
    pub control_context: bool,
    pub control_context_id: Option<u8>,
    pub control_flags: u64,
    pub action_flags: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub aim_pitch: Option<f32>,
    pub throttle: [f32; 2],
    pub analog_throttle: Option<f32>,
    pub has_look_velocity: bool,
    pub flag_29: bool,
    pub look_velocity: [f32; 2],
    pub vehicle_throttle_mode: u8,
    pub primary_trigger: f32,
    pub secondary_trigger: f32,
    pub desired_weapon_set: i8,
    pub weapon_slots: [Option<u8>; 2],
    pub grenade_slot: Option<u8>,
    pub zoom_level: i8,
    pub analog_pair: [f32; 2],
    pub requests: [Option<PlayerActionRequest>; 3],
    pub aim_target_flag: bool,
    pub aim_extra: Option<u8>,
    pub extra_2b: u8,
    pub extra_32b: u32,
}

impl Default for PlayerAction {
    fn default() -> Self {
        Self {
            control_context: false,
            control_context_id: None,
            control_flags: 0,
            action_flags: 0,
            yaw: 0.0,
            pitch: 0.0,
            aim_pitch: None,
            throttle: [0.0, 0.0],
            analog_throttle: None,
            has_look_velocity: false,
            flag_29: false,
            look_velocity: [0.0, 0.0],
            vehicle_throttle_mode: 0,
            primary_trigger: 0.0,
            secondary_trigger: 0.0,
            desired_weapon_set: -1,
            weapon_slots: [None, None],
            grenade_slot: None,
            zoom_level: -1,
            analog_pair: [0.0, 0.0],
            requests: [None, None, None],
            aim_target_flag: false,
            aim_extra: None,
            extra_2b: 0,
            extra_32b: 0,
        }
    }
}

fn read_inv_opt_u32(r: &mut BitReader<'_>, bits: u32) -> Result<Option<u32>> {
    if r.read_bool()? {
        Ok(None)
    } else {
        Ok(Some(r.read_u32(bits)?))
    }
}

fn write_inv_opt_u32(w: &mut BitWriter, val: Option<u32>, bits: u32) -> Result<()> {
    match val {
        None => {
            w.write_bool(true);
            Ok(())
        }
        Some(v) => {
            w.write_bool(false);
            w.write_u32(v, bits)
        }
    }
}

impl PlayerAction {
    /// Decodes one `player_action` matching `dll+0x50fca0`, `0x5122c0`, and `0x27b470`.
    pub fn decode(r: &mut BitReader<'_>) -> Result<Self> {
        let control_context = r.read_bool()?;
        let mut act = Self {
            control_context,
            ..Self::default()
        };
        if act.control_context {
            // Standard CU4 uses 2 bits; multiplayer campaign flag uses 4 bits (`0x50fd57`).
            act.control_context_id = Some(r.read_u32(2)? as u8);
        }
        if r.read_bool()? {
            act.control_flags = r.read_u64(51)?;
        }
        if r.read_bool()? {
            act.action_flags = r.read_u32(31)?;
        }
        act.yaw = dequantize_yaw_13(r.read_u32(13)?);
        act.pitch = dequantize_pitch_12(r.read_u32(12)?);
        if r.read_bool()? {
            act.aim_pitch = Some(dequantize_pitch_12(r.read_u32(12)?));
        }

        // `0x5122c0`: throttle_x (5b), throttle_y (5b), optional analog_throttle (1b -> 5b)
        act.throttle[0] = dequantize_throttle_5(r.read_u32(5)?);
        act.throttle[1] = dequantize_throttle_5(r.read_u32(5)?);
        if r.read_bool()? {
            act.analog_throttle = Some(dequantize_unit_5(r.read_u32(5)?));
        }

        act.has_look_velocity = r.read_bool()?;
        act.flag_29 = r.read_bool()?;
        if act.has_look_velocity {
            act.look_velocity[0] = dequantize_look_vel_5(r.read_u32(5)?);
            act.look_velocity[1] = dequantize_look_vel_5(r.read_u32(5)?);
        }

        act.vehicle_throttle_mode = r.read_u32(2)? as u8;
        if r.read_bool()? {
            act.primary_trigger = dequantize_unit_5(r.read_u32(5)?);
            if r.read_bool()? {
                act.secondary_trigger = dequantize_unit_5(r.read_u32(5)?);
            }
        }

        act.desired_weapon_set = (r.read_u32(3)? as i8) - 1;
        act.weapon_slots[0] = read_inv_opt_u32(r, 2)?.map(|v| v as u8);
        act.weapon_slots[1] = read_inv_opt_u32(r, 2)?.map(|v| v as u8);
        act.grenade_slot = read_inv_opt_u32(r, 1)?.map(|v| v as u8);
        act.zoom_level = (r.read_u32(2)? as i8) - 1;

        if r.read_bool()? {
            // `has_respawn_loadout` depends on scenario unit palette bit width (`0x510066`).
            let _class_id = r.read_u32(3)?;
            return Err(SimError::InvalidPacketField {
                field: "player_action_dynamic_respawn_loadout",
                value: 1,
            });
        }

        act.analog_pair[0] = dequantize_unit_5(r.read_u32(5)?);
        act.analog_pair[1] = dequantize_unit_5(r.read_u32(5)?);

        for slot in &mut act.requests {
            let kind = r.read_u32(4)? as u8;
            if kind == 0 {
                *slot = None;
            } else {
                let object_handle = r.read_u32(32)?;
                let seat_or_slot = match kind {
                    2 | 10 => Some(r.read_u32(4)? as u8),
                    5 | 6 | 9 => read_inv_opt_u32(r, 6)?.map(|v| v as u8),
                    _ => None,
                };
                *slot = Some(PlayerActionRequest {
                    kind,
                    object_handle,
                    seat_or_slot,
                });
            }
        }

        // `0x27b470`: aim assist tail
        if r.read_bool()? {
            if r.read_bool()? {
                let target_kind = r.read_u32(2)?;
                if target_kind == 1 {
                    let _target_obj = r.read_u32(32)?;
                    if !r.read_bool()? {
                        let _node_idx = r.read_u32(5)?;
                    }
                } else if target_kind == 2 {
                    let _target_obj = r.read_u32(32)?;
                }
            }
            let _mag_a = r.read_u32(4)?;
            let _mag_b = r.read_u32(4)?;
            let flags = r.read_u32(4)?;
            if (flags & 2) != 0 && !r.read_bool()? {
                r.skip_bits(20 + 14)?;
            }
        } else {
            act.aim_target_flag = r.read_bool()?;
        }
        if r.read_bool()? {
            act.aim_extra = Some(r.read_u32(4)? as u8);
        }

        act.extra_2b = r.read_u32(2)? as u8;
        act.extra_32b = r.read_u32(32)?;
        Ok(act)
    }

    /// Encodes one `player_action` in exact CU4 bitstream order (`0x50f2f0` / `0x50fca0`).
    pub fn encode(&self, w: &mut BitWriter) -> Result<()> {
        w.write_bool(self.control_context);
        if self.control_context {
            w.write_u32(u32::from(self.control_context_id.unwrap_or(0)) & 0x3, 2)?;
        }
        let has_ctrl = (self.control_flags & player_control_flag::MASK_51BIT) != 0;
        w.write_bool(has_ctrl);
        if has_ctrl {
            w.write_u64(self.control_flags & player_control_flag::MASK_51BIT, 51)?;
        }
        let has_act = (self.action_flags & 0x7fff_ffff) != 0;
        w.write_bool(has_act);
        if has_act {
            w.write_u32(self.action_flags & 0x7fff_ffff, 31)?;
        }

        w.write_u32(quantize_yaw_13(self.yaw), 13)?;
        w.write_u32(quantize_pitch_12(self.pitch), 12)?;
        match self.aim_pitch {
            Some(ap) => {
                w.write_bool(true);
                w.write_u32(quantize_pitch_12(ap), 12)?;
            }
            None => w.write_bool(false),
        }

        w.write_u32(quantize_throttle_5(self.throttle[0]), 5)?;
        w.write_u32(quantize_throttle_5(self.throttle[1]), 5)?;
        match self.analog_throttle {
            Some(t) => {
                w.write_bool(true);
                w.write_u32(quantize_unit_5(t), 5)?;
            }
            None => w.write_bool(false),
        }

        w.write_bool(self.has_look_velocity);
        w.write_bool(self.flag_29);
        if self.has_look_velocity {
            w.write_u32(quantize_look_vel_5(self.look_velocity[0]), 5)?;
            w.write_u32(quantize_look_vel_5(self.look_velocity[1]), 5)?;
        }

        w.write_u32(u32::from(self.vehicle_throttle_mode) & 0x3, 2)?;
        let has_trig = self.primary_trigger > 0.0 || self.secondary_trigger > 0.0;
        w.write_bool(has_trig);
        if has_trig {
            w.write_u32(quantize_unit_5(self.primary_trigger), 5)?;
            if self.secondary_trigger > 0.0 {
                w.write_bool(true);
                w.write_u32(quantize_unit_5(self.secondary_trigger), 5)?;
            } else {
                w.write_bool(false);
            }
        }

        w.write_u32(((i32::from(self.desired_weapon_set) + 1) as u32) & 0x7, 3)?;
        write_inv_opt_u32(w, self.weapon_slots[0].map(|v| u32::from(v) & 0x3), 2)?;
        write_inv_opt_u32(w, self.weapon_slots[1].map(|v| u32::from(v) & 0x3), 2)?;
        write_inv_opt_u32(w, self.grenade_slot.map(|v| u32::from(v) & 0x1), 1)?;
        w.write_u32(((i32::from(self.zoom_level) + 1) as u32) & 0x3, 2)?;

        // Respawn loadout requires scenario tag-table range; clean-room encodes `false`.
        w.write_bool(false);

        w.write_u32(quantize_unit_5(self.analog_pair[0]), 5)?;
        w.write_u32(quantize_unit_5(self.analog_pair[1]), 5)?;

        for slot in self.requests {
            match slot {
                None => w.write_u32(0, 4)?,
                Some(req) => {
                    w.write_u32(u32::from(req.kind) & 0xf, 4)?;
                    w.write_u32(req.object_handle, 32)?;
                    match req.kind {
                        2 | 10 => {
                            w.write_u32(u32::from(req.seat_or_slot.unwrap_or(0)) & 0xf, 4)?;
                        }
                        5 | 6 | 9 => {
                            write_inv_opt_u32(w, req.seat_or_slot.map(|v| u32::from(v) & 0x3f), 6)?;
                        }
                        _ => {}
                    }
                }
            }
        }

        // Aim assist tail (`0x27b470`)
        w.write_bool(false);
        w.write_bool(self.aim_target_flag);
        match self.aim_extra {
            Some(v) => {
                w.write_bool(true);
                w.write_u32(u32::from(v) & 0xf, 4)?;
            }
            None => w.write_bool(false),
        }

        w.write_u32(u32::from(self.extra_2b) & 0x3, 2)?;
        w.write_u32(self.extra_32b, 32)?;
        Ok(())
    }
}

/// All 15 `c_simulation_queue` element kinds from CU4 jump table `0x500858`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum SimulationQueueKind {
    SimulationEvent = 1,
    EntityCreation = 2,
    EntityUpdate = 3,
    EntityDeletion = 4,
    EntityPromotion = 5,
    VariantUpdate = 6,
    EntityClaim = 7,
    ControlTransfer = 8,
    PlayerConfiguration = 9,
    Kind10 = 10,
    EditorRequest = 11,
    HaloScriptCommand = 12,
    Kind13 = 13,
    Kind14 = 14,
    CustomPayload = 15,
}

impl SimulationQueueKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::SimulationEvent),
            2 => Some(Self::EntityCreation),
            3 => Some(Self::EntityUpdate),
            4 => Some(Self::EntityDeletion),
            5 => Some(Self::EntityPromotion),
            6 => Some(Self::VariantUpdate),
            7 => Some(Self::EntityClaim),
            8 => Some(Self::ControlTransfer),
            9 => Some(Self::PlayerConfiguration),
            10 => Some(Self::Kind10),
            11 => Some(Self::EditorRequest),
            12 => Some(Self::HaloScriptCommand),
            13 => Some(Self::Kind13),
            14 => Some(Self::Kind14),
            15 => Some(Self::CustomPayload),
            _ => None,
        }
    }
}

/// 14 Unicode `(start, end)` code-point ranges from CU4 `dll+0x8c0de0` (`0x515190`).
const SERVICE_TAG_CHAR_RANGES: [(u16, u16); 14] = [
    (0x0000, 0x0000),
    (0x0020, 0x0060),
    (0x007b, 0x007e),
    (0x00a1, 0x00df),
    (0x00f7, 0x00f7),
    (0x0131, 0x0131),
    (0x0141, 0x0141),
    (0x0152, 0x0152),
    (0x0160, 0x0160),
    (0x0178, 0x0178),
    (0x017d, 0x017d),
    (0x0192, 0x0192),
    (0xfb01, 0xfb02),
    (0x20ac, 0x20ac),
];

fn decode_service_tag_code_unit(mut idx: u32) -> u16 {
    for &(start, end) in &SERVICE_TAG_CHAR_RANGES {
        let span = u32::from(end - start) + 1;
        if idx < span {
            return start + (idx as u16);
        }
        idx -= span;
    }
    b'?' as u16
}

fn read_bit_utf16_str(r: &mut BitReader<'_>) -> Result<String> {
    let mut units = Vec::new();
    let mut ended = false;
    for _ in 0..16 {
        let u = r.read_u32(16)? as u16;
        if u == 0 {
            ended = true;
            break;
        }
        units.push(u);
    }
    let _ = ended;
    Ok(String::from_utf16_lossy(&units))
}

/// Decodes a `SimulationQueueKind::PlayerConfiguration` (`9`) element payload matching
/// `dll+0x4ff5da` -> `0x514190`, `0x514e00`, `0x515190`, and `0x514590`.
pub fn decode_player_configuration_queue_element(
    payload: &[u8],
    tick: u32,
) -> Option<SavedFilmPlayerInfo> {
    let mut r = BitReader::new(payload);
    let slot = r.read_u32(4).ok()? as u8;
    if slot > 15 {
        return None;
    }
    let pid_bytes = r.read_bytes(8).ok()?;
    let player_identifier = u64::from_le_bytes(pid_bytes.try_into().ok()?);
    let sub_op = r.read_u32(3).ok()?;
    if sub_op != 3 && sub_op != 4 {
        return None;
    }

    let mut is_bot_or_left = false;
    let mut machine_id = None;
    if sub_op == 3 {
        is_bot_or_left = r.read_bool().ok()?;
        let _flag2 = r.read_bool().ok()?;
        if !is_bot_or_left {
            let mid = r.read_bytes(6).ok()?;
            let arr: [u8; 6] = mid.try_into().ok()?;
            machine_id = Some(arr);
            let _user_idx = r.read_u32(2).ok()?;
            let _ctrl_idx = r.read_u32(2).ok()?;
        }
    }

    // `0x514190`: client player configuration
    let mut gamertag = String::new();
    if r.read_bool().ok()? {
        gamertag = read_bit_utf16_str(&mut r).ok()?;
    }
    let mut xuid = 0u64;
    if r.read_bool().ok()? {
        let xb = r.read_bytes(8).ok()?;
        xuid = u64::from_le_bytes(xb.try_into().ok()?);
    }
    let mut primary_color = None;
    let mut secondary_color = None;
    let mut tertiary_color = None;
    let mut service_tag = None;
    if r.read_bool().ok()? {
        // `0x514e00`: player appearance
        let _app_flags = r.read_u32(2).ok()?;
        primary_color = Some((r.read_u32(6).ok()? as i8).wrapping_sub(1));
        secondary_color = Some((r.read_u32(6).ok()? as i8).wrapping_sub(1));
        tertiary_color = Some((r.read_u32(6).ok()? as i8).wrapping_sub(1));
        let _gender = r.read_bool().ok()?;
        let armor_count = r.read_u32(4).ok()?.min(10);
        for _ in 0..armor_count {
            r.skip_bits(9).ok()?;
        }
        if r.read_bool().ok()? {
            for _ in 0..8 {
                if !r.read_bool().ok()? {
                    r.skip_bits(7).ok()?;
                }
            }
        }
        for _ in 0..4 {
            if !r.read_bool().ok()? {
                r.skip_bits(7).ok()?;
            }
        }
        // `0x515190`: 4 × 8b service tag characters
        let mut st_units = Vec::with_capacity(4);
        let mut st_ended = false;
        for _ in 0..4 {
            let idx = r.read_u32(8).ok()?;
            let ch = decode_service_tag_code_unit(idx);
            if ch == 0 {
                st_ended = true;
            } else if !st_ended {
                st_units.push(ch);
            }
        }
        let st = String::from_utf16_lossy(&st_units);
        if !st.is_empty() {
            service_tag = Some(st);
        }
        r.skip_bits(7 + 7 + 3 + 6 + 6 + 6).ok()?;
    }
    if r.read_bool().ok()? {
        r.skip_bits(3).ok()?;
    }
    let mut team: i8 = -1;
    if r.read_bool().ok()? {
        team = (r.read_u32(5).ok()? as i8) - 1;
    }
    if r.read_bool().ok()? {
        r.skip_bits(1).ok()?;
    }
    if r.read_bool().ok()? {
        r.skip_bits(2).ok()?;
    }

    // `0x514590`: host player configuration
    let mut display_name = None;
    if r.read_bool().ok()? {
        let dn = read_bit_utf16_str(&mut r).ok()?;
        if !dn.is_empty() {
            display_name = Some(dn);
        }
    }
    if r.read_bool().ok()? {
        team = (r.read_u32(5).ok()? as i8) - 1;
    }
    if r.read_bool().ok()? {
        team = (r.read_u32(5).ok()? as i8) - 1;
    }

    if gamertag.is_empty() {
        if let Some(dn) = &display_name {
            gamertag = dn.clone();
        }
    }

    Some(SavedFilmPlayerInfo {
        slot,
        gamertag,
        display_name,
        service_tag,
        team,
        xuid,
        player_identifier,
        machine_id,
        primary_color,
        secondary_color,
        tertiary_color,
        is_bot_or_left,
        first_seen_tick: tick,
        source: "stream".to_string(),
    })
}

/// One encoded element inside `bookkeeping_queue` or `game_queue` (`0x511ba0` / `0x511d90`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationQueueElement {
    pub kind: u8,
    pub subtype_a: u8,
    pub subtype_b: u8,
    pub sequence: u16,
    pub payload: Vec<u8>,
}

/// Camera override embedded inside `SimulationUpdate` (`0x510bf0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationCameraOverride {
    pub mode: u32,
    pub player_index: i32,
    pub position_raw: [u8; 12],
    pub look_raw: [u8; 12],
    pub flag: bool,
}

/// One decoded `SimulationUpdate` stream record (`0x510ca0` / `0x511170` / `0x511a40`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SimulationUpdate {
    pub update_number: u32,
    pub flags: u8,
    pub player_actions: Vec<(u8, PlayerAction)>,
    pub sim_flags_a: u8,
    pub sim_flags_b: u8,
    pub bookkeeping_queue: Vec<SimulationQueueElement>,
    pub game_queue: Vec<SimulationQueueElement>,
    pub queue_flag_b4c: bool,
    pub queue_flag_b4d: bool,
    pub camera_override: Option<SimulationCameraOverride>,
    pub machine_update_flags: u32,
    #[serde(default)]
    pub player_prediction_mask: u16,
}

fn skip_optional_handle_28(r: &mut BitReader<'_>) -> Result<()> {
    if r.read_bool()? {
        r.skip_bits(28)?;
    }
    Ok(())
}

/// Decodes and skips one `player_prediction` entry matching `dll+0x565d90`.
fn skip_player_prediction_entry(
    r: &mut BitReader<'_>,
    default_pos_bits: usize,
    is_sandbox: bool,
) -> Result<()> {
    let flags = r.read_u32(2)?;
    let _mode = r.read_u32(if is_sandbox { 4 } else { 2 })?;
    r.skip_bits(13 + 12 + 32)?;
    if (flags & 2) == 0 {
        return Ok(());
    }

    skip_optional_handle_28(r)?;
    r.skip_bits(2)?;
    for _ in 0..3 {
        r.skip_bits(5)?;
        skip_optional_handle_28(r)?;
    }
    // `0x5120d0`
    r.skip_bits(3)?;
    if !r.read_bool()? {
        r.skip_bits(2)?;
    }
    if !r.read_bool()? {
        r.skip_bits(2)?;
    }
    skip_optional_handle_28(r)?;

    let has_parent = r.read_bool()?;
    if has_parent {
        r.skip_bits(28)?;
    }
    if !has_parent {
        let use_default_bounds = r.read_bool()?;
        if !use_default_bounds && !r.read_bool()? {
            r.skip_bits(5)?;
        }
        r.skip_bits(default_pos_bits)?;
        if is_sandbox {
            if !r.read_bool()? {
                r.skip_bits(20)?;
            }
            r.skip_bits(14)?;
        } else {
            if !r.read_bool()? {
                r.skip_bits(19)?;
            }
            r.skip_bits(8)?;
        }
    } else {
        // `0x50f140` (relative_pos) + `0x5660dc` (normal orientation)
        r.skip_bits(2 + 48)?;
        if !r.read_bool()? {
            r.skip_bits(19)?;
        }
        r.skip_bits(8)?;
    }

    // Linear velocity (`0x2ab670` dir=19, mag=10) & angular velocity (dir=19, mag=8) + trailing 3b
    if !r.read_bool()? {
        r.skip_bits(29)?;
    }
    if !r.read_bool()? {
        r.skip_bits(27)?;
    }
    r.skip_bits(3)?;
    Ok(())
}

fn read_queue(r: &mut BitReader<'_>, has_flags: bool) -> Result<(Vec<SimulationQueueElement>, bool, bool)> {
    let count = r.read_u32(12)? as usize;
    let total_size = r.read_u32(17)? as usize;
    let (flag_b4c, flag_b4d) = if has_flags {
        (r.read_bool()?, r.read_bool()?)
    } else {
        (false, false)
    };
    if count > MAX_QUEUE_ELEMENTS || total_size > MAX_QUEUE_BYTES {
        return Err(SimError::InvalidPacketField {
            field: "simulation_queue_bounds",
            value: (count as u64).max(total_size as u64),
        });
    }
    let mut items = Vec::with_capacity(count);
    let mut sum_size = 0usize;
    for _ in 0..count {
        let kind = r.read_u32(4)? as u8;
        let subtype_a = r.read_u32(8)? as u8;
        let subtype_b = r.read_u32(8)? as u8;
        let sequence = r.read_u32(16)? as u16;
        let data_len = r.read_u32(13)? as usize;
        if kind == 0 || data_len == 0 {
            return Err(SimError::InvalidPacketField {
                field: "simulation_queue_element_header",
                value: u64::from(kind),
            });
        }
        let payload = r.read_bytes(data_len)?;
        sum_size = sum_size.saturating_add(data_len + QUEUE_ELEMENT_HEADER_OVERHEAD);
        items.push(SimulationQueueElement {
            kind,
            subtype_a,
            subtype_b,
            sequence,
            payload,
        });
    }
    if sum_size != total_size {
        return Err(SimError::InvalidPacketField {
            field: "simulation_queue_total_size",
            value: total_size as u64,
        });
    }
    Ok((items, flag_b4c, flag_b4d))
}

fn write_queue(
    w: &mut BitWriter,
    items: &[SimulationQueueElement],
    flags: Option<(bool, bool)>,
) -> Result<()> {
    if items.len() > MAX_QUEUE_ELEMENTS {
        return Err(SimError::InvalidPacketField {
            field: "simulation_queue_count",
            value: items.len() as u64,
        });
    }
    let total_size: usize = items
        .iter()
        .map(|e| e.payload.len() + QUEUE_ELEMENT_HEADER_OVERHEAD)
        .sum();
    if total_size > MAX_QUEUE_BYTES {
        return Err(SimError::InvalidPacketField {
            field: "simulation_queue_total_size",
            value: total_size as u64,
        });
    }
    w.write_u32(items.len() as u32, 12)?;
    w.write_u32(total_size as u32, 17)?;
    if let Some((f1, f2)) = flags {
        w.write_bool(f1);
        w.write_bool(f2);
    }
    for e in items {
        if e.kind == 0 || e.kind > 15 || e.payload.is_empty() || e.payload.len() >= 8192 {
            return Err(SimError::InvalidPacketField {
                field: "simulation_queue_element",
                value: u64::from(e.kind),
            });
        }
        w.write_u32(u32::from(e.kind), 4)?;
        w.write_u32(u32::from(e.subtype_a), 8)?;
        w.write_u32(u32::from(e.subtype_b), 8)?;
        w.write_u32(u32::from(e.sequence), 16)?;
        w.write_u32(e.payload.len() as u32, 13)?;
        w.write_bytes(&e.payload)?;
    }
    Ok(())
}

impl SimulationUpdate {
    /// Decodes a `SimulationUpdate` byte payload matching `dll+0x511170` + `0x511a40`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        match Self::decode_with_prediction_bits(bytes, None, false) {
            Ok((upd, _)) => Ok(upd),
            Err(SimError::InvalidPacketField {
                field: "simulation_update_player_prediction",
                ..
            }) => {
                for cand in 24usize..=78 {
                    if let Ok((upd, rem)) =
                        Self::decode_with_prediction_bits(bytes, Some(cand), false)
                    {
                        if rem < 8 {
                            return Ok(upd);
                        }
                    }
                }
                Err(SimError::InvalidPacketField {
                    field: "simulation_update_player_prediction",
                    value: 1,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Decodes a `SimulationUpdate` payload with an optional known world-bounds
    /// quantized-position bit count (`0x565d90`), returning `(update, bits_remaining)`.
    pub fn decode_with_prediction_bits(
        bytes: &[u8],
        default_pos_bits: Option<usize>,
        is_sandbox: bool,
    ) -> Result<(Self, usize)> {
        let mut r = BitReader::new(bytes);

        // 1. Optional machine bitmask (`0x5111a1`: 1b; if set, 8 × 32b + entries)
        if r.read_bool()? {
            return Err(SimError::InvalidPacketField {
                field: "simulation_update_machine_descriptors",
                value: 1,
            });
        }

        // 2. Optional machine action masks (`0x51130e`: 1b -> 17b mask + 48b per set bit)
        if r.read_bool()? {
            let mask = r.read_u32(17)?;
            r.skip_bits((mask.count_ones() as usize) * 48)?;
        }

        // 3. Optional player prediction (`0x5113cc`: 1b -> 16b mask + `0x565d90`)
        let player_prediction_mask = if r.read_bool()? {
            let mask = r.read_u32(16)? as u16;
            let Some(pos_bits) = default_pos_bits else {
                return Err(SimError::InvalidPacketField {
                    field: "simulation_update_player_prediction",
                    value: u64::from(mask),
                });
            };
            for slot in 0..16u16 {
                if (mask & (1u16 << slot)) != 0 {
                    skip_player_prediction_entry(&mut r, pos_bits, is_sandbox)?;
                }
            }
            mask
        } else {
            0
        };

        // 4. Machine update flags (`0x511439`: 17b mask + 4b per set bit)
        let machine_update_flags = r.read_u32(17)?;
        if machine_update_flags != 0 {
            r.skip_bits((machine_update_flags.count_ones() as usize) * 4)?;
        }

        // 5. Optional camera override (`0x511488` -> `0x510bf0`)
        let camera_override = if r.read_bool()? {
            let mode = r.read_u32(2)?;
            let mut cam = SimulationCameraOverride {
                mode,
                player_index: -1,
                position_raw: [0u8; 12],
                look_raw: [0u8; 12],
                flag: false,
            };
            if mode != 0 {
                cam.player_index = (r.read_u32(5)? as i32) - 1;
                if mode == 2 {
                    let pos = r.read_bytes(12)?;
                    let look = r.read_bytes(12)?;
                    cam.position_raw.copy_from_slice(&pos);
                    cam.look_raw.copy_from_slice(&look);
                    cam.flag = r.read_bool()?;
                }
            }
            Some(cam)
        } else {
            None
        };

        // 6. 4× extension slots (`0x511572`: 1b -> 32b tag, 32b bit_count, payload)
        for _ in 0..4 {
            if r.read_bool()? {
                let _tag = r.read_u32(32)?;
                let bits = r.read_u32(32)? as usize;
                r.skip_bits(bits)?;
            }
        }

        // 7. Core section (`0x511a40`)
        let update_number = r.read_u32(32)?;
        let flags = r.read_u32(5)? as u8;
        let mut player_actions = Vec::new();
        if r.read_bool()? {
            let mask = r.read_u32(16)?;
            for slot in 0..16u8 {
                if (mask & (1u32 << slot)) != 0 {
                    player_actions.push((slot, PlayerAction::decode(&mut r)?));
                }
            }
        }
        let sim_flags_a = r.read_u32(2)? as u8;
        let sim_flags_b = r.read_u32(2)? as u8;
        let (bookkeeping_queue, _, _) = read_queue(&mut r, false)?;
        let (game_queue, queue_flag_b4c, queue_flag_b4d) = read_queue(&mut r, true)?;
        let rem = r.remaining();

        Ok((
            Self {
                update_number,
                flags,
                player_actions,
                sim_flags_a,
                sim_flags_b,
                bookkeeping_queue,
                game_queue,
                queue_flag_b4c,
                queue_flag_b4d,
                camera_override,
                machine_update_flags,
                player_prediction_mask,
            },
            rem,
        ))
    }

    /// Encodes a `SimulationUpdate` into CU4 MSB-first packed bytes (`0x510ca0`).
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        // Outer flags matching clean-room playback/recording (`0x511170`)
        w.write_bool(false); // has_machines
        w.write_bool(false); // has_machine_action_masks
        w.write_bool(false); // has_player_prediction
        w.write_u32(self.machine_update_flags & 0x1_ffff, 17)?;
        for _ in 0..(self.machine_update_flags & 0x1_ffff).count_ones() {
            w.write_u32(0, 4)?;
        }

        match &self.camera_override {
            None => w.write_bool(false),
            Some(cam) => {
                w.write_bool(true);
                w.write_u32(cam.mode & 0x3, 2)?;
                if cam.mode != 0 {
                    w.write_u32(((cam.player_index + 1) as u32) & 0x1f, 5)?;
                    if cam.mode == 2 {
                        w.write_bytes(&cam.position_raw)?;
                        w.write_bytes(&cam.look_raw)?;
                        w.write_bool(cam.flag);
                    }
                }
            }
        }

        for _ in 0..4 {
            w.write_bool(false);
        }

        // Core (`0x511a40`)
        w.write_u32(self.update_number, 32)?;
        w.write_u32(u32::from(self.flags) & 0x1f, 5)?;
        if self.player_actions.is_empty() {
            w.write_bool(false);
        } else {
            w.write_bool(true);
            let mut mask = 0u32;
            let mut by_slot: [Option<&PlayerAction>; 16] = [None; 16];
            for (slot, act) in &self.player_actions {
                if *slot < 16 {
                    mask |= 1u32 << *slot;
                    by_slot[*slot as usize] = Some(act);
                }
            }
            w.write_u32(mask, 16)?;
            for act in by_slot.into_iter().flatten() {
                act.encode(&mut w)?;
            }
        }

        w.write_u32(u32::from(self.sim_flags_a) & 0x3, 2)?;
        w.write_u32(u32::from(self.sim_flags_b) & 0x3, 2)?;
        write_queue(&mut w, &self.bookkeeping_queue, None)?;
        write_queue(
            &mut w,
            &self.game_queue,
            Some((self.queue_flag_b4c, self.queue_flag_b4d)),
        )?;

        Ok(w.finish())
    }
}

/// One framed record in the `.film` stream (`0x1f9b8.._eof`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FilmStreamRecord {
    /// Record type `0` (`0x386aa0` / `0x385b60`): per-tick input and queue update.
    SimulationUpdate(SimulationUpdate),
    /// Record type `1` (`0x386e90` / `0x385d2b`): keyframe snapshot + Jenkins hash.
    GamestateHeader {
        tick: u32,
        expected_hash: u32,
        hash_valid: bool,
        payload: Vec<u8>,
    },
    /// Record type `2` (`0x386f36` / `0x385e38`): 28-byte gamestate footer.
    GamestateFooter {
        raw: Vec<u8>,
        aux_buffers: [i32; 2],
    },
    /// Record type `3` (`0x386fd0` / `0x3874f2`): auxiliary buffer index.
    GamestateAuxBuffer { buffer_index: u32 },
}

/// Complete decoded CU4 `.film` file: `0x1f9b8`-byte header + stream records + `_eof`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFilmDocument {
    pub header: SavedFilmHeader,
    pub records: Vec<FilmStreamRecord>,
    pub has_eof: bool,
}

fn score_prediction_lookahead(
    bytes: &[u8],
    mut pos: usize,
    pos_bits: usize,
    mut expected_tick: u32,
    is_sandbox: bool,
) -> usize {
    let mut matched = 0usize;
    while matched < 16 && pos + 4 <= bytes.len() {
        if &bytes[pos..pos + 4] == CHUNK_EOF {
            break;
        }
        let word = read_u32_le_at(bytes, pos);
        pos += 4;
        let rec_type = word >> 30;
        let rec_size = (word & 0x3fff_ffff) as usize;
        if pos + rec_size > bytes.len() {
            break;
        }
        match rec_type {
            0 => {
                if rec_size == 0 || rec_size > MAX_SIM_UPDATE_BYTES {
                    break;
                }
                let Ok((upd, rem)) = SimulationUpdate::decode_with_prediction_bits(
                    &bytes[pos..pos + rec_size],
                    Some(pos_bits),
                    is_sandbox,
                ) else {
                    break;
                };
                if rem >= 8 || upd.update_number != expected_tick {
                    break;
                }
                expected_tick = expected_tick.wrapping_add(1);
                matched += 1;
                pos += rec_size;
            }
            1 => {
                if rec_size != GAMESTATE_HEADER_RECORD_BYTES || pos + rec_size > bytes.len() {
                    break;
                }
                let payload_size = read_u32_le_at(bytes, pos) as usize;
                pos += rec_size + payload_size;
            }
            2 | 3 => pos += rec_size,
            _ => break,
        }
    }
    matched
}

fn probe_prediction_pos_bits(
    bytes: &[u8],
    next_pos: usize,
    slice: &[u8],
    last_update_number: Option<u32>,
    is_sandbox: bool,
) -> Result<(usize, SimulationUpdate)> {
    let mut seq_candidates = Vec::new();
    let mut any_candidates = Vec::new();
    for cand in 24usize..=78 {
        let Ok((upd, rem)) =
            SimulationUpdate::decode_with_prediction_bits(slice, Some(cand), is_sandbox)
        else {
            continue;
        };
        if rem >= 8 {
            continue;
        }
        if last_update_number.is_some_and(|prev| upd.update_number == prev.wrapping_add(1)) {
            seq_candidates.push((cand, upd));
        } else {
            any_candidates.push((cand, upd));
        }
    }
    let pool = if seq_candidates.is_empty() {
        any_candidates
    } else {
        seq_candidates
    };
    if pool.is_empty() {
        return Err(SimError::InvalidPacketField {
            field: "simulation_update_player_prediction",
            value: 1,
        });
    }
    if pool.len() == 1 {
        return Ok(pool.into_iter().next().unwrap());
    }
    Ok(pool
        .into_iter()
        .max_by_key(|(cand, upd)| {
            score_prediction_lookahead(
                bytes,
                next_pos,
                *cand,
                upd.update_number.wrapping_add(1),
                is_sandbox,
            )
        })
        .unwrap())
}

impl SavedFilmDocument {
    /// Extracts the merged player roster from BLF header slot 0 and every
    /// `SimulationQueueKind::PlayerConfiguration` (`9`) record in the stream.
    pub fn extract_players(&self) -> Vec<SavedFilmPlayerInfo> {
        let mut by_slot: BTreeMap<u8, SavedFilmPlayerInfo> = BTreeMap::new();
        for hp in &self.header.header_players {
            by_slot.insert(hp.slot, hp.clone());
        }
        for rec in &self.records {
            let FilmStreamRecord::SimulationUpdate(upd) = rec else {
                continue;
            };
            for elem in upd
                .bookkeeping_queue
                .iter()
                .chain(upd.game_queue.iter())
            {
                if elem.kind != SimulationQueueKind::PlayerConfiguration as u8 {
                    continue;
                }
                let Some(info) =
                    decode_player_configuration_queue_element(&elem.payload, upd.update_number)
                else {
                    continue;
                };
                match by_slot.get_mut(&info.slot) {
                    Some(existing) => {
                        if !info.gamertag.is_empty()
                            && (info.gamertag != "/dev/null"
                                || existing.gamertag.is_empty()
                                || existing.gamertag == "/dev/null")
                        {
                            existing.gamertag = info.gamertag;
                        }
                        if info.display_name.is_some() {
                            existing.display_name = info.display_name;
                        }
                        if info.service_tag.is_some() {
                            existing.service_tag = info.service_tag;
                        }
                        if info.team >= 0 || existing.team < 0 {
                            existing.team = info.team;
                        }
                        if info.xuid != 0 {
                            existing.xuid = info.xuid;
                        }
                        if info.player_identifier != 0 {
                            existing.player_identifier = info.player_identifier;
                        }
                        if info.machine_id.is_some() {
                            existing.machine_id = info.machine_id;
                        }
                        if info.primary_color.is_some() {
                            existing.primary_color = info.primary_color;
                        }
                        if info.secondary_color.is_some() {
                            existing.secondary_color = info.secondary_color;
                        }
                        if info.tertiary_color.is_some() {
                            existing.tertiary_color = info.tertiary_color;
                        }
                        existing.is_bot_or_left = info.is_bot_or_left;
                        existing.first_seen_tick =
                            existing.first_seen_tick.min(info.first_seen_tick);
                        existing.source = info.source;
                    }
                    None => {
                        by_slot.insert(info.slot, info);
                    }
                }
            }
        }
        by_slot.into_values().collect()
    }

    /// Parses a full uncompressed CU4 `.film` container into typed header and stream records.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let header = SavedFilmHeader::parse(bytes)?;
        let is_sandbox = header.game_mode == 3 && header.game_engine == 1;
        let mut cached_pred_pos_bits: Option<usize> = None;
        let mut last_update_number: Option<u32> = None;
        let mut pos = SAVED_FILM_HEADER_BYTES;
        let mut records = Vec::new();
        let mut has_eof = false;

        while pos + 4 <= bytes.len() {
            // Check `_eof` sentinel BEFORE decoding record header bits (`b"_eof"` top bits == 1).
            if &bytes[pos..pos + 4] == CHUNK_EOF {
                has_eof = true;
                break;
            }
            let word = read_u32_le_at(bytes, pos);
            pos += 4;
            let rec_type = word >> 30;
            let rec_size = (word & 0x3fff_ffff) as usize;
            if pos + rec_size > bytes.len() {
                return Err(SimError::InvalidPacketField {
                    field: "film_record_length",
                    value: rec_size as u64,
                });
            }
            match rec_type {
                0 => {
                    if rec_size == 0 || rec_size > MAX_SIM_UPDATE_BYTES {
                        return Err(SimError::InvalidPacketField {
                            field: "sim_update_size",
                            value: rec_size as u64,
                        });
                    }
                    let slice = &bytes[pos..pos + rec_size];
                    let update = match SimulationUpdate::decode_with_prediction_bits(
                        slice,
                        cached_pred_pos_bits,
                        is_sandbox,
                    ) {
                        Ok((upd, _)) => upd,
                        Err(SimError::InvalidPacketField {
                            field: "simulation_update_player_prediction",
                            ..
                        }) if cached_pred_pos_bits.is_none() => {
                            let (bits, upd) = probe_prediction_pos_bits(
                                bytes,
                                pos + rec_size,
                                slice,
                                last_update_number,
                                is_sandbox,
                            )?;
                            cached_pred_pos_bits = Some(bits);
                            upd
                        }
                        Err(e) => return Err(e),
                    };
                    last_update_number = Some(update.update_number);
                    pos += rec_size;
                    records.push(FilmStreamRecord::SimulationUpdate(update));
                }
                1 => {
                    if rec_size != GAMESTATE_HEADER_RECORD_BYTES {
                        return Err(SimError::InvalidPacketField {
                            field: "gamestate_header_size",
                            value: rec_size as u64,
                        });
                    }
                    let payload_size = read_u32_le_at(bytes, pos) as usize;
                    let expected_hash = read_u32_le_at(bytes, pos + 4);
                    let tick = read_u32_le_at(bytes, pos + 8);
                    pos += rec_size;
                    if pos + payload_size > bytes.len() {
                        return Err(SimError::InvalidPacketField {
                            field: "gamestate_payload_size",
                            value: payload_size as u64,
                        });
                    }
                    let payload = bytes[pos..pos + payload_size].to_vec();
                    let actual_hash = jenkins_hashlittle(&payload, GAMESTATE_HASH_INITVAL);
                    pos += payload_size;
                    records.push(FilmStreamRecord::GamestateHeader {
                        tick,
                        expected_hash,
                        hash_valid: actual_hash == expected_hash,
                        payload,
                    });
                }
                2 => {
                    if rec_size != GAMESTATE_FOOTER_RECORD_BYTES {
                        return Err(SimError::InvalidPacketField {
                            field: "gamestate_footer_size",
                            value: rec_size as u64,
                        });
                    }
                    let raw = bytes[pos..pos + rec_size].to_vec();
                    let aux0 = read_i32_le_at(&raw, 0x14);
                    let aux1 = read_i32_le_at(&raw, 0x18);
                    pos += rec_size;
                    records.push(FilmStreamRecord::GamestateFooter {
                        raw,
                        aux_buffers: [aux0, aux1],
                    });
                }
                3 => {
                    if rec_size != 4 {
                        return Err(SimError::InvalidPacketField {
                            field: "gamestate_aux_size",
                            value: rec_size as u64,
                        });
                    }
                    let buffer_index = read_u32_le_at(bytes, pos);
                    pos += rec_size;
                    records.push(FilmStreamRecord::GamestateAuxBuffer { buffer_index });
                }
                _ => {
                    return Err(SimError::InvalidPacketField {
                        field: "film_record_type",
                        value: u64::from(rec_type),
                    });
                }
            }
        }

        Ok(Self {
            header,
            records,
            has_eof,
        })
    }

    /// Encodes a complete CU4 `.film` file with `0x1f9b8` BLF header, framed records,
    /// `_eof` chunk (`0x11` B), and 16-byte alignment tail padding (`0x387e05..0x387fe0`).
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut stream = Vec::new();
        for rec in &self.records {
            match rec {
                FilmStreamRecord::SimulationUpdate(upd) => {
                    let payload = upd.encode()?;
                    if payload.is_empty() || payload.len() > MAX_SIM_UPDATE_BYTES {
                        return Err(SimError::InvalidPacketField {
                            field: "sim_update_size",
                            value: payload.len() as u64,
                        });
                    }
                    stream.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    stream.extend_from_slice(&payload);
                }
                FilmStreamRecord::GamestateHeader {
                    tick,
                    expected_hash: _,
                    hash_valid: _,
                    payload,
                } => {
                    let hash = jenkins_hashlittle(payload, GAMESTATE_HASH_INITVAL);
                    let word = (1u32 << 30) | (GAMESTATE_HEADER_RECORD_BYTES as u32);
                    stream.extend_from_slice(&word.to_le_bytes());
                    stream.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    stream.extend_from_slice(&hash.to_le_bytes());
                    stream.extend_from_slice(&tick.to_le_bytes());
                    stream.extend_from_slice(payload);
                }
                FilmStreamRecord::GamestateFooter { raw, aux_buffers } => {
                    let word = (2u32 << 30) | (GAMESTATE_FOOTER_RECORD_BYTES as u32);
                    stream.extend_from_slice(&word.to_le_bytes());
                    let mut buf = [0u8; GAMESTATE_FOOTER_RECORD_BYTES];
                    let n = raw.len().min(GAMESTATE_FOOTER_RECORD_BYTES);
                    buf[..n].copy_from_slice(&raw[..n]);
                    buf[0x14..0x18].copy_from_slice(&aux_buffers[0].to_le_bytes());
                    buf[0x18..0x1c].copy_from_slice(&aux_buffers[1].to_le_bytes());
                    stream.extend_from_slice(&buf);
                }
                FilmStreamRecord::GamestateAuxBuffer { buffer_index } => {
                    let word = (3u32 << 30) | 4u32;
                    stream.extend_from_slice(&word.to_le_bytes());
                    stream.extend_from_slice(&buffer_index.to_le_bytes());
                }
            }
        }

        let mut hdr = self.header.clone();
        let eof_offset = (SAVED_FILM_HEADER_BYTES + stream.len()) as u32;
        hdr.chdr_file_length = eof_offset;
        let mut out = hdr.encode(stream.len());
        out.extend_from_slice(&stream);

        if self.has_eof {
            out.extend_from_slice(CHUNK_EOF);
            out.extend_from_slice(&0x11u32.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&eof_offset.to_le_bytes());
            out.push(0);
            let pad = (16 - (out.len() % 16)) % 16;
            out.resize(out.len() + pad, 0);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{EditorRequest, RawObjectTagCodec, Vec3, WorldBounds};
    use crate::theater::inspect_saved_film_header;

    #[test]
    fn jenkins_hashlittle_matches_reference_vectors() {
        assert_eq!(jenkins_hashlittle(b"", 0), 0xdead_beef);
        assert_eq!(jenkins_hashlittle(b"", GAMESTATE_HASH_INITVAL), 0xdead_beee);
        assert_eq!(jenkins_hashlittle(b"abcdefghijkl", 0), 0x4012_f87b);
        assert_eq!(
            jenkins_hashlittle(b"abcdefghijkl", GAMESTATE_HASH_INITVAL),
            0x0b99_1b9d
        );
        assert_eq!(jenkins_hashlittle(b"abcdefghijkl0123456789ab", 0), 0x0b79_eac4);
        assert_eq!(
            jenkins_hashlittle(b"abcdefghijkl0123456789ab", GAMESTATE_HASH_INITVAL),
            0xfc75_3e10
        );
        assert_eq!(jenkins_hashlittle(b"Four score and seven years ago", 0), 0x1777_0551);
        assert_eq!(jenkins_hashlittle(b"Four score and seven years ago", 1), 0xcd62_8161);
        assert_eq!(
            jenkins_hashlittle(b"Four score and seven years ago", GAMESTATE_HASH_INITVAL),
            0xa893_2d25
        );
    }

    #[test]
    fn player_action_quantization_and_bitstream_roundtrip() {
        let act = PlayerAction {
            control_context: true,
            control_context_id: Some(2),
            control_flags: player_control_flag::JUMP | player_control_flag::FIRE_PRIMARY,
            action_flags: 0x0012_3456,
            yaw: 1.25,
            pitch: -0.35,
            aim_pitch: Some(0.15),
            throttle: [0.5, -1.0],
            analog_throttle: Some(0.75),
            has_look_velocity: true,
            flag_29: true,
            look_velocity: [-0.5, 0.0],
            vehicle_throttle_mode: 1,
            primary_trigger: 1.0,
            secondary_trigger: 0.25,
            desired_weapon_set: 1,
            weapon_slots: [Some(2), None],
            grenade_slot: Some(1),
            zoom_level: 0,
            analog_pair: [0.0, 1.0],
            requests: [
                Some(PlayerActionRequest {
                    kind: 2,
                    object_handle: 0x1234_5678,
                    seat_or_slot: Some(3),
                }),
                Some(PlayerActionRequest {
                    kind: 6,
                    object_handle: 0x9abc_def0,
                    seat_or_slot: Some(17),
                }),
                None,
            ],
            aim_target_flag: true,
            aim_extra: Some(9),
            extra_2b: 3,
            extra_32b: 0xdead_cafe,
        };

        let mut w = BitWriter::new();
        act.encode(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let decoded = PlayerAction::decode(&mut r).unwrap();

        assert_eq!(decoded.control_context, act.control_context);
        assert_eq!(decoded.control_context_id, act.control_context_id);
        assert_eq!(decoded.control_flags, act.control_flags);
        assert_eq!(decoded.action_flags, act.action_flags);
        assert!((decoded.yaw - act.yaw).abs() < 0.002);
        assert!((decoded.pitch - act.pitch).abs() < 0.004);
        assert!((decoded.aim_pitch.unwrap() - act.aim_pitch.unwrap()).abs() < 0.004);
        assert!((decoded.throttle[0] - act.throttle[0]).abs() < 0.08);
        assert!((decoded.throttle[1] - (-1.0)).abs() < 1e-4);
        assert!((decoded.analog_throttle.unwrap() - 0.75).abs() < 0.05);
        assert_eq!(decoded.weapon_slots, act.weapon_slots);
        assert_eq!(decoded.grenade_slot, act.grenade_slot);
        assert_eq!(decoded.requests, act.requests);
        assert_eq!(decoded.aim_target_flag, act.aim_target_flag);
        assert_eq!(decoded.aim_extra, act.aim_extra);
        assert_eq!(decoded.extra_32b, act.extra_32b);
    }

    #[test]
    fn saved_film_document_full_container_roundtrip() {
        let req = EditorRequest::PlaceObject {
            player: Some(0),
            palette: 1,
            entry: 2,
            variant: 3,
            position: Vec3::new(10.0, -4.0, 2.5),
        };
        let req_bytes = req
            .encode_local_queue_0b(&WorldBounds::default(), &RawObjectTagCodec)
            .unwrap();

        let doc = SavedFilmDocument {
            header: SavedFilmHeader {
                length_in_ticks: 2,
                scenario_path: "levels\\multi\\forge_world\\forge_world".into(),
                tick_rate: 60,
                saved_film_mode: 1,
                ..SavedFilmHeader::default()
            },
            records: vec![
                FilmStreamRecord::GamestateHeader {
                    tick: 0,
                    expected_hash: 0,
                    hash_valid: true,
                    payload: vec![0xaa, 0xbb, 0xcc, 0xdd, 0xee],
                },
                FilmStreamRecord::GamestateAuxBuffer { buffer_index: 7 },
                FilmStreamRecord::GamestateFooter {
                    raw: vec![0x42; GAMESTATE_FOOTER_RECORD_BYTES],
                    aux_buffers: [7, -1],
                },
                FilmStreamRecord::SimulationUpdate(SimulationUpdate {
                    update_number: 1,
                    flags: 3,
                    player_actions: vec![(
                        0,
                        PlayerAction {
                            primary_trigger: 1.0,
                            throttle: [1.0, 0.0],
                            ..PlayerAction::default()
                        },
                    )],
                    game_queue: vec![SimulationQueueElement {
                        kind: SimulationQueueKind::EditorRequest as u8,
                        subtype_a: 0,
                        subtype_b: 0,
                        sequence: 1,
                        payload: req_bytes,
                    }],
                    ..SimulationUpdate::default()
                }),
            ],
            has_eof: true,
        };

        let encoded = doc.encode().unwrap();
        assert_eq!(encoded.len() % 16, 0);
        assert_eq!(&encoded[OFFSET_BLF..OFFSET_BLF + 4], CHUNK_BLF);
        assert_eq!(&encoded[OFFSET_CHDR..OFFSET_CHDR + 4], CHUNK_CHDR);
        assert_eq!(&encoded[OFFSET_ATHR..OFFSET_ATHR + 4], CHUNK_ATHR);
        assert_eq!(&encoded[OFFSET_FLMH..OFFSET_FLMH + 4], CHUNK_FLMH);
        assert_eq!(&encoded[OFFSET_SSIG..OFFSET_SSIG + 4], CHUNK_SSIG);
        assert_eq!(&encoded[OFFSET_FLMD..OFFSET_FLMD + 4], CHUNK_FLMD);

        let summary = inspect_saved_film_header(&encoded);
        assert!(summary.magic_found);
        assert_eq!(summary.tick_rate, 60);
        assert_eq!(
            summary.film_mode,
            Some(crate::theater::SavedFilmMode::LocalPlayback)
        );

        let parsed = SavedFilmDocument::parse(&encoded).unwrap();
        assert!(parsed.has_eof);
        assert_eq!(parsed.header.scenario_path, doc.header.scenario_path);
        assert_eq!(parsed.records.len(), 4);
        match &parsed.records[0] {
            FilmStreamRecord::GamestateHeader {
                tick,
                hash_valid,
                payload,
                ..
            } => {
                assert_eq!(*tick, 0);
                assert!(*hash_valid);
                assert_eq!(payload, &[0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
            }
            other => panic!("unexpected record 0: {other:?}"),
        }
        match &parsed.records[3] {
            FilmStreamRecord::SimulationUpdate(u) => {
                assert_eq!(u.update_number, 1);
                assert_eq!(u.player_actions.len(), 1);
                assert_eq!(u.game_queue.len(), 1);
                assert_eq!(
                    u.game_queue[0].kind,
                    SimulationQueueKind::EditorRequest as u8
                );
            }
            other => panic!("unexpected record 3: {other:?}"),
        }
    }

    #[test]
    fn aim_assist_target_and_player_prediction_skip_decode_cleanly() {
        // Synthetic PlayerAction carrying aim_assist (`0x27b470`) with target_kind=1 and flags&2 vector.
        let mut w = BitWriter::new();
        w.write_bool(false); // control_context
        w.write_bool(false); // control_flags
        w.write_bool(false); // action_flags
        w.write_u32(0, 13).unwrap(); // yaw
        w.write_u32(2048, 12).unwrap(); // pitch
        w.write_bool(false); // aim_pitch
        w.write_u32(0, 5).unwrap(); // throttle x
        w.write_u32(0, 5).unwrap(); // throttle y
        w.write_bool(false); // analog_throttle
        w.write_bool(false); // has_look_velocity
        w.write_bool(false); // flag_29
        w.write_u32(0, 2).unwrap(); // vehicle_throttle_mode
        w.write_bool(false); // triggers
        w.write_u32(0, 3).unwrap(); // desired_weapon_set
        write_inv_opt_u32(&mut w, None, 2).unwrap();
        write_inv_opt_u32(&mut w, None, 2).unwrap();
        write_inv_opt_u32(&mut w, None, 1).unwrap();
        w.write_u32(0, 2).unwrap(); // zoom_level
        w.write_bool(false); // respawn loadout
        w.write_u32(0, 5).unwrap(); // analog_pair[0]
        w.write_u32(0, 5).unwrap(); // analog_pair[1]
        for _ in 0..3 {
            w.write_u32(0, 4).unwrap();
        }
        // Aim assist (`0x27b470`): target_kind=1 (obj + node), flags=2 (dir=20 + mag=14)
        w.write_bool(true);
        w.write_bool(true);
        w.write_u32(1, 2).unwrap();
        w.write_u32(0x1234_5678, 32).unwrap();
        w.write_bool(false);
        w.write_u32(7, 5).unwrap();
        w.write_u32(3, 4).unwrap();
        w.write_u32(4, 4).unwrap();
        w.write_u32(2, 4).unwrap();
        w.write_bool(false);
        w.write_u64(0, 34).unwrap();
        w.write_bool(true); // aim_extra
        w.write_u32(5, 4).unwrap();
        w.write_u32(1, 2).unwrap(); // extra_2b
        w.write_u32(0xdead_beef, 32).unwrap(); // extra_32b
        let pa_bytes = w.finish();
        let mut pa_reader = BitReader::new(&pa_bytes);
        let pa = PlayerAction::decode(&mut pa_reader).unwrap();
        assert_eq!(pa.aim_extra, Some(5));
        assert_eq!(pa.extra_2b, 1);
        assert_eq!(pa.extra_32b, 0xdead_beef);

        // Synthetic SimulationUpdate with has_player_prediction=1 (slot 1, flags=3, default bounds, pos_bits=39)
        let mut sw = BitWriter::new();
        sw.write_bool(false);
        sw.write_bool(false);
        sw.write_bool(true); // has_player_prediction
        sw.write_u32(0x0002, 16).unwrap(); // slot 1
        sw.write_u32(3, 2).unwrap(); // flags=3 (has state)
        sw.write_u32(0, 2).unwrap(); // mode
        sw.write_u32(0, 13 + 12).unwrap(); // yaw + pitch
        sw.write_u32(9, 32).unwrap(); // tick
        sw.write_bool(false); // h1
        sw.write_u32(0, 2).unwrap();
        for _ in 0..3 {
            sw.write_u32(0, 5).unwrap();
            sw.write_bool(false);
        }
        sw.write_u32(0, 3).unwrap();
        sw.write_bool(true);
        sw.write_bool(true);
        sw.write_bool(false); // h2
        sw.write_bool(false); // h3 (no parent)
        sw.write_bool(true); // use_default_bounds
        sw.write_u64(0x12_3456_789a, 39).unwrap();
        sw.write_bool(true); // zero normal orientation
        sw.write_u32(0, 8).unwrap(); // orient angle
        sw.write_bool(true); // zero lin vel
        sw.write_bool(true); // zero ang vel
        sw.write_u32(2, 3).unwrap(); // trailing 3b
        sw.write_u32(0, 17).unwrap(); // machine_update_flags
        sw.write_bool(false); // cam
        for _ in 0..4 {
            sw.write_bool(false);
        }
        sw.write_u32(10, 32).unwrap(); // update_number
        sw.write_u32(0, 5).unwrap();
        sw.write_bool(false);
        sw.write_u32(0, 2).unwrap();
        sw.write_u32(0, 2).unwrap();
        sw.write_u32(0, 12).unwrap();
        sw.write_u32(0, 17).unwrap();
        sw.write_u32(0, 12).unwrap();
        sw.write_u32(0, 17).unwrap();
        sw.write_bool(false);
        sw.write_bool(false);
        let bytes = sw.finish();
        let (upd, rem) =
            SimulationUpdate::decode_with_prediction_bits(&bytes, Some(39), false).unwrap();
        assert_eq!(upd.player_prediction_mask, 0x0002);
        assert_eq!(upd.update_number, 10);
        assert!(rem < 8);
    }

    #[test]
    fn player_configuration_queue_element_decodes_gamertag_service_tag_and_team() {
        let mut w = BitWriter::new();
        w.write_u32(2, 4).unwrap(); // slot 2
        w.write_bytes(&0x1122_3344_5566_7788u64.to_le_bytes()).unwrap();
        w.write_u32(3, 3).unwrap(); // sub_op=3
        w.write_bool(false); // not bot
        w.write_bool(false);
        w.write_bytes(&[1, 2, 3, 4, 5, 6]).unwrap(); // machine_id
        w.write_u32(0, 2).unwrap();
        w.write_u32(0, 2).unwrap();

        // Client config (`0x514190`): gamertag "Kat" + NUL
        w.write_bool(true);
        for ch in ["Kat".encode_utf16().collect::<Vec<u16>>(), vec![0]].concat() {
            w.write_u32(u32::from(ch), 16).unwrap();
        }
        w.write_bool(true); // xuid
        w.write_bytes(&0x9988_7766_5544_3322u64.to_le_bytes()).unwrap();
        w.write_bool(true); // appearance (`0x514e00`)
        w.write_u32(0, 2).unwrap();
        w.write_u32(5, 6).unwrap(); // primary 4
        w.write_u32(6, 6).unwrap(); // secondary 5
        w.write_u32(0, 6).unwrap(); // tertiary -1
        w.write_bool(true); // female
        w.write_u32(0, 4).unwrap(); // 0 armor overrides
        w.write_bool(false); // optional emblem
        for _ in 0..4 {
            w.write_bool(true);
        }
        // Service tag "KAT\0": range 1 starts at 0x20 (' ') so code - 0x20 + 1
        for cp in [b'K' as u32 - 0x20 + 1, b'A' as u32 - 0x20 + 1, b'T' as u32 - 0x20 + 1, 0] {
            w.write_u32(cp, 8).unwrap();
        }
        for _ in 0..35 {
            w.write_bool(false);
        }
        w.write_bool(false); // 3b skipped
        w.write_bool(false); // desired team skipped
        w.write_bool(false); // 1b skipped
        w.write_bool(false); // model skipped

        // Host config (`0x514590`): display name + team 1 (Blue => 1+1=2)
        w.write_bool(false);
        w.write_bool(true);
        w.write_u32(2, 5).unwrap();
        w.write_bool(false);

        let bytes = w.finish();
        let info = decode_player_configuration_queue_element(&bytes, 1).unwrap();
        assert_eq!(info.slot, 2);
        assert_eq!(info.gamertag, "Kat");
        assert_eq!(info.service_tag.as_deref(), Some("KAT"));
        assert_eq!(info.team, 1);
        assert_eq!(info.xuid, 0x9988_7766_5544_3322);
        assert_eq!(info.primary_color, Some(4));
        assert_eq!(info.secondary_color, Some(5));
        assert_eq!(info.machine_id, Some([1, 2, 3, 4, 5, 6]));
    }
}
