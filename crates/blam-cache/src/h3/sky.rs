//! A sky model's own light, as Halo 3 keeps it in the sky's render model
//! (`mode`), and the colours the stager bakes from it.
//!
//! | offset | field |
//! |---|---|
//! | +0xE8 | sky light samples, 0x1C each: direction (towards the sky), colour (linear radiance), solid angle |
//! | +0xF4, +0x134, +0x174 | the red, green and blue spherical harmonics (order 2: nine of sixteen floats used) |
//!
//! Measured on Zanzibar, Guardian, Sandbox and Bunkerworld (MCC). The
//! samples cover the upper half of the sky, 200 of them at a solid angle
//! of 4π/200 each, plus the sun: one sample in the atmosphere's sun
//! direction (Zanzibar's at azimuth 175°, elevation 40°) with a tiny
//! solid angle and a very large colour. Projected onto the harmonics
//! (colour times solid angle times each basis function at the direction),
//! the samples give the stored coefficients, with the x and y terms'
//! signs flipped (the lightmap's convention, `lighting::dominant`). The
//! probe is the sky object's light: the engine lights a sky object by it
//! and by nothing else. Its irradiance for an upward face (about 3.4 on
//! Zanzibar) is in the lightmap's units, the sunlit ground's.
//!
//! The samples are the sky as it looks from the level, atmosphere and all
//! (Zanzibar's zenith is blue, its sunward horizon warm, Sandbox's low
//! sun an orange band), so the stager colours a sky surface that has no
//! texture of its own (the plain dome) from them. They are in the
//! lightmap's units, and the stager draws them on the lightmap pages'
//! scale (`lighting::EXPOSURE`), so a sky stands as bright against its
//! ground as it does in Halo 3: Sandbox's storm (brightest direction 0.12)
//! dark over its sunlit sand, Zanzibar's (0.20) brighter.

use crate::h3::Struct;

/// A sky model's light.
pub struct SkyLight {
    /// Direction (unit, Halo axes) and colour of each sky sample, the sun
    /// left out.
    samples: Vec<([f32; 3], [f32; 3])>,
    /// Per colour channel, the nine coefficients as stored.
    sh: [[f32; 9]; 3],
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (l > 1e-6).then(|| v.map(|x| x / l))
}

/// The direction (unit, Halo axes, towards the light) of a render model's
/// last light sample: on a sky model, its sun. Halo 3 turns its shaded
/// decorators to this light of the visible sky, and to straight down when
/// the sky has no samples.
pub fn last_light_direction(mode: Struct<'_>) -> Option<[f32; 3]> {
    let block = mode.block(0xE8, 0x1C);
    block.get(block.count.checked_sub(1)?).and_then(|s| normalize(s.vec3(0)))
}

impl SkyLight {
    /// The light of a render model, or `None` when it has no samples.
    pub fn read(mode: Struct<'_>) -> Option<SkyLight> {
        let block = mode.block(0xE8, 0x1C);
        let all: Vec<([f32; 3], [f32; 3], f32)> = block.iter().filter_map(|s| Some((normalize(s.vec3(0))?, s.vec3(0x0C), s.f32(0x18)))).collect();
        let widest = all.iter().map(|s| s.2).fold(0.0f32, f32::max);
        // The sun's solid angle is a thousandth of a sky sample's.
        let samples: Vec<([f32; 3], [f32; 3])> = all.iter().filter(|s| s.2 > widest * 0.1).map(|s| (s.0, s.1)).collect();
        let brightest = samples.iter().map(|s| luma(s.1)).fold(0.0f32, f32::max);
        if samples.is_empty() || brightest <= 0.0 {
            return None;
        }
        let sh = std::array::from_fn(|c| std::array::from_fn(|k| mode.f32(0xF4 + c * 0x40 + k * 4)));
        Some(SkyLight { samples, sh })
    }

    /// The sky's colour seen in direction `d` (Halo axes), linear radiance
    /// in the lightmap's units: the samples near it, weighted by a narrow
    /// cosine lobe.
    pub fn radiance(&self, d: [f32; 3]) -> [f32; 3] {
        let Some(d) = normalize(d) else { return [0.0; 3] };
        let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
        for (dir, c) in &self.samples {
            let w = (dir[0] * d[0] + dir[1] * d[1] + dir[2] * d[2]).max(0.0).powi(32);
            for k in 0..3 {
                sum[k] += c[k] * w;
            }
            weight += w;
        }
        if weight <= 0.0 {
            // Below every sample (under the horizon): the nearest one.
            let near = self.samples.iter().max_by(|a, b| {
                let da = a.0[0] * d[0] + a.0[1] * d[1] + a.0[2] * d[2];
                let db = b.0[0] * d[0] + b.0[1] * d[1] + b.0[2] * d[2];
                da.total_cmp(&db)
            });
            return near.map_or([0.0; 3], |s| s.1);
        }
        sum.map(|c| c / weight)
    }

    /// The light a white diffuse surface facing `n` (Halo axes) sends
    /// back: the probe's irradiance over π.
    pub fn lit(&self, n: [f32; 3]) -> [f32; 3] {
        let Some(n) = normalize(n) else { return [0.0; 3] };
        // The stored x and y terms have their signs flipped.
        let (x, y, z) = (-n[0], -n[1], n[2]);
        let basis = [
            0.282_095,
            0.488_603 * y,
            0.488_603 * z,
            0.488_603 * x,
            1.092_548 * x * y,
            1.092_548 * y * z,
            0.315_392 * (3.0 * z * z - 1.0),
            1.092_548 * x * z,
            0.546_274 * (x * x - y * y),
        ];
        // The clamped cosine lobe's bands: π, 2π/3, π/4.
        let band = [1.0, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.25, 0.25, 0.25, 0.25, 0.25];
        std::array::from_fn(|c| {
            let e: f32 = (0..9).map(|k| band[k] * self.sh[c][k] * basis[k]).sum::<f32>() * std::f32::consts::PI;
            (e / std::f32::consts::PI).max(0.0)
        })
    }

    /// Bake a linear RGBA8 6-face sky environment cubemap (D3D/UE face order:
    /// +X, -X, +Y, -Y, +Z, -Z, with UE +Z up and UE +Y = -Halo Y, matching
    /// Unreal Engine's `CopyCubemapToCubeFaceColorPS`) from the sky's 200
    /// directional samples.
    ///
    /// Normalised to the upper-hemisphere peak channel so linear RGB fits
    /// cleanly in `[0, 1]` without clipping zenith blue or horizon warmth.
    /// Returns `(faces_rgba, upper_mean_rgb, upper_mean_luma)` where the mean
    /// is cosine-weighted over the upper hemisphere in the encoded `[0, 1]`
    /// cube space so `SkyLight` intensity can match the level's lightmap
    /// probes 1:1.
    pub fn bake_ue_env_cubemap(&self, size: usize) -> ([Vec<u8>; 6], [f32; 3], f32) {
        let n = size.max(4);
        let ue_dir = |face: usize, u: f32, v: f32| -> [f32; 3] {
            match face {
                0 => [1.0, -v, -u],
                1 => [-1.0, -v, u],
                2 => [u, 1.0, v],
                3 => [u, -1.0, -v],
                4 => [u, -v, 1.0],
                _ => [-u, -v, -1.0],
            }
        };
        let mut raw: [Vec<[f32; 3]>; 6] = std::array::from_fn(|_| Vec::with_capacity(n * n));
        let mut peak = 0.0f32;
        for face in 0..6 {
            for py in 0..n {
                let v = (py as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                for px in 0..n {
                    let u = (px as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                    let c = ue_dir(face, u, v);
                    // UE world (x, y, z) -> Halo (x, -y, z).
                    let rad = self.radiance([c[0], -c[1], c[2]]).map(|x| x.max(0.0));
                    if c[2] >= 0.0 {
                        peak = peak.max(rad[0]).max(rad[1]).max(rad[2]);
                    }
                    raw[face].push(rad);
                }
            }
        }
        let scale = if peak > 1e-6 { 1.0 / peak } else { 1.0 };
        let mut cos_sum = [0.0f64; 3];
        let mut cos_w = 0.0f64;
        let faces: [Vec<u8>; 6] = std::array::from_fn(|face| {
            let mut rgba = Vec::with_capacity(n * n * 4);
            for (idx, rad) in raw[face].iter().enumerate() {
                let px = idx % n;
                let py = idx / n;
                let u = (px as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let v = (py as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let c = ue_dir(face, u, v);
                let enc = rad.map(|x| (x * scale).clamp(0.0, 1.0));
                if c[2] > 0.0 {
                    let r2 = (1.0 + u * u + v * v) as f64;
                    let len = r2.sqrt();
                    let dw = 1.0 / (r2 * len);
                    let w = dw * (c[2] as f64 / len);
                    for ch in 0..3 {
                        cos_sum[ch] += enc[ch] as f64 * w;
                    }
                    cos_w += w;
                }
                for ch in 0..3 {
                    rgba.push((enc[ch] * 255.0).round() as u8);
                }
                rgba.push(255);
            }
            rgba
        });
        let upper_mean = if cos_w > 1e-9 {
            [0, 1, 2].map(|ch| (cos_sum[ch] / cos_w) as f32)
        } else {
            [1.0; 3]
        };
        let upper_luma = luma(upper_mean).max(1e-4);
        (faces, upper_mean, upper_luma)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_ue_env_cubemap_preserves_zenith_on_plus_z_face() {
        let light = SkyLight {
            samples: vec![
                ([0.0, 0.0, 1.0], [0.2, 0.4, 0.8]),
                ([1.0, 0.0, 0.05], [0.5, 0.45, 0.45]),
            ],
            sh: [[0.0; 9]; 3],
        };
        let (faces, mean, luma) = light.bake_ue_env_cubemap(8);
        assert_eq!(faces[4].len(), 8 * 8 * 4);
        // Face 4 is +Z (zenith): blue channel should exceed red channel.
        let center = (4 * 8 + 4) * 4;
        assert!(faces[4][center + 2] > faces[4][center], "expected blue zenith on +Z face: {:?}", &faces[4][center..center + 4]);
        assert!(luma > 0.1 && luma <= 1.01, "unexpected luma {luma}, mean={mean:?}");
    }

    #[test]
    fn lit_matches_the_constant_term_for_a_uniform_probe() {
        // A uniform sky of radiance 1 has L00 = 1 * 4π * Y00, and a face
        // lit by it sends back 1 whatever its direction.
        let l00 = 4.0 * std::f32::consts::PI * 0.282_095;
        let mut sh = [[0.0f32; 9]; 3];
        for c in &mut sh {
            c[0] = l00;
        }
        let light = SkyLight { samples: vec![([0.0, 0.0, 1.0], [1.0, 1.0, 1.0])], sh };
        for n in [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            let v = light.lit(n);
            assert!((v[0] - 1.0).abs() < 1e-3, "{v:?}");
        }
    }

    #[test]
    fn radiance_takes_the_nearest_samples() {
        let light = SkyLight {
            samples: vec![([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]), ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0])],
            sh: [[0.0; 9]; 3],
        };
        assert!(light.radiance([0.0, 0.0, 1.0])[2] > 0.99);
        assert!(light.radiance([1.0, 0.0, 0.0])[0] > 0.99);
        // Under the horizon: the nearest sample.
        assert!(light.radiance([0.9, 0.0, -0.4])[0] > 0.99);
    }
}
