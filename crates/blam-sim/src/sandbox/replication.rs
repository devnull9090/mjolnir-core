//! Host→client Forge replication dirty-mask math.
//!
//! Mirrors CU4 routines:
//! - 31 map-variant replication entities (`mv + 0xd940[0..31]`, 21 entries per
//!   entity, 3 bits per slot = 63 bits of each entity's `u64` dirty mask):
//!   `0x4d1b70` (host mark dirty) and `0x579350` (client apply).
//! - Extended `0x2b4`-byte sandbox globals entity (`0x303770` init, `0x303920`
//!   host diff/build, `0x303bd0` client apply) adding bits `44..=47` on top of
//!   Megalo's `0x228`-byte globals entity.

use serde::{Deserialize, Serialize};

use crate::sandbox::{MAX_MAP_VARIANT_ENTRIES, MAX_PLAYERS};
use crate::{Result, SimError};

/// Number of fixed map-variant replication entities (`31 * 21 = 651`).
pub const MAP_VARIANT_ENTITY_COUNT: usize = 31;
/// Number of map-variant entries replicated by each entity (`0x15`).
pub const ENTRIES_PER_ENTITY: usize = 21;
/// Number of dirty bits allocated per entry slot inside an entity's `u64` mask.
pub const DIRTY_BITS_PER_ENTRY: u32 = 3;

/// 3-bit dirty mask passed to `0x4d1b70(entry_index, mask)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(transparent)]
pub struct EntryDirtyMask(pub u8);

impl EntryDirtyMask {
    /// Entry identity (`flat_palette_index`, `variant_index`) + `0x1c` properties.
    pub const IDENTITY_AND_PROPS: Self = Self(0x01);
    /// World transform (`position`, `forward`, `up`, `parent_entry_index`, flag bit 1).
    pub const TRANSFORM: Self = Self(0x02);
    /// Quota slot (`run_time_min`, `run_time_max`, `placed_on_map`).
    pub const QUOTA: Self = Self(0x04);
    /// Full creation or deletion (`IDENTITY_AND_PROPS | TRANSFORM | QUOTA`).
    pub const ALL: Self = Self(0x07);

    pub const fn union(self, other: Self) -> Self {
        Self((self.0 | other.0) & 0x07)
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// Maps a map-variant entry index (`0..651`) to its `(entity_index, bit_shift)`
/// inside the 31-entity replication array (`0x4d1b70`).
pub fn entry_dirty_target(entry_index: usize) -> Result<(usize, u32)> {
    if entry_index >= MAX_MAP_VARIANT_ENTRIES {
        return Err(SimError::InvalidEntryIndex(entry_index));
    }
    let entity_index = entry_index / ENTRIES_PER_ENTITY;
    let slot = entry_index % ENTRIES_PER_ENTITY;
    Ok((entity_index, (slot as u32) * DIRTY_BITS_PER_ENTRY))
}

/// Tracks pending `u64` dirty masks across all 31 map-variant replication
/// entities (`31 * 21 = 651` entries, 63 bits used per entity).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapVariantReplicationTracker {
    entity_masks: [u64; MAP_VARIANT_ENTITY_COUNT],
}

impl Default for MapVariantReplicationTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl MapVariantReplicationTracker {
    pub const fn new() -> Self {
        Self {
            entity_masks: [0u64; MAP_VARIANT_ENTITY_COUNT],
        }
    }

    /// Marks `entry_index` dirty with `mask`, mirroring `0x4d1b70(entry, mask)`.
    pub fn mark_dirty(&mut self, entry_index: usize, mask: EntryDirtyMask) -> Result<()> {
        let (entity, shift) = entry_dirty_target(entry_index)?;
        self.entity_masks[entity] |= u64::from(mask.0 & 0x07) << shift;
        Ok(())
    }

    /// Reads the pending 3-bit dirty mask for `entry_index`.
    pub fn entry_mask(&self, entry_index: usize) -> Result<EntryDirtyMask> {
        let (entity, shift) = entry_dirty_target(entry_index)?;
        Ok(EntryDirtyMask(((self.entity_masks[entity] >> shift) & 0x07) as u8))
    }

    /// Returns the raw 64-bit dirty mask for entity `entity_index` (`0..31`).
    pub fn entity_mask(&self, entity_index: usize) -> u64 {
        self.entity_masks[entity_index]
    }

    /// Iterates over all `(entry_index, mask)` pairs currently dirty inside
    /// `entity_index`, mirroring the loop inside `0x579350`.
    pub fn dirty_entries_in_entity(&self, entity_index: usize) -> Vec<(usize, EntryDirtyMask)> {
        let mask64 = self.entity_masks[entity_index];
        let mut out = Vec::new();
        for slot in 0..ENTRIES_PER_ENTITY {
            let bits = ((mask64 >> (slot as u32 * DIRTY_BITS_PER_ENTRY)) & 0x07) as u8;
            if bits != 0 {
                out.push((entity_index * ENTRIES_PER_ENTITY + slot, EntryDirtyMask(bits)));
            }
        }
        out
    }

    pub fn take_entity_mask(&mut self, entity_index: usize) -> u64 {
        let m = self.entity_masks[entity_index];
        self.entity_masks[entity_index] = 0;
        m
    }

    pub fn clear(&mut self) {
        self.entity_masks = [0u64; MAP_VARIANT_ENTITY_COUNT];
    }
}

/// Dirty bits `44..=47` of the extended `0x2b4`-byte sandbox globals
/// replication entity (`0x303770` / `0x303920` / `0x303bd0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum SandboxGlobalsDirtyBit {
    /// Bit 44 (`0x1000_0000_0000`): 16-bit `is_editor` player mask (`+0x22c`).
    IsEditorMask = 44,
    /// Bit 45 (`0x2000_0000_0000`): 16 held-object entity handles (`+0x230..+0x2b0`).
    HeldObjects = 45,
    /// Bit 46 (`0x4000_0000_0000`): `budget_spent` (`+0x228`).
    BudgetSpent = 46,
    /// Bit 47 (`0x8000_0000_0000`): `megalo_triggers_enabled` (`+0x2b0`).
    MegaloTriggersEnabled = 47,
}

impl SandboxGlobalsDirtyBit {
    pub const fn mask(self) -> u64 {
        1u64 << (self as u32)
    }
}

/// 8-byte replicated object reference stored in `SandboxGlobalsState`
/// (`+0x230 + player * 8`, updated by `0x50e1a0` in `0x303920` and resolved
/// through `[TLS+0xc0]` in `0x303bd0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct ReplicatedObjectRef {
    pub object_datum: u32,
    pub sim_entity_handle: u32,
}

impl ReplicatedObjectRef {
    pub const NONE: Self = Self {
        object_datum: u32::MAX,
        sim_entity_handle: u32::MAX,
    };
}

impl Default for ReplicatedObjectRef {
    fn default() -> Self {
        Self::NONE
    }
}

/// Replicated tail (`+0x228..+0x2b4`, `0x8c` bytes) of the sandbox globals
/// simulation entity (`0x303770` / `0x303920` / `0x303bd0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct SandboxGlobalsState {
    pub budget_spent: i32,
    pub is_editor_mask: u32,
    pub held_objects: [ReplicatedObjectRef; MAX_PLAYERS],
    pub megalo_triggers_enabled: u8,
    pub _tail_pad: [u8; 3],
}

impl Default for SandboxGlobalsState {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxGlobalsState {
    pub const TAIL_SIZE: usize = 0x8c;

    /// Matches `0x303770`: zeroes budget/mask/triggers and fills all 16 held
    /// object references with `0xffffffff_ffffffff`.
    pub const fn new() -> Self {
        Self {
            budget_spent: 0,
            is_editor_mask: 0,
            held_objects: [ReplicatedObjectRef::NONE; MAX_PLAYERS],
            megalo_triggers_enabled: 0,
            _tail_pad: [0; 3],
        }
    }

    pub const fn is_player_editor(&self, player: usize) -> bool {
        player < MAX_PLAYERS && (self.is_editor_mask & (1u32 << player)) != 0
    }

    pub fn set_player_editor(&mut self, player: usize, editing: bool) {
        if player < MAX_PLAYERS {
            if editing {
                self.is_editor_mask |= 1u32 << player;
            } else {
                self.is_editor_mask &= !(1u32 << player);
            }
        }
    }

    /// Computes the `bits 44..=47` dirty mask between `self` (previous snapshot)
    /// and `next` (current host state), mirroring `0x303920`.
    pub fn diff_mask(&self, next: &Self) -> u64 {
        let mut mask = 0u64;
        if self.is_editor_mask != next.is_editor_mask {
            mask |= SandboxGlobalsDirtyBit::IsEditorMask.mask();
        }
        if self.held_objects != next.held_objects {
            mask |= SandboxGlobalsDirtyBit::HeldObjects.mask();
        }
        if self.budget_spent != next.budget_spent {
            mask |= SandboxGlobalsDirtyBit::BudgetSpent.mask();
        }
        if self.megalo_triggers_enabled != next.megalo_triggers_enabled {
            mask |= SandboxGlobalsDirtyBit::MegaloTriggersEnabled.mask();
        }
        mask
    }

    /// Applies selected `bits 44..=47` from `incoming` onto `self`, mirroring
    /// client apply in `0x303bd0`.
    pub fn apply_update(&mut self, incoming: &Self, mask: u64) {
        if (mask & SandboxGlobalsDirtyBit::IsEditorMask.mask()) != 0 {
            self.is_editor_mask = incoming.is_editor_mask;
        }
        if (mask & SandboxGlobalsDirtyBit::HeldObjects.mask()) != 0 {
            self.held_objects = incoming.held_objects;
        }
        if (mask & SandboxGlobalsDirtyBit::BudgetSpent.mask()) != 0 {
            self.budget_spent = incoming.budget_spent;
        }
        if (mask & SandboxGlobalsDirtyBit::MegaloTriggersEnabled.mask()) != 0 {
            self.megalo_triggers_enabled = incoming.megalo_triggers_enabled;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn replication_entity_coverage_and_dirty_bits() {
        assert_eq!(MAP_VARIANT_ENTITY_COUNT * ENTRIES_PER_ENTITY, MAX_MAP_VARIANT_ENTRIES);
        assert_eq!(ENTRIES_PER_ENTITY as u32 * DIRTY_BITS_PER_ENTRY, 63);

        // Verify exact boundary entries 0, 20, 21, 650 and reject 651
        assert_eq!(entry_dirty_target(0).unwrap(), (0, 0));
        assert_eq!(entry_dirty_target(20).unwrap(), (0, 60));
        assert_eq!(entry_dirty_target(21).unwrap(), (1, 0));
        assert_eq!(entry_dirty_target(650).unwrap(), (30, 60));
        assert_eq!(entry_dirty_target(651), Err(SimError::InvalidEntryIndex(651)));

        let mut tracker = MapVariantReplicationTracker::new();
        tracker.mark_dirty(0, EntryDirtyMask::IDENTITY_AND_PROPS).unwrap();
        tracker.mark_dirty(20, EntryDirtyMask::TRANSFORM).unwrap();
        tracker.mark_dirty(650, EntryDirtyMask::ALL).unwrap();

        assert_eq!(tracker.entity_mask(0), 1u64 | (2u64 << 60));
        assert_eq!(tracker.entity_mask(30), 7u64 << 60);
        assert_eq!(
            tracker.dirty_entries_in_entity(0),
            vec![
                (0, EntryDirtyMask::IDENTITY_AND_PROPS),
                (20, EntryDirtyMask::TRANSFORM),
            ]
        );
        assert_eq!(
            tracker.dirty_entries_in_entity(30),
            vec![(650, EntryDirtyMask::ALL)]
        );
    }

    #[test]
    fn sandbox_globals_layout_and_bits_44_to_47() {
        assert_eq!(size_of::<SandboxGlobalsState>(), 0x8c);
        assert_eq!(offset_of!(SandboxGlobalsState, budget_spent), 0x00);
        assert_eq!(offset_of!(SandboxGlobalsState, is_editor_mask), 0x04);
        assert_eq!(offset_of!(SandboxGlobalsState, held_objects), 0x08);
        assert_eq!(offset_of!(SandboxGlobalsState, megalo_triggers_enabled), 0x88);

        assert_eq!(SandboxGlobalsDirtyBit::IsEditorMask.mask(), 0x1000_0000_0000);
        assert_eq!(SandboxGlobalsDirtyBit::HeldObjects.mask(), 0x2000_0000_0000);
        assert_eq!(SandboxGlobalsDirtyBit::BudgetSpent.mask(), 0x4000_0000_0000);
        assert_eq!(
            SandboxGlobalsDirtyBit::MegaloTriggersEnabled.mask(),
            0x8000_0000_0000
        );

        let mut host = SandboxGlobalsState::new();
        let mut client = SandboxGlobalsState::new();

        host.set_player_editor(0, true);
        host.held_objects[0] = ReplicatedObjectRef {
            object_datum: 0xe100_0042,
            sim_entity_handle: 0x0001_0007,
        };
        host.budget_spent = 350;
        host.megalo_triggers_enabled = 1;

        let mask = client.diff_mask(&host);
        assert_eq!(mask, 0xf000_0000_0000);

        // Apply only budget + triggers first
        client.apply_update(
            &host,
            SandboxGlobalsDirtyBit::BudgetSpent.mask()
                | SandboxGlobalsDirtyBit::MegaloTriggersEnabled.mask(),
        );
        assert_eq!(client.budget_spent, 350);
        assert_eq!(client.megalo_triggers_enabled, 1);
        assert!(!client.is_player_editor(0));
        assert_eq!(client.held_objects[0], ReplicatedObjectRef::NONE);

        // Apply remaining editor mask + held handles
        client.apply_update(
            &host,
            SandboxGlobalsDirtyBit::IsEditorMask.mask()
                | SandboxGlobalsDirtyBit::HeldObjects.mask(),
        );
        assert_eq!(client, host);
    }
}
