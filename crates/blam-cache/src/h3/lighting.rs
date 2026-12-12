//! A structure BSP's baked light: the lightmap BSP tag's coefficient atlas
//! and its per-vertex light, decoded to linear spherical harmonics plus a
//! dominant light's colour and evaluated as irradiance.
//!
//! Measured on guardian and zanzibar (MCC). The lightmap BSP tag (`Lbsp`):
//!
//! | offset | field |
//! |---|---|
//! | +0x08 | nine scales, 0x18 each (two RGB triples; the first float is the scale): the four coefficients', then the dominant light's |
//! | +0xE0 | coefficient bitmap: an array of four layer pairs, one pair per coefficient |
//! | +0xF0 | dominant light bitmap: one layer pair, the dominant light's colour |
//! | +0x100 | per-vertex light buckets, 16 bytes: i32 vertex buffer index at +0x0C |
//! | +0x10C | per-cluster entries (unused on the maps measured) |
//! | +0x118 | per-instance light, 8 bytes: i16 atlas index, i16 bucket, i16 probe |
//! | +0x124 | per-instance probes (zanzibar: 37) |
//! | +0x130 | render geometry |
//!
//! A coefficient is read from its pair of layers (first, second), all
//! channels over 0..1: `((first.rgb + second.rgb - 0.5) * 2 - 1) * scale *
//! first.a * second.a`, one value per colour channel; the dominant light's
//! colour the same way with the fifth scale (guardian: 131 against the
//! coefficients' 35 to 51).
//!
//! A per-vertex bucket's vertex buffer (declaration 6, stride 20) holds five
//! packed vectors per vertex: the dominant light's colour, then the four
//! coefficients (red, green, blue). (The first is a colour, not a
//! direction: its components are never negative, and it stands 1.4 to 2.8
//! times the constant term, as the atlas's dominant colour does.) Each is a u32 of four signed bytes
//! (exponent in the top byte, then blue, green, red when read little
//! endian), the vector being `bytes / 127 * 2^(exponent / 127 * 31.75)`.
//!
//! The coefficients are linear spherical harmonics in the order constant,
//! y, z, x, the first-order ones with the sign that makes the light's
//! direction `(-c3, -c1, c2)`.

use std::collections::HashMap;

use crate::h3::bitmap;
use crate::h3::dynamic_light::Simple;
use crate::h3::{Cache, Group, RStruct, ResourceView};
use crate::Error;

/// Decoded IEEE-754 binary16 half-float.
pub(crate) fn decode_f16(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1F) as i32;
    let frac = (bits & 0x3FF) as u32;
    let v = match exp {
        0 => (frac as f32 / 1024.0) * 2.0f32.powi(-14),
        31 => if frac == 0 { f32::INFINITY } else { f32::NAN },
        e => (1.0 + frac as f32 / 1024.0) * 2.0f32.powi(e - 15),
    };
    if sign != 0 { -v } else { v }
}

/// One baked per-object spherical-harmonic probe from `sLdT + 0x28` (`0x50` bytes),
/// binary-verified against `riverworld.map` (143 probes) and `guardian.map` (76 probes):
///
/// - `+0x00` (`u32`): scenario object `unique_id` (matches placement `+0x38`)
/// - `+0x04` (`u32`): flags / validity word
/// - `+0x08` (`3 × f16` + pad): unit `dominant_dir`
/// - `+0x10` (`3 × f16` + pad): linear RGB `dominant_intensity`
/// - `+0x18` (`27 × f16` + pad): 9 Red, 9 Green, 9 Blue Order-3 SH coefficients.
#[derive(Debug, Clone, Copy)]
pub struct SceneryProbe {
    pub unique_id: u32,
    pub dominant_dir: [f32; 3],
    pub dominant_intensity: [f32; 3],
    pub sh_r: [f32; 9],
    pub sh_g: [f32; 9],
    pub sh_b: [f32; 9],
}

impl SceneryProbe {
    /// Constant (DC) Lambertian ambient RGB (`pi * Y00 * L00 = 0.886227 * sh[0]`).
    pub fn ambient_rgb(&self) -> [f32; 3] {
        const A0: f32 = std::f32::consts::PI * 0.282_095;
        [
            (A0 * self.sh_r[0]).max(0.0),
            (A0 * self.sh_g[0]).max(0.0),
            (A0 * self.sh_b[0]).max(0.0),
        ]
    }
}

/// Decode all baked per-object scenery light probes from the scenario's `sLdT`
/// tag (`+0x28` block, `0x50`-byte stride), keyed by scenario object `unique_id`.
pub fn scenery_probes(cache: &Cache) -> HashMap<u32, SceneryProbe> {
    let Some(scnr) = cache.first(Group::new(b"scnr")) else {
        return HashMap::new();
    };
    let Some(sldt) = scnr.root.tagref(0x6AC) else {
        return HashMap::new();
    };
    if sldt.group() != Group::new(b"sLdT") {
        return HashMap::new();
    }
    let mut out = HashMap::new();
    for entry in sldt.root.block(0x28, 0x50).iter() {
        let unique_id = entry.u32(0x00);
        if unique_id == 0 || unique_id == u32::MAX {
            continue;
        }
        let h = |off: usize| {
            let v = decode_f16(entry.u16(off));
            if v.is_finite() { v } else { 0.0 }
        };
        let dominant_dir = [h(0x08), h(0x0A), h(0x0C)];
        let dominant_intensity = [h(0x10).max(0.0), h(0x12).max(0.0), h(0x14).max(0.0)];
        let sh_r = std::array::from_fn(|i| h(0x18 + i * 2));
        let sh_g = std::array::from_fn(|i| h(0x2A + i * 2));
        let sh_b = std::array::from_fn(|i| h(0x3C + i * 2));
        out.insert(
            unique_id,
            SceneryProbe {
                unique_id,
                dominant_dir,
                dominant_intensity,
                sh_r,
                sh_g,
                sh_b,
            },
        );
    }
    out
}

/// Four linear spherical harmonic coefficients, each an RGB triple, then
/// the dominant light's colour (zero where none was stored).
pub type Sh = [[f32; 3]; 5];

/// Lambertian irradiance of `sh` for a surface facing `n`.
///
/// The stored coefficients are linear only. The engine rebuilds the
/// quadratic band from the dominant light: a light of the stored colour
/// along the direction the linear terms point (`dominant`), whose quadratic
/// coefficients are its colour times the basis there. Through the clamped
/// cosine lobe (pi/4 for that band) its irradiance is
/// `colour x 5/16 x (3 (n.d)^2 - 1) / 2`: faces towards the light (and away
/// from it) gain a third of its colour, faces across it lose a sixth.
pub fn irradiance(sh: &Sh, n: [f32; 3]) -> [f32; 3] {
    // The constant and first-order terms of the clamped cosine lobe
    // (pi and 2pi/3) times the basis functions' normalisations.
    const A0: f32 = std::f32::consts::PI * 0.282_095;
    const A1: f32 = 2.0 * std::f32::consts::PI / 3.0 * 0.488_603;
    let quadratic = if sh[4] == [0.0; 3] {
        0.0
    } else {
        let d = dominant(sh);
        let c = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
        5.0 / 16.0 * (3.0 * c * c - 1.0) / 2.0
    };
    std::array::from_fn(|k| (A0 * sh[0][k] + A1 * (-sh[3][k] * n[0] - sh[1][k] * n[1] + sh[2][k] * n[2]) + quadratic * sh[4][k]).max(0.0))
}

/// The direction the light mostly comes from (towards the light).
pub fn dominant(sh: &Sh) -> [f32; 3] {
    let luma = |c: [f32; 3]| 0.2127 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let d = [-luma(sh[3]), -luma(sh[1]), luma(sh[2])];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if l < 1e-6 { [0.0, 0.0, 1.0] } else { d.map(|v| v / l) }
}

/// What share of the probe's power (green: the constant and first-order
/// coefficients squared) is left once the dominant light, a light of colour
/// `sh[4]` along `dominant`, is taken out of it; 0 for a lone light, 1 with
/// no dominant light. Halo 3 fades the analytical highlight by
/// `(1 - share)^(100 x anti_shadow_control)`, so a surface lit mostly by the
/// ambient left over shows no sun glint.
pub fn residual_share(sh: &Sh) -> f32 {
    const Y0: f32 = 0.282_095;
    const Y1: f32 = 0.488_603;
    let i = sh[4][1].max(0.0);
    let d = dominant(sh);
    // The light's direction is (-c3, -c1, c2) (module notes).
    let res = [sh[0][1] - Y0 * i, sh[1][1] + Y1 * i * d[1], sh[2][1] - Y1 * i * d[2], sh[3][1] + Y1 * i * d[0]];
    let all: f32 = (0..4).map(|k| sh[k][1] * sh[k][1]).sum();
    let left: f32 = res.iter().map(|v| v * v).sum();
    if all <= 1e-12 { 1.0 } else { (left / all).min(1.0) }
}

/// The furthest the bump's light direction leans off the surface normal.
pub const BUMP_TILT: f32 = 30.0 * std::f32::consts::PI / 180.0;

/// The light a bump map turns against, for a surface facing `n`: the
/// direction (the normal leaned towards the dominant light, at most
/// `BUMP_TILT`), the weight (the directional share of the light), and what
/// the CE masters' bump term, `mix(1, N.L, weight)`, gives the unbumped
/// surface. The coefficients are constant plus first order, so the
/// irradiance is `a + b (n . d)` (luminance), and `b / (a + b)` is the share
/// of it that turns with the surface. The page is divided by the last value
/// (`AtlasPage`), so a flat surface keeps its light and only the bump's
/// slopes move it: Guardian's wall glyphs, which are in its bump map alone.
pub fn bump_light(sh: &Sh, n: [f32; 3]) -> ([f32; 3], f32, f32) {
    const A0: f32 = std::f32::consts::PI * 0.282_095;
    const A1: f32 = 2.0 * std::f32::consts::PI / 3.0 * 0.488_603;
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let a = A0 * luma(sh[0]);
    let b = [-luma(sh[3]), -luma(sh[1]), luma(sh[2])].map(|v| v * A1);
    let bl = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2]).sqrt();
    if a + bl <= 1e-6 || bl <= 1e-6 {
        return (n, 0.0, 1.0);
    }
    let w = (bl / (a + bl)).clamp(0.0, 1.0);
    let d = b.map(|v| v / bl);
    let c = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
    let t = [d[0] - c * n[0], d[1] - c * n[1], d[2] - c * n[2]];
    let tl = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
    if tl <= 1e-6 {
        return (n, w, 1.0);
    }
    let tilt = c.clamp(-1.0, 1.0).acos().min(BUMP_TILT);
    let (s, k) = tilt.sin_cos();
    let l = [n[0] * k + t[0] / tl * s, n[1] * k + t[1] / tl * s, n[2] * k + t[2] / tl * s];
    (l, w, 1.0 - w + w * k)
}

/// How one instance is lit.
#[derive(Debug, Clone)]
pub enum InstanceLight {
    /// From the atlas, by lightmap coordinates of its own (one per vertex
    /// of its mesh), when they were found.
    Atlas(Option<Vec<[f32; 2]>>),
    /// Per vertex, a set of coefficients each.
    Vertices(Vec<Sh>),
    /// No light of its own.
    None,
}

/// A lightmap BSP's decoded light.
pub struct Light {
    pub width: usize,
    pub height: usize,
    /// Per texel: the coefficients, or none where the atlas is unused.
    pub texels: Vec<Option<Sh>>,
    pub instances: Vec<InstanceLight>,
    pub notes: Vec<String>,
}

impl Light {
    /// The coefficients at a lightmap coordinate (nearest texel), if any.
    pub fn at(&self, uv: [f32; 2]) -> Option<&Sh> {
        if self.width == 0 {
            return None;
        }
        let x = ((uv[0] * self.width as f32) as isize).clamp(0, self.width as isize - 1) as usize;
        let y = ((uv[1] * self.height as f32) as isize).clamp(0, self.height as isize - 1) as usize;
        self.texels[y * self.width + x].as_ref()
    }
}

fn packed(v: u32) -> [f32; 3] {
    // Each byte is stored offset by 128 (0x80 is zero).
    let b = |s: u32| (((v >> s) & 0xFF) as f32 - 128.0) / 127.0;
    let scale = 2f32.powf(b(24) * 127.0 / 4.0);
    [b(0) * scale, b(8) * scale, b(16) * scale]
}

/// Decode a vertex buffer of packed per-vertex light (declaration 6).
fn vertex_light(root: RStruct<'_>, index: i32) -> Option<Vec<Sh>> {
    let def = root.block(0x18, 12).get(usize::try_from(index).ok()?)?.pointer(0)?;
    let (count, stride) = (def.u32(0) as usize, def.i16(6).max(0) as usize);
    let data = def.data(8);
    if stride < 20 || count.checked_mul(stride)? > data.len() {
        return None;
    }
    Some(
        data.chunks_exact(stride)
            .take(count)
            .map(|v| {
                let w = |k: usize| packed(u32::from_le_bytes(v[k * 4..k * 4 + 4].try_into().unwrap()));
                // Each packed vector is a colour (red, green, blue): the
                // dominant light's, then each coefficient's.
                [w(1), w(2), w(3), w(4), w(0)]
            })
            .collect(),
    )
}

/// Decode a vertex buffer of lightmap coordinates (declaration 4).
fn lightmap_uv(root: RStruct<'_>, index: i16) -> Option<Vec<[f32; 2]>> {
    let def = root.block(0x18, 12).get(usize::try_from(index).ok()?)?.pointer(0)?;
    let (count, stride) = (def.u32(0) as usize, def.i16(6).max(0) as usize);
    let data = def.data(8);
    if stride < 4 || count.checked_mul(stride)? > data.len() {
        return None;
    }
    let unorm = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as f32 / 65535.0;
    Some(data.chunks_exact(stride).take(count).map(|v| [unorm(v, 0), unorm(v, 2)]).collect())
}

/// Read the light of lightmap BSP `lightmap`.
pub fn read(cache: &mut Cache, lightmap: u32) -> Result<Light, Error> {
    let mut notes = Vec::new();
    let (scales, coefficients, buckets, instance_refs) = {
        let tag = cache.tag(lightmap).ok_or_else(|| Error::Format("the lightmap BSP has no data".into()))?;
        let r = tag.root;
        let scales: [f32; 9] = std::array::from_fn(|i| r.f32(0x08 + i * 0x18));
        let coefficients = r.tagref(0xE0).filter(|t| t.group() == Group::new(b"bitm")).map(|t| t.datum());
        let intensity = r.tagref(0xF0).filter(|t| t.group() == Group::new(b"bitm")).map(|t| t.datum());
        let buckets: Vec<i32> = r.block(0x100, 0x10).iter().map(|b| b.u32(0x0C) as i32).collect();
        let instance_refs: Vec<(i16, i16)> = r.block(0x118, 0x08).iter().map(|e| (e.i16(0), e.i16(2))).collect();
        (scales, (coefficients, intensity), buckets, instance_refs)
    };
    let (coefficients, intensity) = coefficients;
    // The dominant light's colour: one layer pair, packed as a coefficient
    // is, with the fifth scale.
    let intensity = match intensity.map(|d| bitmap::decode(cache, d, 0)) {
        Some(Ok(b)) if b.layers.len() >= 2 => Some(b),
        Some(Ok(b)) => {
            notes.push(format!("the dominant light bitmap has {} layers, not a pair", b.layers.len()));
            None
        }
        Some(Err(e)) => {
            notes.push(format!("the dominant light bitmap did not decode: {e}"));
            None
        }
        None => None,
    };

    let (mut width, mut height, mut texels) = (0, 0, Vec::new());
    if let Some(datum) = coefficients {
        match bitmap::decode(cache, datum, 0) {
            Ok(b) if b.layers.len() >= 8 => {
                width = b.width as usize;
                height = b.height as usize;
                let intensity = intensity.as_ref().filter(|i| i.width as usize == width && i.height as usize == height);
                if intensity.is_none() {
                    notes.push("no dominant light colour matching the coefficients: linear light only".into());
                }
                let unit = |p: &[u8]| p.iter().map(|&c| c as f32 / 255.0).collect::<Vec<_>>();
                let unpack = |first: &[u8], second: &[u8], scale: f32| -> ([f32; 3], bool) {
                    let (f, s) = (unit(first), unit(second));
                    let k = scale * f[3] * s[3];
                    (std::array::from_fn(|ch| ((f[ch] + s[ch] - 0.5) * 2.0 - 1.0) * k), f[3] > 0.0)
                };
                texels = (0..width * height)
                    .map(|t| {
                        fn px(l: &bitmap::Image, t: usize) -> &[u8] { &l.rgba[t * 4..t * 4 + 4] }
                        let mut sh: Sh = [[0.0; 3]; 5];
                        let mut lit = false;
                        for i in 0..4 {
                            let (c, on) = unpack(px(&b.layers[2 * i], t), px(&b.layers[2 * i + 1], t), scales[i]);
                            sh[i] = c;
                            lit |= on;
                        }
                        if let Some(d) = intensity {
                            sh[4] = unpack(px(&d.layers[0], t), px(&d.layers[1], t), scales[4]).0.map(|v| v.max(0.0));
                        }
                        lit.then_some(sh)
                    })
                    .collect();
            }
            Ok(b) => notes.push(format!("the coefficient bitmap has {} layers, not the eight packed ones", b.layers.len())),
            Err(e) => notes.push(format!("the coefficient bitmap did not decode: {e}")),
        }
    }

    // The atlas-lit instances' own lightmap coordinates: the render
    // geometry's per-instance block (+0x70, 16 bytes, i16 vertex buffer at
    // +0x0C). Its entries with a buffer belong to the atlas-lit instances in
    // order (guardian: 45 of 51 entries, every vertex count matching).
    let uv_buffers: Vec<i16> = {
        let tag = cache.tag(lightmap).ok_or_else(|| Error::Format("the lightmap BSP has no data".into()))?;
        tag.root.at(0x130).block(0x70, 0x10).iter().map(|e| e.i16(0x0C)).filter(|&v| v >= 0).collect()
    };
    let view: Option<ResourceView> = cache.resource_of(lightmap, "render_geometry_api_resource_definition")?;
    let root = view.as_ref().and_then(|v| v.root());
    let mut decoded = 0;
    let mut next_uv = 0;
    let instances = instance_refs
        .iter()
        .map(|&(atlas, bucket)| {
            if bucket >= 0 {
                if let Some(sh) = root.and_then(|r| buckets.get(bucket as usize).and_then(|&vb| vertex_light(r, vb))) {
                    decoded += 1;
                    return InstanceLight::Vertices(sh);
                }
            }
            if atlas >= 0 {
                let uv = uv_buffers.get(next_uv).and_then(|&vb| root.and_then(|r| lightmap_uv(r, vb)));
                next_uv += 1;
                InstanceLight::Atlas(uv)
            } else {
                InstanceLight::None
            }
        })
        .collect::<Vec<_>>();
    let wanted = instance_refs.iter().filter(|r| r.1 >= 0).count();
    if decoded < wanted {
        notes.push(format!("{} of {wanted} instances' per-vertex light did not decode", wanted - decoded));
    }
    Ok(Light { width, height, texels, instances, notes })
}

/// How bright a lightmap page is drawn for irradiance `e`: a soft
/// shoulder (`1 - exp(-y x EXPOSURE)`) on the light's luminance y, so
/// sunlit faces approach white without clipping, every channel scaled by
/// the same factor, then gamma encoded as the other games' pages are.
///
/// The shoulder is taken on luminance, not per channel: per channel it
/// presses the brighter channels down more than the dim ones, so bright
/// coloured light loses its hue. (Guardian's interiors sit low on the
/// curve: their page's green to red went only from 1.10 to 1.11.) A
/// channel the shared factor takes past 1 stops at 1.
pub const EXPOSURE: f32 = 0.6;

/// How far above the page's white the dominant light's colour page reaches
/// (`AtlasPage::intensity_page`): a lone light's colour stands above the
/// irradiance it gives a face turned from it. The masters multiply it back
/// (H3Intensity).
pub const INTENSITY_HEADROOM: f32 = 4.0;

pub fn page_value(e: [f32; 3]) -> [u8; 3] {
    let e = e.map(|v| v.max(0.0));
    let y = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
    let scale = if y > 1e-6 { (1.0 - (-y * EXPOSURE).exp()) / y } else { EXPOSURE };
    e.map(|v| ((v * scale).min(1.0).powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The factor the BSP light pages the masters decode exactly (atlas and
/// per-vertex, and the dominant light's colour beside them) take
/// irradiance `e` by: the same shoulder as `page_value`, but on the
/// brightest channel instead of luminance, so no channel passes 1 and the
/// masters undo it exactly (`unshoulder`). On luminance, saturated light
/// clipped: the cyan Guardian's lift emblems and tech strips throw on the
/// metal next to them reached two to three times the page's white in green
/// and blue (5% of its vertex page clipped; now 0.2%).
pub fn lit_scale(e: [f32; 3]) -> f32 {
    let m = e[0].max(e[1]).max(e[2]);
    if m > 1e-6 { (1.0 - (-m * EXPOSURE).exp()) / m } else { EXPOSURE }
}

/// How far below white a BSP light page's brightest texel sits (gamma
/// encoded): the page is divided by the flat bump term (`bump_light`),
/// which is never under `cos(BUMP_TILT)`, so the division never clips. At
/// 1 it did, on a fifth of Sandbox's sunlit atlas. The masters divide it
/// back out (`Ld`).
pub const PAGE_HEADROOM: f32 = 0.866_025_4;

/// A BSP light page's texel for irradiance `e` (`lit_scale`), gamma
/// encoded as `page_value`'s, times `PAGE_HEADROOM`.
pub fn lit_page_value(e: [f32; 3]) -> [u8; 3] {
    let e = e.map(|v| v.max(0.0));
    let scale = lit_scale(e);
    e.map(|v| ((v * scale).min(1.0).powf(1.0 / 2.2) * PAGE_HEADROOM * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The distance from `q` to the nearest edge of triangle `p`, in the
/// coordinates they are given in.
fn edge_distance(p: [[f32; 2]; 3], q: [f32; 2]) -> f32 {
    (0..3)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % 3]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 1e-12 { (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            ((q[0] - a[0] - t * dx).powi(2) + (q[1] - a[1] - t * dy).powi(2)).sqrt()
        })
        .fold(f32::MAX, f32::min)
}

/// The atlas page, baked from the coefficients and the surfaces' own
/// normals: each triangle drawn in its lightmap coordinates, the normal
/// interpolated across it, the texel's irradiance for that normal.
pub struct AtlasPage<'a> {
    light: &'a Light,
    /// The simple lights placed objects carry (`dynamic_light`), which the
    /// engine adds to the lightmap's light surface by surface: they go
    /// into the page with it, each texel's by where it is in the world.
    lamps: &'a [Simple],
    /// Per texel: summed irradiance (rgb), weight, and summed bump term
    /// for the unbumped surface (`bump_light`).
    sum: Vec<[f32; 5]>,
}

impl<'a> AtlasPage<'a> {
    pub fn new(light: &'a Light, lamps: &'a [Simple]) -> Self {
        AtlasPage { light, lamps, sum: vec![[0.0; 5]; light.width * light.height] }
    }

    /// A triangle by its lightmap coordinates, normals and world positions.
    pub fn triangle(&mut self, uv: [[f32; 2]; 3], n: [[f32; 3]; 3], at: [[f32; 3]; 3]) {
        let (w, h) = (self.light.width as f32, self.light.height as f32);
        let p: [[f32; 2]; 3] = uv.map(|t| [t[0] * w - 0.5, t[1] * h - 0.5]);
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        let lo = |k: usize| p.iter().map(|q| q[k]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let hi = |k: usize, m: f32| p.iter().map(|q| q[k]).fold(f32::MIN, f32::max).ceil().min(m - 1.0).max(0.0) as usize;
        let (x0, x1, y0, y1) = (lo(0), hi(0, w), lo(1), hi(1, h));
        if x1 < x0 || y1 < y0 || (x1 - x0) * (y1 - y0) > 1 << 20 {
            return;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32, y as f32);
                let bary = if area.abs() < 1e-9 {
                    [1.0 / 3.0; 3]
                } else {
                    let e = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]);
                    [e(p[1], p[2]) / area, e(p[2], p[0]) / area, e(p[0], p[1]) / area]
                };
                // Texels within a texel of the triangle still take its light
                // (with its normal and their own coefficients), so the
                // chart's edge texels, which the bilinear filter reads, are
                // filled. The reach is measured in texels, not in the
                // triangle's own terms: a chart one or two texels tall (a
                // wall's base strip) would otherwise leave its edge rows to
                // the hole fill below, which takes the neighbouring chart's
                // light; on Guardian that drew a bright blue band along the
                // walls from the chart of a surface lit from below.
                if bary.iter().any(|&b| b < 0.0) && edge_distance(p, [px, py]) > 1.0 {
                    continue;
                }
                let t = y * self.light.width + x;
                let Some(sh) = self.light.texels[t].as_ref() else { continue };
                let inside = bary.iter().all(|&b| b >= 0.0);
                let wgt = if inside { 1.0 } else { 0.05 };
                let nn: [f32; 3] = std::array::from_fn(|k| bary[0] * n[0][k] + bary[1] * n[1][k] + bary[2] * n[2][k]);
                let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt().max(1e-6);
                let nn = nn.map(|v| v / l);
                let mut e = irradiance(sh, nn);
                if !self.lamps.is_empty() {
                    let q: [f32; 3] = std::array::from_fn(|k| bary[0] * at[0][k] + bary[1] * at[1][k] + bary[2] * at[2][k]);
                    for lamp in self.lamps {
                        let l = lamp.irradiance(q, nn);
                        for k in 0..3 {
                            e[k] += l[k];
                        }
                    }
                }
                let flat = bump_light(sh, nn).2;
                let s = &mut self.sum[t];
                for k in 0..3 {
                    s[k] += e[k] * wgt;
                }
                s[3] += wgt;
                s[4] += flat * wgt;
            }
        }
    }

    /// The dominant light per texel, beside the page (RGBA8, linear): the
    /// direction towards it (`dominant`, Halo axes) as `0.5 + 0.5 v` in rgb
    /// and its share of the irradiance (`bump_light`'s weight) in alpha,
    /// both the texel's own, which do not depend on the surface's normal.
    /// Texels no triangle reached take their reached neighbours' values.
    ///
    /// Halo 3's analytical specular aims along the lightmap's dominant
    /// light texel by texel; taken from the vertices alone, it is one
    /// direction across a whole wall, and a wall's highlight drew as one
    /// narrow band where MCC's spreads over the face.
    pub fn dominant_page(&self) -> (u32, u32, Vec<u8>) {
        let (w, h) = (self.light.width, self.light.height);
        let mut v: Vec<Option<[f32; 4]>> = self
            .sum
            .iter()
            .zip(&self.light.texels)
            .map(|(s, sh)| {
                let sh = sh.as_ref().filter(|_| s[3] > 0.0)?;
                let d = dominant(sh);
                let share = bump_light(sh, d).1;
                Some([d[0], d[1], d[2], share])
            })
            .collect();
        for _ in 0..4 {
            let from = v.clone();
            for y in 0..h {
                for x in 0..w {
                    if from[y * w + x].is_some() {
                        continue;
                    }
                    let (mut sum, mut n) = ([0.0f32; 4], 0.0f32);
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        if let Some(c) = from[ny as usize * w + nx as usize] {
                            for k in 0..4 {
                                sum[k] += c[k];
                            }
                            n += 1.0;
                        }
                    }
                    if n > 0.0 {
                        v[y * w + x] = Some(sum.map(|c| c / n));
                    }
                }
            }
        }
        let byte = |c: f32| ((c.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8;
        let rgba = v
            .iter()
            .flat_map(|c| {
                let c = c.unwrap_or([0.0, 0.0, 1.0, 0.0]);
                [byte(c[0]), byte(c[1]), byte(c[2]), (c[3].clamp(0.0, 1.0) * 255.0).round() as u8]
            })
            .collect();
        (w as u32, h as u32, rgba)
    }

    /// The dominant light's colour per texel (the lightmap's own
    /// `dominant_light_intensity`, `Sh`'s fifth entry), on the page's scale:
    /// times the factor `lit_scale` takes that texel's irradiance by, over
    /// `INTENSITY_HEADROOM`, in the page's gamma (RGBA8). Halo 3 draws the
    /// dominant light from this colour and the rest from the probe with that
    /// light taken out, so its highlights take the sun's colour, not the
    /// whole probe's.
    ///
    /// Alpha holds how much of the probe is left once that light is taken
    /// out (`residual_share`), which the anti-shadow term fades the
    /// highlight by.
    pub fn intensity_page(&self) -> (u32, u32, Vec<u8>) {
        let (w, h) = (self.light.width, self.light.height);
        let mut v: Vec<Option<[f32; 4]>> = self
            .sum
            .iter()
            .zip(&self.light.texels)
            .map(|(s, sh)| {
                let sh = sh.as_ref().filter(|_| s[3] > 0.0)?;
                let e = [s[0] / s[3], s[1] / s[3], s[2] / s[3]].map(|c| c.max(0.0));
                let scale = lit_scale(e);
                let c = sh[4].map(|c| c.max(0.0) * scale);
                Some([c[0], c[1], c[2], residual_share(sh)])
            })
            .collect();
        for _ in 0..4 {
            let from = v.clone();
            for y in 0..h {
                for x in 0..w {
                    if from[y * w + x].is_some() {
                        continue;
                    }
                    let (mut sum, mut n) = ([0.0f32; 4], 0.0f32);
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        if let Some(c) = from[ny as usize * w + nx as usize] {
                            for k in 0..4 {
                                sum[k] += c[k];
                            }
                            n += 1.0;
                        }
                    }
                    if n > 0.0 {
                        v[y * w + x] = Some(sum.map(|c| c / n));
                    }
                }
            }
        }
        let rgba = v
            .iter()
            .flat_map(|c| {
                let c = c.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let g = |x: f32| ((x / INTENSITY_HEADROOM).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
                [g(c[0]), g(c[1]), g(c[2]), (c[3].clamp(0.0, 1.0) * 255.0).round() as u8]
            })
            .collect();
        (w as u32, h as u32, rgba)
    }

    /// The page (RGBA8) and the mean irradiance over its baked texels.
    /// Texels no triangle reached take their baked neighbours' light.
    pub fn finish(self) -> (u32, u32, Vec<u8>, [f32; 3]) {
        let (w, h) = (self.light.width, self.light.height);
        let mut e: Vec<Option<[f32; 3]>> = self.sum.iter().map(|s| (s[3] > 0.0).then(|| [s[0] / s[3], s[1] / s[3], s[2] / s[3]])).collect();
        // What the masters' bump term leaves of a flat texel, divided back
        // out of the page (in the page's own gamma terms, as the masters
        // multiply); a page at 1 cannot rise, so there it stays a little dim.
        let flat: Vec<f32> = self.sum.iter().map(|s| if s[3] > 0.0 { (s[4] / s[3]).clamp(0.25, 1.0) } else { 1.0 }).collect();
        let baked: Vec<[f32; 3]> = e.iter().flatten().copied().collect();
        let mean: [f32; 3] = if baked.is_empty() {
            [1.0; 3]
        } else {
            std::array::from_fn(|k| baked.iter().map(|c| c[k]).sum::<f32>() / baked.len() as f32)
        };
        for _ in 0..4 {
            let from = e.clone();
            for y in 0..h {
                for x in 0..w {
                    if from[y * w + x].is_some() {
                        continue;
                    }
                    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        if let Some(c) = from[ny as usize * w + nx as usize] {
                            for k in 0..3 {
                                sum[k] += c[k];
                            }
                            n += 1.0;
                        }
                    }
                    if n > 0.0 {
                        e[y * w + x] = Some(sum.map(|v| v / n));
                    }
                }
            }
        }
        let fill = lit_page_value(mean);
        let rgba = e
            .iter()
            .zip(&flat)
            .flat_map(|(c, f)| {
                let v = c.map(lit_page_value).unwrap_or(fill).map(|v| (v as f32 / f).round().min(255.0) as u8);
                [v[0], v[1], v[2], 255]
            })
            .collect();
        (w as u32, h as u32, rgba, mean)
    }
}

/// A page of per-vertex light: each triangle a 2 x 2 cell whose texels hold
/// its three vertices' light at three corners and the fourth corner's by
/// extrapolation, so the bilinear filter, sampled between the texel
/// centres, gives exactly the light interpolated across the triangle.
///
/// Beside it, in the same cells, the dominant light's direction and share
/// and its colour, each vertex's own, encoded as `AtlasPage`'s
/// `dominant_page` and `intensity_page` are, so per-vertex surfaces take
/// the masters' exact split of the light as atlas-lit ones do. Without
/// them the masters drew the page as it stands, shoulder and all: the
/// metal round Guardian's man cannon, all lit per vertex, kept its cyan's
/// hue but lost its strength.
pub struct VertexPage {
    pub width: usize,
    pub height: usize,
    /// Per triangle, per layer (light, dominant, intensity), per corner:
    /// the texel, encoded (0 to 255, not yet rounded).
    cells: Vec<[[[f32; 4]; 3]; 3]>,
}

/// A vertex page's three textures (RGBA8): the light, the dominant light's
/// direction and share, and its colour.
pub struct VertexPages {
    pub light: Vec<u8>,
    pub dominant: Vec<u8>,
    pub intensity: Vec<u8>,
}

impl VertexPage {
    const CELLS_PER_ROW: usize = 1024;

    /// A page with room for `triangles` cells.
    pub fn new(triangles: usize) -> Self {
        let rows = triangles.div_ceil(Self::CELLS_PER_ROW).max(1);
        VertexPage { width: Self::CELLS_PER_ROW * 2, height: (rows * 2).next_power_of_two(), cells: Vec::with_capacity(triangles) }
    }

    /// Add a triangle from its three vertices' coefficients, (world)
    /// normals and positions, with the simple lights that reach them
    /// (`AtlasPage`'s `lamps`); the lightmap coordinate of each of its
    /// corners.
    pub fn triangle(&mut self, sh: [&Sh; 3], n: [[f32; 3]; 3], at: [[f32; 3]; 3], lamps: &[Simple]) -> [[f32; 2]; 3] {
        let k = self.cells.len();
        let corner = |j: usize| -> [[f32; 4]; 3] {
            let mut e = irradiance(sh[j], n[j]);
            for lamp in lamps {
                let l = lamp.irradiance(at[j], n[j]);
                for c in 0..3 {
                    e[c] += l[c];
                }
            }
            // What the bump term leaves of the unbumped surface, divided
            // back out (in the page's own gamma terms, as `AtlasPage` does).
            let flat = bump_light(sh[j], n[j]).2.clamp(0.25, 1.0);
            let l = lit_page_value(e).map(|b| (b as f32 / flat).min(255.0));
            let d = dominant(sh[j]);
            let share = bump_light(sh[j], d).1;
            let dir = |c: f32| (c.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0;
            let scale = lit_scale(e.map(|v| v.max(0.0)));
            let colour = |c: f32| (c.max(0.0) * scale / INTENSITY_HEADROOM).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
            [
                [l[0], l[1], l[2], 255.0],
                [dir(d[0]), dir(d[1]), dir(d[2]), share.clamp(0.0, 1.0) * 255.0],
                [colour(sh[j][4][0]), colour(sh[j][4][1]), colour(sh[j][4][2]), residual_share(sh[j]).clamp(0.0, 1.0) * 255.0],
            ]
        };
        let c = [corner(0), corner(1), corner(2)];
        // Stored layer first: `cells[k][layer][corner]`.
        self.cells.push(std::array::from_fn(|layer| std::array::from_fn(|corner| c[corner][layer])));
        let (cx, cy) = ((k % Self::CELLS_PER_ROW) * 2, (k / Self::CELLS_PER_ROW) * 2);
        let at = |x: usize, y: usize| [(x as f32 + 0.5) / self.width as f32, (y as f32 + 0.5) / self.height as f32];
        [at(cx, cy), at(cx + 1, cy), at(cx, cy + 1)]
    }

    pub fn finish(&self) -> VertexPages {
        let size = self.width * self.height * 4;
        let mut pages = [vec![0u8; size], vec![0u8; size], vec![0u8; size]];
        // Untouched texels: no light, a light from above with no share,
        // no colour with the whole probe left.
        for (layer, fill) in [[0u8, 0, 0, 255], [128, 128, 255, 0], [0, 0, 0, 255]].iter().enumerate() {
            for t in pages[layer].chunks_exact_mut(4) {
                t.copy_from_slice(fill);
            }
        }
        for (k, cell) in self.cells.iter().enumerate() {
            let (cx, cy) = ((k % Self::CELLS_PER_ROW) * 2, (k / Self::CELLS_PER_ROW) * 2);
            for (layer, page) in pages.iter_mut().enumerate() {
                let v = cell[layer];
                // The cell is laid out in the encoded values, the fourth
                // corner extrapolated so the filter interpolates linearly.
                let d: [f32; 4] = std::array::from_fn(|ch| v[1][ch] + v[2][ch] - v[0][ch]);
                for (x, y, c) in [(cx, cy, v[0]), (cx + 1, cy, v[1]), (cx, cy + 1, v[2]), (cx + 1, cy + 1, d)] {
                    let i = (y * self.width + x) * 4;
                    let b = c.map(|x| x.round().clamp(0.0, 255.0) as u8);
                    page[i..i + 4].copy_from_slice(&b);
                }
            }
        }
        let [light, dominant, intensity] = pages;
        VertexPages { light, dominant, intensity }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_f16_handles_normals_negatives_zero_subnormals_and_specials() {
        assert_eq!(decode_f16(0x0000), 0.0);
        assert_eq!(decode_f16(0x8000), -0.0);
        assert!((decode_f16(0x3C00) - 1.0).abs() < 1e-6);
        assert!((decode_f16(0xC100) - (-2.5)).abs() < 1e-6);
        assert!((decode_f16(0x0001) - 2.0f32.powi(-24)).abs() < 1e-12);
        assert!(decode_f16(0x7C00).is_infinite() && decode_f16(0x7C00).is_sign_positive());
        assert!(decode_f16(0xFC00).is_infinite() && decode_f16(0xFC00).is_sign_negative());
        assert!(decode_f16(0x7E00).is_nan());
    }

    #[test]
    fn scenery_probe_ambient_rgb_scales_dc_term_and_clamps_negative() {
        let probe = SceneryProbe {
            unique_id: 42,
            dominant_dir: [0.0, 0.0, 1.0],
            dominant_intensity: [1.0, 0.8, 0.6],
            sh_r: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            sh_g: [0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            sh_b: [-0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        let amb = probe.ambient_rgb();
        assert!((amb[0] - std::f32::consts::PI * 0.282_095).abs() < 1e-5);
        assert!((amb[1] - 0.5 * std::f32::consts::PI * 0.282_095).abs() < 1e-5);
        assert_eq!(amb[2], 0.0);
    }
}
