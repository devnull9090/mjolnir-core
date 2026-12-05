//! Device groups (`TLS+0x1a8`, `0x14` B × `0x600` = 1,536, `0x5b9940`) and
//! device power/position state machines (`0x5bad40..0x5bafc0`).

/// TLS offset of `"device groups"` `'d@t@'` array (`0x5b989f`, `0x5bafff`).
pub const DEVICE_GROUP_TLS_OFFSET: usize = 0x1a8;
/// Exact byte stride of one `device_group` datum (`0x5b99d9`).
pub const DEVICE_GROUP_DATUM_SIZE: usize = 0x14;
/// Exact maximum slot count of `"device groups"` (`0x5b99c6` = `0x600`).
pub const DEVICE_GROUP_MAX_COUNT: usize = 1_536;

/// `device_group + 0x02` flag bit 0: group may only change value once.
pub const DEVICE_GROUP_FLAG_CHANGE_ONLY_ONCE: u16 = 0x0001;
/// `device_group + 0x02` flag bit 1: group value has already been changed.
pub const DEVICE_GROUP_FLAG_CHANGED: u16 = 0x0002;

/// Exact `0x14`-byte `device_group` datum layout (`TLS+0x1a8`, `0x5bafc0`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct DeviceGroup {
    pub generation: u16,
    pub flags: u16,
    pub desired_value: f32,
    pub initial_value: f32,
    pub _reserved_0c: u32,
    pub _reserved_10: u32,
}

impl DeviceGroup {
    pub fn new(initial_value: f32, change_only_once: bool) -> Self {
        let clamped = if initial_value.is_finite() {
            initial_value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            generation: 1,
            flags: if change_only_once {
                DEVICE_GROUP_FLAG_CHANGE_ONLY_ONCE
            } else {
                0
            },
            desired_value: clamped,
            initial_value: clamped,
            _reserved_0c: 0,
            _reserved_10: 0,
        }
    }
}

/// Clean-room `"device groups"` table enforcing `0x5bafc0` (`device_group_set`).
#[derive(Debug, Clone, Default)]
pub struct DeviceGroupTable {
    pub groups: Vec<DeviceGroup>,
}

impl DeviceGroupTable {
    /// Allocates a new device group up to `DEVICE_GROUP_MAX_COUNT` (`1,536`).
    pub fn add_group(&mut self, initial_value: f32, change_only_once: bool) -> Option<usize> {
        if self.groups.len() >= DEVICE_GROUP_MAX_COUNT {
            return None;
        }
        let idx = self.groups.len();
        self.groups
            .push(DeviceGroup::new(initial_value, change_only_once));
        Some(idx)
    }

    /// Mirrors `device_group_set` (`0x5bafc0`):
    /// - clamps desired value to `[0.0, 1.0]`
    /// - rejects pure clients (`network_protocol == 4`)
    /// - rejects no-op equal value or one-shot lockout (`flags & 3 == 3`)
    /// - sets `DEVICE_GROUP_FLAG_CHANGED` (`0x02`) and updates `desired_value`.
    pub fn set_value(&mut self, index: usize, desired: f32, network_protocol: u8) -> bool {
        if !desired.is_finite() || network_protocol == 4 {
            return false;
        }
        let clamped = desired.clamp(0.0, 1.0);
        let Some(group) = self.groups.get_mut(index) else {
            return false;
        };
        if (group.desired_value - clamped).abs() == 0.0 {
            return false;
        }
        if (group.flags & (DEVICE_GROUP_FLAG_CHANGE_ONLY_ONCE | DEVICE_GROUP_FLAG_CHANGED))
            == (DEVICE_GROUP_FLAG_CHANGE_ONLY_ONCE | DEVICE_GROUP_FLAG_CHANGED)
        {
            return false;
        }
        group.flags |= DEVICE_GROUP_FLAG_CHANGED;
        group.desired_value = clamped;
        true
    }

    pub fn get_value(&self, index: usize) -> f32 {
        self.groups
            .get(index)
            .map(|g| g.desired_value)
            .unwrap_or(0.0)
    }
}

/// Per-device runtime fields mirroring `device+0x19c..+0x1b4` (`0x5bad40..0x5baea0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceState {
    pub power_group: Option<usize>,
    pub power: f32,
    pub position_group: Option<usize>,
    pub position: f32,
    pub target_position: f32,
    pub position_transition_time_secs: f32,
    pub operates_automatically: bool,
    pub one_sided: bool,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            power_group: None,
            power: 1.0,
            position_group: None,
            position: 0.0,
            target_position: 0.0,
            position_transition_time_secs: 1.0,
            operates_automatically: false,
            one_sided: false,
        }
    }
}

impl DeviceState {
    /// Steps `position` smoothly toward `target_position` over `dt` seconds
    /// whenever the device is powered (`power > 0.0`).
    pub fn step(&mut self, groups: &DeviceGroupTable, dt: f32) {
        if let Some(pg) = self.power_group {
            self.power = groups.get_value(pg);
        }
        if let Some(posg) = self.position_group {
            self.target_position = groups.get_value(posg);
        }
        if self.power <= 0.0 {
            return;
        }
        let target = self.target_position.clamp(0.0, 1.0);
        if self.position_transition_time_secs <= 0.0 {
            self.position = target;
        } else {
            let max_delta = dt / self.position_transition_time_secs;
            let diff = target - self.position;
            if diff.abs() <= max_delta {
                self.position = target;
            } else {
                self.position += diff.signum() * max_delta;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn device_group_layout_and_0x5bafc0_rules() {
        assert_eq!(size_of::<DeviceGroup>(), DEVICE_GROUP_DATUM_SIZE);
        assert_eq!(offset_of!(DeviceGroup, flags), 0x02);
        assert_eq!(offset_of!(DeviceGroup, desired_value), 0x04);

        let mut table = DeviceGroupTable::default();
        let g = table.add_group(0.0, true).unwrap();
        // Pure client (protocol == 4) and non-finite NaN/Inf are rejected
        assert!(!table.set_value(g, 1.0, 4));
        assert!(!table.set_value(g, f32::NAN, 5));
        assert!(!table.set_value(g, f32::INFINITY, 5));
        assert_eq!(table.get_value(g), 0.0);
        // Host clamps > 1.0 to 1.0 and succeeds once
        assert!(table.set_value(g, 2.5, 5));
        assert_eq!(table.get_value(g), 1.0);
        // Second change blocked by change_only_once | changed (0x03)
        assert!(!table.set_value(g, 0.0, 5));
        assert_eq!(table.get_value(g), 1.0);
    }
}
