//! Halo 3's lifts: physics model phantoms that push what enters them (man
//! cannons, gravity lifts, Guardian's holy light), written in the Halo 2
//! stager's `lifts` vocabulary (crate::h2::phantom) for the level loader.
//!
//! Layout (MCC Halo 3, checked on Guardian's man cannons, lift and holy
//! light and the gravity lift equipment). The shape records are the 64-bit
//! engine's sizes:
//!
//! - hlmt +0x30: the physics model (`phmo`).
//! - phmo: phantom types 0x34 (0x68 each), materials 0x64 (0x0C: name,
//!   global material, i16 phantom type 0x08, -1 for none), capsules 0x88
//!   (0x70), boxes 0x94 (0xE0).
//! - A shape starts with its name and i16 material at 0x04. A capsule:
//!   radius 0x40, ends 0x50 and 0x60. A box: half extents 0x50, rotation
//!   rows 0xA0 / 0xB0 / 0xC0, centre 0xD0 (Halo 2's box 0x30 further on).
//! - A phantom type: u32 flags, marker 0x08 (a render model marker whose
//!   forward is the push), alignment marker 0x0C, then pairs of
//!   acceleration and maximum speed: towards the marker 0x20, towards its
//!   axis 0x28, along its forward 0x30 (Halo 2's three pairs). The flags
//!   are Halo 2's: bit 2 negates gravity, bits 3 and 5 ignore players and
//!   bipeds.
//! - mode: marker groups 0x3C (0x10: name, markers 0x04 of 0x24:
//!   translation 0x04, rotation 0x10 as i, j, k, w).
//!
//! A shape is a phantom when its material names a phantom type. Convex
//! shapes are not read (none of these maps' pushing phantoms is one).

use serde_json::{json, Value};

use super::{Struct, Tag};

// Halo 2's phantom type flags, which Halo 3 keeps: Guardian's man cannon
// launch volumes set bit 2, the sword holder's pick-up volume bits 3 and 5.
const NEGATES_GRAVITY: u32 = 1 << 2;
const IGNORES_PLAYERS: u32 = 1 << 3;
const IGNORES_BIPEDS: u32 = 1 << 5;

/// Rotate `v` by the quaternion (i, j, k, w).
pub(crate) fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let c = [y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0]];
    let cc = [y * c[2] - z * c[1], z * c[0] - x * c[2], x * c[1] - y * c[0]];
    [v[0] + 2.0 * (w * c[0] + cc[0]), v[1] + 2.0 * (w * c[1] + cc[1]), v[2] + 2.0 * (w * c[2] + cc[2])]
}

pub(crate) fn marker(mode: &Tag<'_>, name: &str) -> Option<([f32; 3], [f32; 3])> {
    markers(mode, name).into_iter().next()
}

/// Every instance of a marker (a marker group holds one per place the
/// model marks: Guardian's mini lift marks each of its three pads), as
/// origin and forward axis.
pub(crate) fn markers(mode: &Tag<'_>, name: &str) -> Vec<([f32; 3], [f32; 3])> {
    marker_frames(mode, name).into_iter().map(|(o, q)| (o, rotate(q, [1.0, 0.0, 0.0]))).collect()
}

/// Every instance of a marker as origin and rotation (i, j, k, w): its
/// forward is the rotated x, its left y and its up z.
pub(crate) fn marker_frames(mode: &Tag<'_>, name: &str) -> Vec<([f32; 3], [f32; 4])> {
    let Some(group) = mode.root.block(0x3C, 0x10).iter().find(|g| g.sid(0x00) == name) else { return Vec::new() };
    group
        .block(0x04, 0x24)
        .iter()
        .map(|m| (m.vec3(0x04), [m.f32(0x10), m.f32(0x14), m.f32(0x18), m.f32(0x1C)]))
        .collect()
}

fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn round(v: [f32; 3]) -> [f32; 3] {
    v.map(|x| (x * 10000.0).round() / 10000.0)
}

/// Every shape of the physics model with its material: (shape JSON,
/// material index).
fn shapes(phmo: &Struct<'_>) -> Vec<(Value, i16)> {
    let mut out = Vec::new();
    for p in phmo.block(0x88, 0x70).iter() {
        let (a, b, r) = (p.vec3(0x50), p.vec3(0x60), p.f32(0x40));
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
        let half = ((0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f32>()).sqrt() / 2.0;
        out.push((json!({"pill": [round(a), round(b)], "radius": r, "bounds": [round(mid), half + r]}), p.i16(0x04)));
    }
    for b in phmo.block(0x94, 0xE0).iter() {
        let half = b.vec3(0x50);
        let centre = b.vec3(0xD0);
        let mut planes = Vec::new();
        for (k, row) in [0xA0, 0xB0, 0xC0].into_iter().enumerate() {
            let a = b.vec3(row);
            let along: f32 = (0..3).map(|j| a[j] * centre[j]).sum();
            planes.push([a[0], a[1], a[2], -along - half[k]]);
            planes.push([-a[0], -a[1], -a[2], along - half[k]]);
        }
        out.push((json!({"planes": planes, "bounds": [round(centre), length(half)]}), b.i16(0x04)));
    }
    out
}

/// The phantoms of an object that push players, in its own space (world
/// units), as crate::h2::phantom::lifts gives them.
pub fn lifts(object: &Tag<'_>) -> Vec<Value> {
    let Some(model) = object.root.tagref(0x34) else { return Vec::new() };
    let Some(phmo) = model.root.tagref(0x30) else { return Vec::new() };
    let mode = model.root.tagref(0x00);
    let root = phmo.root;
    let types = root.block(0x34, 0x68);
    if types.count == 0 {
        return Vec::new();
    }
    let materials = root.block(0x64, 0x0C);
    let mut out = Vec::new();
    for (shape, material) in shapes(&root) {
        let Some(kind) = usize::try_from(material).ok().and_then(|m| materials.get(m)).map(|m| m.i16(0x08)) else { continue };
        let Some(t) = usize::try_from(kind).ok().and_then(|k| types.get(k)) else { continue };
        let pairs = [t.f32(0x20), t.f32(0x24), t.f32(0x28), t.f32(0x2C), t.f32(0x30), t.f32(0x34)];
        let flags = t.u32(0x00);
        if flags & (IGNORES_PLAYERS | IGNORES_BIPEDS) != 0 || pairs.iter().step_by(2).all(|&a| a <= 0.0) {
            continue;
        }
        let name = t.sid(0x08);
        let (origin, forward) = mode.as_ref().and_then(|m| marker(m, name)).unwrap_or(([0.0; 3], [0.0, 0.0, 1.0]));
        out.push(json!({
            "shape": shape,
            "marker": name, "origin": round(origin), "forward": round(forward),
            "center": [pairs[0], pairs[1]], "axis": [pairs[2], pairs[3]], "direction": [pairs[4], pairs[5]],
            "negates_gravity": flags & NEGATES_GRAVITY != 0,
            "h3_flags": flags,
            "phmo": phmo.name(),
        }));
    }
    out
}

/// Solid (non-phantom) `phmo` capsules and boxes for an H3 object as flat
/// triangle vertex floats (`[x0, y0, z0, ...]`), used when `coll` is absent.
pub fn solid_triangles(object: &Tag<'_>) -> Vec<f32> {
    let Some(model) = object.root.tagref(0x34) else { return Vec::new() };
    let Some(phmo) = model.root.tagref(0x30) else { return Vec::new() };
    let root = phmo.root;
    let materials = root.block(0x64, 0x0C);
    let is_solid = |mat: i16| {
        if mat < 0 {
            return true;
        }
        materials.get(mat as usize).is_some_and(|m| m.i16(0x08) < 0)
    };
    let mut out = Vec::new();
    for p in root.block(0x88, 0x70).iter() {
        if !is_solid(p.i16(0x04)) {
            continue;
        }
        let (a, b, r) = (p.vec3(0x50), p.vec3(0x60), p.f32(0x40));
        if !a.iter().chain(b.iter()).all(|x| x.is_finite()) || !r.is_finite() || r <= 0.0 {
            continue;
        }
        let planes = crate::h2::phantom::capsule_box_planes(a, b, r);
        for v in crate::h2::phantom::hull_triangles(&planes) {
            out.extend_from_slice(&v);
        }
    }
    for b in root.block(0x94, 0xE0).iter() {
        if !is_solid(b.i16(0x04)) {
            continue;
        }
        let half = b.vec3(0x50);
        let centre = b.vec3(0xD0);
        if !half.iter().chain(centre.iter()).all(|x| x.is_finite()) || half.iter().any(|&h| h <= 0.0) {
            continue;
        }
        let mut planes = Vec::with_capacity(6);
        for (k, row) in [0xA0usize, 0xB0, 0xC0].into_iter().enumerate() {
            let a = b.vec3(row);
            let along: f32 = (0..3).map(|j| a[j] * centre[j]).sum();
            planes.push([a[0], a[1], a[2], -along - half[k]]);
            planes.push([-a[0], -a[1], -a[2], along - half[k]]);
        }
        for v in crate::h2::phantom::hull_triangles(&planes) {
            out.extend_from_slice(&v);
        }
    }
    out
}
