//! CHUD TLS structures (`0x4682b0`) and the settled `0x50`-byte `Host[21]`
//! per-local-player observer/FOV snapshot (`0x00cebc..0x00d093`), including
//! Gram-Schmidt orthonormalization (`0x257250`) and profile FOV math (`0x233be0`).

/// Exact byte size of `ObserverHostSnapshot` passed to `Host[21]->slot_0` (`0x00cebc..0x00d082`).
pub const OBSERVER_HOST_SNAPSHOT_SIZE: usize = 0x50;

/// Max widget instances in each `chud widgets[0..3]` data array (`0x46836a`).
pub const CHUD_WIDGETS_MAX_COUNT: usize = 128;

/// Byte stride of one `chud widgets` datum (`0x468371`).
pub const CHUD_WIDGET_ENTRY_SIZE: usize = 0x20;

/// Base default FOV in degrees (`0x9e56a0`).
pub const DEFAULT_FOV_DEGREES: f32 = 78.0;

/// Fallback default FOV in radians (`0x8f2ae8`: `78.0 * pi / 180.0`).
pub const DEFAULT_FOV_RADIANS: f32 = f32::from_bits(0x3fae_40f1);

/// Minimum valid FOV in radians (`0x8f26c8`: `1.0°` = `0.017453292 rad`).
pub const MIN_VALID_FOV_RADIANS: f32 = f32::from_bits(0x3c8e_fa35);

/// Maximum valid FOV in radians (`0x8f2c40`: `150.0°` = `2.6179938 rad`).
pub const MAX_VALID_FOV_RADIANS: f32 = f32::from_bits(0x4027_8d36);

/// Orthonormalization epsilon in `matrix3x3_orthonormalize` (`0x257287`, `0x8f259c`).
pub const ORTHONORMALIZE_EPSILON: f32 = f32::from_bits(0x38d1_b717);

/// Exact `0x50`-byte per-local-player snapshot packed by `0x00cebc..0x00d082`
/// from `TLS+0x4e8` (`observer globals`, stride `0x410` B) and passed to
/// `Host[21]->slot_0(this, &snapshot, local_player_index)`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct ObserverHostSnapshot {
    /// `+0x00`: Scale constant (`1.0f` from `0x8f2a7c`).
    pub scale: f32,
    /// `+0x04`: Orthonormalized forward vector (`observer +0x17c..+0x184`).
    pub forward: [f32; 3],
    /// `+0x10`: Orthonormalized left vector (`up × forward`).
    pub left: [f32; 3],
    /// `+0x1c`: Orthonormalized up vector (`observer +0x188..+0x190`).
    pub up: [f32; 3],
    /// `+0x28`: Camera world position (`observer +0x154..+0x15c`).
    pub position: [f32; 3],
    /// `+0x34`: Camera focus/velocity vector (`observer +0x164..+0x16c`).
    pub focus_or_velocity: [f32; 3],
    /// `+0x40`: Vertical FOV in radians (`observer +0x194`).
    pub vertical_fov_rad: f32,
    /// `+0x44`: Depth / focus distance (`observer +0x1c0`).
    pub depth_or_focus: f32,
    /// `+0x48`: `vertical_fov_rad / observer_get_default_fov_radians(true)`.
    pub fov_ratio: f32,
    /// `+0x4c`: Mapped director perspective (`0 -> 1`, `1 -> 2`, else `0`).
    pub perspective_mode: u8,
    /// `+0x4d`: Trailing alignment padding.
    pub _pad4d: [u8; 3],
}

/// Maps `[TLS+0x148 + slot*12 + 0x6b4]` director perspective dword to the byte
/// written at `ObserverHostSnapshot + 0x4c` (`0x00d057..0x00d074`).
pub const fn map_perspective_mode(director_state: i32) -> u8 {
    match director_state {
        0 => 1,
        1 => 2,
        _ => 0,
    }
}

/// Pure-Rust model of `matrix3x3_orthonormalize` (`dll+0x257250`).
/// Normalizes `forward`, removes the forward projection from `up`, normalizes
/// `up`, and computes `left = up × forward`.
pub fn orthonormalize_basis(forward: [f32; 3], up: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let f_len = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt();
    let f = if f_len >= ORTHONORMALIZE_EPSILON {
        [forward[0] / f_len, forward[1] / f_len, forward[2] / f_len]
    } else {
        forward
    };

    let u_len0 = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2]).sqrt();
    let u0 = if u_len0 >= ORTHONORMALIZE_EPSILON {
        [up[0] / u_len0, up[1] / u_len0, up[2] / u_len0]
    } else {
        up
    };

    let dot = u0[0] * f[0] + u0[1] * f[1] + u0[2] * f[2];
    let u_orth = [u0[0] - dot * f[0], u0[1] - dot * f[1], u0[2] - dot * f[2]];
    let u_len1 = (u_orth[0] * u_orth[0] + u_orth[1] * u_orth[1] + u_orth[2] * u_orth[2]).sqrt();
    let u = if u_len1 >= ORTHONORMALIZE_EPSILON {
        [u_orth[0] / u_len1, u_orth[1] / u_len1, u_orth[2] / u_len1]
    } else {
        u_orth
    };

    let l = [
        u[1] * f[2] - u[2] * f[1],
        u[2] * f[0] - u[0] * f[2],
        u[0] * f[1] - u[1] * f[0],
    ];
    (f, l, u)
}

/// Pure-Rust model of `observer_get_default_fov_radians` (`dll+0x233be0`).
/// Uses `profile_fov_deg` only when `use_profile` is true, `local_user_count < 2`
/// (non-split-screen), and `profile_fov_deg != 0.0`; falls back to `78.0°`
/// (`DEFAULT_FOV_RADIANS`) whenever the resulting radian angle is NaN or
/// outside `[1.0°, 150.0°]`.
pub fn resolve_default_fov_radians(
    use_profile: bool,
    local_user_count: u16,
    profile_fov_deg: Option<f32>,
) -> f32 {
    let mut fov_rad = DEFAULT_FOV_DEGREES * MIN_VALID_FOV_RADIANS;
    if use_profile && local_user_count < 2 {
        if let Some(deg) = profile_fov_deg {
            if deg != 0.0 {
                fov_rad = deg * MIN_VALID_FOV_RADIANS;
            }
        }
    }
    if !(MIN_VALID_FOV_RADIANS..=MAX_VALID_FOV_RADIANS).contains(&fov_rad) {
        DEFAULT_FOV_RADIANS
    } else {
        fov_rad
    }
}

/// Descriptor for one CHUD TLS runtime structure allocated in `0x4682b0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChudTlsSpec {
    pub name: &'static str,
    pub tls_offset: usize,
    pub size_bytes: usize,
    pub max_count: usize,
}

/// All 6 verified CHUD & incident TLS blocks in CU4.
pub const CHUD_TLS_SPECS: [ChudTlsSpec; 6] = [
    ChudTlsSpec { name: "chud widgets[0..3]", tls_offset: 0x528, size_bytes: 0x0020, max_count: 128 },
    ChudTlsSpec { name: "chud persistent global data", tls_offset: 0x428, size_bytes: 0xcb10, max_count: 1 },
    ChudTlsSpec { name: "chud persistent user data", tls_offset: 0x458, size_bytes: 0x43400, max_count: 4 },
    ChudTlsSpec { name: "chud draw user globals", tls_offset: 0x160, size_bytes: 0x13eef8, max_count: 4 },
    ChudTlsSpec { name: "chud control / HUD user block", tls_offset: 0x4f8, size_bytes: 0x52d8, max_count: 4 },
    ChudTlsSpec { name: "incident accumulators", tls_offset: 0x498, size_bytes: 0x0008, max_count: 16 },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn observer_host_snapshot_exact_0x50_layout() {
        assert_eq!(size_of::<ObserverHostSnapshot>(), OBSERVER_HOST_SNAPSHOT_SIZE);
        assert_eq!(offset_of!(ObserverHostSnapshot, scale), 0x00);
        assert_eq!(offset_of!(ObserverHostSnapshot, forward), 0x04);
        assert_eq!(offset_of!(ObserverHostSnapshot, left), 0x10);
        assert_eq!(offset_of!(ObserverHostSnapshot, up), 0x1c);
        assert_eq!(offset_of!(ObserverHostSnapshot, position), 0x28);
        assert_eq!(offset_of!(ObserverHostSnapshot, focus_or_velocity), 0x34);
        assert_eq!(offset_of!(ObserverHostSnapshot, vertical_fov_rad), 0x40);
        assert_eq!(offset_of!(ObserverHostSnapshot, depth_or_focus), 0x44);
        assert_eq!(offset_of!(ObserverHostSnapshot, fov_ratio), 0x48);
        assert_eq!(offset_of!(ObserverHostSnapshot, perspective_mode), 0x4c);
    }

    #[test]
    fn orthonormalize_and_fov_resolution_match_cu4() {
        let (f, l, u) = orthonormalize_basis([2.0, 0.0, 0.0], [1.0, 0.0, 2.0]);
        assert!((f[0] - 1.0).abs() < 1e-5);
        assert!((u[2] - 1.0).abs() < 1e-5);
        assert!((l[1] - 1.0).abs() < 1e-5);

        // Single screen honors profile FOV (e.g. 105 deg)
        let fov105 = resolve_default_fov_radians(true, 1, Some(105.0));
        assert!((fov105 - 105.0_f32.to_radians()).abs() < 1e-4);

        // Split-screen ignores profile FOV and returns 78 deg
        let split = resolve_default_fov_radians(true, 2, Some(105.0));
        assert!((split - DEFAULT_FOV_RADIANS).abs() < 1e-4);

        // Out-of-range (>150 deg) and NaN fall back to DEFAULT_FOV_RADIANS
        assert_eq!(resolve_default_fov_radians(true, 1, Some(170.0)), DEFAULT_FOV_RADIANS);
        assert_eq!(resolve_default_fov_radians(true, 1, Some(f32::NAN)), DEFAULT_FOV_RADIANS);

        assert_eq!(map_perspective_mode(0), 1);
        assert_eq!(map_perspective_mode(1), 2);
        assert_eq!(map_perspective_mode(2), 0);
    }
}
