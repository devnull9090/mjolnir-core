//! Halo 2 MCC cutscene flags, camera points, recorded animations, and
//! cinematic lighting tag references.
//!
//! Verified on live MCC Halo 2 maps (`zanzibar.map`, `turf.map`):
//! - `scnr + 0x1E0`: `cutscene_flags` (stride `0x38`: `char[32] name @ +0x04`,
//!   `[f32; 3] pos @ +0x24`, `[f32; 2] facing @ +0x30`).
//! - `scnr + 0x1E8`: `cutscene_camera_points` (stride `0x40`: `u16 flags @ +0x00`,
//!   `u16 type @ +0x02`, `char[32] name @ +0x04`, `[f32; 3] pos @ +0x24`,
//!   `[f32; 3] orientation @ +0x30`, `f32 fov @ +0x3C`).
//! - `scnr + 0x1C8` / `+0x1F8`: `recorded_animations` (stride `0x34`).

pub use crate::h1::cinematic::{
    CinematicDump, CinematicLightingRef, CutsceneCameraPoint, CutsceneFlag, RecordedAnimation,
};

use crate::h1::cinematic::{euler_to_basis, normalize_fov_deg};
use crate::h1::scenario_ai::{clean_f32, clean_vec3};
use crate::h1::script::cstr_lossy;
use crate::h2::cache::{CacheFile, Group};
use crate::h2::script::{block_checked, f32_checked, slice_at, u16_checked, u32_checked};
use crate::h2::Cache;

fn vec3_checked(file: &CacheFile, at: usize) -> [f32; 3] {
    clean_vec3([
        f32_checked(file, at).unwrap_or(0.0),
        f32_checked(file, at + 4).unwrap_or(0.0),
        f32_checked(file, at + 8).unwrap_or(0.0),
    ])
}

/// Extract Halo 2 cutscene flags, camera points, recorded animations, and cinematic tag refs.
pub fn extract(cache: &Cache) -> Option<CinematicDump> {
    let scnr = cache.scenario().ok()?;
    let file = scnr.file;
    let base = scnr.root.at;

    let flags: Vec<CutsceneFlag> = match block_checked(file, base + 0x1E0, 0x38) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x38;
                let name = slice_at(file, e + 0x04, 32).map(cstr_lossy)?;
                Some(CutsceneFlag {
                    index: i,
                    name,
                    position: vec3_checked(file, e + 0x24),
                    facing_rad: [
                        clean_f32(f32_checked(file, e + 0x30).unwrap_or(0.0)),
                        clean_f32(f32_checked(file, e + 0x34).unwrap_or(0.0)),
                    ],
                })
            })
            .collect(),
        None => Vec::new(),
    };

    let camera_points: Vec<CutsceneCameraPoint> = match block_checked(file, base + 0x1E8, 0x40) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x40;
                let name = slice_at(file, e + 0x04, 32).map(cstr_lossy)?;
                let orient = vec3_checked(file, e + 0x30);
                let (forward, up) = euler_to_basis(orient[0], orient[1], orient[2]);
                Some(CutsceneCameraPoint {
                    index: i,
                    name,
                    flags: u16_checked(file, e).unwrap_or(0),
                    point_type: u16_checked(file, e + 0x02).unwrap_or(0),
                    position: vec3_checked(file, e + 0x24),
                    orientation_rad: orient,
                    forward,
                    up,
                    fov_deg: normalize_fov_deg(f32_checked(file, e + 0x3C).unwrap_or(0.0)),
                })
            })
            .collect(),
        None => Vec::new(),
    };

    let recorded_animations: Vec<RecordedAnimation> = match block_checked(file, base + 0x1F8, 0x34) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x34;
                let name = slice_at(file, e, 32).map(cstr_lossy)?;
                let version = slice_at(file, e + 0x20, 1).map(|b| b[0]).unwrap_or(0);
                let byte_length = u32_checked(file, e + 0x24).unwrap_or(0) as usize;
                Some(RecordedAnimation {
                    index: i,
                    name,
                    version,
                    length_ticks: (byte_length / 8) as u32,
                    byte_length,
                })
            })
            .collect(),
        None => Vec::new(),
    };

    let mut lighting_refs = Vec::new();
    for g_code in [b"cine", b"cisc"] {
        let grp = Group::new(g_code);
        for t in cache.map.tags.iter().filter(|t| t.group == grp) {
            lighting_refs.push(CinematicLightingRef {
                index: lighting_refs.len(),
                group: grp.name(),
                tag_path: t.name.clone(),
            });
        }
    }

    Some(CinematicDump {
        engine: "halo2_mcc".to_string(),
        map_name: cache.map.header.name.clone(),
        flags,
        camera_points,
        recorded_animations,
        lighting_refs,
    })
}
