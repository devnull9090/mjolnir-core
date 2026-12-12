//! Halo: Reach MCC cutscene flags, camera points, recorded animations, and
//! cinematic lighting (`cine` / `cisc`) tag references.
//!
//! Verified on live MCC Halo: Reach campaign map `m10.map`:
//! - `scnr + 0x46C`: `cutscene_flags` (stride `0x20`: `u32 name_sid @ +0x04`,
//!   `[f32; 3] pos @ +0x08`, `[f32; 2] facing @ +0x14`).
//! - `scnr + 0x478`: `cutscene_camera_points` (stride `0x40`: `u16 flags @ +0x00`,
//!   `u16 type @ +0x02`, `char[32] name @ +0x04`, `[f32; 3] pos @ +0x24`,
//!   `[f32; 3] orientation @ +0x30`, `f32 fov @ +0x3C`).
//! - `scnr + 0x77C`: `cinematics` (stride `0x14`, `cine` tagref @ `+0x04`).

pub use crate::h1::cinematic::{
    CinematicDump, CinematicLightingRef, CutsceneCameraPoint, CutsceneFlag, RecordedAnimation,
};

use std::collections::BTreeSet;

use crate::h1::cinematic::{euler_to_basis, normalize_fov_deg};
use crate::h1::scenario_ai::{clean_f32, clean_vec3};
use crate::h1::script::cstr_lossy;
use crate::h2::cache::Group;
use crate::reach::cache::{f32_at, u16_at, u32_at, CacheFile};

fn vec3_at(b: &[u8], off: usize) -> [f32; 3] {
    clean_vec3([
        f32_at(b, off).unwrap_or(0.0),
        f32_at(b, off + 4).unwrap_or(0.0),
        f32_at(b, off + 8).unwrap_or(0.0),
    ])
}

/// Extract Halo: Reach cutscene flags, camera points, and cinematic lighting refs.
pub fn extract(map: &CacheFile) -> Option<CinematicDump> {
    let scnr_off = map.first(Group::new(b"scnr")).and_then(|t| t.offset)?;

    let (fl_cnt, fl_at) = map.block(scnr_off.saturating_add(0x46C), 0x20);
    let mut flags = Vec::with_capacity(fl_cnt);
    for i in 0..fl_cnt {
        let e = fl_at + i * 0x20;
        let name = u32_at(&map.data, e + 0x04)
            .map(|sid| map.string(sid).to_string())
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

    let (cc_cnt, cc_at) = map.block(scnr_off.saturating_add(0x478), 0x40);
    let mut camera_points = Vec::with_capacity(cc_cnt);
    for i in 0..cc_cnt {
        let e = cc_at + i * 0x40;
        let Some(name) = map.data.get(e + 0x04..e + 0x24).map(cstr_lossy) else {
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

    let mut lighting_refs = Vec::new();
    let mut seen = BTreeSet::new();
    let (cin_cnt, cin_at) = map.block(scnr_off.saturating_add(0x77C), 0x14);
    for i in 0..cin_cnt {
        if let Some((grp, datum)) = map.tagref(cin_at + i * 0x14 + 0x04) {
            if let Some(entry) = map.entry(datum) {
                if seen.insert(entry.name.clone()) {
                    lighting_refs.push(CinematicLightingRef {
                        index: lighting_refs.len(),
                        group: grp.name(),
                        tag_path: entry.name.clone(),
                    });
                }
            }
        }
    }
    for g_code in [b"cine", b"cisc"] {
        let grp = Group::new(g_code);
        for t in map.tags.iter().filter(|t| t.group == grp) {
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
        engine: "haloreach_mcc".to_string(),
        map_name: map.name.clone(),
        flags,
        camera_points,
        recorded_animations: Vec::new(),
        lighting_refs,
    })
}
