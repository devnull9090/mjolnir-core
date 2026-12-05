//! Clean-room CU4 `c_replication_control_view` (`0x4c`-byte player motion update)
//! MSB-first bitstream codec and client prediction reconciliation (`0x549330`,
//! `0x549bc0`, `0x564ee0`, `0x4de6d0`, `0x512170`, `0x5122c0`, `0x5651f0`,
//! `0x5654f0`, `docs/engine_replication.md`).
//!
//! Quantizers (`0x4de6d0` throttle, `0x5122c0`/`0x564faa` triggers, `0x564fee`
//! 12-bit facing angle, `0x565698` aim strengths) and `0x564ee0`/`0x565133..0x5651de`
//! motion fields/validation match CU4 bit-for-bit; the optional `0x3e2140`
//! world-space aim point and `0x9c`-byte `0x565800` prediction-feedback body
//! are modeled as presence flags.

use crate::bitstream::{BitReader, BitWriter};
use crate::replication::SimulationEventType;
use crate::{Result, SimError};

/// Exact CU4 constant `2.0 / 29.0` (`0x8f2754` = `0x3d8d3dcb`) used by `0x5122c0`.
pub const THROTTLE_DECODE_STEP: f32 = f32::from_bits(0x3d8d_3dcb);
/// Exact CU4 constant `-28.0 / 29.0` (`0x8f3110` = `0xbf772c23`) used by `0x5122c0`.
pub const THROTTLE_DECODE_BIAS: f32 = f32::from_bits(0xbf77_2c23);
/// Exact CU4 constant `1.0 / 30.0` (`0x8f2700` = `0x3d088889`) used by `0x564fd5`.
pub const TRIGGER_DECODE_STEP: f32 = f32::from_bits(0x3d08_8889);
/// Exact CU4 constant `2*pi / 4096.0` (`0x8f2614` = `0x3ac90fdb`) used by `0x564ffb`.
pub const ANGLE_12BIT_STEP: f32 = f32::from_bits(0x3ac9_0fdb);
/// Exact CU4 constant `-pi + pi/4096` (`0x8f318c` = `0xc049034a`) used by `0x56500b`.
pub const ANGLE_12BIT_BIAS: f32 = f32::from_bits(0xc049_034a);
/// Exact CU4 constant `4096.0 / (2*pi)` (`0x8f2ee0`) used by `0x5496f6`.
pub const ANGLE_12BIT_SCALE: f32 = 4096.0 / std::f32::consts::TAU;
/// Exact CU4 constant `1.0 / 14.0` (`0x8f275c` = `0x3d924925`) used by `0x5656d7`.
pub const AIM_STRENGTH_4BIT_STEP: f32 = f32::from_bits(0x3d92_4925);

/// Size in bytes of CU4's `s_player_motion` slot in `c_replication_control_view`.
pub const PLAYER_MOTION_SLOT_SIZE: usize = 0x4c;
/// Size in bytes of CU4's prediction/feedback slot in `c_replication_control_view`.
pub const PREDICTION_FEEDBACK_SLOT_SIZE: usize = 0x9c;

/// Quantizes a throttle axis `[-1.0, 1.0]` to CU4's 5-bit code (`0..=30`, `15` = exact `0.0`)
/// matching `0x4de6d0`.
pub fn encode_throttle_5bit(v: f32) -> u32 {
    let clamped = if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    if clamped == -1.0 {
        return 0;
    }
    if clamped == 1.0 {
        return 30;
    }
    let raw = (-14.5_f32 * clamped - 14.5_f32) as i32;
    (1 - raw).clamp(1, 29) as u32
}

/// Decodes CU4's 5-bit throttle axis code (`0..=30`) matching `0x5122c0`.
pub fn decode_throttle_5bit(code: u32) -> f32 {
    let c = code.min(30);
    if c == 0 {
        return -1.0;
    }
    if c == 30 {
        return 1.0;
    }
    if c * 2 == 30 {
        return 0.0;
    }
    ((c - 1) as f32).mul_add(THROTTLE_DECODE_STEP, THROTTLE_DECODE_BIAS)
}

/// Quantizes a trigger value `[0.0, 1.0]` to CU4's 5-bit code (`0..=31`)
/// matching `0x5121e3..0x512224` and `0x549602..0x54964e`.
pub fn encode_trigger_5bit(v: f32) -> u32 {
    let clamped = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if clamped == 0.0 {
        return 0;
    }
    if clamped == 1.0 {
        return 31;
    }
    let raw = (clamped * -30.0_f32) as i32;
    (1 - raw).clamp(1, 30) as u32
}

/// Decodes CU4's 5-bit trigger code (`0..=31`) matching `0x564faa..0x564fdd`.
pub fn decode_trigger_5bit(code: u32) -> f32 {
    let c = code & 0x1f;
    if c == 0 {
        return 0.0;
    }
    if c == 31 {
        return 1.0;
    }
    (((c - 1) as f32) + 0.5) * TRIGGER_DECODE_STEP
}

/// Quantizes an angle in `[-pi, +pi]` to CU4's 12-bit code (`0..=4095`)
/// matching `0x5496e5..0x549713`.
pub fn encode_angle_12bit(rad: f32) -> u32 {
    let clamped = if rad.is_finite() {
        rad.clamp(-std::f32::consts::PI, std::f32::consts::PI)
    } else {
        0.0
    };
    let scaled = ((clamped + std::f32::consts::PI) * ANGLE_12BIT_SCALE) as i32;
    scaled.clamp(0, 0xfff) as u32
}

/// Decodes CU4's 12-bit angle code (`0..=4095`) matching `0x564fee..0x565014`.
pub fn decode_angle_12bit(code: u32) -> f32 {
    ((code & 0xfff) as f32).mul_add(ANGLE_12BIT_STEP, ANGLE_12BIT_BIAS)
}

/// Quantizes an aim-assist strength in `[0.0, 1.0]` to 4 bits (`0..=15`).
pub fn encode_aim_strength_4bit(v: f32) -> u32 {
    let clamped = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if clamped == 0.0 {
        return 0;
    }
    if clamped == 1.0 {
        return 15;
    }
    let raw = (clamped * -14.0_f32) as i32;
    (1 - raw).clamp(1, 14) as u32
}

/// Decodes CU4's 4-bit aim-assist strength (`0..=15`) matching `0x565698..0x56571e`.
pub fn decode_aim_strength_4bit(code: u32) -> f32 {
    let c = code & 0x0f;
    if c == 0 {
        return 0.0;
    }
    if c == 15 {
        return 1.0;
    }
    (((c - 1) as f32) + 0.5) * AIM_STRENGTH_4BIT_STEP
}

/// Decoded aim-assist sub-block (`s_aim_assist_targeting_result`, `0x24` B at `+0x28..+0x4c`)
/// matching `0x5651f0` (write) and `0x5654f0` (read).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AimAssistTarget {
    /// `+0x00`: `1` = replicated entity target, `2` = gamestate index target.
    pub aim_type: u8,
    /// `+0x08`: target entity index (up to 11 bits for `0x600` entity table) + 2-bit tag.
    pub target_entity_id: u32,
    /// `+0x04`: optional model target index (`0..=31`), `None` encodes as `0xffff_ffff`.
    pub model_target_index: Option<u8>,
    /// `+0x0c`: primary autoaim strength in `[0.0, 1.0]` (4-bit quantized).
    pub primary_autoaim: f32,
    /// `+0x10`: magnetism strength in `[0.0, 1.0]` (4-bit quantized).
    pub magnetism: f32,
    /// `+0x20` bit 0: when set, world-space point replaces strength weights.
    pub use_world_point_only: bool,
}

/// Clean-room model of CU4's `0x4c`-byte player motion update inside
/// `c_replication_control_view` (`0x549330` write / `0x564ee0` read).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerMotionUpdate {
    /// `+0x00`: `0` or `1` (`u32`, 1 wire bit).
    pub control_context: u8,
    /// `+0x04`: `0xff` when `control_context == 0`, else `0..=3` (or `0..=15` in extended MP).
    pub control_context_identifier: u8,
    /// `+0x08..+0x0f`: movement stick `[x, y]` in `[-1.0, 1.0]` (5 bits each).
    pub throttle: [f32; 2],
    /// `+0x10`: primary trigger in `[0.0, 1.0]` (1-bit flag + optional 5 bits).
    pub primary_trigger: f32,
    /// `+0x14`: secondary trigger in `[0.0, 1.0]` (1-bit flag + optional 5 bits).
    pub secondary_trigger: f32,
    /// `+0x18`: facing angle in `[-pi, +pi]` (1-bit flag + optional 12 bits).
    pub facing_angle: f32,
    /// `+0x1c`: 6-bit motion flags (`0x00..=0x3f`; 4 bits in standard mode, 6 bits in extended MP).
    pub motion_flags: u8,
    /// `+0x1d..+0x20`: 4 action boolean flags (weapon/grenade/equipment triggers).
    pub action_flags: [bool; 4],
    /// `+0x22`: selected item/grenade index in `-1..=6` (3 bits biased by `+1`).
    pub selected_item_index: i16,
    /// `+0x24`: primary weapon slot (`0..=3`, or `0xff` = none).
    pub weapon_slot_a: u8,
    /// `+0x25`: dual-wield / secondary weapon slot (`0..=3`, or `0xff` = none).
    pub weapon_slot_b: u8,
    /// `+0x28..+0x4c`: optional aim-assist targeting sub-block.
    pub aim_assist: Option<AimAssistTarget>,
}

impl Default for PlayerMotionUpdate {
    fn default() -> Self {
        Self {
            control_context: 0,
            control_context_identifier: 0xff,
            throttle: [0.0, 0.0],
            primary_trigger: 0.0,
            secondary_trigger: 0.0,
            facing_angle: 0.0,
            motion_flags: 0,
            action_flags: [false; 4],
            selected_item_index: -1,
            weapon_slot_a: 0xff,
            weapon_slot_b: 0xff,
            aim_assist: None,
        }
    }
}

impl PlayerMotionUpdate {
    /// Enforces all CU4 `0x565133..0x5651de` player motion validation invariants.
    pub fn validate(&self, extended_mp: bool) -> Result<()> {
        if self.control_context > 1 {
            return Err(SimError::InvalidPacketField {
                field: "control_context",
                value: u64::from(self.control_context),
            });
        }
        if self.control_context == 0 {
            if self.control_context_identifier != 0xff {
                return Err(SimError::InvalidPacketField {
                    field: "control_context_identifier",
                    value: u64::from(self.control_context_identifier),
                });
            }
        } else {
            let max_id = if extended_mp { 15 } else { 3 };
            if self.control_context_identifier > max_id {
                return Err(SimError::InvalidPacketField {
                    field: "control_context_identifier",
                    value: u64::from(self.control_context_identifier),
                });
            }
        }
        for t in self.throttle {
            if !t.is_finite() || t.abs() > 1.0 {
                return Err(SimError::InvalidPacketField {
                    field: "throttle",
                    value: u64::from(t.to_bits()),
                });
            }
        }
        if !self.primary_trigger.is_finite() || !(0.0..=1.0).contains(&self.primary_trigger) {
            return Err(SimError::InvalidPacketField {
                field: "primary_trigger",
                value: u64::from(self.primary_trigger.to_bits()),
            });
        }
        if !self.secondary_trigger.is_finite() || !(0.0..=1.0).contains(&self.secondary_trigger) {
            return Err(SimError::InvalidPacketField {
                field: "secondary_trigger",
                value: u64::from(self.secondary_trigger.to_bits()),
            });
        }
        if !self.facing_angle.is_finite()
            || !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&self.facing_angle)
        {
            return Err(SimError::InvalidPacketField {
                field: "facing_angle",
                value: u64::from(self.facing_angle.to_bits()),
            });
        }
        let max_flags = if extended_mp { 0x3f } else { 0x0f };
        if (self.motion_flags & !max_flags) != 0 {
            return Err(SimError::InvalidPacketField {
                field: "motion_flags",
                value: u64::from(self.motion_flags),
            });
        }
        if !(-1..=6).contains(&self.selected_item_index) {
            return Err(SimError::InvalidPacketField {
                field: "selected_item_index",
                value: self.selected_item_index as u64,
            });
        }
        if self.weapon_slot_a != 0xff && self.weapon_slot_a > 3 {
            return Err(SimError::InvalidPacketField {
                field: "weapon_slot_a",
                value: u64::from(self.weapon_slot_a),
            });
        }
        if self.weapon_slot_b != 0xff && self.weapon_slot_b > 3 {
            return Err(SimError::InvalidPacketField {
                field: "weapon_slot_b",
                value: u64::from(self.weapon_slot_b),
            });
        }
        // `0x5651ce`: primary and secondary slots cannot be the same live slot
        if self.weapon_slot_a != 0xff && self.weapon_slot_a == self.weapon_slot_b {
            return Err(SimError::InvalidPacketField {
                field: "weapon_slot_duplicate",
                value: u64::from(self.weapon_slot_a),
            });
        }
        if let Some(aim) = self.aim_assist {
            if aim.aim_type != 1 && aim.aim_type != 2 {
                return Err(SimError::InvalidPacketField {
                    field: "aim_type",
                    value: u64::from(aim.aim_type),
                });
            }
            // Bits 11..30 are unused by CU4's 11-bit entity index + 2-bit top generation tag
            if (aim.target_entity_id & 0x3fff_f800) != 0 {
                return Err(SimError::InvalidPacketField {
                    field: "target_entity_id",
                    value: u64::from(aim.target_entity_id),
                });
            }
            if aim.aim_type == 2 && aim.model_target_index.is_some() {
                return Err(SimError::InvalidPacketField {
                    field: "model_target_index",
                    value: u64::from(aim.model_target_index.unwrap_or(0)),
                });
            }
            if let Some(mt) = aim.model_target_index {
                if mt > 31 {
                    return Err(SimError::InvalidPacketField {
                        field: "model_target_index",
                        value: u64::from(mt),
                    });
                }
            }
            if !aim.primary_autoaim.is_finite()
                || !(0.0..=1.0).contains(&aim.primary_autoaim)
                || !aim.magnetism.is_finite()
                || !(0.0..=1.0).contains(&aim.magnetism)
            {
                return Err(SimError::InvalidPacketField {
                    field: "aim_strength",
                    value: 0,
                });
            }
        }
        Ok(())
    }

    /// Encodes this motion update in CU4's exact MSB-first bit order (`0x54949b..0x549a68`).
    pub fn encode_bits(&self, extended_mp: bool, w: &mut BitWriter) -> Result<()> {
        self.validate(extended_mp)?;
        w.write_u32(u32::from(self.control_context), 1)?;
        if self.control_context == 1 {
            let bits = if extended_mp { 4 } else { 2 };
            w.write_u32(u32::from(self.control_context_identifier), bits)?;
        }
        // `0x512170`: 2× 5-bit throttle + primary trigger
        w.write_u32(encode_throttle_5bit(self.throttle[0]), 5)?;
        w.write_u32(encode_throttle_5bit(self.throttle[1]), 5)?;
        if self.primary_trigger != 0.0 {
            w.write_bool(true);
            w.write_u32(encode_trigger_5bit(self.primary_trigger), 5)?;
        } else {
            w.write_bool(false);
        }
        // `+0x14` secondary trigger
        if self.secondary_trigger != 0.0 {
            w.write_bool(true);
            w.write_u32(encode_trigger_5bit(self.secondary_trigger), 5)?;
        } else {
            w.write_bool(false);
        }
        // `+0x18` facing angle (12 bits)
        if self.facing_angle != 0.0 {
            w.write_bool(true);
            w.write_u32(encode_angle_12bit(self.facing_angle), 12)?;
        } else {
            w.write_bool(false);
        }
        // `+0x1c` motion flags (4 or 6 bits)
        if self.motion_flags != 0 {
            w.write_bool(true);
            let bits = if extended_mp { 6 } else { 4 };
            w.write_u32(u32::from(self.motion_flags), bits)?;
        } else {
            w.write_bool(false);
        }
        // `+0x1d..+0x4c` action / weapon / aim-assist block
        let has_actions = self.action_flags.iter().any(|&f| f)
            || self.selected_item_index != -1
            || self.aim_assist.is_some();
        w.write_bool(has_actions);
        if has_actions {
            for &f in &self.action_flags {
                w.write_bool(f);
            }
            w.write_u32((self.selected_item_index + 1) as u32, 3)?;
            if self.action_flags[0] || self.action_flags[1] {
                if self.weapon_slot_a == 0xff {
                    w.write_bool(true);
                } else {
                    w.write_bool(false);
                    w.write_u32(u32::from(self.weapon_slot_a), 2)?;
                }
            }
            if self.action_flags[2] || self.action_flags[3] {
                if self.weapon_slot_b == 0xff {
                    w.write_bool(true);
                } else {
                    w.write_bool(false);
                    w.write_u32(u32::from(self.weapon_slot_b), 2)?;
                }
            }
            if let Some(aim) = self.aim_assist {
                w.write_bool(true);
                w.write_u32(u32::from(aim.aim_type), 2)?;
                w.write_u32(aim.target_entity_id & 0x7ff, 11)?;
                w.write_u32((aim.target_entity_id >> 30) & 0x3, 2)?;
                if aim.aim_type == 1 {
                    match aim.model_target_index {
                        None => w.write_bool(true),
                        Some(mt) => {
                            w.write_bool(false);
                            w.write_u32(u32::from(mt), 5)?;
                        }
                    }
                }
                w.write_bool(aim.use_world_point_only);
                if !aim.use_world_point_only {
                    w.write_u32(encode_aim_strength_4bit(aim.primary_autoaim), 4)?;
                    w.write_u32(encode_aim_strength_4bit(aim.magnetism), 4)?;
                }
            } else {
                w.write_bool(false);
            }
        }
        Ok(())
    }

    /// Decodes a CU4 player motion update (`0x564ee0`) and validates all invariants.
    pub fn decode_bits(extended_mp: bool, r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self {
            control_context: r.read_u32(1)? as u8,
            ..Default::default()
        };
        if out.control_context == 1 {
            let bits = if extended_mp { 4 } else { 2 };
            out.control_context_identifier = r.read_u32(bits)? as u8;
        }
        let tx = r.read_u32(5)?;
        let ty = r.read_u32(5)?;
        if tx > 30 || ty > 30 {
            return Err(SimError::InvalidPacketField {
                field: "throttle_code",
                value: u64::from(tx.max(ty)),
            });
        }
        out.throttle = [decode_throttle_5bit(tx), decode_throttle_5bit(ty)];
        if r.read_bool()? {
            out.primary_trigger = decode_trigger_5bit(r.read_u32(5)?);
        }
        if r.read_bool()? {
            out.secondary_trigger = decode_trigger_5bit(r.read_u32(5)?);
        }
        if r.read_bool()? {
            out.facing_angle = decode_angle_12bit(r.read_u32(12)?);
        }
        if r.read_bool()? {
            let bits = if extended_mp { 6 } else { 4 };
            out.motion_flags = r.read_u32(bits)? as u8;
        }
        if r.read_bool()? {
            for flag in &mut out.action_flags {
                *flag = r.read_bool()?;
            }
            out.selected_item_index = (r.read_u32(3)? as i16) - 1;
            if out.action_flags[0] || out.action_flags[1] {
                out.weapon_slot_a = if r.read_bool()? {
                    0xff
                } else {
                    r.read_u32(2)? as u8
                };
            }
            if out.action_flags[2] || out.action_flags[3] {
                out.weapon_slot_b = if r.read_bool()? {
                    0xff
                } else {
                    r.read_u32(2)? as u8
                };
            }
            if r.read_bool()? {
                let aim_type = r.read_u32(2)? as u8;
                let idx = r.read_u32(11)?;
                let gen_bits = r.read_u32(2)?;
                let target_entity_id = idx | (gen_bits << 30);
                let model_target_index = if aim_type == 1 {
                    if r.read_bool()? {
                        None
                    } else {
                        Some(r.read_u32(5)? as u8)
                    }
                } else {
                    None
                };
                let use_world_point_only = r.read_bool()?;
                let (primary_autoaim, magnetism) = if use_world_point_only {
                    (0.0, 0.0)
                } else {
                    (
                        decode_aim_strength_4bit(r.read_u32(4)?),
                        decode_aim_strength_4bit(r.read_u32(4)?),
                    )
                };
                out.aim_assist = Some(AimAssistTarget {
                    aim_type,
                    target_entity_id,
                    model_target_index,
                    primary_autoaim,
                    magnetism,
                    use_world_point_only,
                });
            }
        }
        out.validate(extended_mp)?;
        Ok(out)
    }
}

/// Outer `c_replication_control_view` packet envelope (`0x5493ca..0x549aff` / `0x549cac..0x54a020`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlViewMotionEnvelope {
    /// 4-bit player slot index (`0..=15`).
    pub player_index: u8,
    pub motion: Option<PlayerMotionUpdate>,
    pub has_prediction_feedback: bool,
}

impl ControlViewMotionEnvelope {
    /// Encodes the control-view envelope (`1`-bit active + `4`-bit player index + optional motion + feedback bit).
    pub fn encode_bits(&self, extended_mp: bool, w: &mut BitWriter) -> Result<()> {
        if self.player_index > 15 {
            return Err(SimError::InvalidPacketField {
                field: "player_index",
                value: u64::from(self.player_index),
            });
        }
        w.write_bool(true);
        w.write_u32(u32::from(self.player_index), 4)?;
        if let Some(m) = self.motion {
            w.write_bool(true);
            m.encode_bits(extended_mp, w)?;
        } else {
            w.write_bool(false);
        }
        w.write_bool(self.has_prediction_feedback);
        Ok(())
    }

    /// Decodes one control-view envelope; returns `Ok(None)` when the leading present bit is `0`.
    pub fn decode_bits(extended_mp: bool, r: &mut BitReader<'_>) -> Result<Option<Self>> {
        if !r.read_bool()? {
            return Ok(None);
        }
        let player_index = r.read_u32(4)? as u8;
        let motion = if r.read_bool()? {
            Some(PlayerMotionUpdate::decode_bits(extended_mp, r)?)
        } else {
            None
        };
        let has_prediction_feedback = r.read_bool()?;
        Ok(Some(Self {
            player_index,
            motion,
            has_prediction_feedback,
        }))
    }
}

/// Evaluates client movement prediction error against host authority (`0x4f7a62` / event `31`).
///
/// Returns `Some(SimulationEventType::AuthorityIgnoredPredictedPosition)` when the
/// Euclidean mismatch exceeds `snap_threshold` (or any coordinate is non-finite).
pub fn reconcile_predicted_position(
    predicted: [f32; 3],
    authoritative: [f32; 3],
    snap_threshold: f32,
) -> Option<SimulationEventType> {
    if !snap_threshold.is_finite()
        || snap_threshold < 0.0
        || !predicted.iter().all(|v| v.is_finite())
        || !authoritative.iter().all(|v| v.is_finite())
    {
        return Some(SimulationEventType::AuthorityIgnoredPredictedPosition);
    }
    let dx = f64::from(predicted[0]) - f64::from(authoritative[0]);
    let dy = f64::from(predicted[1]) - f64::from(authoritative[1]);
    let dz = f64::from(predicted[2]) - f64::from(authoritative[2]);
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let thresh = f64::from(snap_threshold);
    if dist_sq > thresh * thresh {
        Some(SimulationEventType::AuthorityIgnoredPredictedPosition)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_trigger_angle_and_motion_envelope_roundtrip_matches_cu4() {
        // Exact 5-bit throttle endpoints & midpoint (0x4de6d0 / 0x5122c0)
        assert_eq!(encode_throttle_5bit(-1.0), 0);
        assert_eq!(decode_throttle_5bit(0), -1.0);
        assert_eq!(encode_throttle_5bit(0.0), 15);
        assert_eq!(decode_throttle_5bit(15), 0.0);
        assert_eq!(encode_throttle_5bit(1.0), 30);
        assert_eq!(decode_throttle_5bit(30), 1.0);

        // Exact 5-bit trigger & 12-bit angle roundtrip
        assert_eq!(encode_trigger_5bit(0.0), 0);
        assert_eq!(encode_trigger_5bit(1.0), 31);
        assert!((decode_trigger_5bit(encode_trigger_5bit(0.5)) - 0.5).abs() < 0.04);
        assert!((decode_angle_12bit(encode_angle_12bit(1.25)) - 1.25).abs() < 0.01);

        // Full ControlViewMotionEnvelope roundtrip
        let env = ControlViewMotionEnvelope {
            player_index: 5,
            motion: Some(PlayerMotionUpdate {
                control_context: 1,
                control_context_identifier: 9,
                throttle: [1.0, 0.0],
                primary_trigger: 1.0,
                secondary_trigger: 0.5,
                facing_angle: -0.75,
                motion_flags: 0x2a,
                action_flags: [true, false, true, false],
                selected_item_index: 2,
                weapon_slot_a: 0,
                weapon_slot_b: 1,
                aim_assist: Some(AimAssistTarget {
                    aim_type: 1,
                    target_entity_id: 42 | (2 << 30),
                    model_target_index: Some(7),
                    primary_autoaim: 1.0,
                    magnetism: 0.5,
                    use_world_point_only: false,
                }),
            }),
            has_prediction_feedback: true,
        };
        let mut w = BitWriter::new();
        env.encode_bits(true, &mut w).unwrap();
        let bytes = w.as_bytes().to_vec();
        let dec = ControlViewMotionEnvelope::decode_bits(true, &mut BitReader::new(&bytes))
            .unwrap()
            .unwrap();
        assert_eq!(dec.player_index, 5);
        assert!(dec.has_prediction_feedback);
        let m = dec.motion.unwrap();
        assert_eq!(m.control_context, 1);
        assert_eq!(m.control_context_identifier, 9);
        assert_eq!(m.throttle, [1.0, 0.0]);
        assert_eq!(m.weapon_slot_a, 0);
        assert_eq!(m.weapon_slot_b, 1);
        assert_eq!(m.selected_item_index, 2);
        let aim = m.aim_assist.unwrap();
        assert_eq!(aim.target_entity_id, 42 | (2 << 30));
        assert_eq!(aim.model_target_index, Some(7));

        // Duplicate live weapon slot rejected (`0x5651ce`)
        let mut dup = m;
        dup.weapon_slot_b = dup.weapon_slot_a;
        assert!(dup.validate(true).is_err());

        // Prediction reconciliation snaps back with event 31
        assert_eq!(
            reconcile_predicted_position([0.0, 0.0, 0.0], [0.05, 0.0, 0.0], 0.25),
            None
        );
        assert_eq!(
            reconcile_predicted_position([0.0, 0.0, 0.0], [1.5, 0.0, 0.0], 0.25),
            Some(SimulationEventType::AuthorityIgnoredPredictedPosition)
        );
    }
}
