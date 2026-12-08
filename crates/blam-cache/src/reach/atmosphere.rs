//! MCC Halo: Reach atmospheric scattering, fog, color grading / post-FX,
//! and sky atmosphere extraction (`atgf`, `fogg`, `cfxs`, `skya`).
//!
//! Verified on 10 live MCC Reach maps (`20_sword_slayer.map`, `cex_beaver_creek.map`,
//! `30_settlement.map`, `35_island.map`, `50_panopticon.map`, `52_ivory_tower.map`,
//! `70_boneyard.map`, `forge_halo.map`, `cex_hangemhigh.map`, `45_aftship.map`):
//! - `scnr`: `+0x6A8` `cfxs` TagRef, `+0x6D8` `skya` TagRef, `+0x6E8` `atgf` TagRef.
//! - `atgf`: `+0x00` patchy fog `bitm` TagRef, `+0x10..+0x20` density/scale scalars.
//! - `fogg`:
//!   - Layer 1 (sky/distance fog): `+0x0C` base_height, `+0x10` height,
//!     `+0x14` thickness, `+0x18` distance, `+0x1C..+0x24` linear RGB.
//!   - Layer 2 (ground/patchy fog): `+0x2C` base_height, `+0x30` height,
//!     `+0x34` thickness, `+0x38` distance, `+0x3C..+0x44` linear RGB.
//!   - `+0x4C..+0x54` sun direction vector, `+0x58..+0x60` sun scatter/glow RGB.
//! - `cfxs`: `+0x10` exposure_min, `+0x14` exposure_max, `+0x2C` bloom_knee,
//!   `+0x3C` bloom_inherent, `+0x4C` bloom_gain.
//! - `skya`: `+0x2C` atmosphere settings block (`stride 0xA4`):
//!   `+0x20..+0x2C` fog/tint RGB, `+0x40..+0x4C` scatter RGB,
//!   `+0x50` sun elevation deg, `+0x54` sun azimuth deg,
//!   `+0x5C..+0x68` sun color RGB, `+0x68` sun intensity,
//!   `+0x6C..+0x78` sun direction unit vector, `+0x94` weather `effe` TagRef.

use serde::Serialize;

use crate::h2::cache::Group;
use crate::ir::AtmosphereExtIr;
use crate::reach::cache::{f32_at, CacheFile};

const DEFAULT_RAYLEIGH: [f32; 3] = [0.15, 0.35, 0.75];
const DEFAULT_MIE: [f32; 3] = [0.02, 0.02, 0.02];

fn clean_f(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn clean_rgb(b: &[u8], off: usize, fallback: [f32; 3]) -> [f32; 3] {
    let r = clean_f(f32_at(b, off).unwrap_or(fallback[0]), fallback[0]);
    let g = clean_f(f32_at(b, off + 4).unwrap_or(fallback[1]), fallback[1]);
    let bl = clean_f(f32_at(b, off + 8).unwrap_or(fallback[2]), fallback[2]);
    [r, g, bl]
}

fn valid_color(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0.0..=20.0).contains(v)) && (c[0] + c[1] + c[2]) > 0.0
}

fn valid_scatter(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0.0..=100.0).contains(v)) && (c[0] + c[1] + c[2]) > 0.0
}

/// Extracted Reach atmosphere / fog / post-FX summary.
#[derive(Debug, Clone, Serialize)]
pub struct ReachAtmosphereInfo {
    pub atgf_tag: Option<String>,
    pub fogg_tag: Option<String>,
    pub cfxs_tag: Option<String>,
    pub skya_tag: Option<String>,
    pub rayleigh_scatter: [f32; 3],
    pub mie_scatter: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub fog_start_wu: f32,
    pub fog_max_wu: f32,
    pub sky_fog_color: Option<[f32; 3]>,
    pub sky_fog_base_height_wu: Option<f32>,
    pub sky_fog_height_wu: Option<f32>,
    pub sky_fog_thickness: Option<f32>,
    pub sky_fog_distance_wu: Option<f32>,
    pub exposure_min: f32,
    pub exposure_max: f32,
    pub bloom_intensity: f32,
    pub bloom_gain: Option<f32>,
    pub bloom_inherent: Option<f32>,
    pub sun_direction: Option<[f32; 3]>,
    pub sun_color: Option<[f32; 3]>,
    pub sun_intensity: Option<f32>,
    pub sun_source: Option<String>,
    pub patchy_fog_bitmap: Option<String>,
    pub weather_effect: Option<String>,
}

impl ReachAtmosphereInfo {
    /// Project into the unified [`AtmosphereExtIr`] schema.
    pub fn to_ir(&self) -> AtmosphereExtIr {
        AtmosphereExtIr {
            atgf_tag: self.atgf_tag.clone(),
            fogg_tag: self.fogg_tag.clone(),
            cfxs_tag: self.cfxs_tag.clone(),
            skya_tag: self.skya_tag.clone(),
            rayleigh_scatter: self.rayleigh_scatter,
            mie_scatter: self.mie_scatter,
            fog_color: self.fog_color,
            fog_density: self.fog_density,
            fog_start_wu: self.fog_start_wu,
            exposure_min: self.exposure_min,
            exposure_max: self.exposure_max,
            bloom_intensity: self.bloom_intensity,
            sky_fog_color: self.sky_fog_color,
            sky_fog_base_height_wu: self.sky_fog_base_height_wu,
            sky_fog_height_wu: self.sky_fog_height_wu,
            sky_fog_thickness: self.sky_fog_thickness,
            sky_fog_distance_wu: self.sky_fog_distance_wu,
            color_grading_lut: None,
            bloom_gain: self.bloom_gain,
            bloom_inherent: self.bloom_inherent,
        }
    }
}

fn norm_vec3(v: [f32; 3]) -> Option<[f32; 3]> {
    if !v.iter().all(|c| c.is_finite()) {
        return None;
    }
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= 1e-4 || len > 100.0 {
        return None;
    }
    Some([v[0] / len, v[1] / len, v[2] / len])
}

fn norm_sun_tint(c: [f32; 3]) -> Option<[f32; 3]> {
    if !c.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 100.0) {
        return None;
    }
    let pk = c[0].max(c[1]).max(c[2]);
    if pk <= 1e-4 {
        return None;
    }
    Some([
        (c[0] / pk).clamp(0.45, 1.0),
        (c[1] / pk).clamp(0.45, 1.0),
        (c[2] / pk).clamp(0.45, 1.0),
    ])
}

fn find_tag_of_group(map: &CacheFile, grp: &[u8; 4]) -> Option<(u32, String, usize)> {
    let g = Group::new(grp);
    map.tags
        .iter()
        .filter(|t| t.group == g)
        .find_map(|t| t.offset.map(|off| (t.datum, t.name.clone(), off)))
}

fn resolve_scnr_ref(map: &CacheFile, scnr_root: usize, offset: usize, grp: &[u8; 4]) -> Option<(String, usize)> {
    let expected = Group::new(grp);
    let (g, d) = map.tagref(scnr_root.checked_add(offset)?)?;
    if g != expected {
        return None;
    }
    let entry = map.entry(d)?;
    let off = entry.offset?;
    Some((entry.name.clone(), off))
}

/// Extract Reach atmosphere, fog, camera FX, and sky parameters from `map`.
pub fn extract_atmosphere(map: &CacheFile) -> Option<ReachAtmosphereInfo> {
    let scnr_off = map.first(Group::new(b"scnr")).and_then(|t| t.offset);

    let cfxs = scnr_off
        .and_then(|s| resolve_scnr_ref(map, s, 0x6A8, b"cfxs"))
        .or_else(|| find_tag_of_group(map, b"cfxs").map(|(_, n, o)| (n, o)));
    let skya = scnr_off
        .and_then(|s| resolve_scnr_ref(map, s, 0x6D8, b"skya"))
        .or_else(|| find_tag_of_group(map, b"skya").map(|(_, n, o)| (n, o)));
    let atgf = scnr_off
        .and_then(|s| resolve_scnr_ref(map, s, 0x6E8, b"atgf"))
        .or_else(|| find_tag_of_group(map, b"atgf").map(|(_, n, o)| (n, o)));
    let fogg = find_tag_of_group(map, b"fogg").map(|(_, n, o)| (n, o));

    if cfxs.is_none() && skya.is_none() && atgf.is_none() && fogg.is_none() {
        return None;
    }

    let mut info = ReachAtmosphereInfo {
        atgf_tag: atgf.as_ref().map(|(n, _)| n.clone()),
        fogg_tag: fogg.as_ref().map(|(n, _)| n.clone()),
        cfxs_tag: cfxs.as_ref().map(|(n, _)| n.clone()),
        skya_tag: skya.as_ref().map(|(n, _)| n.clone()),
        rayleigh_scatter: DEFAULT_RAYLEIGH,
        mie_scatter: DEFAULT_MIE,
        fog_color: [0.5, 0.6, 0.7],
        fog_density: 0.0,
        fog_start_wu: 0.0,
        fog_max_wu: 5000.0,
        sky_fog_color: None,
        sky_fog_base_height_wu: None,
        sky_fog_height_wu: None,
        sky_fog_thickness: None,
        sky_fog_distance_wu: None,
        exposure_min: -1.5,
        exposure_max: 1.5,
        bloom_intensity: 0.25,
        bloom_gain: None,
        bloom_inherent: None,
        sun_direction: None,
        sun_color: None,
        sun_intensity: None,
        sun_source: None,
        patchy_fog_bitmap: None,
        weather_effect: None,
    };

    if let Some((_, off)) = atgf {
        if let Some((g, d)) = map.tagref(off) {
            if g == Group::new(b"bitm") {
                if let Some(name) = map.entry(d).map(|e| e.name.as_str()).filter(|s| !s.is_empty()) {
                    info.patchy_fog_bitmap = Some(name.to_string());
                }
            }
        }
        let d = clean_f(f32_at(&map.data, off + 0x18).unwrap_or(0.0), 0.0);
        if (0.0..=10.0).contains(&d) && info.fog_density == 0.0 {
            info.fog_density = d;
        }
        let dist = clean_f(f32_at(&map.data, off + 0x1C).unwrap_or(0.0), 0.0);
        if dist > 0.0 && dist.is_finite() {
            info.fog_max_wu = dist;
        }
    }

    let mut fogg_sun_dir: Option<[f32; 3]> = None;
    let mut fogg_sun_tint: Option<[f32; 3]> = None;

    if let Some((_, off)) = fogg {
        let base1 = clean_f(f32_at(&map.data, off + 0x0C).unwrap_or(0.0), 0.0);
        let h1 = clean_f(f32_at(&map.data, off + 0x10).unwrap_or(0.0), 0.0);
        let thick1 = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(0.0), 0.0).clamp(0.0, 100.0);
        let dist1 = clean_f(f32_at(&map.data, off + 0x18).unwrap_or(0.0), 0.0).max(0.0);
        let col1 = clean_rgb(&map.data, off + 0x1C, info.fog_color);

        let base2 = clean_f(f32_at(&map.data, off + 0x2C).unwrap_or(0.0), 0.0);
        let h2 = clean_f(f32_at(&map.data, off + 0x30).unwrap_or(0.0), 0.0);
        let thick2 = clean_f(f32_at(&map.data, off + 0x34).unwrap_or(0.0), 0.0).clamp(0.0, 100.0);
        let dist2 = clean_f(f32_at(&map.data, off + 0x38).unwrap_or(0.0), 0.0).max(0.0);
        let col2 = clean_rgb(&map.data, off + 0x3C, info.mie_scatter);

        let sun_vec = clean_rgb(&map.data, off + 0x4C, [0.0; 3]);
        if let Some(u) = norm_vec3(sun_vec) {
            if u[2] > 0.05 {
                fogg_sun_dir = Some(u);
            }
        }
        let glow_col = clean_rgb(&map.data, off + 0x58, info.rayleigh_scatter);
        fogg_sun_tint = norm_sun_tint(glow_col);

        let layer1_active = thick1 > 0.0 && thick1 <= 10.0 && dist1 > 0.0 && valid_color(col1);
        let layer2_active = thick2 > 0.0 && thick2 <= 10.0 && dist2 > 0.0 && valid_color(col2);

        if layer1_active {
            info.sky_fog_color = Some(col1);
            info.sky_fog_base_height_wu = Some(base1.clamp(-10_000.0, 10_000.0));
            info.sky_fog_height_wu = Some(if h1 > 0.0 { h1.clamp(0.1, 20_000.0) } else { 500.0 });
            info.sky_fog_thickness = Some(thick1);
            info.sky_fog_distance_wu = Some(dist1);
            info.fog_color = if layer2_active { col2 } else { col1 };
            info.fog_density = thick1;
            info.fog_max_wu = dist1;
        } else if layer2_active {
            info.sky_fog_color = Some(col2);
            info.sky_fog_base_height_wu = Some(base2.clamp(-10_000.0, 10_000.0));
            info.sky_fog_height_wu = Some(if h2 > 0.0 { h2.clamp(0.1, 20_000.0) } else { 100.0 });
            info.sky_fog_thickness = Some(thick2);
            info.sky_fog_distance_wu = Some(dist2);
            info.fog_color = col2;
            info.fog_density = thick2;
            info.fog_max_wu = dist2;
        } else if valid_color(col1) {
            info.fog_color = col1;
        }

        if valid_scatter(glow_col) {
            info.rayleigh_scatter = glow_col;
        }
        if valid_color(col2) {
            info.mie_scatter = col2;
        }
    }

    if let Some((_, off)) = cfxs {
        let emin = clean_f(f32_at(&map.data, off + 0x10).unwrap_or(-1.5), -1.5).clamp(-16.0, 16.0);
        let emax = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(1.5), 1.5).clamp(emin, 16.0);
        let bloom_knee = clean_f(f32_at(&map.data, off + 0x2C).unwrap_or(0.0), 0.0);
        let bloom_inh = clean_f(f32_at(&map.data, off + 0x3C).unwrap_or(-1.0), -1.0);
        let bloom_gain = clean_f(f32_at(&map.data, off + 0x4C).unwrap_or(0.0), 0.0);
        let legacy_gain = clean_f(f32_at(&map.data, off + 0x54).unwrap_or(0.0), 0.0);

        info.exposure_min = emin;
        info.exposure_max = emax;
        if (0.0..=4.0).contains(&bloom_inh) {
            info.bloom_inherent = Some(bloom_inh);
        }
        if bloom_gain > 0.0 && bloom_gain <= 16.0 {
            info.bloom_gain = Some(bloom_gain);
            info.bloom_intensity = bloom_gain;
        } else if bloom_knee > 0.0 && bloom_knee <= 16.0 {
            info.bloom_intensity = bloom_knee;
        } else if legacy_gain > 0.0 && legacy_gain <= 16.0 {
            info.bloom_intensity = legacy_gain;
        }
    }

    let mut skya_sun_dir: Option<[f32; 3]> = None;
    let mut skya_sun_tint: Option<[f32; 3]> = None;
    let mut skya_sun_int: Option<f32> = None;

    if let Some((_, off)) = skya {
        let (cnt, soff) = map.block(off + 0x2C, 0xA4);
        if cnt > 0 {
            let tint = clean_rgb(&map.data, soff + 0x20, info.fog_color);
            let scat = clean_rgb(&map.data, soff + 0x40, info.mie_scatter);
            let pitch_deg = clean_f(f32_at(&map.data, soff + 0x50).unwrap_or(0.0), 0.0);
            let yaw_deg = clean_f(f32_at(&map.data, soff + 0x54).unwrap_or(0.0), 0.0);
            let sun_rgb = clean_rgb(&map.data, soff + 0x5C, [1.0, 1.0, 1.0]);
            let sun_int = clean_f(f32_at(&map.data, soff + 0x68).unwrap_or(0.0), 0.0);
            let sun_raw = clean_rgb(&map.data, soff + 0x6C, [0.0; 3]);

            skya_sun_dir = norm_vec3(sun_raw).or_else(|| {
                ((pitch_deg.abs() > 1e-3 || yaw_deg.abs() > 1e-3)
                    && (-90.0..=90.0).contains(&pitch_deg))
                .then(|| {
                    let (pr, yr) = (pitch_deg.to_radians(), yaw_deg.to_radians());
                    [pr.cos() * yr.cos(), pr.cos() * yr.sin(), pr.sin()]
                })
            });
            skya_sun_tint = norm_sun_tint(sun_rgb);
            if sun_int > 0.0 && sun_int <= 500.0 {
                skya_sun_int = Some(sun_int);
            }

            if info.fogg_tag.is_none() && valid_color(tint) {
                info.fog_color = tint;
            }
            if info.fogg_tag.is_none() && valid_color(scat) {
                info.mie_scatter = scat;
            }
            if let Some((g, d)) = map.tagref(soff + 0x94) {
                if g == Group::new(b"effe") {
                    if let Some(name) = map.entry(d).map(|e| e.name.as_str()).filter(|s| !s.is_empty()) {
                        info.weather_effect = Some(name.to_string());
                    }
                }
            }
        }
    }

    if let Some(dir) = fogg_sun_dir {
        info.sun_direction = Some(dir);
        info.sun_color = fogg_sun_tint.or(skya_sun_tint);
        info.sun_intensity = skya_sun_int;
        info.sun_source = Some("fogg".to_string());
    } else if let Some(dir) = skya_sun_dir {
        info.sun_direction = Some(dir);
        info.sun_color = skya_sun_tint.or(fogg_sun_tint);
        info.sun_intensity = skya_sun_int;
        info.sun_source = Some("skya".to_string());
    } else {
        info.sun_color = skya_sun_tint.or(fogg_sun_tint);
        info.sun_intensity = skya_sun_int;
    }

    Some(info)
}

/// Convenience wrapper returning [`AtmosphereExtIr`] directly.
pub fn extract_atmosphere_ir(map: &CacheFile) -> Option<AtmosphereExtIr> {
    extract_atmosphere(map).map(|a| a.to_ir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn optional_live_reach_atmosphere_decodes_sword_beaver_boneyard_and_forge() {
        let mcc = std::env::var_os("MCC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
                )
            });
        for (rel, expect_sun_src, expect_sky_fog) in [
            ("haloreach/maps/20_sword_slayer.map", "fogg", true),
            ("haloreach/maps/cex_beaver_creek.map", "fogg", true),
            ("haloreach/maps/70_boneyard.map", "fogg", true),
            ("haloreach/maps/forge_halo.map", "fogg", true),
        ] {
            let p = mcc.join(rel);
            if !p.is_file() {
                continue;
            }
            let cache = CacheFile::open(&p).expect("open reach map");
            let info = extract_atmosphere(&cache).expect("atmosphere");
            assert_eq!(info.sun_source.as_deref(), Some(expect_sun_src), "{rel}");
            let dir = info.sun_direction.expect("sun direction");
            assert!(dir[2] > 0.05, "{rel}: sun below horizon {dir:?}");
            let col = info.sun_color.expect("sun color");
            assert!(col.iter().all(|&c| (0.45..=1.0).contains(&c)), "{rel}: bad sun tint {col:?}");
            assert_eq!(info.sky_fog_color.is_some(), expect_sky_fog, "{rel}");
            assert!(info.bloom_gain.is_some(), "{rel}: missing cfxs bloom_gain");
            let ir = info.to_ir();
            assert_eq!(ir.sky_fog_color, info.sky_fog_color);
            assert_eq!(ir.bloom_gain, info.bloom_gain);
        }
    }
}
