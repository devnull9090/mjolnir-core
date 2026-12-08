//! Gen 4 (Halo 4 MCC and Halo 2: Anniversary MP `groundhog`) cutscene flags,
//! camera points, recorded animations, and cinematic lighting (`cine` / `cisc`).
//!
//! Verified on live MCC Halo 4 (`z11_valhalla.map`) and H2A (`ca_lockout.map`):
//! - `scnr + 0x4C8`: `cutscene_flags` (stride `0x24`: `u32 name_sid @ +0x04`,
//!   `[f32; 3] pos @ +0x08`, `[f32; 2] facing @ +0x14`).
//! - `scnr + 0x4D4`: `cutscene_camera_points` (stride `0x40`: `u16 flags @ +0x00`,
//!   `u16 type @ +0x02`, `char[32] name @ +0x04`, `[f32; 3] pos @ +0x24`,
//!   `[f32; 3] orientation @ +0x30`, `f32 fov @ +0x3C`).

pub use crate::h1::cinematic::{
    CinematicDump, CinematicLightingRef, CutsceneCameraPoint, CutsceneFlag, RecordedAnimation,
};

use std::collections::BTreeSet;

use crate::detect::Game;
use crate::h1::cinematic::{euler_to_basis, normalize_fov_deg};
use crate::h1::scenario_ai::{clean_f32, clean_vec3};
use crate::h1::script::cstr_lossy;
use crate::h2::Group;
use crate::h4::cache::{f32_at, u16_at, u32_at, CacheFile};

fn vec3_at(b: &[u8], off: usize) -> [f32; 3] {
    clean_vec3([
        f32_at(b, off).unwrap_or(0.0),
        f32_at(b, off + 4).unwrap_or(0.0),
        f32_at(b, off + 8).unwrap_or(0.0),
    ])
}

/// Extract Gen 4 (`Halo 4` and `H2A MP`) cutscene flags, camera points, and cinematic refs.
pub fn extract(map: &CacheFile) -> Option<CinematicDump> {
    let scnr_off = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset)?;
    let engine = match map.game {
        Game::Halo2Anniversary => "halo2a_mcc",
        _ => "halo4_mcc",
    };

    let mut flags = Vec::new();
    if let Some((fl_cnt, fl_at)) = map.block_checked(scnr_off + 0x4C8, 0x24) {
        flags.reserve(fl_cnt);
        for i in 0..fl_cnt {
            let e = fl_at + i * 0x24;
            let name = u32_at(&map.data, e + 0x04)
                .and_then(|sid| map.string_id(sid))
                .unwrap_or_default();
            flags.push(CutsceneFlag {
                index: i,
                name,
                position: vec3_at(&map.data, e + 0x08),
                facing_rad: [
                    clean_f32(f32_at(&map.data, e + 0x14).unwrap_or(0.0)),
                    clean_f32(f32_at(&map.data, e + 0x18).unwrap_or(0.0)),
                ],
            });
        }
    }

    let mut camera_points = Vec::new();
    if let Some((cc_cnt, cc_at)) = map.block_checked(scnr_off + 0x4D4, 0x40) {
        camera_points.reserve(cc_cnt);
        for i in 0..cc_cnt {
            let e = cc_at + i * 0x40;
            let Some(name) = map.slice(e + 0x04, 32).map(cstr_lossy) else {
                break;
            };
            let orient = vec3_at(&map.data, e + 0x30);
            let (forward, up) = euler_to_basis(orient[0], orient[1], orient[2]);
            camera_points.push(CutsceneCameraPoint {
                index: i,
                name,
                flags: u16_at(&map.data, e).unwrap_or(0),
                point_type: u16_at(&map.data, e + 0x02).unwrap_or(0),
                position: vec3_at(&map.data, e + 0x24),
                orientation_rad: orient,
                forward,
                up,
                fov_deg: normalize_fov_deg(f32_at(&map.data, e + 0x3C).unwrap_or(0.0)),
            });
        }
    }

    let mut lighting_refs = Vec::new();
    let mut seen = BTreeSet::new();
    for g_code in [b"cine", b"cisc"] {
        let grp = Group::new(g_code);
        for t in map.tags_of(grp) {
            if seen.insert(t.name.clone()) {
                lighting_refs.push(CinematicLightingRef {
                    index: lighting_refs.len(),
                    group: grp.name(),
                    tag_path: t.name.clone(),
                });
            }
        }
    }

    Some(CinematicDump {
        engine: engine.to_string(),
        map_name: map.name.clone(),
        flags,
        camera_points,
        recorded_animations: Vec::new(),
        lighting_refs,
    })
}
