//! The player appearance block: colors, object customization, service tag and
//! emblem, as the simulation packs it into a player's configuration.
//!
//! An object customization travels as a pair of indices, never as a name: which
//! object definition, and which of its selections. Both index
//! `player_model_customization_globals`, so a pair means the same thing only on
//! machines with the same tag.
//!
//! CU5 widened the list. CU4 sent up to 10 pairs of 9 bits behind a 4-bit
//! count; CU5 sends up to 20 pairs of 5 + 7 bits behind a 5-bit count.

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::{Result, SimError};

/// Pairs the CU5 encoder will write.
pub const MAX_ENCODED_PAIRS: usize = 20;
/// Pairs a CU5 host accepts. The encoder allows one more than the validator.
pub const MAX_ACCEPTED_PAIRS: usize = 19;
/// Object definitions the CU5 validator accepts (0..=19).
pub const MAX_DEFINITION: u8 = 19;
/// Selections the CU5 validator accepts (0..=127).
pub const MAX_SELECTION: u8 = 127;

/// Which build's bit layout a block uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppearanceLayout {
    Cu4,
    Cu5,
}

/// One customized object: its definition, and the selection worn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CustomizationPair {
    pub definition: u8,
    pub selection: u8,
}

/// A decoded appearance block. Colors are -1 for none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerAppearance {
    pub flags: u8,
    pub colors: [i8; 3],
    pub female: bool,
    /// Empty for CU4 blocks: that layout's 9 bits are not read as a pair.
    pub pairs: Vec<CustomizationPair>,
    /// The eight per-area selections, sent only when there are no pairs.
    pub areas: Option<[Option<u8>; 8]>,
    pub options: [Option<u8>; 4],
    pub service_tag: [u8; 4],
    pub emblem: [u8; 6],
}

impl Default for PlayerAppearance {
    fn default() -> Self {
        Self {
            flags: 0,
            colors: [-1; 3],
            female: false,
            pairs: Vec::new(),
            areas: None,
            options: [None; 4],
            service_tag: [0; 4],
            emblem: [0; 6],
        }
    }
}

const EMBLEM_BITS: [u32; 6] = [7, 7, 3, 6, 6, 6];

/// A set bit means "none"; a clear one is followed by 7 bits.
fn read_optional(r: &mut BitReader<'_>) -> Result<Option<u8>> {
    if r.read_bool()? {
        return Ok(None);
    }
    Ok(Some(r.read_u32(7)? as u8))
}

fn write_optional(w: &mut BitWriter, value: Option<u8>) -> Result<()> {
    w.write_bool(value.is_none());
    if let Some(v) = value {
        w.write_u32(u32::from(v), 7)?;
    }
    Ok(())
}

impl PlayerAppearance {
    pub fn read(r: &mut BitReader<'_>, layout: AppearanceLayout) -> Result<Self> {
        let mut out = Self {
            flags: r.read_u32(2)? as u8,
            ..Self::default()
        };
        for color in &mut out.colors {
            *color = (r.read_u32(6)? as i8).wrapping_sub(1);
        }
        out.female = r.read_bool()?;
        let count = match layout {
            AppearanceLayout::Cu4 => {
                let count = r.read_u32(4)?.min(10);
                for _ in 0..count {
                    r.skip_bits(9)?;
                }
                count
            }
            AppearanceLayout::Cu5 => {
                let count = r.read_u32(5)?.min(MAX_ENCODED_PAIRS as u32);
                for _ in 0..count {
                    out.pairs.push(CustomizationPair {
                        definition: r.read_u32(5)? as u8,
                        selection: r.read_u32(7)? as u8,
                    });
                }
                count
            }
        };
        // CU4 always sends this flag; CU5 only when the list is empty.
        if (layout == AppearanceLayout::Cu4 || count == 0) && r.read_bool()? {
            let mut areas = [None; 8];
            for area in &mut areas {
                *area = read_optional(r)?;
            }
            out.areas = Some(areas);
        }
        for option in &mut out.options {
            *option = read_optional(r)?;
        }
        for unit in &mut out.service_tag {
            *unit = r.read_u32(8)? as u8;
        }
        for (value, bits) in out.emblem.iter_mut().zip(EMBLEM_BITS) {
            *value = r.read_u32(bits)? as u8;
        }
        Ok(out)
    }

    /// Writes the CU5 layout.
    pub fn write(&self, w: &mut BitWriter) -> Result<()> {
        self.validate()?;
        w.write_u32(u32::from(self.flags), 2)?;
        for color in self.colors {
            w.write_u32((i32::from(color) + 1) as u32, 6)?;
        }
        w.write_bool(self.female);
        w.write_u32(self.pairs.len() as u32, 5)?;
        for pair in &self.pairs {
            w.write_u32(u32::from(pair.definition), 5)?;
            w.write_u32(u32::from(pair.selection), 7)?;
        }
        if self.pairs.is_empty() {
            w.write_bool(self.areas.is_some());
            for area in self.areas.iter().flatten() {
                write_optional(w, *area)?;
            }
        }
        for option in self.options {
            write_optional(w, option)?;
        }
        for unit in self.service_tag {
            w.write_u32(u32::from(unit), 8)?;
        }
        for (value, bits) in self.emblem.into_iter().zip(EMBLEM_BITS) {
            w.write_u32(u32::from(value), bits)?;
        }
        Ok(())
    }

    /// The limits a CU5 host puts on the customization list. An object may
    /// appear once: the receiver takes the first pair and ignores the rest.
    pub fn validate(&self) -> Result<()> {
        let bad = |field, value: usize| {
            Err(SimError::InvalidPacketField {
                field,
                value: value as u64,
            })
        };
        if self.pairs.len() > MAX_ACCEPTED_PAIRS {
            return bad("customization_pair_count", self.pairs.len());
        }
        for (i, pair) in self.pairs.iter().enumerate() {
            if pair.definition > MAX_DEFINITION {
                return bad("customization_definition", pair.definition.into());
            }
            if pair.selection > MAX_SELECTION {
                return bad("customization_selection", pair.selection.into());
            }
            if self.pairs[..i].iter().any(|p| p.definition == pair.definition) {
                return bad("customization_definition_repeated", pair.definition.into());
            }
        }
        if !self.pairs.is_empty() && self.areas.is_some() {
            return bad("customization_areas_with_pairs", self.pairs.len());
        }
        Ok(())
    }

    /// The selection worn on one object, if the player chose one.
    pub fn selection(&self, definition: u8) -> Option<u8> {
        self.pairs
            .iter()
            .find(|p| p.definition == definition)
            .map(|p| p.selection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worn(pairs: &[(u8, u8)]) -> PlayerAppearance {
        PlayerAppearance {
            flags: 1,
            colors: [4, 5, -1],
            female: true,
            pairs: pairs
                .iter()
                .map(|&(definition, selection)| CustomizationPair {
                    definition,
                    selection,
                })
                .collect(),
            options: [None, Some(7), None, Some(127)],
            service_tag: [44, 34, 53, 0],
            emblem: [100, 3, 5, 60, 1, 63],
            ..PlayerAppearance::default()
        }
    }

    fn round_trip(a: &PlayerAppearance) -> PlayerAppearance {
        let mut w = BitWriter::new();
        a.write(&mut w).unwrap();
        let bytes = w.finish();
        PlayerAppearance::read(&mut BitReader::new(&bytes), AppearanceLayout::Cu5).unwrap()
    }

    #[test]
    fn every_shipped_object_and_the_index_limits_round_trip() {
        let all: Vec<_> = (0..18).map(|d| (d, 127 - d)).collect();
        for a in [worn(&all), worn(&[(0, 0)]), worn(&[(19, 127)])] {
            assert_eq!(round_trip(&a), a);
        }
        assert_eq!(worn(&all).selection(3), Some(124));
        assert_eq!(worn(&all).selection(18), None);
    }

    #[test]
    fn areas_travel_only_without_pairs() {
        let mut a = worn(&[]);
        assert_eq!(round_trip(&a), a);
        a.areas = Some([Some(1), None, None, Some(39), None, None, None, Some(0)]);
        assert_eq!(round_trip(&a), a);
        a.pairs = worn(&[(0, 3)]).pairs;
        assert!(a.write(&mut BitWriter::new()).is_err());
    }

    #[test]
    fn lists_a_host_refuses_are_not_written() {
        let twenty: Vec<_> = (0..20).map(|d| (d, 0)).collect();
        for pairs in [&twenty[..], &[(20, 0)], &[(0, 128)], &[(2, 1), (2, 4)]] {
            assert!(worn(pairs).write(&mut BitWriter::new()).is_err(), "{pairs:?}");
        }
    }

    #[test]
    fn a_truncated_block_is_an_error() {
        let mut w = BitWriter::new();
        worn(&[(0, 5), (1, 2)]).write(&mut w).unwrap();
        let bytes = w.finish();
        for len in 0..bytes.len() - 1 {
            let mut r = BitReader::new(&bytes[..len]);
            assert!(PlayerAppearance::read(&mut r, AppearanceLayout::Cu5).is_err());
        }
    }
}
