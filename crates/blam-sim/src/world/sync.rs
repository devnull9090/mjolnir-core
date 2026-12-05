//! Complete 19-slot `Host[29]` per-frame object synchronization protocol traced
//! from `snapshot_objects_units` (`dll+0x0011d20`, 13,708 bytes), plus the
//! auxiliary `Host[29]`, `Host[31]`, and `Host[26]` snapshot slots.

use super::datums::ObjectClass;

/// Bitmask tested by `0x11d20` for unit classes (`biped` 0 | `vehicle` 1 | `giant` 12 = `0x1003`).
pub const UNIT_TYPE_MASK: u32 = (1 << 0) | (1 << 1) | (1 << 12);

/// Bitmask tested by `0x11d20` for device classes (`terminal` 4 | `machine` 7 | `control` 8 = `0x190`).
pub const DEVICE_TYPE_MASK: u32 = (1 << 4) | (1 << 7) | (1 << 8);

/// Filter determining which live objects trigger a given `Host[29]` sync vtable call inside `0x11d20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectSyncFilter {
    /// Invoked for every live object (`0..=13`).
    AllObjects,
    /// Invoked for unit subclasses matching [`UNIT_TYPE_MASK`] (`0x1003`).
    Units,
    /// Invoked for units with `seat_count > 0`.
    UnitsWithSeats,
    /// Invoked for units seated inside a parent vehicle (`unit+0x328 != -1`).
    SeatedUnits,
    /// Invoked for item subclasses (`weapon` 2, `equipment` 3).
    Items,
    /// Invoked for device subclasses matching [`DEVICE_TYPE_MASK`] (`0x190`).
    Devices,
    /// Invoked for one specific object class.
    Exact(ObjectClass),
    /// Invoked for `vehicle` (1) or `giant` (12).
    VehicleOrGiant,
}

impl ObjectSyncFilter {
    /// Returns `true` if `class` is eligible for this `Host[29]` sync slot.
    pub const fn matches_class(self, class: ObjectClass) -> bool {
        match self {
            Self::AllObjects => true,
            Self::Units | Self::UnitsWithSeats | Self::SeatedUnits => class.is_unit(),
            Self::Items => class.is_item(),
            Self::Devices => class.is_device(),
            Self::Exact(target) => (class as u8) == (target as u8),
            Self::VehicleOrGiant => matches!(class, ObjectClass::Vehicle | ObjectClass::Giant),
        }
    }
}

/// Traced descriptor for one `Host[29]` per-object snapshot vtable call inside `0x11d20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host29SyncSlotSpec {
    /// Vtable byte offset on the `Host[29]` snapshot writer object.
    pub vtable_offset: usize,
    /// Call-site RVA inside `snapshot_objects_units` (`0x11d20`).
    pub call_site_rva: u32,
    pub filter: ObjectSyncFilter,
    pub name: &'static str,
}

/// All 19 `Host[29]` per-object sync calls traced inside `0x11d20` (in execution order).
/// Note: `+0xd0` returns a sub-buffer whose `[0]` slot receives animation/region/damage data.
pub const HOST29_OBJECT_SYNC_SLOTS: [Host29SyncSlotSpec; 19] = [
    Host29SyncSlotSpec { vtable_offset: 0x10, call_site_rva: 0x12313, filter: ObjectSyncFilter::AllObjects, name: "WriteCoreObjectTransform" },
    Host29SyncSlotSpec { vtable_offset: 0x18, call_site_rva: 0x1275b, filter: ObjectSyncFilter::AllObjects, name: "WriteSkeletonNodes" },
    Host29SyncSlotSpec { vtable_offset: 0xd0, call_site_rva: 0x1276d, filter: ObjectSyncFilter::AllObjects, name: "GetAnimRegionDamageBuffer" },
    Host29SyncSlotSpec { vtable_offset: 0x20, call_site_rva: 0x12a39, filter: ObjectSyncFilter::AllObjects, name: "WriteVitalityAndDamage" },
    Host29SyncSlotSpec { vtable_offset: 0xa0, call_site_rva: 0x12b17, filter: ObjectSyncFilter::AllObjects, name: "WriteShaderCamoState" },
    Host29SyncSlotSpec { vtable_offset: 0x78, call_site_rva: 0x135f4, filter: ObjectSyncFilter::Units, name: "WriteUnitState" },
    Host29SyncSlotSpec { vtable_offset: 0x80, call_site_rva: 0x13813, filter: ObjectSyncFilter::UnitsWithSeats, name: "WriteUnitSeatAimArray" },
    Host29SyncSlotSpec { vtable_offset: 0x88, call_site_rva: 0x1384a, filter: ObjectSyncFilter::SeatedUnits, name: "WriteSeatedParentLink" },
    Host29SyncSlotSpec { vtable_offset: 0x28, call_site_rva: 0x1429a, filter: ObjectSyncFilter::Exact(ObjectClass::Biped), name: "WriteBipedLocomotion" },
    Host29SyncSlotSpec { vtable_offset: 0x90, call_site_rva: 0x14160, filter: ObjectSyncFilter::VehicleOrGiant, name: "WriteVehicleSuspensionAndBoost" },
    Host29SyncSlotSpec { vtable_offset: 0x58, call_site_rva: 0x14341, filter: ObjectSyncFilter::Items, name: "WriteItemOwnershipAndTimers" },
    Host29SyncSlotSpec { vtable_offset: 0x98, call_site_rva: 0x14eb4, filter: ObjectSyncFilter::Exact(ObjectClass::Weapon), name: "WriteWeaponAmmoHeatAndBarrels" },
    Host29SyncSlotSpec { vtable_offset: 0x48, call_site_rva: 0x1450b, filter: ObjectSyncFilter::Exact(ObjectClass::Equipment), name: "WriteEquipmentState" },
    Host29SyncSlotSpec { vtable_offset: 0x40, call_site_rva: 0x14fda, filter: ObjectSyncFilter::Devices, name: "WriteDevicePowerAndPosition" },
    Host29SyncSlotSpec { vtable_offset: 0x30, call_site_rva: 0x1508d, filter: ObjectSyncFilter::Exact(ObjectClass::Machine), name: "WriteMachinePhase" },
    Host29SyncSlotSpec { vtable_offset: 0x60, call_site_rva: 0x1513c, filter: ObjectSyncFilter::Exact(ObjectClass::Control), name: "WriteControlSwitchState" },
    Host29SyncSlotSpec { vtable_offset: 0x70, call_site_rva: 0x15184, filter: ObjectSyncFilter::Exact(ObjectClass::Terminal), name: "WriteTerminalActiveFlag" },
    Host29SyncSlotSpec { vtable_offset: 0x38, call_site_rva: 0x151fe, filter: ObjectSyncFilter::Exact(ObjectClass::Projectile), name: "WriteProjectileFlightFlags" },
    Host29SyncSlotSpec { vtable_offset: 0xa8, call_site_rva: 0x1521c, filter: ObjectSyncFilter::AllObjects, name: "EndObjectSync" },
];

/// Auxiliary per-frame snapshot vtable offsets outside `0x11d20`.
pub mod auxiliary_snapshot_slots {
    /// `Host[29]` slots called by `snapshot_weapons_fx` (`0x1bf50`).
    pub const HOST29_FX_SLOT_C0: usize = 0xc0;
    pub const HOST29_FX_SLOT_C8: usize = 0xc8;

    /// `Host[31]` slots called by `snapshot_camera_hud` (`0x1abd0`).
    pub const HOST31_CAMERA_SLOTS: [usize; 4] = [0x00, 0x48, 0x58, 0x60];

    /// `Host[26]` slots called by `snapshot_world_batch` (`0x19f90`) and `snapshot_lighting_batch` (`0x1a2e0`).
    pub const HOST26_WORLD_SLOT_10: usize = 0x10;
    pub const HOST26_LIGHTING_SLOT_18: usize = 0x18;
    pub const HOST26_WORLD_SLOT_20: usize = 0x20;

    /// Per-local-player snapshot stride written into `Host[21]` inside `0x00ce50`.
    pub const HOST21_PLAYER_RECORD_SIZE: usize = 0x410;
}

/// Device overlay/function query IDs passed to `0x11820` during device sync (`Host[29]+0x40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceSyncFlags;

impl DeviceSyncFlags {
    pub const POWER_FUNCTION_ID: u16 = 0x17c;
    pub const POSITION_FUNCTION_ID: u16 = 0x17d;
    pub const OVERLAY_FUNCTION_ID: u16 = 0x17f;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_match_traced_immediates_in_0x11d20() {
        assert_eq!(UNIT_TYPE_MASK, 0x1003);
        assert_eq!(DEVICE_TYPE_MASK, 0x0190);
        assert!(ObjectClass::Biped.is_unit());
        assert!(ObjectClass::Vehicle.is_unit());
        assert!(ObjectClass::Giant.is_unit());
        assert!(!ObjectClass::Creature.is_unit());

        assert!(ObjectClass::Terminal.is_device());
        assert!(ObjectClass::Machine.is_device());
        assert!(ObjectClass::Control.is_device());
        assert!(!ObjectClass::Scenery.is_device());
    }

    #[test]
    fn host29_slot_dispatch_matches_object_classes() {
        assert_eq!(HOST29_OBJECT_SYNC_SLOTS.len(), 19);
        // Every call site lies strictly inside 0x11d20..0x152ac (13,708 B)
        for slot in &HOST29_OBJECT_SYNC_SLOTS {
            assert!(slot.call_site_rva >= 0x11d20 && slot.call_site_rva < 0x11d20 + 13_708);
            assert_eq!(slot.vtable_offset % 8, 0);
        }

        // Biped hits: 6 AllObjects + 3 Units + 1 Biped = 10 slots
        let biped_slots = HOST29_OBJECT_SYNC_SLOTS
            .iter()
            .filter(|s| s.filter.matches_class(ObjectClass::Biped))
            .count();
        assert_eq!(biped_slots, 10);

        // Weapon hits: 6 AllObjects + 1 Items + 1 Weapon = 8 slots
        let weapon_slots = HOST29_OBJECT_SYNC_SLOTS
            .iter()
            .filter(|s| s.filter.matches_class(ObjectClass::Weapon))
            .count();
        assert_eq!(weapon_slots, 8);

        // Scenery hits only the 6 AllObjects slots
        let scenery_slots = HOST29_OBJECT_SYNC_SLOTS
            .iter()
            .filter(|s| s.filter.matches_class(ObjectClass::Scenery))
            .count();
        assert_eq!(scenery_slots, 6);
    }
}
