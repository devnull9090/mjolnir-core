//! Gen 4 (Halo 4 / H2A MP) atmospheric scattering, fog, color grading /
//! post-FX, and sky atmosphere extraction (`atgf`, `fogg`, `cfxs`, `skya`).
//!
//! Verified on live MCC Gen 4 maps (`z11_valhalla.map`, `ca_lockout.map`):
//! - `scnr`: `+0x70C` `cfxs` TagRef, `+0x73C` `atgf` TagRef.
//! - `atgf`: `+0x00` patchy fog `bitm` TagRef, `+0x10..+0x20` density/distance scalars.
//! - `fogg`: `+0x0C` start distance (wu), `+0x14` fog density, `+0x18..+0x24` fog RGBA,
//!   `+0x44..+0x50` scatter RGBA, `+0xB8..+0xC4` Rayleigh scatter, `+0xC4..+0xD0` Mie scatter.
//! - `cfxs`: `+0x10` exposure_min, `+0x14` exposure_max, `+0x54` / `+0x2C` bloom gain/stops,
//!   `+0xF0` color-grading LUT `bitm` TagRef.

use serde::Serialize;

use crate::h2::Group;
use crate::ir::AtmosphereExtIr;

use super::cache::{f32_at, CacheFile};

const DEFAULT_RAYLEIGH: [f32; 3] = [0.18, 0.42, 0.85];
const DEFAULT_MIE: [f32; 3] = [0.03, 0.03, 0.03];

fn clean_f(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn clean_rgb(b: &[u8], off: usize, fallback: [f32; 3]) -> [f32; 3] {
    [
        clean_f(f32_at(b, off).unwrap_or(fallback[0]), fallback[0]),
        clean_f(f32_at(b, off + 4).unwrap_or(fallback[1]), fallback[1]),
        clean_f(f32_at(b, off + 8).unwrap_or(fallback[2]), fallback[2]),
    ]
}

fn valid_color(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0.0..=20.0).contains(v)) && (c[0] + c[1] + c[2]) > 0.0
}

fn valid_scatter(c: [f32; 3]) -> bool {
    c.iter().all(|v| v.is_finite() && (0.0..=100.0).contains(v)) && (c[0] + c[1] + c[2]) > 0.0
}

/// Extracted Gen 4 atmosphere, fog, and post-FX descriptor.
#[derive(Debug, Clone, Serialize)]
pub struct Gen4AtmosphereInfo {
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
    pub color_grading_bitmap: Option<String>,
    pub patchy_fog_bitmap: Option<String>,
}

impl Gen4AtmosphereInfo {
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

fn find_tag_of_group(map: &CacheFile, grp: &[u8; 4]) -> Option<(String, usize)> {
    let g = Group::new(grp);
    map.tags_of(g)
        .find_map(|t| t.offset.map(|off| (t.name.clone(), off)))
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

/// Extract Gen 4 atmosphere, fog, and camera FX parameters from `map`.
pub fn extract_atmosphere(map: &CacheFile) -> Option<Gen4AtmosphereInfo> {
    let scnr_off = map.tags_of(Group::new(b"scnr")).find_map(|t| t.offset);

    let cfxs = scnr_off
        .and_then(|s| resolve_scnr_ref(map, s, 0x70C, b"cfxs"))
        .or_else(|| find_tag_of_group(map, b"cfxs"));
    let atgf = scnr_off
        .and_then(|s| resolve_scnr_ref(map, s, 0x73C, b"atgf"))
        .or_else(|| find_tag_of_group(map, b"atgf"));
    let fogg = find_tag_of_group(map, b"fogg");
    let skya = find_tag_of_group(map, b"skya");

    if cfxs.is_none() && atgf.is_none() && fogg.is_none() && skya.is_none() {
        return None;
    }

    let mut info = Gen4AtmosphereInfo {
        atgf_tag: atgf.as_ref().map(|(n, _)| n.clone()),
        fogg_tag: fogg.as_ref().map(|(n, _)| n.clone()),
        cfxs_tag: cfxs.as_ref().map(|(n, _)| n.clone()),
        skya_tag: skya.as_ref().map(|(n, _)| n.clone()),
        rayleigh_scatter: DEFAULT_RAYLEIGH,
        mie_scatter: DEFAULT_MIE,
        fog_color: [0.5, 0.6, 0.65],
        fog_density: 0.0,
        fog_start_wu: 0.0,
        fog_max_wu: 6000.0,
        exposure_min: -2.0,
        exposure_max: 1.0,
        bloom_intensity: 0.2,
        color_grading_bitmap: None,
        patchy_fog_bitmap: None,
    };

    if let Some((_, off)) = atgf {
        if let Some((g, d)) = map.tagref(off) {
            if g == Group::new(b"bitm") {
                let name = map.tag_name(d);
                if !name.is_empty() {
                    info.patchy_fog_bitmap = Some(name.to_string());
                }
            }
        }
        let d = clean_f(f32_at(&map.data, off + 0x18).unwrap_or(0.0), 0.0);
        if (0.0..=10.0).contains(&d) {
            info.fog_density = d;
        }
        let max_d = clean_f(f32_at(&map.data, off + 0x1C).unwrap_or(0.0), 0.0);
        if max_d > 0.0 && max_d.is_finite() {
            info.fog_max_wu = max_d;
        }
    }

    if let Some((_, off)) = fogg {
        let start = clean_f(f32_at(&map.data, off + 0x0C).unwrap_or(0.0), 0.0).max(0.0);
        let density = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(0.0), 0.0).clamp(0.0, 100.0);
        let max_d = clean_f(f32_at(&map.data, off + 0x34).unwrap_or(6000.0), 6000.0).max(start);
        let fc = clean_rgb(&map.data, off + 0x18, info.fog_color);
        let sc = clean_rgb(&map.data, off + 0x44, info.mie_scatter);
        let ray = clean_rgb(&map.data, off + 0xB8, info.rayleigh_scatter);
        let mie = clean_rgb(&map.data, off + 0xC4, info.mie_scatter);

        info.fog_start_wu = start;
        info.fog_density = density;
        info.fog_max_wu = max_d;
        if valid_color(fc) {
            info.fog_color = fc;
        }
        if valid_scatter(ray) {
            info.rayleigh_scatter = ray;
        } else if valid_color(sc) {
            info.rayleigh_scatter = sc;
        }
        if valid_scatter(mie) {
            info.mie_scatter = mie;
        } else if valid_color(sc) {
            info.mie_scatter = sc;
        }
    }

    if let Some((_, off)) = cfxs {
        let emin = clean_f(f32_at(&map.data, off + 0x10).unwrap_or(-2.0), -2.0).clamp(-16.0, 16.0);
        let emax = clean_f(f32_at(&map.data, off + 0x14).unwrap_or(1.0), 1.0).clamp(emin, 16.0);
        let bloom_gain = clean_f(f32_at(&map.data, off + 0x54).unwrap_or(0.0), 0.0);
        let bloom_stops = clean_f(f32_at(&map.data, off + 0x2C).unwrap_or(0.0), 0.0);
        info.exposure_min = emin;
        info.exposure_max = emax;
        info.bloom_intensity = if bloom_gain > 0.0 && bloom_gain <= 16.0 {
            bloom_gain
        } else if bloom_stops > 0.0 && bloom_stops <= 16.0 {
            bloom_stops
        } else {
            0.2
        };
        if let Some((g, d)) = map.tagref(off + 0xF0) {
            if g == Group::new(b"bitm") {
                let name = map.tag_name(d);
                if !name.is_empty() {
                    info.color_grading_bitmap = Some(name.to_string());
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
