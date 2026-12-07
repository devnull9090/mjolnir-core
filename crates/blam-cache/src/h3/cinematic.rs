//! Halo 3 MCC cutscene flags, camera points, recorded animations, and
//! cinematic lighting (`cine` / `cisc`) tag references.
//!
//! - `scnr + 0x428`: `cutscene_flags` (stride `0x20`: `u32 name_sid @ +0x04`,
//!   `[f32; 3] pos @ +0x08`, `[f32; 2] facing @ +0x14`).
//! - `scnr + 0x434`: `cutscene_camera_points` (stride `0x40`: `u16 flags @ +0x00`,
//!   `u16 type @ +0x02`, `char[32] name @ +0x04`, `[f32; 3] pos @ +0x24`,
//!   `[f32; 3] orientation @ +0x30`, `f32 fov @ +0x3C`).
//! - `scnr + 0x644`: `cinematics` (stride `0x14`, `cine` tagref @ `+0x04`).

pub use crate::h1::cinematic::{
    CinematicDump, CinematicLightingRef, CutsceneCameraPoint, CutsceneFlag, RecordedAnimation,
};

use std::collections::BTreeSet;

use crate::h1::cinematic::{euler_to_basis, normalize_fov_deg};
use crate::h1::scenario_ai::{clean_f32, clean_vec3};
use crate::h1::script::cstr_lossy;
use crate::h3::{Cache, Group};

/// Extract Halo 3 cutscene flags, camera points, recorded animations, and cinematic refs.
pub fn extract(cache: &Cache) -> Option<CinematicDump> {
    let scnr = cache.first(Group::new(b"scnr"))?;
    let r = scnr.root;

    let flags: Vec<CutsceneFlag> = r
        .block(0x428, 0x20)
        .iter()
        .enumerate()
        .map(|(index, f)| CutsceneFlag {
            index,
            name: f.sid(0x04).to_string(),
            position: clean_vec3(f.vec3(0x08)),
            facing_rad: [clean_f32(f.f32(0x14)), clean_f32(f.f32(0x18))],
        })
        .collect();

    let camera_points: Vec<CutsceneCameraPoint> = r
        .block(0x434, 0x40)
        .iter()
        .enumerate()
        .map(|(index, c)| {
            let orient = clean_vec3(c.vec3(0x30));
            let (forward, up) = euler_to_basis(orient[0], orient[1], orient[2]);
            CutsceneCameraPoint {
                index,
                name: cstr_lossy(c.bytes(0x04, 32)),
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

    let mut lighting_refs = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in r.block(0x644, 0x14).iter() {
        if let Some(t) = entry.tagref(0x04) {
            if seen.insert(t.name().to_string()) {
                lighting_refs.push(CinematicLightingRef {
                    index: lighting_refs.len(),
                    group: t.group().name(),
                    tag_path: t.name().to_string(),
                });
            }
        }
    }
    for g_code in [b"cine", b"cisc"] {
        let grp = Group::new(g_code);
        for t in cache.map.tags.iter().filter(|t| t.group == grp) {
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
        engine: "halo3_mcc".to_string(),
        map_name: cache.map.name.clone(),
        flags,
        camera_points,
        recorded_animations: Vec::new(),
        lighting_refs,
    })
}
