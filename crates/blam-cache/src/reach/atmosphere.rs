//! MCC Halo: Reach atmospheric scattering, fog, color grading / post-FX,
//! and sky atmosphere extraction (`atgf`, `fogg`, `cfxs`, `skya`).
//!
//! Verified on live MCC Reach maps (`20_sword_slayer.map`):
//! - `scnr`: `+0x6A8` `cfxs` TagRef, `+0x6D8` `skya` TagRef, `+0x6E8` `atgf` TagRef.
//! - `atgf`: `+0x00` patchy fog `bitm` TagRef, `+0x10..+0x20` density/scale scalars.
//! - `fogg`: `+0x04` base height, `+0x08` height falloff, `+0x0C` start distance,
//!   `+0x10` max distance, `+0x14` fog density, `+0x1C..+0x28` fog RGBA,
//!   `+0x3C..+0x48` scatter RGBA, `+0x58..+0x64` Rayleigh/Mie scatter terms.
//! - `cfxs`: `+0x10` exposure_min, `+0x14` exposure_max, `+0x2C..+0x54` bloom stops/gain.
//! - `skya`: `+0x2C` atmosphere settings block (`stride 0xA4`): `+0x20..+0x2C` fog/tint RGB,
//!   `+0x40..+0x4C` scatter RGB, `+0x6C..+0x78` sun direction, `+0x94` weather `effe` TagRef.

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
    pub exposure_min: f32,
    pub exposure_max: f32,
    pub bloom_intensity: f32,
    pub sun_direction: Option<[f32; 3]>,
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
        }
    }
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
        exposure_min: -1.5,
        exposure_max: 1.5,
        bloom_intensity: 0.25,
        sun_direction: None,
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

    if let Some((_, off)) = fogg {
        let start = clean_f(f32_at(&map.data, off + 0x0C).unwrap_or(0.0), 0.0).max(0.0);
        let max_d = clean_f(f32_at(&map.data, off + 0x10).unwrap_or(5000.0), 5000.0).max(start);
        let density = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(0.0), 0.0).clamp(0.0, 100.0);
        let fc = clean_rgb(&map.data, off + 0x1C, info.fog_color);
        let sc = clean_rgb(&map.data, off + 0x3C, info.mie_scatter);
        let ray = clean_rgb(&map.data, off + 0x58, info.rayleigh_scatter);

        info.fog_start_wu = start;
        info.fog_max_wu = max_d;
        info.fog_density = density;
        if valid_color(fc) {
            info.fog_color = fc;
        }
        if valid_scatter(ray) {
            info.rayleigh_scatter = ray;
        }
        if valid_color(sc) {
            info.mie_scatter = sc;
        }
    }

    if let Some((_, off)) = cfxs {
        let emin = clean_f(f32_at(&map.data, off + 0x10).unwrap_or(-1.5), -1.5).clamp(-16.0, 16.0);
        let emax = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(1.5), 1.5).clamp(emin, 16.0);
        let bloom_gain = clean_f(f32_at(&map.data, off + 0x54).unwrap_or(0.0), 0.0);
        let bloom_stops = clean_f(f32_at(&map.data, off + 0x2C).unwrap_or(0.0), 0.0);
        let bloom = if bloom_gain > 0.0 && bloom_gain <= 16.0 {
            bloom_gain
        } else if bloom_stops > 0.0 && bloom_stops <= 16.0 {
            bloom_stops
        } else {
            0.25
        };
        info.exposure_min = emin;
        info.exposure_max = emax;
        info.bloom_intensity = bloom;
    }

    if let Some((_, off)) = skya {
        let (cnt, soff) = map.block(off + 0x2C, 0xA4);
        if cnt > 0 {
            let tint = clean_rgb(&map.data, soff + 0x20, info.fog_color);
            let scat = clean_rgb(&map.data, soff + 0x40, info.mie_scatter);
            let sun = clean_rgb(&map.data, soff + 0x6C, [0.0, 0.0, 1.0]);
            let sun_len_sq = sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2];
            if sun_len_sq > 1e-4 && sun_len_sq <= 4.0 {
                info.sun_direction = Some(sun);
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

    Some(info)
}

/// Convenience wrapper returning [`AtmosphereExtIr`] directly.
pub fn extract_atmosphere_ir(map: &CacheFile) -> Option<AtmosphereExtIr> {
    extract_atmosphere(map).map(|a| a.to_ir())
}
