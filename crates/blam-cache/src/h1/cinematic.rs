//! Halo 1 (Classic PC/CE and MCC v13) cutscene flags, camera points,
//! recorded animations, and cinematic lighting extraction.
//!
//! - `scnr + 0x4cc`: `recorded_animations` (stride `0x40`: `char[32] name`,
//!   `u8 version @ +0x20`, `tag_data raw_data @ +0x2C`).
//! - `scnr + 0x4f0`: `cutscene_flags` (stride `0x5C`: `char[32] name @ +0x04`,
//!   `[f32; 3] pos @ +0x24`, `[f32; 2] facing @ +0x30`).
//! - `scnr + 0x4fc`: `cutscene_camera_points` (stride `0x68`: `char[32] name @ +0x04`,
//!   `[f32; 3] pos @ +0x24`, `[f32; 3] orientation @ +0x30`, `f32 fov @ +0x3C`).

use serde::{Deserialize, Serialize};

use crate::h1::cache::CacheFile;
use crate::h1::scenario_ai::{clean_f32, clean_vec3};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CutsceneFlag {
    pub index: usize,
    pub name: String,
    pub position: [f32; 3],
    pub facing_rad: [f32; 2],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CutsceneCameraPoint {
    pub index: usize,
    pub name: String,
    pub flags: u16,
    pub point_type: u16,
    pub position: [f32; 3],
    pub orientation_rad: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub fov_deg: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RecordedAnimation {
    pub index: usize,
    pub name: String,
    pub version: u8,
    pub length_ticks: u32,
    pub byte_length: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CinematicLightingRef {
    pub index: usize,
    pub group: String,
    pub tag_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CinematicDump {
    pub engine: String,
    pub map_name: String,
    pub flags: Vec<CutsceneFlag>,
    pub camera_points: Vec<CutsceneCameraPoint>,
    pub recorded_animations: Vec<RecordedAnimation>,
    pub lighting_refs: Vec<CinematicLightingRef>,
}

/// Convert Blam `(yaw, pitch, roll)` radians into orthonormal `(forward, up)` vectors
/// matching `R_halo = Rx(+roll) * Ry(-pitch) * Rz(+yaw)`.
pub(crate) fn euler_to_basis(yaw: f32, pitch: f32, roll: f32) -> ([f32; 3], [f32; 3]) {
    let (y, p, r) = (clean_f32(yaw), clean_f32(pitch), clean_f32(roll));
    let (sy, cy) = y.sin_cos();
    let (sp, cp) = p.sin_cos();
    let (sr, cr) = r.sin_cos();
    let rot_axis = |v: [f32; 3]| -> [f32; 3] {
        let (x1, y1, z1) = (cy * v[0] - sy * v[1], sy * v[0] + cy * v[1], v[2]);
        let (x2, y2, z2) = (cp * x1 - sp * z1, y1, sp * x1 + cp * z1);
        clean_vec3([x2, cr * y2 - sr * z2, sr * y2 + cr * z2])
    };
    (rot_axis([1.0, 0.0, 0.0]), rot_axis([0.0, 0.0, 1.0]))
}

/// Transform a local-space offset by Blam `(yaw, pitch, roll)` radians and add `origin`.
pub(crate) fn halo_offset_to_world(origin: [f32; 3], rot: [f32; 3], local: [f32; 3]) -> [f32; 3] {
    let (fwd, up) = euler_to_basis(rot[0], rot[1], rot[2]);
    let left = [
        up[1] * fwd[2] - up[2] * fwd[1],
        up[2] * fwd[0] - up[0] * fwd[2],
        up[0] * fwd[1] - up[1] * fwd[0],
    ];
    [
        origin[0] + local[0] * fwd[0] + local[1] * left[0] + local[2] * up[0],
        origin[1] + local[0] * fwd[1] + local[1] * left[1] + local[2] * up[1],
        origin[2] + local[0] * fwd[2] + local[1] * left[2] + local[2] * up[2],
    ]
}

/// Normalize camera vertical FOV to degrees (`78.0` default when unset or invalid).
pub(crate) fn normalize_fov_deg(raw: f32) -> f32 {
    if !raw.is_finite() || raw <= 0.0 {
        return 78.0;
    }
    if raw <= 3.1 {
        let deg = raw.to_degrees();
        if (10.0..=170.0).contains(&deg) {
            deg
        } else {
            78.0
        }
    } else if raw <= 170.0 {
        raw
    } else {
        78.0
    }
}

/// Extract Halo 1 cutscene flags, camera points, and recorded animations.
pub fn extract(map: &CacheFile) -> Option<CinematicDump> {
    let (_, scnr) = map.scenario().ok()?;

    let flags: Vec<CutsceneFlag> = scnr
        .block(0x4f0, 0x5C)
        .iter()
        .enumerate()
        .map(|(index, f)| CutsceneFlag {
            index,
            name: f.cstr(0x04, 32),
            position: clean_vec3(f.vec3(0x24)),
            facing_rad: [clean_f32(f.f32(0x30)), clean_f32(f.f32(0x34))],
        })
        .collect();

    let camera_points: Vec<CutsceneCameraPoint> = scnr
        .block(0x4fc, 0x68)
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let orient = clean_vec3(c.vec3(0x30));
            let (forward, up) = euler_to_basis(orient[0], orient[1], orient[2]);
            CutsceneCameraPoint {
                index,
                name: c.cstr(0x04, 32),
                flags: c.u16(0x00),
                point_type: c.u16(0x02),
                position: clean_vec3(c.vec3(0x24)),
                orientation_rad: orient,
                forward,
                up,
                fov_deg: normalize_fov_deg(c.f32(0x3C)),
            }
        })
        .collect();

    let recorded_animations: Vec<RecordedAnimation> = scnr
        .block(0x4cc, 0x40)
        .iter()
        .enumerate()
        .map(|(index, r)| {
            let byte_length = r.u32(0x2C) as usize;
            let version = r.u8(0x20);
            let length_ticks = (byte_length / 8) as u32;
            RecordedAnimation {
                index,
                name: r.cstr(0x00, 32),
                version,
                length_ticks,
                byte_length,
            }
        })
        .collect();

    let engine = if map.header.is_mcc {
        "halo1_mcc"
    } else {
        "halo1_classic"
    };

    Some(CinematicDump {
        engine: engine.to_string(),
        map_name: map.header.name.clone(),
        flags,
        camera_points,
        recorded_animations,
        lighting_refs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::euler_to_basis;

    #[test]
    fn euler_to_basis_matches_halo_world_convention() {
        let (f0, u0) = euler_to_basis(0.0, 0.0, 0.0);
        assert!((f0[0] - 1.0).abs() < 1e-6 && f0[1].abs() < 1e-6 && f0[2].abs() < 1e-6);
        assert!(u0[0].abs() < 1e-6 && u0[1].abs() < 1e-6 && (u0[2] - 1.0).abs() < 1e-6);

        let p = 0.4_f32;
        let (fp, up) = euler_to_basis(0.0, p, 0.0);
        assert!((fp[0] - p.cos()).abs() < 1e-5 && (fp[2] - p.sin()).abs() < 1e-5);
        assert!((up[0] + p.sin()).abs() < 1e-5 && (up[2] - p.cos()).abs() < 1e-5);

        let (f, u) = euler_to_basis(0.9, 0.35, -0.25);
        let dot = f[0] * u[0] + f[1] * u[1] + f[2] * u[2];
        assert!(dot.abs() < 1e-5);
    }
}
