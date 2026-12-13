//! Clean-room CU4 bit-schema codec for `vehicle` (`flags 27..=32`, `state_size = 1312` B,
//! `dll+0x58a080` / `dll+0x58b0e0`).
//!
//! `vehicle` inherits `mover` (`0..=22`) and `unit` (`23..=26`), extending
//! `unit`'s `0x4d8`-byte baseline with 6 vehicle-specific dirty flags (`27..=32`)
//! grouped by two section-skip boundaries (`[27, 29]`).

use crate::bitstream::{BitReader, BitWriter};
use crate::replication::biped_codec::{
    encode_unit_fraction, read_entity_ref, write_entity_ref, SectionCursor, UnitExtensionState,
};
use crate::{Result, SimError};

/// Verified CU4 `vehicle` replicated state size (`1312` bytes, flags `0..=32`).
pub const VEHICLE_STATE_SIZE_BYTES: usize = 1312;
/// Exact CU4 `vehicle` extension section-skip boundaries (`dll+0x58a080` / `dll+0x58b0e0`).
pub const VEHICLE_SECTION_STARTS: [u32; 2] = [27, 29];

const VEH_RATE_MAX_250_STEP: f32 = 0.003_814_813_7; // 250.0 / 65533.0 approx
const VEH_RATE_MAX_10_STEP: f32 = 0.002_442_598_8; // 10.0 / 4093.0 approx

fn encode_scaled(v: f32, max_val: f32, bits: u32) -> u32 {
    encode_unit_fraction(v / max_val, bits)
}

fn decode_scaled(code: u32, max_val: f32, bits: u32, step: f32) -> f32 {
    let max_code = (1u32 << bits) - 1;
    let c = code & max_code;
    if c == 0 {
        0.0
    } else if c == max_code {
        max_val
    } else {
        (((c - 1) as f32) + 0.5) * step
    }
}

/// Optional vehicle seat / turret telemetry payload inside `flag 27` (`0x1b`, `+0x4e8..+0x4f8`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleSeatRates {
    pub seat_index: u16,
    pub speed_a: f32,
    pub speed_b: f32,
    pub turn_rate: f32,
}

/// Vehicle `flag 27` (`0x1b`) primary link + turret/seat state (`+0x4d8..+0x4f9`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehiclePrimaryState {
    pub linked_entity_a: Option<u32>,
    pub linked_entity_b: Option<u32>,
    pub seat_rates: Option<VehicleSeatRates>,
    pub active_trick_or_boost: bool,
}

/// Clean-room CU4 `vehicle` state delta (`flags 23..=32`, `1312` B, `dll+0x58a080` / `0x58b0e0`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VehicleExtensionState {
    pub unit: UnitExtensionState,
    /// Full 64-bit dirty flag mask (`flags 27..=32` used by `vehicle`).
    pub vehicle_dirty_flags: u64,
    /// Flag `27` (`0x1b`).
    pub primary: Option<VehiclePrimaryState>,
    /// Flag `28` (`0x1c`).
    pub driver_or_tether_entity: Option<u32>,
    /// Flag `29` (`0x1d`, `+0x504`).
    pub flag_29: Option<bool>,
    /// Flag `30` (`0x1e`, `+0x505`).
    pub flag_30: Option<bool>,
    /// Flag `31` (`0x1f`, `+0x506`).
    pub flag_31: Option<bool>,
    /// Flag `32` (`0x20`): bit width (`<= 64`) + two seat-occupancy/damage masks (`+0x508..+0x520`).
    pub seat_masks: Option<(u8, u64, u64)>,
}

impl VehicleExtensionState {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut w = BitWriter::new();
        self.unit.encode(&mut w)?;

        let mut cursor = SectionCursor::new(&VEHICLE_SECTION_STARTS);
        let mask = self.vehicle_dirty_flags;

        if cursor.write_flag(&mut w, 27, 33, mask) {
            let p = self.primary.unwrap_or(VehiclePrimaryState {
                linked_entity_a: None,
                linked_entity_b: None,
                seat_rates: None,
                active_trick_or_boost: false,
            });
            write_entity_ref(&mut w, p.linked_entity_a, 28)?;
            write_entity_ref(&mut w, p.linked_entity_b, 28)?;
            w.write_bool(p.seat_rates.is_some());
            if let Some(sr) = p.seat_rates {
                w.write_u32(u32::from(sr.seat_index), 9)?;
                w.write_u32(encode_scaled(sr.speed_a, 250.0, 16), 16)?;
                w.write_u32(encode_scaled(sr.speed_b, 250.0, 16), 16)?;
                w.write_u32(encode_scaled(sr.turn_rate, 10.0, 12), 12)?;
            }
            w.write_bool(p.active_trick_or_boost);
        }

        if cursor.write_flag(&mut w, 28, 33, mask) {
            write_entity_ref(&mut w, self.driver_or_tether_entity, 28)?;
        }
        if cursor.write_flag(&mut w, 29, 33, mask) {
            w.write_bool(self.flag_29.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 30, 33, mask) {
            w.write_bool(self.flag_30.unwrap_or(false));
        }
        if cursor.write_flag(&mut w, 31, 33, mask) {
            w.write_bool(self.flag_31.unwrap_or(false));
        }

        if cursor.write_flag(&mut w, 32, 33, mask) {
            let (width, m0, m1) = self.seat_masks.unwrap_or((0, 0, 0));
            if width > 64 {
                return Err(SimError::InvalidBitWidth {
                    bits: u32::from(width),
                });
            }
            w.write_u32(u32::from(width), 7)?;
            w.write_u64(m0, u32::from(width))?;
            w.write_u64(m1, u32::from(width))?;
        }

        Ok(w.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = BitReader::new(bytes);
        let unit = UnitExtensionState::decode(&mut r)?;
        let mut cursor = SectionCursor::new(&VEHICLE_SECTION_STARTS);
        let mut mask = 0u64;

        let primary = if cursor.read_flag(&mut r, 27)? {
            mask |= 1u64 << 27;
            let linked_entity_a = read_entity_ref(&mut r, 28)?;
            let linked_entity_b = read_entity_ref(&mut r, 28)?;
            let seat_rates = if r.read_bool()? {
                let seat_index = r.read_u32(9)? as u16;
                let speed_a = decode_scaled(r.read_u32(16)?, 250.0, 16, VEH_RATE_MAX_250_STEP);
                let speed_b = decode_scaled(r.read_u32(16)?, 250.0, 16, VEH_RATE_MAX_250_STEP);
                let turn_rate = decode_scaled(r.read_u32(12)?, 10.0, 12, VEH_RATE_MAX_10_STEP);
                Some(VehicleSeatRates {
                    seat_index,
                    speed_a,
                    speed_b,
                    turn_rate,
                })
            } else {
                None
            };
            let active_trick_or_boost = r.read_bool()?;
            Some(VehiclePrimaryState {
                linked_entity_a,
                linked_entity_b,
                seat_rates,
                active_trick_or_boost,
            })
        } else {
            None
        };

        let driver_or_tether_entity = if cursor.read_flag(&mut r, 28)? {
            mask |= 1u64 << 28;
            read_entity_ref(&mut r, 28)?
        } else {
            None
        };

        let flag_29 = if cursor.read_flag(&mut r, 29)? {
            mask |= 1u64 << 29;
            Some(r.read_bool()?)
        } else {
            None
        };
        let flag_30 = if cursor.read_flag(&mut r, 30)? {
            mask |= 1u64 << 30;
            Some(r.read_bool()?)
        } else {
            None
        };
        let flag_31 = if cursor.read_flag(&mut r, 31)? {
            mask |= 1u64 << 31;
            Some(r.read_bool()?)
        } else {
            None
        };

        let seat_masks = if cursor.read_flag(&mut r, 32)? {
            mask |= 1u64 << 32;
            let width = r.read_u32(7)? as u8;
            if width > 64 {
                return Err(SimError::InvalidBitWidth {
                    bits: u32::from(width),
                });
            }
            let m0 = r.read_u64(u32::from(width))?;
            let m1 = r.read_u64(u32::from(width))?;
            Some((width, m0, m1))
        } else {
            None
        };

        let unit_flags = u64::from(unit.dirty_flags);
        Ok(Self {
            unit,
            vehicle_dirty_flags: mask | unit_flags,
            primary,
            driver_or_tether_entity,
            flag_29,
            flag_30,
            flag_31,
            seat_masks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicle_extension_round_trip() {
        let veh = VehicleExtensionState {
            unit: UnitExtensionState::default(),
            vehicle_dirty_flags: (1 << 27) | (1 << 30) | (1 << 32),
            primary: Some(VehiclePrimaryState {
                linked_entity_a: Some(102),
                linked_entity_b: None,
                seat_rates: Some(VehicleSeatRates {
                    seat_index: 3,
                    speed_a: 125.0,
                    speed_b: 250.0,
                    turn_rate: 5.0,
                }),
                active_trick_or_boost: true,
            }),
            flag_30: Some(true),
            seat_masks: Some((12, 0x0a5, 0x3f0)),
            ..VehicleExtensionState::default()
        };

        let bytes = veh.encode().unwrap();
        let dec = VehicleExtensionState::decode(&bytes).unwrap();
        let p = dec.primary.unwrap();
        assert_eq!(p.linked_entity_a, Some(102));
        assert_eq!(p.linked_entity_b, None);
        assert!(p.active_trick_or_boost);
        let sr = p.seat_rates.unwrap();
        assert_eq!(sr.seat_index, 3);
        assert!((sr.speed_a - 125.0).abs() < 0.05);
        assert_eq!(sr.speed_b, 250.0);
        assert!((sr.turn_rate - 5.0).abs() < 0.02);
        assert_eq!(dec.flag_30, Some(true));
        assert_eq!(dec.seat_masks, Some((12, 0x0a5, 0x3f0)));
    }

    #[test]
    fn rejects_invalid_seat_mask_width() {
        let bad = VehicleExtensionState {
            vehicle_dirty_flags: 1 << 32,
            seat_masks: Some((65, 0, 0)),
            ..VehicleExtensionState::default()
        };
        assert!(matches!(
            bad.encode(),
            Err(SimError::InvalidBitWidth { bits: 65 })
        ));
    }
}
