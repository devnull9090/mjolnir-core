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
    pub automatic_radius: f32,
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
            automatic_radius: 0.0,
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

/// Keyframed rotational motion state for staged `h2_motion` turning machines.
#[derive(Debug, Clone, PartialEq)]
pub struct MachineMotionState {
    pub period_secs: f32,
    pub axis: [f32; 3],
    /// `(time_secs, angle_deg)` keyframes.
    pub keys: Vec<(f32, f32)>,
    pub phase_secs: f32,
    pub current_angle_deg: f32,
    pub rest_forward: [f32; 3],
    pub rest_up: [f32; 3],
}

impl MachineMotionState {
    /// Creates a new turning motion state from staged `h2_motion` parameters.
    pub fn new(
        period_secs: f32,
        axis: [f32; 3],
        keys: Vec<(f32, f32)>,
        rest_forward: [f32; 3],
        rest_up: [f32; 3],
    ) -> Self {
        let len_sq = axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2];
        let unit_axis = if len_sq.is_finite() && len_sq > 1e-8 {
            let inv = 1.0 / len_sq.sqrt();
            [axis[0] * inv, axis[1] * inv, axis[2] * inv]
        } else {
            [0.0, 0.0, 1.0]
        };
        Self {
            period_secs: if period_secs.is_finite() && period_secs > 0.0 {
                period_secs
            } else {
                0.0
            },
            axis: unit_axis,
            keys,
            phase_secs: 0.0,
            current_angle_deg: 0.0,
            rest_forward,
            rest_up,
        }
    }

    /// Evaluates keyframed angle in degrees at `t` seconds.
    pub fn angle_at(&self, t: f32) -> f32 {
        if self.keys.is_empty() {
            return 0.0;
        }
        if self.keys.len() == 1 || t <= self.keys[0].0 {
            return self.keys[0].1;
        }
        for pair in self.keys.windows(2) {
            let (t0, a0) = pair[0];
            let (t1, a1) = pair[1];
            if t <= t1 {
                return if t1 > t0 {
                    a0 + (a1 - a0) * (t - t0) / (t1 - t0)
                } else {
                    a1
                };
            }
        }
        self.keys.last().map(|k| k.1).unwrap_or(0.0)
    }

    /// Advances the rotation phase by `dt` seconds and returns `(forward, up)`.
    pub fn step(&mut self, dt: f32) -> ([f32; 3], [f32; 3]) {
        if dt.is_finite() && dt > 0.0 && self.period_secs > 0.0 {
            self.phase_secs = (self.phase_secs + dt) % self.period_secs;
        }
        self.current_angle_deg = self.angle_at(self.phase_secs);
        let rad = self.current_angle_deg.to_radians();
        (
            rotate_around_axis(self.rest_forward, self.axis, rad),
            rotate_around_axis(self.rest_up, self.axis, rad),
        )
    }
}

fn rotate_around_axis(v: [f32; 3], k: [f32; 3], rad: f32) -> [f32; 3] {
    if !rad.is_finite() {
        return v;
    }
    let (s, c) = rad.sin_cos();
    let dot = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
    let cross = [
        k[1] * v[2] - k[2] * v[1],
        k[2] * v[0] - k[0] * v[2],
        k[0] * v[1] - k[1] * v[0],
    ];
    [
        v[0] * c + cross[0] * s + k[0] * dot * (1.0 - c),
        v[1] * c + cross[1] * s + k[1] * dot * (1.0 - c),
        v[2] * c + cross[2] * s + k[2] * dot * (1.0 - c),
    ]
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

    #[test]
    fn machine_motion_rotates_keyframed_orientation() {
        let mut motion = MachineMotionState::new(
            4.0,
            [0.0, 0.0, 1.0],
            vec![(0.0, 0.0), (4.0, 360.0)],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        let (fwd, up) = motion.step(1.0);
        assert!((motion.current_angle_deg - 90.0).abs() < 1e-4);
        assert!(fwd[0].abs() < 1e-4 && (fwd[1] - 1.0).abs() < 1e-4);
        assert!((up[2] - 1.0).abs() < 1e-4);
    }
}
