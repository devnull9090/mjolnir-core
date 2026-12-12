//! Forge held-object physics state resolution (`0x2fe9f0`), live object `+0xdc`
//! flag mutations (`0x2feb20`), release transitions (`0x306d80`), grab distance
//! bounds (`0x301510`), and the 32-slot post-release settling tracker
//! (`0x304b90` / `0x304eb0`).

use serde::{Deserialize, Serialize};

use crate::sandbox::orientation::Vec3;
use crate::sandbox::properties::{ForgeObjectFlags, PhysicsMode};
use crate::sandbox::MAX_SETTLING_OBJECTS;

/// Live physics state returned by `0x2fe9f0` and consumed by `0x2feb20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LivePhysicsState {
    /// Normal dynamic physics (free-falling / resting).
    Normal = 0,
    /// Held by an editor (Normal or Fixed) or post-release Normal settling.
    HeldOrSettling = 1,
    /// Held by an editor while in Phased physics mode (passes through geometry).
    PhasedHeld = 2,
    /// Stationary Fixed/Phased object (Havok body locked to motion type 5).
    Fixed = 3,
}

/// Resolves an object's live physics state (`0..=3`), mirroring `0x2fe9f0`.
///
/// - Non-map-variant objects (`is_map_variant_object == false`) always return
///   [`LivePhysicsState::Normal`].
/// - Phased (`flags & 0x80`) takes precedence over Fixed (`flags & 0x40`).
/// - Normal objects remain in [`LivePhysicsState::HeldOrSettling`] while held
///   or while tracked in the post-release settling list (`mp_data + 0x12 & 0x2000`).
pub const fn resolve_physics_state(
    is_map_variant_object: bool,
    flags: ForgeObjectFlags,
    is_held: bool,
    is_settling: bool,
) -> LivePhysicsState {
    if !is_map_variant_object {
        return LivePhysicsState::Normal;
    }
    match flags.physics_mode() {
        PhysicsMode::Phased => {
            if is_held {
                LivePhysicsState::PhasedHeld
            } else {
                LivePhysicsState::Fixed
            }
        }
        PhysicsMode::Fixed => {
            if is_held {
                LivePhysicsState::HeldOrSettling
            } else {
                LivePhysicsState::Fixed
            }
        }
        PhysicsMode::Normal => {
            if is_held || is_settling {
                LivePhysicsState::HeldOrSettling
            } else {
                LivePhysicsState::Normal
            }
        }
    }
}

/// Bitmask constants inside live `object + 0xdc` updated by `0x2feb20`.
pub mod object_physics_flags {
    /// Static / fixed motion flag (`0x40`).
    pub const FIXED: u32 = 0x0000_0040;
    /// Sleeping / stationary bit set whenever `FIXED` is enabled (`0x400`).
    pub const SLEEPING: u32 = 0x0000_0400;
    /// Editor-manipulated / settling dynamic flag (`0x200000`).
    pub const EDITOR_HELD: u32 = 0x0020_0000;
    /// Phased-collision pass-through flag (`0x400000`, combined with `EDITOR_HELD` -> `0x600000`).
    pub const PHASED_COLLISION: u32 = 0x0040_0000;
}

/// Applies the live object `+0xdc` flag transition for `state`, mirroring `0x2feb20`.
pub const fn apply_live_flags(current_flags: u32, state: LivePhysicsState) -> u32 {
    let mut next = match state {
        LivePhysicsState::Normal => current_flags & 0xff9f_ffbf,
        LivePhysicsState::HeldOrSettling => (current_flags & 0xffbf_ffbf) | 0x0020_0000,
        LivePhysicsState::PhasedHeld => (current_flags & 0xffff_ffbf) | 0x0060_0000,
        LivePhysicsState::Fixed => (current_flags & 0xff9f_ffff) | 0x0000_0040,
    };
    if (next & object_physics_flags::FIXED) != 0 {
        next |= object_physics_flags::SLEEPING;
    }
    next
}

/// Outcome of releasing a held object in `0x306d80` (Request 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseOutcome {
    /// Object was inside a kill/forbidden volume (`0x307630`) and must be deleted.
    DeleteForbidden,
    /// Object was frozen into Fixed/Phased physics (new entry flags returned).
    Frozen(ForgeObjectFlags),
    /// Normal-physics object released dynamically; should be tracked in [`SettlingList`].
    ReleasedToSettle(ForgeObjectFlags),
}

/// Computes the flag mutation and post-release path for Request 4 (`0x306d80`).
///
/// - If `in_forbidden_zone` is true, the object is deleted instead of released.
/// - If `freeze_fixed` is true or `flags` already has `PHYSICS_FIXED` or
///   `PHYSICS_PHASED`, bit `0x40` (`PHYSICS_FIXED`) is ORed in (so Phased
///   `0x80` becomes `0xc0`) and the object freezes immediately.
/// - Otherwise (Normal physics, `freeze_fixed == false`), the object enters
///   the settling list until its rigid body sleeps.
pub const fn release_transition(
    flags: ForgeObjectFlags,
    freeze_fixed: bool,
    in_forbidden_zone: bool,
) -> ReleaseOutcome {
    if in_forbidden_zone {
        return ReleaseOutcome::DeleteForbidden;
    }
    if freeze_fixed || !matches!(flags.physics_mode(), PhysicsMode::Normal) {
        ReleaseOutcome::Frozen(ForgeObjectFlags(flags.0 | ForgeObjectFlags::PHYSICS_FIXED))
    } else {
        ReleaseOutcome::ReleasedToSettle(flags)
    }
}

/// Computes the `(min_distance, max_distance)` clamp range for `grab_distance`
/// (`editor + 0x0c`), mirroring `0x301510`:
/// - `min_d = if has_grab_offset { 2.0 } else { (bounding_radius + 0.4).max(2.0) }`
/// - `max_d = (min_d * 5.0).min(22.0)`
pub fn grab_distance_bounds(bounding_radius: f32, has_grab_offset: bool) -> (f32, f32) {
    let min_d = if has_grab_offset {
        2.0
    } else {
        (bounding_radius + 0.4).max(2.0)
    };
    let max_d = (min_d * 5.0).min(22.0);
    (min_d, max_d)
}

/// Entry in the host's 32-slot post-release settling tracker (`G + 0x2a64`,
/// `G + 0x2ae4`, count at `G + 0x2c64`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SettlingEntry {
    pub object_datum: u32,
    pub reference_point: Vec3,
}

/// Pure-Rust model of the host settling-object tracker (`0x304b90` / `0x304eb0`).
///
/// Tracks up to 32 Normal-physics objects recently released by editors. While
/// the list is full (`count >= 32`, matching `G + 0x2c64 > 31` in `0x306550`),
/// duplication is refused.
#[derive(Debug, Clone, Default)]
pub struct SettlingList {
    entries: Vec<SettlingEntry>,
}

impl SettlingList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.entries.len() >= MAX_SETTLING_OBJECTS
    }

    /// Returns whether `0x306550` allows duplication (`count <= 31`).
    pub fn allows_duplication(&self) -> bool {
        self.entries.len() < MAX_SETTLING_OBJECTS
    }

    pub fn contains(&self, object_datum: u32) -> bool {
        self.entries.iter().any(|e| e.object_datum == object_datum)
    }

    pub fn entries(&self) -> &[SettlingEntry] {
        &self.entries
    }

    /// Inserts an object into the settling list if not already present and if
    /// fewer than 32 slots are occupied. Returns `true` if inserted.
    pub fn push(&mut self, object_datum: u32, reference_point: Vec3) -> bool {
        if self.contains(object_datum) || self.is_full() {
            return false;
        }
        self.entries.push(SettlingEntry {
            object_datum,
            reference_point,
        });
        true
    }

    /// Removes an object from the settling list (`0x304eb0`). Returns `true`
    /// if the object was present.
    pub fn remove(&mut self, object_datum: u32) -> bool {
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.object_datum == object_datum)
        {
            self.entries.swap_remove(pos);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physics_state_resolution_truth_table() {
        let normal = ForgeObjectFlags::NEW_ENTRY_DEFAULT;
        let fixed = ForgeObjectFlags(ForgeObjectFlags::PHYSICS_FIXED);
        let phased_raw = ForgeObjectFlags(ForgeObjectFlags::PHYSICS_PHASED);
        let phased_saved =
            ForgeObjectFlags(ForgeObjectFlags::PHYSICS_PHASED | ForgeObjectFlags::PHYSICS_FIXED);

        // Non-map-variant objects are always Normal
        assert_eq!(
            resolve_physics_state(false, phased_saved, true, true),
            LivePhysicsState::Normal
        );

        // Normal: held or settling -> HeldOrSettling, else Normal
        assert_eq!(
            resolve_physics_state(true, normal, false, false),
            LivePhysicsState::Normal
        );
        assert_eq!(
            resolve_physics_state(true, normal, true, false),
            LivePhysicsState::HeldOrSettling
        );
        assert_eq!(
            resolve_physics_state(true, normal, false, true),
            LivePhysicsState::HeldOrSettling
        );

        // Fixed: held -> HeldOrSettling, unheld -> Fixed
        assert_eq!(
            resolve_physics_state(true, fixed, true, false),
            LivePhysicsState::HeldOrSettling
        );
        assert_eq!(
            resolve_physics_state(true, fixed, false, false),
            LivePhysicsState::Fixed
        );

        // Phased (0x80 or 0xc0): held -> PhasedHeld, unheld -> Fixed
        for p in [phased_raw, phased_saved] {
            assert_eq!(
                resolve_physics_state(true, p, true, false),
                LivePhysicsState::PhasedHeld
            );
            assert_eq!(
                resolve_physics_state(true, p, false, false),
                LivePhysicsState::Fixed
            );
        }
    }

    #[test]
    fn live_flags_transitions_match_0x2feb20() {
        let base = 0x1200_0000;
        assert_eq!(apply_live_flags(base | 0x0060_0040, LivePhysicsState::Normal), base);
        assert_eq!(
            apply_live_flags(base | 0x0040_0040, LivePhysicsState::HeldOrSettling),
            base | 0x0020_0000
        );
        assert_eq!(
            apply_live_flags(base | 0x0000_0040, LivePhysicsState::PhasedHeld),
            base | 0x0060_0000
        );
        assert_eq!(
            apply_live_flags(base | 0x0060_0000, LivePhysicsState::Fixed),
            base | 0x0000_0440
        );
    }

    #[test]
    fn release_transition_and_settling_cap() {
        assert_eq!(
            release_transition(ForgeObjectFlags::NEW_ENTRY_DEFAULT, false, true),
            ReleaseOutcome::DeleteForbidden
        );
        assert_eq!(
            release_transition(ForgeObjectFlags(0x80), false, false),
            ReleaseOutcome::Frozen(ForgeObjectFlags(0xc0))
        );
        assert_eq!(
            release_transition(ForgeObjectFlags(0x0c), true, false),
            ReleaseOutcome::Frozen(ForgeObjectFlags(0x4c))
        );
        assert_eq!(
            release_transition(ForgeObjectFlags(0x0c), false, false),
            ReleaseOutcome::ReleasedToSettle(ForgeObjectFlags(0x0c))
        );

        let mut list = SettlingList::new();
        for i in 0..32u32 {
            assert!(list.allows_duplication());
            assert!(list.push(0xe000_0000 + i, Vec3::ZERO));
        }
        assert!(!list.allows_duplication());
        assert!(!list.push(0xe000_9999, Vec3::ZERO));
        assert!(list.remove(0xe000_0005));
        assert!(list.allows_duplication());
    }

    #[test]
    fn grab_distance_bounds_match_0x301510() {
        assert_eq!(grab_distance_bounds(0.5, false), (2.0, 10.0));
        assert_eq!(grab_distance_bounds(3.0, false), (3.4, 17.0));
        assert_eq!(grab_distance_bounds(6.0, false), (6.4, 22.0));
        assert_eq!(grab_distance_bounds(6.0, true), (2.0, 10.0));
    }
}
