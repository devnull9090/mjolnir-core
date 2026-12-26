//! Halo 2 scenario decals. A placement picks its picture, rotation and
//! size once. Use the baked cast origin where available, since rounding
//! even one coordinate changes all three choices.
use std::collections::BTreeMap;

use crate::h2::{bitmap, Struct, Tag};

/// A negative palette index is an empty placement. Mapping it to zero
/// puts an extra electrical hazard sign on Tombstone.
pub(super) fn placed(root: Struct<'_>) -> impl Iterator<Item = (Struct<'_>, Struct<'_>)> {
    let palette = root.block(0x140, 8);
    root.block(0x138, 16).iter().filter_map(move |d| {
        let slot = palette.get(usize::try_from(d.i16(0)).ok()?)?;
        Some((d, slot))
    })
}

#[derive(Default)]
pub(super) struct Origins(BTreeMap<u32, Vec<[f32; 3]>>);

impl Origins {
    pub fn new(bsps: &[Tag<'_>]) -> Self {
        let mut result = Self::default();
        // The BSP puts the position first, then the palette index and
        // packed angles. Multiple placements may share all four bytes.
        for item in bsps.iter().flat_map(|b| b.root.block(0xf4, 16).iter()) {
            result.0.entry(item.u32(12)).or_default().push(item.vec3(0));
        }
        result
    }

    fn origin(&self, key: u32, target: [f32; 3]) -> [f32; 3] {
        let mut best = target;
        let mut limit = 1e-6;
        for &p in self.0.get(&key).into_iter().flatten() {
            let distance = p.iter().zip(target).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
            if distance < limit {
                best = p;
                limit = distance;
            }
        }
        best
    }
}

pub(super) struct Mark {
    pub cast: [f32; 3],
    pub turn: Option<f32>,
    pub radius: f32,
    pub size: [f32; 2],
    pub center: [f32; 2],
    pub image: u32,
    pub crop: Option<[u32; 4]>,
}

fn choices(origin: [f32; 3], fixed: bool, sequences: usize) -> (Option<f32>, usize, f32) {
    let mut state = origin.map(f32::to_bits).into_iter().fold(0xdeadc0de, |a, b| a ^ b);
    let mut sample = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state >> 16
    };
    let angle = (!fixed).then(|| sample() as f32 * (std::f32::consts::TAU / 65535.0));
    // The map's integer draw scales by the last index, not the count.
    // Even a single sequence consumes a draw before the radius.
    let sequence = if sequences > 0 { (sample() as usize * (sequences - 1)) >> 16 } else { 0 };
    (angle, sequence, sample() as f32 / 65535.0)
}

pub(super) fn mark(d: Struct<'_>, def: Struct<'_>, picture: &Tag<'_>, origins: &Origins) -> Option<Mark> {
    let (sy, cy) = (d.u8(2) as i8 as f32 * (std::f32::consts::PI / 127.0)).sin_cos();
    let (sp, cp) = (d.u8(3) as i8 as f32 * (std::f32::consts::PI / 254.0)).sin_cos();
    let cast = [cy * cp, sy * cp, sp];
    let pos = d.vec3(4);
    let origin = origins.origin(d.u32(0), std::array::from_fn(|i| pos[i] - 0.1 * cast[i]));
    let flags = def.u16(0);
    let aspect = flags & 0x100 != 0;
    let sequences = picture.root.block(0x3c, 0x3c);
    let (turn, seq, t) = choices(origin, flags & 8 != 0, sequences.count);
    let low = def.f32(0x10);
    let radius = low + (def.f32(0x14) - low).max(0.0) * t;
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let images = bitmap::infos(picture);
    let mut result = Mark { cast, turn, radius, size: [2.0 * radius; 2], center: [0.0; 2], image: 0, crop: None };
    if picture.root.u16(0) != 3 {
        let info = images.first()?;
        if aspect {
            result.size[1] *= info.height as f32 / info.width as f32;
        }
        return Some(result);
    }
    // A sprite is positioned by its registration point within the
    // selected rectangle. The registration is in units of the sheet.
    let frame = sequences.get(seq)?.block(0x34, 0x20).get(0)?;
    result.image = u32::try_from(frame.i16(0)).ok()?;
    let info = images.get(result.image as usize)?;
    let (w, h) = (info.width as f32, info.height as f32);
    let [u0, u1, v0, v1] = [8, 12, 16, 20].map(|offset| frame.f32(offset));
    let extent = def.f32(0xa4);
    if !(extent.is_finite() && extent > 0.0 && 0.0 <= u0 && u0 < u1 && u1 <= 1.0 && 0.0 <= v0 && v0 < v1 && v1 <= 1.0) {
        return None;
    }
    let scale = radius / extent;
    let xs = scale * w;
    let ys = scale * h * if aspect { (u1 - u0) * h / ((v1 - v0) * w) } else { 1.0 };
    result.size = [(u1 - u0) * xs, (v1 - v0) * ys];
    result.center = [result.size[0] * 0.5 - frame.f32(24) * xs, result.size[1] * 0.5 - frame.f32(28) * ys];
    let rect = [u0 * w, v0 * h, u1 * w, v1 * h].map(|p| p.round() as u32);
    if rect[0] >= rect[2] || rect[1] >= rect[3] {
        return None;
    }
    result.crop = (rect != [0, 0, info.width, info.height]).then_some(rect);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::testmap::TestMap;

    #[test]
    fn unassigned_or_missing_slots_do_not_draw_the_first_sign() {
        let mut map = TestMap::new();
        let (id, root) = map.tag(b"scnr", "placements", 0x148);
        map.block(root + 0x140, 1, 8);
        let records = map.block(root + 0x138, 3, 16);
        map.put(records, &[255, 255]);
        map.put(records + 32, &[1]);
        let cache = map.open();
        let scene = cache.tag(&cache.map, id).unwrap();
        let slots: Vec<_> = placed(scene.root).map(|(d, _)| d.i16(0)).collect();
        assert_eq!(slots, [0]);
    }

    #[test]
    fn exact_origin_keeps_the_map_draws_even_with_float_roundoff() {
        let mut index = Origins::default();
        index.0.insert(5, vec![[4.0; 3], [1.0, 2.0, 3.0]]);
        let pos = [1.00001, 2.0, 3.0];
        assert_eq!(index.origin(4, pos), pos);
        assert_eq!(index.origin(5, [2.0; 3]), [2.0; 3]);
        let origin = index.origin(5, pos);
        let (turn, picture, fraction) = choices(origin, false, 4);
        assert_eq!(picture, 2);
        assert!((turn.unwrap() - std::f32::consts::TAU * 16264.0 / 65535.0).abs() < 1e-6);
        assert_eq!(fraction, 4484.0 / 65535.0);
        assert_eq!(choices(origin, true, 0), (None, 0, 16264.0 / 65535.0));
        assert_eq!(choices(origin, true, 1), (None, 0, 44196.0 / 65535.0));
    }

    #[test]
    fn sign_width_and_sprite_anchor() {
        let mut map = TestMap::new();
        let (id, p) = map.tag(b"bitm", "test", 0x5c);
        let image = map.block(p + 0x44, 1, 0xa8);
        map.put(image, b"mtib");
        map.put(image + 4, &[64, 0, 128, 0]);
        let (decal, a) = map.tag(b"deca", "mark", 0xa8);
        map.put(a, &[8, 1]);
        map.u32s(a + 16, &[0.5f32.to_bits(); 2]);
        map.u32s(a + 0xa4, &[16f32.to_bits()]);
        let (placement, b) = map.tag(b"scnr", "placement", 16);
        map.put(b, &[0, 0, 0, 129]);
        let (atlas, c) = map.tag(b"bitm", "sheet", 0x5c);
        map.put(c, &[3]);
        let bitmap = map.block(c + 0x44, 1, 0xa8);
        map.put(bitmap, b"mtib");
        map.put(bitmap + 4, &[64, 0, 64, 0]);
        let seq = map.block(c + 0x3c, 1, 0x3c);
        let frame = map.block(seq + 0x34, 1, 0x20);
        map.u32s(frame + 8, &[0.25f32, 0.75, 0.5, 1.0, 0.25, 0.125].map(f32::to_bits));
        let cache = map.open();
        let read = |i| cache.tag(&cache.map, i).unwrap();
        let get = |i| mark(read(placement).root, read(decal).root, &read(i), &Origins::default()).unwrap();
        let sign = get(id);
        assert_eq!(sign.size, [1.0, 2.0]);
        assert_eq!(sign.turn, None);
        assert!((sign.cast[2] + 1.0).abs() < 1e-6);
        let sprite = get(atlas);
        assert_eq!(sprite.size, [1.0, 1.0]);
        assert_eq!(sprite.crop, Some([16, 32, 48, 64]));
        assert_eq!(sprite.center, [0.0, 0.25]);
    }
}
