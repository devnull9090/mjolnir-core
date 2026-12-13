//! Clean-room CU4 bit-schema codecs for `unit` (`flags 23..=26`, `dll+0x54c520` /
//! `dll+0x54cfd0`) and `biped` (`flags 27..=63`, `dll+0x4e6b70` / `dll+0x4e8e10`).
//!
//! `biped` (`state_size = 1592` B, `64` dirty flags) inherits `mover` (`0..=22`)
//! and `unit` (`23..=26`), extending `unit`'s `0x4d8`-byte baseline with 37
//! biped-specific dirty flags partitioned into CU4's exact 6 section-skip
//! boundaries (`[28, 33, 38, 43, 48, 52]`).

use crate::bitstream::{BitReader, BitWriter};
use crate::replication::motion::{
    decode_throttle_5bit, decode_trigger_5bit, encode_throttle_5bit, encode_trigger_5bit,
};
use crate::{Result, SimError};

/// Verified CU4 `unit` baseline size (`0x4d8` = 1,240 bytes) before `biped`/`vehicle` extension.
pub const UNIT_STATE_SIZE_BYTES: usize = 0x4d8;
/// Verified CU4 `biped` replicated state size (`1592` bytes, flags `0..=63`).
pub const BIPED_STATE_SIZE_BYTES: usize = 1592;
/// Exact CU4 `biped` extension section-skip boundaries (`dll+0x4e8e10` / `dll+0x4e6b70`).
pub const BIPED_SECTION_STARTS: [u32; 6] = [28, 33, 38, 43, 48, 52];

const UNIT_FRAC_12BIT_STEP: f32 = 0.000_244_259_9;
const UNIT_FRAC_7BIT_STEP: f32 = 0.007_936_508; // 1.0 / 126.0
const SYNC_ORIGIN_TIME_LOG_SCALE: f32 = 537.224_37;
const SYNC_DURATION_LOG_SCALE: f32 = 857.347_6;
const POLAR_ELEV_STEP: f32 = 0.001_533_980_8; // pi / 2048
const POLAR_AZIMUTH_STEP: f32 = 0.003_067_961_7; // tau / 2048
const POLAR_AZIMUTH_BIAS: f32 = -3.140_058_8;

/// Section-skip encoder/decoder cursor matching CU4's replication group skip framing.
#[derive(Debug, Default)]
pub(crate) struct SectionCursor<'a> {
    boundaries: &'a [u32],
    next_idx: usize,
    skipping: bool,
}

impl<'a> SectionCursor<'a> {
    pub(crate) fn new(boundaries: &'a [u32]) -> Self {
        Self {
            boundaries,
            next_idx: 0,
            skipping: false,
        }
    }

    pub(crate) fn write_flag(
        &mut self,
        w: &mut BitWriter,
        flag: u32,
        group_end_exclusive: u32,
        dirty_mask: u64,
    ) -> bool {
        if self.next_idx < self.boundaries.len() && self.boundaries[self.next_idx] == flag {
            let group_end = if self.next_idx + 1 < self.boundaries.len() {
                self.boundaries[self.next_idx + 1]
            } else {
                group_end_exclusive
            };
            let span = group_end - flag;
            let mask = if span >= 64 {
                u64::MAX
            } else {
                ((1u64 << span) - 1) << flag
            };
            let any = (dirty_mask & mask) != 0;
            w.write_bool(any);
            self.skipping = !any;
            self.next_idx += 1;
        }
        if self.skipping {
            return false;
        }
        let present = ((dirty_mask >> flag) & 1) != 0;
        w.write_bool(present);
        present
    }

    pub(crate) fn read_flag(&mut self, r: &mut BitReader<'_>, flag: u32) -> Result<bool> {
        if self.next_idx < self.boundaries.len() && self.boundaries[self.next_idx] == flag {
            self.skipping = !r.read_bool()?;
            self.next_idx += 1;
        }
        if self.skipping {
            return Ok(false);
        }
        r.read_bool()
    }
}

pub(crate) fn encode_unit_fraction(v: f32, bits: u32) -> u32 {
    let max_code = (1u32 << bits) - 1;
    let clamped = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if clamped <= 0.0 {
        return 0;
    }
    if clamped >= 1.0 {
        return max_code;
    }
    let interior = (max_code - 1) as f32;
    let raw = 1 + (clamped * interior) as i32;
    raw.clamp(1, (max_code - 1) as i32) as u32
}

pub(crate) fn decode_unit_fraction(code: u32, bits: u32, interior_step: f32) -> f32 {
    let max_code = (1u32 << bits) - 1;
    let c = code & max_code;
    if c == 0 {
        0.0
    } else if c == max_code {
        1.0
    } else {
        (((c - 1) as f32) + 0.5) * interior_step
    }
}

pub(crate) fn encode_log_f32(v: f32, bias: f32, scale: f32, max_code: u32) -> u32 {
    if !v.is_finite() || v + bias <= 0.0 {
        return 0;
    }
    let raw = ((v + bias).ln() * scale) as i32;
    raw.clamp(0, max_code as i32) as u32
}

pub(crate) fn decode_log_f32(code: u32, bias: f32, scale: f32) -> f32 {
    ((code as f32) / scale).exp() - bias
}

pub(crate) fn write_entity_ref(
    w: &mut BitWriter,
    entity_index: Option<u32>,
    bits: u32,
) -> Result<()> {
    match entity_index {
        None => {
            w.write_bool(false);
            Ok(())
        }
        Some(idx) => {
            w.write_bool(true);
            w.write_u32(idx, bits)
        }
    }
}

pub(crate) fn read_entity_ref(r: &mut BitReader<'_>, bits: u32) -> Result<Option<u32>> {
    if !r.read_bool()? {
        Ok(None)
    } else {
        Ok(Some(r.read_u32(bits)?))
    }
}

pub(crate) fn write_opt_object_handle(w: &mut BitWriter, handle: Option<u32>) -> Result<()> {
    match handle {
        None => {
            w.write_bool(false);
            Ok(())
        }
        Some(h) => {
            w.write_bool(true);
            w.write_u32(h, 32)
        }
    }
}

pub(crate) fn read_opt_object_handle(r: &mut BitReader<'_>) -> Result<Option<u32>> {
    if !r.read_bool()? {
        Ok(None)
    } else {
        Ok(Some(r.read_u32(32)?))
    }
}

/// Writes a 19-bit quantized unit vector (`dll+0x3f57d0`: 3b octant + 8b U + 8b V).
pub(crate) fn write_unit_vec_19bit(w: &mut BitWriter, v: [f32; 3]) -> Result<()> {
    let octant = ((v[0] < 0.0) as u32) << 2 | ((v[1] < 0.0) as u32) << 1 | ((v[2] < 0.0) as u32);
    let ax = v[0].abs();
    let ay = v[1].abs();
    let az = v[2].abs();
    let sum = (ax + ay + az).max(1e-6);
    let u = ((ax / sum) * 255.0).round().clamp(0.0, 255.0) as u32;
    let t = ((ay / sum) * 255.0).round().clamp(0.0, 255.0) as u32;
    let packed = (octant << 16) | (u << 8) | t;
    w.write_u32(packed, 19)
}

/// Reads a 19-bit quantized unit vector (`dll+0x3f57d0`).
pub(crate) fn read_unit_vec_19bit(r: &mut BitReader<'_>) -> Result<[f32; 3]> {
    let packed = r.read_u32(19)?;
    let octant = (packed >> 16) & 0x7;
    let u = ((packed >> 8) & 0xff) as f32 / 255.0;
    let t = (packed & 0xff) as f32 / 255.0;
    let w = (1.0 - u - t).max(0.0);
    let len = (u * u + t * t + w * w).sqrt().max(1e-6);
    let mut x = u / len;
    let mut y = t / len;
    let mut z = w / len;
    if (octant & 4) != 0 {
        x = -x;
    }
    if (octant & 2) != 0 {
        y = -y;
    }
    if (octant & 1) != 0 {
        z = -z;
    }
    Ok([x, y, z])
}

/// Quantized world position (`dll+0x50e990` / `0x50e400`: 16-bit per axis in `[-512, +512]` wu).
pub(crate) fn write_pos_16bit(w: &mut BitWriter, pos: [f32; 3]) -> Result<()> {
    for &c in &pos {
        let norm = ((c + 512.0) / 1024.0).clamp(0.0, 1.0);
        let q = (norm * 65535.0).round() as u32;
        w.write_u32(q, 16)?;
    }
    Ok(())
}

/// Reads a 16-bit-per-axis quantized world position.
pub(crate) fn read_pos_16bit(r: &mut BitReader<'_>) -> Result<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for c in &mut out {
        let q = r.read_u32(16)? as f32;
        *c = (q / 65535.0) * 1024.0 - 512.0;
    }
    Ok(out)
}

pub(crate) fn write_aiming_polar_23bit(w: &mut BitWriter, dir: [f32; 3]) -> Result<()> {
    let z = dir[2].clamp(-1.0, 1.0);
    let elev = z.acos();
    let az = dir[1].atan2(dir[0]);
    let elev_code = ((elev / POLAR_ELEV_STEP) - 0.5).round().clamp(0.0, 4095.0) as u32;
    let az_code = ((az - POLAR_AZIMUTH_BIAS) / POLAR_AZIMUTH_STEP)
        .round()
        .clamp(0.0, 2047.0) as u32;
    w.write_u32(elev_code, 12)?;
    w.write_u32(az_code, 11)
}

pub(crate) fn read_aiming_polar_23bit(r: &mut BitReader<'_>) -> Result<[f32; 3]> {
    let elev_code = r.read_u32(12)?;
    let az_code = r.read_u32(11)?;
    let elev = ((elev_code as f32) + 0.5) * POLAR_ELEV_STEP;
    let az = (az_code as f32) * POLAR_AZIMUTH_STEP + POLAR_AZIMUTH_BIAS;
    let (se, ce) = elev.sin_cos();
    let (sa, ca) = az.sin_cos();
    let out = [ca * se, sa * se, ce];
    let norm_err = (out[0] * out[0] + out[1] * out[1] + out[2] * out[2] - 1.0).abs();
    if !norm_err.is_finite() || norm_err >= 0.001 {
        return Err(SimError::InvalidPacketField {
            field: "biped_aiming_vector_norm",
            value: u64::from(elev_code),
        });
    }
    Ok(out)
}

/// CU4 `unit` Flag 24 weapon-set selection (`dll+0x512060` / `dll+0x5120d0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponSetSelection {
    /// `-1..=6` encoded as 3-bit `(desired_weapon_set + 1)`.
    pub desired_weapon_set: i16,
    /// Weapon slot A (`Some(0..=3)` or `None`). Must differ from `slot_b` when both `Some`.
    pub slot_a: Option<u8>,
    /// Weapon slot B (`Some(0..=3)` or `None`).
    pub slot_b: Option<u8>,
}

impl WeaponSetSelection {
    pub fn encode(&self, w: &mut BitWriter) -> Result<()> {
        if !(-1..=6).contains(&self.desired_weapon_set) {
            return Err(SimError::InvalidPacketField {
                field: "desired_weapon_set",
                value: self.desired_weapon_set as u64,
            });
        }
        validate_weapon_slot_pair(self.slot_a, self.slot_b)?;
        w.write_u32((self.desired_weapon_set + 1) as u32, 3)?;
        write_opt_slot2(w, self.slot_a)?;
        write_opt_slot2(w, self.slot_b)
    }

    pub fn decode(r: &mut BitReader<'_>) -> Result<Self> {
        let desired_weapon_set = (r.read_u32(3)? as i16) - 1;
        let slot_a = read_opt_slot2(r)?;
        let slot_b = read_opt_slot2(r)?;
        validate_weapon_slot_pair(slot_a, slot_b)?;
        Ok(Self {
            desired_weapon_set,
            slot_a,
            slot_b,
        })
    }
}

fn write_opt_slot2(w: &mut BitWriter, slot: Option<u8>) -> Result<()> {
    match slot {
        None => {
            w.write_bool(true);
            Ok(())
        }
        Some(v) => {
            if v > 3 {
                return Err(SimError::InvalidPacketField {
                    field: "weapon_slot",
                    value: u64::from(v),
                });
            }
            w.write_bool(false);
            w.write_u32(u32::from(v), 2)
        }
    }
}

fn read_opt_slot2(r: &mut BitReader<'_>) -> Result<Option<u8>> {
    if r.read_bool()? {
        Ok(None)
    } else {
        Ok(Some(r.read_u32(2)? as u8))
    }
}

fn validate_weapon_slot_pair(slot_a: Option<u8>, slot_b: Option<u8>) -> Result<()> {
    if let (Some(a), Some(b)) = (slot_a, slot_b) {
        if a == b {
            return Err(SimError::InvalidPacketField {
                field: "weapon_set_slot_pair",
                value: u64::from(a),
            });
        }
    }
    Ok(())
}

/// `unit` Flag 23 AI/control state tag (`dll+0x4dd6d0` / `dll+0x4dde40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitAiStateRef {
    None,
    /// Preset table index (`0..=10`, 4 bits, `dll+0x8bd2e0`).
    PresetTable(u8),
    /// Unlisted 32-bit raw datum.
    RawDatum(u32),
}

/// `unit` Flag 23 (`0x17`) decoded block (`0x420..0x4b0` B, `dll+0x4dd6d0` / `dll+0x4dde40`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitControlState {
    pub ai_state: UnitAiStateRef,
    pub action_flag_bit0: bool,
    /// 17-bit compressed `control_flags` mask (`0` omits the 17-bit word).
    pub compressed_control_flags: u32,
    pub throttle: [f32; 3],
    /// Present when compressed flags include bit 12 or bit 14 (`raw & 0xa5_0000_0000 != 0`).
    pub extra_crouch_or_boost: (bool, bool),
    pub facing_vector: [f32; 3],
    pub aiming_vector: [f32; 3],
    pub looking_vector: [f32; 3],
    /// Present when compressed control flags include bit 10 (`raw & (1 << 23) != 0`).
    pub gaze_world_pos: Option<[f32; 3]>,
    pub trigger_level: f32,
}

impl UnitControlState {
    pub fn encode(&self, w: &mut BitWriter) -> Result<()> {
        match self.ai_state {
            UnitAiStateRef::PresetTable(idx) => {
                if idx > 10 {
                    return Err(SimError::InvalidPacketField {
                        field: "unit_ai_preset",
                        value: u64::from(idx),
                    });
                }
                w.write_bool(true);
                w.write_u32(u32::from(idx), 4)?;
            }
            UnitAiStateRef::None => {
                w.write_bool(false);
                w.write_bool(false);
            }
            UnitAiStateRef::RawDatum(raw) => {
                w.write_bool(false);
                w.write_bool(true);
                w.write_u32(raw, 32)?;
            }
        }
        w.write_bool(self.action_flag_bit0);
        if self.compressed_control_flags == 0 {
            w.write_bool(false);
        } else {
            w.write_bool(true);
            w.write_u32(self.compressed_control_flags, 17)?;
        }
        for &axis in &self.throttle {
            w.write_u32(encode_throttle_5bit(axis), 5)?;
        }
        if (self.compressed_control_flags & 0x5000) != 0 {
            w.write_bool(self.extra_crouch_or_boost.0);
            w.write_bool(self.extra_crouch_or_boost.1);
        }
        write_unit_vec_19bit(w, self.facing_vector)?;
        write_unit_vec_19bit(w, self.aiming_vector)?;
        write_unit_vec_19bit(w, self.looking_vector)?;
        if (self.compressed_control_flags & (1 << 10)) != 0 {
            let pos = self.gaze_world_pos.unwrap_or([0.0; 3]);
            write_pos_16bit(w, pos)?;
        }
        if self.trigger_level <= 0.0 {
            w.write_bool(false);
        } else {
            w.write_bool(true);
            w.write_u32(encode_trigger_5bit(self.trigger_level), 5)?;
        }
        Ok(())
    }

    pub fn decode(r: &mut BitReader<'_>) -> Result<Self> {
        let ai_state = if r.read_bool()? {
            let idx = r.read_u32(4)? as u8;
            if idx > 10 {
                return Err(SimError::InvalidPacketField {
                    field: "unit_ai_preset",
                    value: u64::from(idx),
                });
            }
            UnitAiStateRef::PresetTable(idx)
        } else if r.read_bool()? {
            UnitAiStateRef::RawDatum(r.read_u32(32)?)
        } else {
            UnitAiStateRef::None
        };
        let action_flag_bit0 = r.read_bool()?;
        let compressed_control_flags = if r.read_bool()? { r.read_u32(17)? } else { 0 };
        let throttle = [
            decode_throttle_5bit(r.read_u32(5)?),
            decode_throttle_5bit(r.read_u32(5)?),
            decode_throttle_5bit(r.read_u32(5)?),
        ];
        let extra_crouch_or_boost = if (compressed_control_flags & 0x5000) != 0 {
            (r.read_bool()?, r.read_bool()?)
        } else {
            (false, false)
        };
        let facing_vector = read_unit_vec_19bit(r)?;
        let aiming_vector = read_unit_vec_19bit(r)?;
        let looking_vector = read_unit_vec_19bit(r)?;
        let gaze_world_pos = if (compressed_control_flags & (1 << 10)) != 0 {
            Some(read_pos_16bit(r)?)
        } else {
            None
        };
        let trigger_level = if r.read_bool()? {
            decode_trigger_5bit(r.read_u32(5)?)
        } else {
            0.0
        };
        Ok(Self {
            ai_state,
            action_flag_bit0,
            compressed_control_flags,
            throttle,
            extra_crouch_or_boost,
            facing_vector,
            aiming_vector,
            looking_vector,
            gaze_world_pos,
            trigger_level,
        })
    }
}

/// `unit` Flag 25 (`0x19`) sync action payload (`+0x4b4..+0x4d0`, `dll+0x54c520`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitSyncActionState {
    pub active: bool,
    pub sync_type: u8,
    pub is_flag: bool,
    pub jmad_tag_datum: u32,
    pub target_object_handle: Option<u32>,
    pub sync_entity_ref: Option<u32>,
    pub origin_time: Option<f32>,
    pub duration: Option<f32>,
}

/// `unit` Flag 26 (`0x1a`) animation baseline (`+0x4d0..+0x4d8`, `dll+0x54c520`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitAnimationState {
    pub state_a: Option<u8>,
    pub state_b: i16,
    pub anim_fraction: f32,
}

/// CU4 `unit` extension fields (`flags 23..=26`, `0x420..0x4d8` B, `dll+0x54c520` / `0x54cfd0`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UnitExtensionState {
    pub dirty_flags: u32,
    pub control: Option<UnitControlState>,
    pub weapon_set: Option<WeaponSetSelection>,
    pub sync_action: Option<UnitSyncActionState>,
    pub animation: Option<UnitAnimationState>,
}

impl UnitExtensionState {
    pub fn encode(&self, w: &mut BitWriter) -> Result<u32> {
        let mut written = 0u32;
        let bit23 = (self.dirty_flags & (1 << 23)) != 0 && self.control.is_some();
        w.write_bool(bit23);
        if bit23 {
            written |= 1 << 23;
            self.control.as_ref().expect("checked").encode(w)?;
        }

        let bit24 = (self.dirty_flags & (1 << 24)) != 0 && self.weapon_set.is_some();
        w.write_bool(bit24);
        if bit24 {
            written |= 1 << 24;
            self.weapon_set.as_ref().expect("checked").encode(w)?;
        }

        let bit25 = (self.dirty_flags & (1 << 25)) != 0 && self.sync_action.is_some();
        w.write_bool(bit25);
        if bit25 {
            written |= 1 << 25;
            let sa = self.sync_action.as_ref().expect("checked");
            w.write_bool(sa.active);
            if sa.active {
                w.write_u32(u32::from(sa.sync_type), 5)?;
                w.write_bool(sa.is_flag);
                if !sa.is_flag {
                    w.write_u32(sa.jmad_tag_datum, 32)?;
                }
                write_opt_object_handle(w, sa.target_object_handle)?;
                write_entity_ref(w, sa.sync_entity_ref, 28)?;
                w.write_bool(sa.origin_time.is_some());
                if let Some(t) = sa.origin_time {
                    w.write_u32(encode_log_f32(t, 0.5, SYNC_ORIGIN_TIME_LOG_SCALE, 0xfff), 12)?;
                }
                w.write_bool(sa.duration.is_some());
                if let Some(d) = sa.duration {
                    w.write_u32(encode_log_f32(d, 0.9, SYNC_DURATION_LOG_SCALE, 0x7ff), 11)?;
                }
            }
        }

        let bit26 = (self.dirty_flags & (1 << 26)) != 0;
        w.write_bool(bit26);
        if bit26 {
            written |= 1 << 26;
            match self.animation {
                None => w.write_bool(false),
                Some(anim) => {
                    w.write_bool(true);
                    match anim.state_a {
                        None => w.write_bool(true),
                        Some(a) => {
                            w.write_bool(false);
                            w.write_u32(u32::from(a), 3)?;
                        }
                    }
                    w.write_u32((anim.state_b as u32) & 0x7ff, 11)?;
                    if anim.state_b >= 0 {
                        w.write_u32(encode_unit_fraction(anim.anim_fraction, 12), 12)?;
                    }
                }
            }
        }
        Ok(written)
    }

    pub fn decode(r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self::default();
        if r.read_bool()? {
            out.dirty_flags |= 1 << 23;
            out.control = Some(UnitControlState::decode(r)?);
        }
        if r.read_bool()? {
            out.dirty_flags |= 1 << 24;
            out.weapon_set = Some(WeaponSetSelection::decode(r)?);
        }
        if r.read_bool()? {
            out.dirty_flags |= 1 << 25;
            let active = r.read_bool()?;
            let sa = if active {
                let sync_type = r.read_u32(5)? as u8;
                let is_flag = r.read_bool()?;
                let jmad_tag_datum = if !is_flag { r.read_u32(32)? } else { u32::MAX };
                let target_object_handle = read_opt_object_handle(r)?;
                let sync_entity_ref = read_entity_ref(r, 28)?;
                let origin_time = if r.read_bool()? {
                    Some(decode_log_f32(r.read_u32(12)?, 0.5, SYNC_ORIGIN_TIME_LOG_SCALE))
                } else {
                    None
                };
                let duration = if r.read_bool()? {
                    Some(decode_log_f32(r.read_u32(11)?, 0.9, SYNC_DURATION_LOG_SCALE))
                } else {
                    None
                };
                UnitSyncActionState {
                    active,
                    sync_type,
                    is_flag,
                    jmad_tag_datum,
                    target_object_handle,
                    sync_entity_ref,
                    origin_time,
                    duration,
                }
            } else {
                UnitSyncActionState {
                    active: false,
                    sync_type: 0,
                    is_flag: false,
                    jmad_tag_datum: u32::MAX,
                    target_object_handle: None,
                    sync_entity_ref: None,
                    origin_time: None,
                    duration: None,
                }
            };
            out.sync_action = Some(sa);
        }
        if r.read_bool()? {
            out.dirty_flags |= 1 << 26;
            if r.read_bool()? {
                let state_a = if r.read_bool()? {
                    None
                } else {
                    Some(r.read_u32(3)? as u8)
                };
                let raw_b = r.read_u32(11)?;
                let state_b = if (raw_b & 0x400) != 0 {
                    (raw_b | 0xffff_f800) as i16
                } else {
                    raw_b as i16
                };
                let anim_fraction = if state_b >= 0 {
                    decode_unit_fraction(r.read_u32(12)?, 12, UNIT_FRAC_12BIT_STEP)
                } else {
                    0.0
                };
                out.animation = Some(UnitAnimationState {
                    state_a,
                    state_b,
                    anim_fraction,
                });
            } else {
                out.animation = None;
            }
        }
        Ok(out)
    }
}

/// Per-weapon barrel/ammo/heat state (`0..4` slots, flags `28..=47`, 5 flags per slot).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BipedWeaponSlotState {
    /// Flag `+0`: 9-bit counter (`+0x4ee`).
    pub chamber_or_reload_ticks: Option<u16>,
    /// Flag `+1`: 11-bit reserve/clip ammo (`+0x4f0`).
    pub rounds_loaded: Option<u16>,
    /// Flag `+2`: 7-bit `[0, 1]` heat/age (`+0x4f4`) + 1-bit overheated (`+0x4f8`).
    pub heat: Option<(f32, bool)>,
    /// Flag `+3`: 7-bit `[0, 1]` battery/charge (`+0x4fc`) + two bools (`+0x4f2`, `+0x4f3`).
    pub battery: Option<(f32, bool, bool)>,
    /// Flag `+4`: 15b (`+0x512`) + 4b signed-bias (`-1..=14`, `+0x511`) + 19b vector (`+0x500`).
    pub firing_state: Option<(u16, i8, [f32; 3])>,
}

/// Per-weapon inventory entry (`0..4` slots, flags `48..=51`, `0x30..=0x33`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BipedWeaponInventoryEntry {
    pub weapon_tag_datum: u32,
    pub backpack_slot: Option<u8>,
    pub magazine_rounds: u16,
    pub selection: WeaponSetSelection,
}

/// Biped mount / grapple / seat block (`flag 59` `0x3b`, `+0x5c8..+0x5f0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BipedMountState {
    pub mount_entity_ref: Option<u32>,
    pub mounted_flag: bool,
    pub host_object_handle: Option<u32>,
    pub local_pos: [f32; 3],
    pub local_normal: [f32; 3],
}

/// Biped special action mode payload (`flag 60` `0x3c`, `+0x5f0..+0x634`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BipedActionModePayload {
    /// Mode `13` (`0xd`): optional pos+normal, 32b tag/datum, two bools.
    AssassinationOrSpecial {
        anchor: Option<([f32; 3], [f32; 3])>,
        datum: u32,
        flag_a: bool,
        flag_b: bool,
    },
    /// Mode `14` (`0xe`): two bools + 32b timer/datum.
    SprintOrArmorLock {
        flag_a: bool,
        flag_b: bool,
        timer_or_datum: u32,
    },
    /// Modes `29`/`30` (`0x1d`/`0x1e`): pos + normal + two 2-bit codes.
    VectorAction {
        mode: u8,
        pos: [f32; 3],
        normal: [f32; 3],
        sub_a: u8,
        sub_b: u8,
    },
    /// Any other 7-bit action mode with no trailing payload.
    Simple(u8),
}

/// Clean-room CU4 `biped` state delta (`flags 23..=63`, `1592` B, `dll+0x4e6b70` / `0x4e8e10`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BipedExtensionState {
    pub unit: UnitExtensionState,
    /// Full 64-bit dirty flag mask (`flags 27..=63` used for biped-specific fields).
    pub biped_dirty_flags: u64,
    /// Flag `27` (`0x1b`): 23-bit polar aiming unit vector (`+0x4d8`).
    pub aiming_direction: Option<[f32; 3]>,
    /// Flags `28..=47` (`0x1c..=0x2f`): 4 weapon state slots.
    pub weapon_slots: [BipedWeaponSlotState; 4],
    /// Flags `48..=51` (`0x30..=0x33`): 4 weapon inventory slots.
    pub weapon_inventory: [Option<BipedWeaponInventoryEntry>; 4],
    /// Flag `52` (`0x34`): frag & plasma/spike grenade counts (`i8 >= 0`).
    pub grenades: Option<(i8, i8)>,
    /// Flag `53` (`0x35`): 2-bit (or 4-bit in Survival MP) control context index.
    pub control_context: Option<u8>,
    /// Flag `54` (`0x36`): 3-bit biased zoom level (`-1..=6`).
    pub zoom_level: Option<i8>,
    /// Flags `55..=57` (`0x37..=0x39`): 3 referenced object/entity links.
    pub linked_entities: [Option<u32>; 3],
    /// Flag `58` (`0x3a`): 1-bit bool (`+0x5c6`).
    pub state_flag_58: Option<bool>,
    /// Flag `59` (`0x3b`): vehicle/turret mount block.
    pub mount_state: Option<BipedMountState>,
    /// Flag `60` (`0x3c`): biped action mode block.
    pub action_mode: Option<BipedActionModePayload>,
    /// Flag `61` (`0x3d`): 1-bit bool (`+0x5ed`).
    pub state_flag_61: Option<bool>,
    /// Flag `62` (`0x3e`): 4-bit equipment/state nibble (`+0x5ef`).
    pub state_nibble_62: Option<u8>,
    /// Flag `63` (`0x3f`): 1-bit active + 10-bit timer/value (`+0x634..+0x638`).
    pub tail_state_63: Option<(bool, u16)>,
}

impl BipedExtensionState {
    pub fn encode(&self, survival_mp_context: bool) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        self.unit.encode(&mut w)?;

        let mut cursor = SectionCursor::new(&BIPED_SECTION_STARTS);
        let mask = self.biped_dirty_flags;

        let f27 = ((mask >> 27) & 1) != 0 && self.aiming_direction.is_some();
        w.write_bool(f27);
        if f27 {
            write_aiming_polar_23bit(&mut w, self.aiming_direction.expect("checked"))?;
        }

        for slot in 0..4 {
            let base = 28 + (slot as u32) * 5;
            let st = &self.weapon_slots[slot];
            if cursor.write_flag(&mut w, base, 64, mask) {
                w.write_u32(u32::from(st.chamber_or_reload_ticks.unwrap_or(0)), 9)?;
            }
            if cursor.write_flag(&mut w, base + 1, 64, mask) {
                w.write_u32(u32::from(st.rounds_loaded.unwrap_or(0)), 11)?;
            }
            if cursor.write_flag(&mut w, base + 2, 64, mask) {
                let (h, b) = st.heat.unwrap_or((0.0, false));
                w.write_u32(encode_unit_fraction(h, 7), 7)?;
                w.write_bool(b);
            }
            if cursor.write_flag(&mut w, base + 3, 64, mask) {
                let (bat, b1, b2) = st.battery.unwrap_or((0.0, false, false));
                w.write_u32(encode_unit_fraction(bat, 7), 7)?;
                w.write_bool(b1);
                w.write_bool(b2);
            }
            if cursor.write_flag(&mut w, base + 4, 64, mask) {
                let (a, b, vec) = st.firing_state.unwrap_or((0, -1, [0.0, 0.0, 1.0]));
                w.write_u32(u32::from(a), 15)?;
                w.write_u32((b + 1) as u32 & 0xf, 4)?;
                write_unit_vec_19bit(&mut w, vec)?;
            }
        }

        for inv in 0..4 {
            let flag = 48 + (inv as u32);
            if cursor.write_flag(&mut w, flag, 64, mask) {
                let item = self.weapon_inventory[inv].unwrap_or(BipedWeaponInventoryEntry {
                    weapon_tag_datum: u32::MAX,
                    backpack_slot: None,
                    magazine_rounds: 0,
                    selection: WeaponSetSelection {
                        desired_weapon_set: -1,
                        slot_a: None,
                        slot_b: None,
                    },
                });
                w.write_u32(item.weapon_tag_datum, 32)?;
                match item.backpack_slot {
                    None => w.write_bool(true),
                    Some(s) => {
                        w.write_bool(false);
                        w.write_u32(u32::from(s), 6)?;
                    }
                }
                w.write_u32(u32::from(item.magazine_rounds), 11)?;
                item.selection.encode(&mut w)?;
            }
        }

        if cursor.write_flag(&mut w, 52, 64, mask) {
            let (g0, g1) = self.grenades.unwrap_or((0, 0));
            if g0 < 0 || g1 < 0 {
                return Err(SimError::InvalidPacketField {
                    field: "biped_grenades",
                    value: (g0 as u8 as u64) | ((g1 as u8 as u64) << 8),
                });
            }
            w.write_u32(g0 as u32, 8)?;
            w.write_u32(g1 as u32, 8)?;
        }

        if cursor.write_flag(&mut w, 53, 64, mask) {
            let bits = if survival_mp_context { 4 } else { 2 };
            w.write_u32(u32::from(self.control_context.unwrap_or(0)), bits)?;
        }

        if cursor.write_flag(&mut w, 54, 64, mask) {
            let z = self.zoom_level.unwrap_or(-1);
            w.write_u32((z + 1) as u32 & 0x7, 3)?;
        }

        for idx in 0..3 {
            if cursor.write_flag(&mut w, 55 + idx as u32, 64, mask) {
                write_entity_ref(&mut w, self.linked_entities[idx], 28)?;
            }
        }

        if cursor.write_flag(&mut w, 58, 64, mask) {
            w.write_bool(self.state_flag_58.unwrap_or(false));
        }

        if cursor.write_flag(&mut w, 59, 64, mask) {
            let m = self.mount_state.unwrap_or(BipedMountState {
                mount_entity_ref: None,
                mounted_flag: false,
                host_object_handle: None,
                local_pos: [0.0; 3],
                local_normal: [0.0, 0.0, 1.0],
            });
            write_entity_ref(&mut w, m.mount_entity_ref, 28)?;
            w.write_bool(m.mounted_flag);
            write_opt_object_handle(&mut w, m.host_object_handle)?;
            write_pos_16bit(&mut w, m.local_pos)?;
            write_unit_vec_19bit(&mut w, m.local_normal)?;
        }

        if cursor.write_flag(&mut w, 60, 64, mask) {
            let mode = self.action_mode.unwrap_or(BipedActionModePayload::Simple(0));
            match mode {
                BipedActionModePayload::AssassinationOrSpecial {
                    anchor,
                    datum,
                    flag_a,
                    flag_b,
                } => {
                    w.write_u32(13, 7)?;
                    w.write_bool(anchor.is_some());
                    if let Some((pos, norm)) = anchor {
                        write_pos_16bit(&mut w, pos)?;
                        write_unit_vec_19bit(&mut w, norm)?;
                    }
                    w.write_u32(datum, 32)?;
                    w.write_bool(flag_a);
                    w.write_bool(flag_b);
                }
                BipedActionModePayload::SprintOrArmorLock {
                    flag_a,
                    flag_b,
                    timer_or_datum,
                } => {
                    w.write_u32(14, 7)?;
                    w.write_bool(flag_a);
                    w.write_bool(flag_b);
                    w.write_u32(timer_or_datum, 32)?;
                }
                BipedActionModePayload::VectorAction {
                    mode: m,
                    pos,
                    normal,
                    sub_a,
                    sub_b,
                } => {
                    w.write_u32(u32::from(m), 7)?;
                    write_pos_16bit(&mut w, pos)?;
                    write_unit_vec_19bit(&mut w, normal)?;
                    w.write_u32(u32::from(sub_a), 2)?;
                    w.write_u32(u32::from(sub_b), 2)?;
                }
                BipedActionModePayload::Simple(m) => {
                    w.write_u32(u32::from(m), 7)?;
                }
            }
        }

        if cursor.write_flag(&mut w, 61, 64, mask) {
            w.write_bool(self.state_flag_61.unwrap_or(false));
        }

        if cursor.write_flag(&mut w, 62, 64, mask) {
            w.write_u32(u32::from(self.state_nibble_62.unwrap_or(0)), 4)?;
        }

        if cursor.write_flag(&mut w, 63, 64, mask) {
            let (b, t) = self.tail_state_63.unwrap_or((false, 0));
            w.write_bool(b);
            w.write_u32(u32::from(t), 10)?;
        }

        Ok(w.finish())
    }

    pub fn decode(bytes: &[u8], survival_mp_context: bool) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let unit = UnitExtensionState::decode(&mut r)?;
        let mut mask = 0u64;
        let mut cursor = SectionCursor::new(&BIPED_SECTION_STARTS);

        let aiming_direction = if r.read_bool()? {
            mask |= 1u64 << 27;
            Some(read_aiming_polar_23bit(&mut r)?)
        } else {
            None
        };

        let mut weapon_slots = [BipedWeaponSlotState::default(); 4];
        for (slot, st) in weapon_slots.iter_mut().enumerate() {
            let base = 28 + (slot as u32) * 5;
            if cursor.read_flag(&mut r, base)? {
                mask |= 1u64 << base;
                st.chamber_or_reload_ticks = Some(r.read_u32(9)? as u16);
            }
            if cursor.read_flag(&mut r, base + 1)? {
                mask |= 1u64 << (base + 1);
                st.rounds_loaded = Some(r.read_u32(11)? as u16);
            }
            if cursor.read_flag(&mut r, base + 2)? {
                mask |= 1u64 << (base + 2);
                let h = decode_unit_fraction(r.read_u32(7)?, 7, UNIT_FRAC_7BIT_STEP);
                let b = r.read_bool()?;
                st.heat = Some((h, b));
            }
            if cursor.read_flag(&mut r, base + 3)? {
                mask |= 1u64 << (base + 3);
                let bat = decode_unit_fraction(r.read_u32(7)?, 7, UNIT_FRAC_7BIT_STEP);
                let b1 = r.read_bool()?;
                let b2 = r.read_bool()?;
                st.battery = Some((bat, b1, b2));
            }
            if cursor.read_flag(&mut r, base + 4)? {
                mask |= 1u64 << (base + 4);
                let a = r.read_u32(15)? as u16;
                let b = (r.read_u32(4)? as i8) - 1;
                let vec = read_unit_vec_19bit(&mut r)?;
                st.firing_state = Some((a, b, vec));
            }
        }

        let mut weapon_inventory = [None; 4];
        for (inv, slot_out) in weapon_inventory.iter_mut().enumerate() {
            let flag = 48 + (inv as u32);
            if cursor.read_flag(&mut r, flag)? {
                mask |= 1u64 << flag;
                let weapon_tag_datum = r.read_u32(32)?;
                let backpack_slot = if r.read_bool()? {
                    None
                } else {
                    Some(r.read_u32(6)? as u8)
                };
                let magazine_rounds = r.read_u32(11)? as u16;
                let selection = WeaponSetSelection::decode(&mut r)?;
                *slot_out = Some(BipedWeaponInventoryEntry {
                    weapon_tag_datum,
                    backpack_slot,
                    magazine_rounds,
                    selection,
                });
            }
        }

        let grenades = if cursor.read_flag(&mut r, 52)? {
            mask |= 1u64 << 52;
            let g0 = r.read_u32(8)? as i8;
            let g1 = r.read_u32(8)? as i8;
            if g0 < 0 || g1 < 0 {
                return Err(SimError::InvalidPacketField {
                    field: "biped_grenades",
                    value: (g0 as u8 as u64) | ((g1 as u8 as u64) << 8),
                });
            }
            Some((g0, g1))
        } else {
            None
        };

        let control_context = if cursor.read_flag(&mut r, 53)? {
            mask |= 1u64 << 53;
            let bits = if survival_mp_context { 4 } else { 2 };
            Some(r.read_u32(bits)? as u8)
        } else {
            None
        };

        let zoom_level = if cursor.read_flag(&mut r, 54)? {
            mask |= 1u64 << 54;
            Some((r.read_u32(3)? as i8) - 1)
        } else {
            None
        };

        let mut linked_entities = [None; 3];
        for (idx, out_link) in linked_entities.iter_mut().enumerate() {
            let flag = 55 + (idx as u32);
            if cursor.read_flag(&mut r, flag)? {
                mask |= 1u64 << flag;
                *out_link = read_entity_ref(&mut r, 28)?;
            }
        }

        let state_flag_58 = if cursor.read_flag(&mut r, 58)? {
            mask |= 1u64 << 58;
            Some(r.read_bool()?)
        } else {
            None
        };

        let mount_state = if cursor.read_flag(&mut r, 59)? {
            mask |= 1u64 << 59;
            let mount_entity_ref = read_entity_ref(&mut r, 28)?;
            let mounted_flag = r.read_bool()?;
            let host_object_handle = read_opt_object_handle(&mut r)?;
            let local_pos = read_pos_16bit(&mut r)?;
            let local_normal = read_unit_vec_19bit(&mut r)?;
            Some(BipedMountState {
                mount_entity_ref,
                mounted_flag,
                host_object_handle,
                local_pos,
                local_normal,
            })
        } else {
            None
        };

        let action_mode = if cursor.read_flag(&mut r, 60)? {
            mask |= 1u64 << 60;
            let raw_mode = r.read_u32(7)? as u8;
            let parsed = match raw_mode {
                13 => {
                    let has_anchor = r.read_bool()?;
                    let anchor = if has_anchor {
                        Some((read_pos_16bit(&mut r)?, read_unit_vec_19bit(&mut r)?))
                    } else {
                        None
                    };
                    let datum = r.read_u32(32)?;
                    let flag_a = r.read_bool()?;
                    let flag_b = r.read_bool()?;
                    BipedActionModePayload::AssassinationOrSpecial {
                        anchor,
                        datum,
                        flag_a,
                        flag_b,
                    }
                }
                14 => {
                    let flag_a = r.read_bool()?;
                    let flag_b = r.read_bool()?;
                    let timer_or_datum = r.read_u32(32)?;
                    BipedActionModePayload::SprintOrArmorLock {
                        flag_a,
                        flag_b,
                        timer_or_datum,
                    }
                }
                29 | 30 => {
                    let pos = read_pos_16bit(&mut r)?;
                    let normal = read_unit_vec_19bit(&mut r)?;
                    let sub_a = r.read_u32(2)? as u8;
                    let sub_b = r.read_u32(2)? as u8;
                    BipedActionModePayload::VectorAction {
                        mode: raw_mode,
                        pos,
                        normal,
                        sub_a,
                        sub_b,
                    }
                }
                _ => BipedActionModePayload::Simple(raw_mode),
            };
            Some(parsed)
        } else {
            None
        };

        let state_flag_61 = if cursor.read_flag(&mut r, 61)? {
            mask |= 1u64 << 61;
            Some(r.read_bool()?)
        } else {
            None
        };

        let state_nibble_62 = if cursor.read_flag(&mut r, 62)? {
            mask |= 1u64 << 62;
            Some(r.read_u32(4)? as u8)
        } else {
            None
        };

        let tail_state_63 = if cursor.read_flag(&mut r, 63)? {
            mask |= 1u64 << 63;
            Some((r.read_bool()?, r.read_u32(10)? as u16))
        } else {
            None
        };

        let unit_flags = u64::from(unit.dirty_flags);
        Ok(Self {
            unit,
            biped_dirty_flags: mask | unit_flags,
            aiming_direction,
            weapon_slots,
            weapon_inventory,
            grenades,
            control_context,
            zoom_level,
            linked_entities,
            state_flag_58,
            mount_state,
            action_mode,
            state_flag_61,
            state_nibble_62,
            tail_state_63,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biped_and_unit_round_trip() {
        let mut st = BipedExtensionState {
            unit: UnitExtensionState {
                dirty_flags: (1 << 23) | (1 << 24) | (1 << 25) | (1 << 26),
                control: Some(UnitControlState {
                    ai_state: UnitAiStateRef::PresetTable(4),
                    action_flag_bit0: true,
                    compressed_control_flags: 0x5403,
                    throttle: [-1.0, 0.0, 1.0],
                    extra_crouch_or_boost: (true, false),
                    facing_vector: [1.0, 0.0, 0.0],
                    aiming_vector: [0.0, 1.0, 0.0],
                    looking_vector: [0.0, 0.0, 1.0],
                    gaze_world_pos: Some([12.5, -4.0, 3.25]),
                    trigger_level: 1.0,
                }),
                weapon_set: Some(WeaponSetSelection {
                    desired_weapon_set: 2,
                    slot_a: Some(0),
                    slot_b: Some(3),
                }),
                sync_action: Some(UnitSyncActionState {
                    active: true,
                    sync_type: 9,
                    is_flag: false,
                    jmad_tag_datum: 0xe123_0045,
                    target_object_handle: Some(0x8001_0002),
                    sync_entity_ref: Some(42),
                    origin_time: Some(2.5),
                    duration: Some(1.75),
                }),
                animation: Some(UnitAnimationState {
                    state_a: Some(2),
                    state_b: 311,
                    anim_fraction: 0.75,
                }),
            },
            biped_dirty_flags: (1 << 27)
                | (1 << 28)
                | (1 << 48)
                | (1 << 52)
                | (1 << 59)
                | (1 << 60)
                | (1 << 63),
            aiming_direction: Some([0.0, 0.6, 0.8]),
            weapon_inventory: [
                Some(BipedWeaponInventoryEntry {
                    weapon_tag_datum: 0xe456_0001,
                    backpack_slot: Some(5),
                    magazine_rounds: 32,
                    selection: WeaponSetSelection {
                        desired_weapon_set: 0,
                        slot_a: Some(0),
                        slot_b: None,
                    },
                }),
                None,
                None,
                None,
            ],
            grenades: Some((2, 1)),
            mount_state: Some(BipedMountState {
                mount_entity_ref: Some(11),
                mounted_flag: true,
                host_object_handle: None,
                local_pos: [1.0, 2.0, -3.0],
                local_normal: [0.0, 0.0, 1.0],
            }),
            action_mode: Some(BipedActionModePayload::AssassinationOrSpecial {
                anchor: Some(([4.0, 5.0, 6.0], [1.0, 0.0, 0.0])),
                datum: 0x1122_3344,
                flag_a: true,
                flag_b: false,
            }),
            tail_state_63: Some((true, 512)),
            ..BipedExtensionState::default()
        };
        st.weapon_slots[0].chamber_or_reload_ticks = Some(77);

        let bytes = st.encode(false).unwrap();
        let decoded = BipedExtensionState::decode(&bytes, false).unwrap();

        assert_eq!(decoded.unit.weapon_set, st.unit.weapon_set);
        assert_eq!(decoded.grenades, Some((2, 1)));
        assert_eq!(decoded.tail_state_63, Some((true, 512)));
        assert_eq!(decoded.weapon_slots[0].chamber_or_reload_ticks, Some(77));
        assert!(decoded.aiming_direction.is_some());
        let aim = decoded.aiming_direction.unwrap();
        assert!((aim[2] - 0.8).abs() < 0.01);
        assert_eq!(
            decoded.weapon_inventory[0].unwrap().weapon_tag_datum,
            0xe456_0001
        );
    }

    #[test]
    fn zero_dirty_mask_compacts_via_section_skips() {
        let empty = BipedExtensionState::default();
        let wire = empty.encode(false).unwrap();
        // 4 unit flag bools + flag 27 bool + 6 section-skip false bools = 11 bits = 2 bytes.
        assert_eq!(wire.len(), 2);
        let decoded = BipedExtensionState::decode(&wire, false).unwrap();
        assert_eq!(decoded.biped_dirty_flags, 0);
        assert!(decoded.aiming_direction.is_none());
        assert!(decoded.grenades.is_none());
    }

    #[test]
    fn rejects_duplicate_weapon_slots_and_negative_grenades() {
        let mut w = BitWriter::new();
        let bad = WeaponSetSelection {
            desired_weapon_set: 1,
            slot_a: Some(2),
            slot_b: Some(2),
        };
        assert!(bad.encode(&mut w).is_err());

        let mut bad_biped = BipedExtensionState {
            biped_dirty_flags: 1 << 52,
            grenades: Some((-1, 0)),
            ..BipedExtensionState::default()
        };
        assert!(bad_biped.encode(false).is_err());
        bad_biped.grenades = Some((0, -2));
        assert!(bad_biped.encode(false).is_err());
    }
}
