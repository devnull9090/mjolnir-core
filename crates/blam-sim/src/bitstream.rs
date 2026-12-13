//! MSB-first packed bitstream matching the simulation's bit-stream primitives.
//!
//! `HaloSimulation_tag_release.dll` packs network events, local simulation
//! queue entries, map variants, and game variants into contiguous big-endian
//! bitstreams without padding between fields (`0x2abde0` write, `0x2abe70` read
//! integer, `0x206580` read bool, `0x2abf60` read raw bits).

use crate::{Result, SimError};

/// Writes arbitrary bit-width fields MSB-first into a byte vector.
#[derive(Debug, Default, Clone)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of bits written so far.
    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    /// Number of bytes required to hold all written bits (rounded up).
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bit_len == 0
    }

    /// Writes a single boolean bit (`1` for `true`, `0` for `false`).
    pub fn write_bool(&mut self, value: bool) {
        let bit_offset = self.bit_len % 8;
        if bit_offset == 0 {
            self.bytes.push(0);
        }
        if value {
            if let Some(last) = self.bytes.last_mut() {
                *last |= 0x80 >> bit_offset;
            }
        }
        self.bit_len += 1;
    }

    /// Writes the low `bits` bits of `value`, most significant bit first.
    pub fn write_u64(&mut self, value: u64, bits: u32) -> Result<()> {
        if bits > 64 {
            return Err(SimError::InvalidBitWidth { bits });
        }
        if bits == 0 {
            return Ok(());
        }
        if bits < 64 && (value >> bits) != 0 {
            return Err(SimError::ValueTooWide {
                value: value as i64,
                bits,
            });
        }
        for shift in (0..bits).rev() {
            self.write_bool(((value >> shift) & 1) != 0);
        }
        Ok(())
    }

    /// Writes an unsigned 32-bit value in `bits` bits (`0..=32`).
    pub fn write_u32(&mut self, value: u32, bits: u32) -> Result<()> {
        self.write_u64(u64::from(value), bits)
    }

    /// Writes an optional unsigned integer using the simulation's convention:
    /// a 1-bit `is_none` flag (`true` if `None`), followed by `bits` bits when
    /// `Some(v)`.
    pub fn write_opt_u32(&mut self, value: Option<u32>, bits: u32) -> Result<()> {
        match value {
            None => {
                self.write_bool(true);
                Ok(())
            }
            Some(v) => {
                self.write_bool(false);
                self.write_u32(v, bits)
            }
        }
    }

    /// Writes raw bytes aligned or unaligned, MSB-first per byte (matching
    /// `0x4074c0`'s 32-bit object-datum prefix in local queue kind `0xb`).
    pub fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        for &b in data {
            self.write_u64(u64::from(b), 8)?;
        }
        Ok(())
    }

    /// Consumes the writer and returns the zero-padded backing byte buffer.
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }

    /// Borrows the zero-padded backing byte buffer written so far.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Reads arbitrary bit-width fields MSB-first from a byte slice.
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
    total_bits: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            bit_pos: 0,
            total_bits: bytes.len() * 8,
        }
    }

    /// Creates a reader capped at an explicit bit length (useful when the exact
    /// bit count of a message is known).
    pub fn with_bit_len(bytes: &'a [u8], bit_len: usize) -> Self {
        let total_bits = bit_len.min(bytes.len() * 8);
        Self {
            bytes,
            bit_pos: 0,
            total_bits,
        }
    }

    pub fn bit_pos(&self) -> usize {
        self.bit_pos
    }

    pub fn remaining(&self) -> usize {
        self.total_bits.saturating_sub(self.bit_pos)
    }

    pub fn read_bool(&mut self) -> Result<bool> {
        if self.remaining() < 1 {
            return Err(SimError::Truncated {
                at: self.bit_pos,
                need: 1,
                remaining: self.remaining(),
            });
        }
        let byte = self.bytes[self.bit_pos / 8];
        let bit = (byte >> (7 - (self.bit_pos % 8))) & 1;
        self.bit_pos += 1;
        Ok(bit != 0)
    }

    pub fn read_u64(&mut self, bits: u32) -> Result<u64> {
        if bits > 64 {
            return Err(SimError::InvalidBitWidth { bits });
        }
        if bits == 0 {
            return Ok(0);
        }
        if (bits as usize) > self.remaining() {
            return Err(SimError::Truncated {
                at: self.bit_pos,
                need: bits,
                remaining: self.remaining(),
            });
        }
        let mut out = 0u64;
        for _ in 0..bits {
            let bit = self.read_bool()? as u64;
            out = (out << 1) | bit;
        }
        Ok(out)
    }

    pub fn read_u32(&mut self, bits: u32) -> Result<u32> {
        if bits > 32 {
            return Err(SimError::InvalidBitWidth { bits });
        }
        Ok(self.read_u64(bits)? as u32)
    }

    /// Reads an optional unsigned integer encoded as `1-bit is_none` + `bits`.
    pub fn read_opt_u32(&mut self, bits: u32) -> Result<Option<u32>> {
        if self.read_bool()? {
            Ok(None)
        } else {
            Ok(Some(self.read_u32(bits)?))
        }
    }

    /// Reads `len` raw bytes MSB-first per byte.
    pub fn read_bytes(&mut self, len: usize) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.read_u32(8)? as u8);
        }
        Ok(out)
    }

    /// Advances the cursor by `bits` bits without decoding values.
    pub fn skip_bits(&mut self, bits: usize) -> Result<()> {
        if bits > self.remaining() {
            return Err(SimError::Truncated {
                at: self.bit_pos,
                need: u32::try_from(bits).unwrap_or(u32::MAX),
                remaining: self.remaining(),
            });
        }
        self.bit_pos += bits;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msb_round_trip() {
        let mut w = BitWriter::new();
        w.write_u32(0b1011, 4).unwrap();
        w.write_bool(false);
        w.write_u32(0x3a, 6).unwrap();
        w.write_opt_u32(None, 8).unwrap();
        w.write_opt_u32(Some(0xcd), 8).unwrap();
        assert_eq!(w.bit_len(), 4 + 1 + 6 + 1 + 1 + 8);

        let buf = w.finish();
        let mut r = BitReader::new(&buf);
        assert_eq!(r.read_u32(4).unwrap(), 0b1011);
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.read_u32(6).unwrap(), 0x3a);
        assert_eq!(r.read_opt_u32(8).unwrap(), None);
        assert_eq!(r.read_opt_u32(8).unwrap(), Some(0xcd));
    }

    #[test]
    fn rejects_value_too_wide() {
        let mut w = BitWriter::new();
        assert!(matches!(
            w.write_u32(0x10, 4),
            Err(SimError::ValueTooWide { value: 16, bits: 4 })
        ));
    }

    #[test]
    fn rejects_truncated_read() {
        let buf = [0xffu8];
        let mut r = BitReader::new(&buf);
        assert_eq!(r.read_u32(5).unwrap(), 0b11111);
        assert!(matches!(
            r.read_u32(4),
            Err(SimError::Truncated {
                at: 5,
                need: 4,
                remaining: 3
            })
        ));
    }
}
