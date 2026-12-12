//! Visual effects (`Host[23]`, `effect`/`effect event`/`effect location`/`lights`
//! TLS arrays) and local controller rumble (`TLS+0x278`, `0x7ac` B = 4 × `0x1e8` B + hdr).

/// TLS offset of the `rumble` globals block (`0x33c020`).
pub const RUMBLE_TLS_OFFSET: usize = 0x278;

/// Exact total byte size of the `rumble` TLS block (`0x33c040` / `0x33c0e7`).
pub const RUMBLE_TOTAL_SIZE: usize = 0x7ac;

/// Per-local-controller byte stride inside `rumble` (`0x33c113`: `imul rcx, rax, 0x1e8`).
pub const RUMBLE_CONTROLLER_STRIDE: usize = 0x1e8;

/// Maximum local controllers tracked by `rumble`.
pub const RUMBLE_MAX_CONTROLLERS: usize = 4;

/// Descriptor for one `Host[23]` (`BlamEffect` / Incidents, `+0xb8`) vtable slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host23EffectSlot {
    pub slot: usize,
    pub vtable_offset: usize,
    pub primary_caller_rva: u32,
    pub role: &'static str,
}

/// All 15 traced `Host[23]` (`+0xb8`) sub-vtable slots on CU4.
pub const HOST23_EFFECT_SLOTS: [Host23EffectSlot; 15] = [
    Host23EffectSlot { slot: 0, vtable_offset: 0x000, primary_caller_rva: 0x0047_402e, role: "CHUD HUD/message event push" },
    Host23EffectSlot { slot: 2, vtable_offset: 0x010, primary_caller_rva: 0x0034_5a24, role: "Screen / fade / cinematic overlay event" },
    Host23EffectSlot { slot: 3, vtable_offset: 0x018, primary_caller_rva: 0x0046_be00, role: "CHUD widget/reticle/navpoint notification" },
    Host23EffectSlot { slot: 4, vtable_offset: 0x020, primary_caller_rva: 0x0040_6560, role: "Megalo / medal incident notification (28 B)" },
    Host23EffectSlot { slot: 5, vtable_offset: 0x028, primary_caller_rva: 0x0001_9dc0, role: "World / screen effect state notification" },
    Host23EffectSlot { slot: 6, vtable_offset: 0x030, primary_caller_rva: 0x0067_6e6d, role: "Object impact / damage effect notification" },
    Host23EffectSlot { slot: 7, vtable_offset: 0x038, primary_caller_rva: 0x002f_abb0, role: "Spawn effe visual effect" },
    Host23EffectSlot { slot: 8, vtable_offset: 0x040, primary_caller_rva: 0x0001_9e40, role: "Stop / expire visual effect" },
    Host23EffectSlot { slot: 9, vtable_offset: 0x048, primary_caller_rva: 0x0048_05fe, role: "Decal / persistent surface effect" },
    Host23EffectSlot { slot: 10, vtable_offset: 0x050, primary_caller_rva: 0x0021_22f0, role: "Weather / atmospheric effect update" },
    Host23EffectSlot { slot: 11, vtable_offset: 0x058, primary_caller_rva: 0x0001_9ea0, role: "Screen effect / post-process / HUD flash" },
    Host23EffectSlot { slot: 12, vtable_offset: 0x060, primary_caller_rva: 0x0019_d400, role: "Checkpoint / revert effect reset" },
    Host23EffectSlot { slot: 13, vtable_offset: 0x068, primary_caller_rva: 0x002f_93f0, role: "Effect-linked audio/VFX handle sync" },
    Host23EffectSlot { slot: 14, vtable_offset: 0x070, primary_caller_rva: 0x0001_9f20, role: "Effect location / marker transform update" },
    Host23EffectSlot { slot: 15, vtable_offset: 0x078, primary_caller_rva: 0x001a_f290, role: "FlushEffects() end-of-tick batch commit" },
];

/// Descriptor for an effect/light Blam data array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectArraySpec {
    pub name: &'static str,
    pub element_size: usize,
    pub max_count: usize,
    pub tls_offset: Option<usize>,
    pub ctor_rva: u32,
}

/// All 4 effect and light runtime data arrays traced in CU4.
pub const EFFECT_ARRAY_SPECS: [EffectArraySpec; 4] = [
    EffectArraySpec { name: "effect", element_size: 0xb0, max_count: 920, tls_offset: Some(0x090), ctor_rva: 0x0025_8ff5 },
    EffectArraySpec { name: "effect event", element_size: 0x14, max_count: 1800, tls_offset: None, ctor_rva: 0x0025_90fe },
    EffectArraySpec { name: "effect location", element_size: 0x4c, max_count: 1380, tls_offset: None, ctor_rva: 0x0025_91ef },
    EffectArraySpec { name: "lights", element_size: 0xbc, max_count: 600, tls_offset: Some(0x178), ctor_rva: 0x0059_cc82 },
];

/// Exact 4-channel `u16` rumble motor output staged at `dll+0x182d182 + user * 8` (`0x1a9610`).
///
/// `0x1a9750` forwards `{ low_grip, high_grip }` directly to `XInputSetState` (`[0x11511a0]`),
/// while `left_trigger` and `right_trigger` remain staged at `+0x04` and `+0x06` for impulse triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct RumbleMotorOutput {
    pub low_grip: u16,
    pub high_grip: u16,
    pub left_trigger: u16,
    pub right_trigger: u16,
}

/// Profile haptic preference flags read by `input_set_rumble` (`0x1a9610`) from `0x171fea0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RumbleProfileGate {
    /// Profile `+0x08 + 0x18`: zeroes `low_grip` and `high_grip` (`0x1a9669`).
    pub vibration_disabled: bool,
    /// Profile `+0x08 + 0x17`: zeroes `left_trigger` and `right_trigger` (`0x1a96de`).
    pub impulse_triggers_disabled: bool,
    /// Profile `+0x08 + 0x14`: swaps `left_trigger` and `right_trigger` (`0x1a971b`).
    pub triggers_swapped: bool,
}

/// Clean-room rumble controller model matching `TLS+0x278` (`0x33c020..0x33d1ff`),
/// `input_set_rumble` (`0x1a9610`), `input_flush_rumble` (`0x1a9750`), and global
/// suppression flag `dll+0x182ccb5` (`input_suppress_rumble`, `0x1eddb0`).
#[derive(Debug, Clone, PartialEq)]
pub struct RumbleState {
    pub global_suppressed: bool,
    pub low_motor: [f32; RUMBLE_MAX_CONTROLLERS],
    pub high_motor: [f32; RUMBLE_MAX_CONTROLLERS],
    pub left_trigger: [f32; RUMBLE_MAX_CONTROLLERS],
    pub right_trigger: [f32; RUMBLE_MAX_CONTROLLERS],
    pub max_scale: [f32; RUMBLE_MAX_CONTROLLERS],
}

impl Default for RumbleState {
    fn default() -> Self {
        Self {
            global_suppressed: false,
            low_motor: [0.0; RUMBLE_MAX_CONTROLLERS],
            high_motor: [0.0; RUMBLE_MAX_CONTROLLERS],
            left_trigger: [0.0; RUMBLE_MAX_CONTROLLERS],
            right_trigger: [0.0; RUMBLE_MAX_CONTROLLERS],
            max_scale: [1.0; RUMBLE_MAX_CONTROLLERS],
        }
    }
}

impl RumbleState {
    /// Quantizes a normalized `[0.0, 1.0]` rumble channel to `u16` (`0..=65535`)
    /// matching CU4 `0x33d044..0x33d113` (clamp `[0.0, 65535.0]`, round-to-nearest;
    /// non-finite values map to `0`).
    pub fn quantize_u16_channel(value: f32) -> u16 {
        if !value.is_finite() || value <= 0.0 {
            return 0;
        }
        let scaled = (value * 65535.0).clamp(0.0, 65535.0);
        (scaled + 0.5).min(65535.0) as u16
    }

    /// Returns effective `(low_motor, high_motor)` for `controller` (`0..=3`),
    /// clamped to `[0.0, max_scale]` and zeroed when `global_suppressed` is set.
    pub fn effective_motors(&self, controller: usize) -> (f32, f32) {
        if self.global_suppressed || controller >= RUMBLE_MAX_CONTROLLERS {
            return (0.0, 0.0);
        }
        let cap = if self.max_scale[controller].is_finite() {
            self.max_scale[controller].clamp(0.0, 1.0)
        } else {
            0.0
        };
        let lo = if self.low_motor[controller].is_finite() {
            self.low_motor[controller].clamp(0.0, cap)
        } else {
            0.0
        };
        let hi = if self.high_motor[controller].is_finite() {
            self.high_motor[controller].clamp(0.0, cap)
        } else {
            0.0
        };
        (lo, hi)
    }

    /// Evaluates the full CU4 `0x33ce50` -> `0x1a9610` -> `0x1a9750` pipeline,
    /// returning the 4 quantized `u16` motor outputs sent to `0x182d182 + user*8`
    /// (and `{ low_grip, high_grip }` passed to `XInputSetState`).
    pub fn evaluate_motor_output(
        &self,
        controller: usize,
        profile: RumbleProfileGate,
        paused_or_cinematic: bool,
    ) -> RumbleMotorOutput {
        if self.global_suppressed || paused_or_cinematic || controller >= RUMBLE_MAX_CONTROLLERS {
            return RumbleMotorOutput::default();
        }
        let cap = if self.max_scale[controller].is_finite() {
            self.max_scale[controller].clamp(0.0, 1.0)
        } else {
            0.0
        };
        let clamp_chan = |v: f32| -> f32 {
            if v.is_finite() {
                v.clamp(0.0, cap)
            } else {
                0.0
            }
        };
        let (low_grip, high_grip) = if profile.vibration_disabled {
            (0, 0)
        } else {
            (
                Self::quantize_u16_channel(clamp_chan(self.low_motor[controller])),
                Self::quantize_u16_channel(clamp_chan(self.high_motor[controller])),
            )
        };
        let (left_trigger, right_trigger) = if profile.impulse_triggers_disabled {
            (0, 0)
        } else {
            let lt = Self::quantize_u16_channel(clamp_chan(self.left_trigger[controller]));
            let rt = Self::quantize_u16_channel(clamp_chan(self.right_trigger[controller]));
            if profile.triggers_swapped {
                (rt, lt)
            } else {
                (lt, rt)
            }
        };
        RumbleMotorOutput {
            low_grip,
            high_grip,
            left_trigger,
            right_trigger,
        }
    }

    /// Resets all 4 controller channels (matching `0x33c0d0`).
    pub fn reset(&mut self) {
        self.low_motor = [0.0; RUMBLE_MAX_CONTROLLERS];
        self.high_motor = [0.0; RUMBLE_MAX_CONTROLLERS];
        self.left_trigger = [0.0; RUMBLE_MAX_CONTROLLERS];
        self.right_trigger = [0.0; RUMBLE_MAX_CONTROLLERS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn host23_slots_and_rumble_bounds() {
        assert_eq!(HOST23_EFFECT_SLOTS.len(), 15);
        for s in &HOST23_EFFECT_SLOTS {
            assert_eq!(s.vtable_offset, s.slot * 8);
        }
        assert_eq!(HOST23_EFFECT_SLOTS[3].slot, 4);
        assert_eq!(HOST23_EFFECT_SLOTS[14].slot, 15);

        assert_eq!(size_of::<RumbleMotorOutput>(), 8);
        assert_eq!(offset_of!(RumbleMotorOutput, low_grip), 0x00);
        assert_eq!(offset_of!(RumbleMotorOutput, high_grip), 0x02);
        assert_eq!(offset_of!(RumbleMotorOutput, left_trigger), 0x04);
        assert_eq!(offset_of!(RumbleMotorOutput, right_trigger), 0x06);

        const {
            assert!(RUMBLE_MAX_CONTROLLERS * RUMBLE_CONTROLLER_STRIDE <= RUMBLE_TOTAL_SIZE);
        }
        let mut r = RumbleState::default();
        r.low_motor[0] = 0.8;
        r.high_motor[0] = 0.6;
        r.left_trigger[0] = 0.4;
        r.right_trigger[0] = 0.2;
        r.max_scale[0] = 0.5;
        assert_eq!(r.effective_motors(0), (0.5, 0.5));
        assert_eq!(r.effective_motors(RUMBLE_MAX_CONTROLLERS), (0.0, 0.0));
        r.global_suppressed = true;
        assert_eq!(r.effective_motors(0), (0.0, 0.0));
        assert_eq!(
            r.evaluate_motor_output(0, RumbleProfileGate::default(), false),
            RumbleMotorOutput::default()
        );
        r.global_suppressed = false;
        r.reset();
        assert_eq!(r.low_motor, [0.0; RUMBLE_MAX_CONTROLLERS]);
        assert_eq!(r.left_trigger, [0.0; RUMBLE_MAX_CONTROLLERS]);
    }

    #[test]
    fn rumble_quantization_and_out_of_bounds_edge_cases() {
        assert_eq!(RumbleState::quantize_u16_channel(0.0), 0);
        assert_eq!(RumbleState::quantize_u16_channel(-0.0), 0);
        assert_eq!(RumbleState::quantize_u16_channel(-0.5), 0);
        assert_eq!(RumbleState::quantize_u16_channel(1.0), 65535);
        assert_eq!(RumbleState::quantize_u16_channel(1.5), 65535);
        assert_eq!(RumbleState::quantize_u16_channel(f32::MAX), 65535);
        assert_eq!(RumbleState::quantize_u16_channel(f32::NAN), 0);
        assert_eq!(RumbleState::quantize_u16_channel(f32::INFINITY), 0);
        assert_eq!(RumbleState::quantize_u16_channel(f32::NEG_INFINITY), 0);

        let mut r = RumbleState::default();
        r.low_motor[0] = 1.0;
        r.max_scale[0] = f32::NAN;
        assert_eq!(
            r.evaluate_motor_output(0, RumbleProfileGate::default(), false),
            RumbleMotorOutput::default()
        );
        assert_eq!(
            r.evaluate_motor_output(4, RumbleProfileGate::default(), false),
            RumbleMotorOutput::default()
        );
    }
}
