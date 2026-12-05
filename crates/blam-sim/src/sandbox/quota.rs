//! In-memory Forge map-variant structures (`MapVariantEntry`, `QuotaEntry`,
//! `PlayerEditorState`, `SandboxVariantTail`) and pure-Rust implementations of
//! the traced budget, quota, parent-transform, and cascade-deletion rules.
//!
//! Mirrors CU4 routines:
//! - `0x3049e0` (`can_create_from_palette`)
//! - `0x305cc8` (Request 6 quota edit + clamping + budget check)
//! - `0x32e300` (`recount_budget`)
//! - `0x32e3b0` (`recount_quota`)
//! - `0x32e580` (`delete_entry_cascade`)
//! - `0x32ea10` (`resolve_world_transform`)
//! - `0x398070` / `0x398100` / `0x398450` / `0x398550` (sandbox variant tail)

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::sandbox::orientation::{Basis3, Vec3};
use crate::sandbox::properties::ForgeObjectProperties;
use crate::sandbox::traits::EditorTraits;
use crate::sandbox::{MAX_MAP_VARIANT_ENTRIES, MAX_PALETTE_QUOTAS};
use crate::{Result, SimError};

/// Exact `0x4c`-byte (76-byte) map-variant placement entry at
/// `MapVariant + 0x14fc + index * 0x4c`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct MapVariantEntry {
    /// Bit 0 (`0x01`) = occupied, bit 1 (`0x02`) = valid/builtin.
    pub flags: u16,
    /// Flat palette entry index (`0..256`, `-1` if unused).
    pub flat_palette_index: i16,
    /// Live spawned object datum (`0xffffffff` if not currently spawned).
    pub object_datum: u32,
    pub position: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    /// Index of parent map-variant entry (`-1` for root entries).
    pub parent_entry_index: i16,
    /// Variant index inside the palette entry (`0..32`).
    pub variant_index: i8,
    pub _pad: u8,
    pub properties: ForgeObjectProperties,
}

impl Default for MapVariantEntry {
    fn default() -> Self {
        Self::empty()
    }
}

impl MapVariantEntry {
    pub const SIZE: usize = 0x4c;
    pub const FLAG_OCCUPIED: u16 = 0x0001;
    pub const FLAG_BUILTIN: u16 = 0x0002;

    pub const fn empty() -> Self {
        Self {
            flags: 0,
            flat_palette_index: -1,
            object_datum: u32::MAX,
            position: Vec3::ZERO,
            forward: Vec3::X,
            up: Vec3::Z,
            parent_entry_index: -1,
            variant_index: 0,
            _pad: 0,
            properties: ForgeObjectProperties::new_entry_default(),
        }
    }

    pub const fn is_occupied(&self) -> bool {
        (self.flags & Self::FLAG_OCCUPIED) != 0
    }
}

/// Exact 3-byte quota slot at `MapVariant + 0xd640 + flat_index * 3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct QuotaEntry {
    pub run_time_min: u8,
    pub run_time_max: u8,
    pub placed_on_map: u8,
}

/// Exact 300-byte (`0x12c`) per-player editor state at `G + 0x17a4 + p * 300`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct PlayerEditorState {
    pub is_editor: i32,
    pub held_object: u32,
    pub cursor_object: u32,
    pub grab_distance: f32,
    pub cursor_world_pos: Vec3,
    pub grab_offset: Vec3,
    pub surface_normal_state: [u8; 0x10],
    pub rotation_axes_mode: i32,
    pub hold_transform_scale: f32,
    pub hold_transform_basis: Basis3,
    pub hold_transform_pos: Vec3,
    pub snap_reference_basis: Basis3,
    pub last_safe_transform_scale: f32,
    pub last_safe_transform_basis: Basis3,
    pub last_safe_transform_pos: Vec3,
    pub rotation_snap_index: i32,
    pub _reserved_cc: [u8; 0x24],
    pub highlighted_object: u32,
    pub axes_toggle_latched: u8,
    pub release_pending: u8,
    pub _tail: [u8; 0x36],
}

impl Default for PlayerEditorState {
    fn default() -> Self {
        Self {
            is_editor: 0,
            held_object: u32::MAX,
            cursor_object: u32::MAX,
            grab_distance: 0.0,
            cursor_world_pos: Vec3::ZERO,
            grab_offset: Vec3::ZERO,
            surface_normal_state: [0; 0x10],
            rotation_axes_mode: 0,
            hold_transform_scale: 1.0,
            hold_transform_basis: Basis3::IDENTITY,
            hold_transform_pos: Vec3::ZERO,
            snap_reference_basis: Basis3::ZERO,
            last_safe_transform_scale: 1.0,
            last_safe_transform_basis: Basis3::IDENTITY,
            last_safe_transform_pos: Vec3::ZERO,
            rotation_snap_index: 0,
            _reserved_cc: [0; 0x24],
            highlighted_object: u32::MAX,
            axes_toggle_latched: 0,
            release_pending: 0,
            _tail: [0; 0x36],
        }
    }
}

/// 2-bit flags at `SandboxVariant + 0xf860`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(transparent)]
pub struct SandboxVariantFlags(pub u8);

impl SandboxVariantFlags {
    pub const OPEN_CHANNEL_VOICE: u8 = 0x01;
    /// Bypasses Megalo object filters in sandbox vtable slots 42 and 43.
    pub const REQUIRES_ALL_OBJECTS: u8 = 0x02;
    pub const VALID_MASK: u8 = 0x03;

    pub const DEFAULT: Self = Self(Self::OPEN_CHANNEL_VOICE);

    pub const fn open_channel_voice(self) -> bool {
        (self.0 & Self::OPEN_CHANNEL_VOICE) != 0
    }

    pub const fn requires_all_objects(self) -> bool {
        (self.0 & Self::REQUIRES_ALL_OBJECTS) != 0
    }
}

impl Default for SandboxVariantFlags {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// 2-bit edit permission mode at `SandboxVariant + 0xf861`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum SandboxEditMode {
    #[default]
    AllPlayers = 0,
    OnlyLeader = 1,
}

impl SandboxEditMode {
    pub fn from_u8(raw: u8) -> Result<Self> {
        match raw {
            0 => Ok(Self::AllPlayers),
            1 => Ok(Self::OnlyLeader),
            other => Err(SimError::InvalidEditMode(other)),
        }
    }
}

/// Exact `0x30`-byte (48-byte) sandbox tail extending Megalo's `0xf860`-byte
/// game variant to `0xf890` bytes (`0x398070` / `0x398100` / `0x398450` /
/// `0x398550`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(C)]
pub struct SandboxVariantTail {
    pub flags: u8,
    pub edit_mode: u8,
    pub respawn_time: u16,
    /// 5 trait sub-blocks (`0x2c` bytes total) overlaid onto editing players in
    /// vtable slot 32 (`0x303f10`).
    pub editor_traits: EditorTraits,
}

impl Default for SandboxVariantTail {
    fn default() -> Self {
        Self::engine_default()
    }
}

impl SandboxVariantTail {
    pub const SIZE: usize = 0x30;
    pub const MAX_RESPAWN_TIME: u16 = 60;

    /// Matches `0x398070` default initialization (`flags = 1`, `edit_mode = 0`,
    /// `respawn_time = 5`, weapon/movement trait sentinels at `+0xf878 = 0xfdfdfd00`
    /// and `+0xf880 = 0xffffffff`).
    pub fn engine_default() -> Self {
        Self {
            flags: SandboxVariantFlags::DEFAULT.0,
            edit_mode: SandboxEditMode::AllPlayers as u8,
            respawn_time: 5,
            editor_traits: EditorTraits::default(),
        }
    }

    /// Validates the header and editor traits according to `0x398100`.
    pub fn validate(&self) -> Result<()> {
        self.validate_header()?;
        if !self.editor_traits.is_valid() {
            return Err(SimError::ValueTooWide { value: -1, bits: 0 });
        }
        Ok(())
    }

    /// Validates the 10-bit sandbox header fields according to `0x398100`.
    pub fn validate_header(&self) -> Result<()> {
        if (self.flags & !SandboxVariantFlags::VALID_MASK) != 0 {
            return Err(SimError::ValueTooWide {
                value: i64::from(self.flags),
                bits: 2,
            });
        }
        let _ = SandboxEditMode::from_u8(self.edit_mode)?;
        if self.respawn_time > Self::MAX_RESPAWN_TIME {
            return Err(SimError::InvalidRespawnTime(self.respawn_time));
        }
        Ok(())
    }

    /// Encodes the full sandbox variant tail (10-bit header + 5 `EditorTraits`
    /// sub-blocks), mirroring `0x398450`.
    pub fn encode_wire(&self, w: &mut BitWriter) -> Result<()> {
        self.encode_header_wire(w)?;
        self.editor_traits.encode_wire(w)
    }

    /// Decodes the full sandbox variant tail (10-bit header + 5 `EditorTraits`
    /// sub-blocks), mirroring `0x398550`.
    pub fn decode_wire(r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self::decode_header_wire(r)?;
        out.editor_traits = EditorTraits::decode_wire(r)?;
        Ok(out)
    }

    /// Encodes the 10-bit sandbox variant header (`flags` 2b, `edit_mode` 2b,
    /// `respawn_time` 6b), mirroring `0x398450`.
    pub fn encode_header_wire(&self, w: &mut BitWriter) -> Result<()> {
        self.validate_header()?;
        w.write_u32(u32::from(self.flags), 2)?;
        w.write_u32(u32::from(self.edit_mode), 2)?;
        w.write_u32(u32::from(self.respawn_time), 6)?;
        Ok(())
    }

    /// Decodes the 10-bit sandbox variant header with `0x398550`'s fallback
    /// clamping (`edit_mode > 1 -> 0`, `respawn_time > 60 -> 5`).
    pub fn decode_header_wire(r: &mut BitReader<'_>) -> Result<Self> {
        let mut out = Self::engine_default();
        out.flags = r.read_u32(2)? as u8;
        let em = r.read_u32(2)? as u8;
        out.edit_mode = if em > 1 { 0 } else { em };
        let rt = r.read_u32(6)? as u16;
        out.respawn_time = if rt <= Self::MAX_RESPAWN_TIME { rt } else { 5 };
        Ok(out)
    }
}

/// Scenario palette entry metadata relevant to budget and quota checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PaletteEntryDef {
    pub palette_index: u8,
    pub palette_name_sid: u32,
    pub palette_hidden: bool,
    /// Maximum instances allowed by scenario tag (`0` = uncapped by palette).
    pub max_allowed: u8,
    /// Cost per instance deducted from the map's budget.
    pub price: i32,
}

/// Pure-Rust Forge map-variant state model implementing `0x3049e0`, `0x305cc8`,
/// `0x32e300`, `0x32e3b0`, `0x32e580`, and `0x32ea10`.
#[derive(Debug, Clone)]
pub struct MapVariantState {
    pub budget_total: i32,
    pub budget_spent: i32,
    pub palette_defs: Vec<PaletteEntryDef>,
    pub entries: Vec<MapVariantEntry>,
    pub quotas: Vec<QuotaEntry>,
}

/// Rejection reasons returned by [`MapVariantState::can_create`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateError {
    InvalidPaletteEntry,
    EntryTableFull,
    QuotaExhausted,
    InsufficientBudget,
}

impl MapVariantState {
    pub fn new(budget_total: i32, palette_defs: Vec<PaletteEntryDef>) -> Self {
        let quota_count = palette_defs.len().min(MAX_PALETTE_QUOTAS);
        let mut quotas = Vec::with_capacity(quota_count);
        for _ in palette_defs.iter().take(quota_count) {
            quotas.push(QuotaEntry {
                run_time_min: 0,
                run_time_max: 0,
                placed_on_map: 0,
            });
        }
        Self {
            budget_total,
            budget_spent: 0,
            palette_defs: palette_defs.into_iter().take(quota_count).collect(),
            entries: vec![MapVariantEntry::empty(); MAX_MAP_VARIANT_ENTRIES],
            quotas,
        }
    }

    /// Checks whether an instance of `flat_index` can be created (`0x3049e0`):
    /// free entry slot, palette `max_allowed` (if > 0), and remaining budget.
    pub fn can_create(&self, flat_index: usize) -> std::result::Result<(), CreateError> {
        let def = self
            .palette_defs
            .get(flat_index)
            .ok_or(CreateError::InvalidPaletteEntry)?;
        let quota = self
            .quotas
            .get(flat_index)
            .ok_or(CreateError::InvalidPaletteEntry)?;

        if !self.entries.iter().any(|e| !e.is_occupied()) {
            return Err(CreateError::EntryTableFull);
        }
        if def.max_allowed > 0 && quota.placed_on_map >= def.max_allowed {
            return Err(CreateError::QuotaExhausted);
        }
        if self.budget_spent + def.price > self.budget_total {
            return Err(CreateError::InsufficientBudget);
        }
        Ok(())
    }

    /// Recounts `placed_on_map` for `flat_index` and clamps `run_time_min` /
    /// `run_time_max`, mirroring `0x32e3b0`.
    pub fn recount_quota(&mut self, flat_index: usize) {
        let Some(def) = self.palette_defs.get(flat_index) else {
            return;
        };
        let Some(quota) = self.quotas.get_mut(flat_index) else {
            return;
        };
        let placed = self
            .entries
            .iter()
            .filter(|e| e.is_occupied() && e.flat_palette_index == flat_index as i16)
            .count()
            .min(255) as u8;
        quota.placed_on_map = placed;
        if quota.run_time_min > placed {
            quota.run_time_min = placed;
        }
        if quota.run_time_max < placed {
            quota.run_time_max = placed;
        }
        if def.max_allowed > 0 && quota.run_time_max > def.max_allowed {
            quota.run_time_max = def.max_allowed;
        }
    }

    /// Recounts total `budget_spent` across all quotas (`0x32e300`): each flat
    /// index with `price > 0` charges `max(run_time_max, placed_on_map) * price`,
    /// clamped to `budget_total`.
    pub fn recount_budget(&mut self) -> i32 {
        let mut total = 0i32;
        for (def, quota) in self.palette_defs.iter().zip(self.quotas.iter()) {
            if def.price > 0 {
                let count = i32::from(quota.run_time_max.max(quota.placed_on_map));
                total = total.saturating_add(count.saturating_mul(def.price));
            }
        }
        self.budget_spent = total.min(self.budget_total);
        self.budget_spent
    }

    /// Applies Request 6 (`EditQuota`) to `flat_index`, mirroring `0x305cc8`:
    /// - Rejects if `(new_max - old_max) * price + budget_spent >= budget_total`
    ///   when increasing `run_time_max`.
    /// - Clamps `max` to `[placed_on_map, def.max_allowed]` (if `max_allowed > 0`).
    /// - Clamps `min` to `[0, placed_on_map]`.
    ///
    /// Returns `true` if the edit succeeded.
    pub fn apply_quota_edit(&mut self, flat_index: usize, new_min: u8, new_max: u8) -> bool {
        let Some(def) = self.palette_defs.get(flat_index).copied() else {
            return false;
        };
        let Some(quota) = self.quotas.get_mut(flat_index) else {
            return false;
        };

        let clamped_max = if def.max_allowed > 0 {
            new_max.clamp(quota.placed_on_map, def.max_allowed)
        } else {
            new_max.max(quota.placed_on_map)
        };
        let clamped_min = new_min.min(quota.placed_on_map);

        let delta = i32::from(clamped_max) - i32::from(quota.run_time_max);
        if delta > 0 && delta.saturating_mul(def.price) + self.budget_spent >= self.budget_total {
            return false;
        }

        quota.run_time_min = clamped_min;
        quota.run_time_max = clamped_max;
        self.recount_budget();
        true
    }

    /// Resolves an entry's world `(position, forward, up)` by recursively
    /// composing its `parent_entry_index` chain, mirroring `0x32ea10`.
    pub fn resolve_world_transform(&self, entry_index: usize) -> Option<(Vec3, Vec3, Vec3)> {
        self.resolve_world_transform_inner(entry_index, 0)
    }

    fn resolve_world_transform_inner(
        &self,
        entry_index: usize,
        depth: usize,
    ) -> Option<(Vec3, Vec3, Vec3)> {
        if depth >= MAX_MAP_VARIANT_ENTRIES {
            return None;
        }
        let entry = self.entries.get(entry_index)?;
        if !entry.is_occupied() {
            return None;
        }
        if entry.parent_entry_index < 0 {
            return Some((entry.position, entry.forward, entry.up));
        }

        let (p_pos, p_fwd, p_up) =
            self.resolve_world_transform_inner(entry.parent_entry_index as usize, depth + 1)?;
        let p_left = p_up.cross(p_fwd);
        let parent_basis = Basis3 {
            forward: p_fwd,
            left: p_left,
            up: p_up,
        };

        let world_pos = parent_basis.transform_vec(entry.position) + p_pos;
        let world_fwd = parent_basis.transform_vec(entry.forward);
        let world_up = parent_basis.transform_vec(entry.up);
        Some((world_pos, world_fwd, world_up))
    }

    /// Deletes `entry_index` and recursively deletes every occupied child entry
    /// whose `parent_entry_index == entry_index`, returning all deleted indices
    /// (for dirty-mask marking with `mask = 7`), mirroring `0x32e580`.
    pub fn delete_entry_cascade(&mut self, entry_index: usize) -> Vec<usize> {
        let mut deleted = Vec::new();
        self.delete_entry_cascade_inner(entry_index, &mut deleted);
        deleted
    }

    fn delete_entry_cascade_inner(&mut self, entry_index: usize, deleted: &mut Vec<usize>) {
        let Some(entry) = self.entries.get(entry_index) else {
            return;
        };
        if !entry.is_occupied() {
            return;
        }
        let flat_idx = entry.flat_palette_index;
        self.entries[entry_index] = MapVariantEntry::empty();
        deleted.push(entry_index);

        let children: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_occupied() && e.parent_entry_index == entry_index as i16)
            .map(|(idx, _)| idx)
            .collect();
        for child in children {
            self.delete_entry_cascade_inner(child, deleted);
        }

        if flat_idx >= 0 {
            self.recount_quota(flat_idx as usize);
        }
        self.recount_budget();
    }

    /// Deletes all entries matching Request 8 (`DeleteAllOfType`) criteria:
    /// `flat_index` (must be `Some`), `variant` (if `Some`), and `label`
    /// (`None` matches entries with `label == -1`).
    pub fn delete_all_of_type(
        &mut self,
        flat_index: Option<u8>,
        variant: Option<u8>,
        label: Option<u8>,
    ) -> Vec<usize> {
        let Some(target_flat) = flat_index else {
            return Vec::new();
        };
        let target_label: i16 = label.map_or(-1, i16::from);
        let matches: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.is_occupied()
                    && e.flat_palette_index == i16::from(target_flat)
                    && variant.is_none_or(|v| e.variant_index == v as i8)
                    && e.properties.label == target_label
            })
            .map(|(idx, _)| idx)
            .collect();

        let mut deleted = Vec::new();
        for idx in matches {
            deleted.extend(self.delete_entry_cascade(idx));
        }
        deleted
    }

    /// Deletes all entries belonging to a visible (non-hidden) palette with
    /// `palette_name_sid` (Request 9).
    pub fn delete_all_in_palette(&mut self, palette_name_sid: u32) -> Vec<usize> {
        if palette_name_sid == 0 || palette_name_sid == u32::MAX {
            return Vec::new();
        }
        let matches: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if !e.is_occupied() || e.flat_palette_index < 0 {
                    return false;
                }
                self.palette_defs
                    .get(e.flat_palette_index as usize)
                    .is_some_and(|d| !d.palette_hidden && d.palette_name_sid == palette_name_sid)
            })
            .map(|(idx, _)| idx)
            .collect();

        let mut deleted = Vec::new();
        for idx in matches {
            deleted.extend(self.delete_entry_cascade(idx));
        }
        deleted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn map_variant_and_editor_abi_layouts_match_cu4() {
        assert_eq!(size_of::<MapVariantEntry>(), 0x4c);
        assert_eq!(offset_of!(MapVariantEntry, flags), 0x00);
        assert_eq!(offset_of!(MapVariantEntry, flat_palette_index), 0x02);
        assert_eq!(offset_of!(MapVariantEntry, object_datum), 0x04);
        assert_eq!(offset_of!(MapVariantEntry, position), 0x08);
        assert_eq!(offset_of!(MapVariantEntry, forward), 0x14);
        assert_eq!(offset_of!(MapVariantEntry, up), 0x20);
        assert_eq!(offset_of!(MapVariantEntry, parent_entry_index), 0x2c);
        assert_eq!(offset_of!(MapVariantEntry, variant_index), 0x2e);
        assert_eq!(offset_of!(MapVariantEntry, properties), 0x30);

        assert_eq!(size_of::<QuotaEntry>(), 3);

        assert_eq!(size_of::<PlayerEditorState>(), 300);
        assert_eq!(offset_of!(PlayerEditorState, is_editor), 0x00);
        assert_eq!(offset_of!(PlayerEditorState, held_object), 0x04);
        assert_eq!(offset_of!(PlayerEditorState, cursor_object), 0x08);
        assert_eq!(offset_of!(PlayerEditorState, grab_distance), 0x0c);
        assert_eq!(offset_of!(PlayerEditorState, cursor_world_pos), 0x10);
        assert_eq!(offset_of!(PlayerEditorState, grab_offset), 0x1c);
        assert_eq!(offset_of!(PlayerEditorState, rotation_axes_mode), 0x38);
        assert_eq!(offset_of!(PlayerEditorState, hold_transform_scale), 0x3c);
        assert_eq!(offset_of!(PlayerEditorState, hold_transform_basis), 0x40);
        assert_eq!(offset_of!(PlayerEditorState, hold_transform_pos), 0x64);
        assert_eq!(offset_of!(PlayerEditorState, snap_reference_basis), 0x70);
        assert_eq!(offset_of!(PlayerEditorState, last_safe_transform_scale), 0x94);
        assert_eq!(offset_of!(PlayerEditorState, rotation_snap_index), 0xc8);
        assert_eq!(offset_of!(PlayerEditorState, highlighted_object), 0xf0);
        assert_eq!(offset_of!(PlayerEditorState, axes_toggle_latched), 0xf4);
        assert_eq!(offset_of!(PlayerEditorState, release_pending), 0xf5);

        assert_eq!(size_of::<SandboxVariantTail>(), 0x30);
        assert_eq!(offset_of!(SandboxVariantTail, flags), 0x00);
        assert_eq!(offset_of!(SandboxVariantTail, edit_mode), 0x01);
        assert_eq!(offset_of!(SandboxVariantTail, respawn_time), 0x02);
        assert_eq!(offset_of!(SandboxVariantTail, editor_traits), 0x04);
    }

    #[test]
    fn sandbox_variant_tail_full_round_trip_and_clamping() {
        let mut tail = SandboxVariantTail::engine_default();
        tail.flags = SandboxVariantFlags::OPEN_CHANNEL_VOICE
            | SandboxVariantFlags::REQUIRES_ALL_OBJECTS;
        tail.edit_mode = SandboxEditMode::OnlyLeader as u8;
        tail.respawn_time = 15;
        tail.editor_traits.vitality.damage_resistance = 12;
        tail.editor_traits.movement.movement_speed = 11;
        tail.editor_traits.sensors.radar_state = 4;

        let mut w = BitWriter::new();
        tail.encode_wire(&mut w).unwrap();

        let dec = SandboxVariantTail::decode_wire(&mut BitReader::new(&w.finish())).unwrap();
        assert_eq!(dec, tail);
        assert!(dec.validate().is_ok());

        // Invalid values clamp per 0x398550: edit_mode=3 -> 0, respawn_time=63 -> 5
        let mut bad = BitWriter::new();
        bad.write_u32(0b01, 2).unwrap();
        bad.write_u32(3, 2).unwrap();
        bad.write_u32(63, 6).unwrap();
        let clamped =
            SandboxVariantTail::decode_header_wire(&mut BitReader::new(&bad.finish())).unwrap();
        assert_eq!(clamped.edit_mode, 0);
        assert_eq!(clamped.respawn_time, 5);
    }

    #[test]
    fn quota_budget_and_request_6_clamping() {
        let defs = vec![
            PaletteEntryDef {
                palette_index: 0,
                palette_name_sid: 0x100,
                palette_hidden: false,
                max_allowed: 4,
                price: 50,
            },
            PaletteEntryDef {
                palette_index: 1,
                palette_name_sid: 0x200,
                palette_hidden: true,
                max_allowed: 10,
                price: 10,
            },
        ];
        let mut mv = MapVariantState::new(160, defs);

        // Place 2 of flat_index 0 (cost 100 / 160)
        for i in 0..2 {
            assert!(mv.can_create(0).is_ok());
            mv.entries[i] = MapVariantEntry {
                flags: MapVariantEntry::FLAG_OCCUPIED,
                flat_palette_index: 0,
                ..MapVariantEntry::empty()
            };
            mv.recount_quota(0);
            mv.recount_budget();
        }
        assert_eq!(mv.quotas[0].placed_on_map, 2);
        assert_eq!(mv.budget_spent, 100);

        // Request 6 clamps min to <= placed (2) and max to [placed (2), max_allowed (4)]
        assert!(mv.apply_quota_edit(0, 5, 1));
        assert_eq!(mv.quotas[0].run_time_min, 2);
        assert_eq!(mv.quotas[0].run_time_max, 2);

        // Increasing max from 2 -> 4 costs (2 * 50) + 100 = 200 >= 160 -> rejected!
        assert!(!mv.apply_quota_edit(0, 1, 4));
        assert_eq!(mv.quotas[0].run_time_max, 2);

        // Increasing max from 2 -> 3 costs (1 * 50) + 100 = 150 < 160 -> accepted!
        assert!(mv.apply_quota_edit(0, 1, 3));
        assert_eq!(mv.quotas[0].run_time_min, 1);
        assert_eq!(mv.quotas[0].run_time_max, 3);
        assert_eq!(mv.budget_spent, 150);

        // Stepping 3 -> 4 must also be rejected now that budget_spent accounts for run_time_max.
        assert!(!mv.apply_quota_edit(0, 1, 4));
        assert_eq!(mv.quotas[0].run_time_max, 3);
        assert_eq!(mv.budget_spent, 150);
    }

    #[test]
    fn recursive_parent_transform_and_cascade_delete() {
        let defs = vec![PaletteEntryDef {
            palette_index: 0,
            palette_name_sid: 0x1111,
            palette_hidden: false,
            max_allowed: 10,
            price: 10,
        }];
        let mut mv = MapVariantState::new(1000, defs);

        // Parent rotated +90 deg around Z: forward = +Y, up = +Z -> left = -X
        mv.entries[0] = MapVariantEntry {
            flags: MapVariantEntry::FLAG_OCCUPIED,
            flat_palette_index: 0,
            position: Vec3::new(10.0, 20.0, 5.0),
            forward: Vec3::Y,
            up: Vec3::Z,
            parent_entry_index: -1,
            ..MapVariantEntry::empty()
        };
        // Child at local (+3, 0, +2) relative to parent -> world (10, 23, 7)
        mv.entries[1] = MapVariantEntry {
            flags: MapVariantEntry::FLAG_OCCUPIED,
            flat_palette_index: 0,
            position: Vec3::new(3.0, 0.0, 2.0),
            forward: Vec3::X,
            up: Vec3::Z,
            parent_entry_index: 0,
            ..MapVariantEntry::empty()
        };
        // Grandchild at local (0, +1, 0) relative to child -> world (9, 23, 7)
        mv.entries[2] = MapVariantEntry {
            flags: MapVariantEntry::FLAG_OCCUPIED,
            flat_palette_index: 0,
            position: Vec3::new(0.0, 1.0, 0.0),
            forward: Vec3::X,
            up: Vec3::Z,
            parent_entry_index: 1,
            ..MapVariantEntry::empty()
        };
        mv.recount_quota(0);
        assert_eq!(mv.quotas[0].placed_on_map, 3);

        let (pos, fwd, up) = mv.resolve_world_transform(2).unwrap();
        assert!((pos.x - 9.0).abs() < 1e-5);
        assert!((pos.y - 23.0).abs() < 1e-5);
        assert!((pos.z - 7.0).abs() < 1e-5);
        assert!((fwd.y - 1.0).abs() < 1e-5);
        assert!((up.z - 1.0).abs() < 1e-5);

        // Deleting root entry 0 recursively deletes 1 and 2 and resets quota to 0
        let deleted = mv.delete_entry_cascade(0);
        assert_eq!(deleted, vec![0, 1, 2]);
        assert_eq!(mv.quotas[0].placed_on_map, 0);
        assert!(!mv.entries[1].is_occupied());
        assert!(!mv.entries[2].is_occupied());
    }
}
