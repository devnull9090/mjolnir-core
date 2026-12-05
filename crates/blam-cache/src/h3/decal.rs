//! A Halo 3 scenario's placed decals, as the staging's `decals` list (the
//! Halo 2 stager's vocabulary, plus the projection's `up` and `left`, from
//! which `tools/level/merge_ce_scene.py` builds each decal as a mesh of the
//! surfaces it covers).
//!
//! A placed decal (scenario +0x348, 0x24 each) is an i16 palette index,
//! flags, a quaternion at 0x04, a position at 0x14 and a scale at 0x20. Its
//! palette entry (+0x354, a tag reference each) names a decal system
//! (`decs`): flags at 0x00 (bit 5: only the material it lands on), fade distances at 0x0C/0x10, its decals at
//! 0x14 (0x74 each) and the largest radius at 0x20. A decal holds its own
//! render method at 0x08 (read by [`super::bitmap::render_method`]), its
//! radius range at 0x48/0x4C, its clamp and cull angles (degrees) at
//! 0x60/0x64 and the bitmap's aspect at 0x70; the system's
//! largest radius is the radius times the aspect, so the aspect stretches
//! the long side. The engine projects a placed decal along the negative of
//! its rotation's up axis, which the staging gives as `up` for the
//! generator to cast along. The bitmap's
//! width runs along the rotation's left (y) axis: Guardian's `water_04`
//! (512 by 128, aspect 4) as decal 235 lies along -y, its left axis, in
//! MCC; laid along world x it crossed the corridor instead.
//!
//! The shader's `blend_mode` says how the decal meets the surface. The
//! level's decal materials alpha blend or add, so multiplies are baked to
//! black with the darkening as alpha (as for Halo 2) and additive modes
//! go to the add material.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::bitmap::write_png;
use crate::h2::stage::sanitize;
use crate::h3::{bitmap, Cache, Group};
use crate::Error;

/// How a decal's blend mode is drawn: the gain of a baked multiply (0 for
/// none) and the CE framebuffer blend the generator reads (3 add, 0 alpha
/// blend).
fn blend(mode: &str) -> (f32, i32) {
    match mode {
        "multiply" => (1.0, 0),
        "double_multiply" => (2.0, 0),
        "additive" | "add_src_times_srcalpha" | "add_src_times_dstalpha" => (0.0, 3),
        _ => (0.0, 0),
    }
}

/// The left (y) axis of the rotation `q` (i, j, k, w).
fn left_axis(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x)]
}

/// The up (z) axis of the rotation `q` (i, j, k, w): the engine projects a
/// placed decal along its negative.
fn up_axis(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)]
}

/// Stage the scenario's decals' textures into `dir/textures` and return
/// the `decals` list.
pub fn stage(cache: &mut Cache, dir: &Path, notes: &mut Vec<String>) -> Result<Vec<Value>, Error> {
    // (decal system datum) -> the staged decal, read once per system.
    struct Kind {
        texture: String,
        radius: f32,
        aspect: f32,
        cull: f32,
        clamp: f32,
        blend_function: i32,
        mode: String,
        tag_path: String,
        same_material: bool,
    }
    let (placed, palette): (Vec<(i16, [f32; 3], f32, [f32; 4])>, Vec<Option<u32>>) = {
        let Some(scnr) = cache.first(Group::new(b"scnr")) else { return Ok(Vec::new()) };
        (
            scnr.root.block(0x348, 0x24).iter().map(|d| (d.i16(0), d.vec3(0x14), d.f32(0x20), [d.f32(4), d.f32(8), d.f32(12), d.f32(16)])).collect(),
            scnr.root.block(0x354, 0x10).iter().map(|p| p.tagref(0).map(|t| t.datum())).collect(),
        )
    };
    let mut kinds: BTreeMap<u32, Option<Kind>> = BTreeMap::new();
    let mut out = Vec::new();
    let mut unread = 0usize;
    for (index, pos, scale, q) in placed {
        let Some(&Some(decs)) = usize::try_from(index).ok().and_then(|i| palette.get(i)) else {
            unread += 1;
            continue;
        };
        if !kinds.contains_key(&decs) {
            let kind = read_kind(cache, decs, dir, notes);
            kinds.insert(decs, kind);
        }
        let Some(Some(k)) = kinds.get(&decs) else {
            unread += 1;
            continue;
        };
        let scale = if scale > 0.0 { scale } else { 1.0 };
        out.push(json!({
            "pos": pos,
            // The generator sizes the long side as twice the radius.
            "radius": k.radius * k.aspect.max(1.0) * scale,
            "aspect": if k.aspect > 0.0 { 1.0 / k.aspect } else { 1.0 },
            // The rotation's left axis, which the bitmap's width runs along.
            "left": left_axis(q),
            "up": up_axis(q),
            // Degrees: a surface whose normal is further than this from
            // `up` takes none of the decal.
            "cull_angle": k.cull,
            // Degrees: where the projection meets a surface more steeply
            // than this, the engine turns it about the edge it crossed
            // until it meets the surface at this angle.
            "clamp_angle": k.clamp,
            // The system's flag bit 5: the decal stays on surfaces of the
            // material it landed on.
            "same_material_only": k.same_material,
            "texture": k.texture,
            "tag_path": k.tag_path,
            "h3_blend_mode": k.mode.as_str(),
            "blend_function": k.blend_function,
        }));
    }
    if unread > 0 {
        notes.push(format!("{unread} decal(s) whose decal system or texture was not read"));
    }
    if !out.is_empty() {
        notes.push(format!("{} decal(s)", out.len()));
    }
    return Ok(out);

    fn read_kind(cache: &mut Cache, decs: u32, dir: &Path, notes: &mut Vec<String>) -> Option<Kind> {
        let (path, radius, aspect, cull, clamp, mode, bitm, image, same_material) = {
            let tag = cache.tag(decs)?;
            let first = tag.root.block(0x14, 0x74).get(0)?;
            let sh = bitmap::render_method(first.at(8), "decal", tag.name())?;
            let base = sh.texture("base_map")?;
            (
                tag.name().to_string(),
                first.f32(0x48).max(first.f32(0x4C)),
                first.f32(0x70),
                first.f32(0x64),
                first.f32(0x60),
                sh.option("blend_mode").unwrap_or("").to_string(),
                base.bitmap_datum?,
                base.image.max(0) as usize,
                tag.root.u32(0) & 0x20 != 0,
            )
        };
        let (gain, blend_function) = blend(&mode);
        let decoded = match bitmap::decode(cache, bitm, image) {
            Ok(d) => d,
            Err(e) => {
                notes.push(format!("decal {path}: {e}"));
                return None;
            }
        };
        let mut img = decoded.layers.into_iter().next()?;
        let bitmap_path = cache.tag(bitm).map(|t| t.name().to_string()).unwrap_or_default();
        let stem = sanitize(bitmap_path.rsplit('\\').next().unwrap_or(&bitmap_path));
        let name = if gain > 0.0 {
            for p in img.rgba.chunks_exact_mut(4) {
                let c = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0);
                // What the stain leaves of the surface's light, measured in
                // MCC, is the bitmap's value to the 1/2.2: a stain's core
                // of 0.05 leaves 0.23 of a wall's light and one of 0.49
                // leaves 0.73 of a floor's. Taken as it is stored, the
                // overlay drew every stain near black.
                let m = (gain * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2])).max(0.0).powf(1.0 / 2.2);
                let a = (1.0 - m).max(0.0) * p[3] as f32 / 255.0;
                p.copy_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
            }
            format!("{stem}__decal_mul{gain:.0}.png")
        } else {
            format!("{stem}__decal.png")
        };
        if let Err(e) = write_png(&dir.join("textures").join(&name), &img) {
            notes.push(format!("decal {path}: {e}"));
            return None;
        }
        Some(Kind {
            texture: name,
            radius,
            aspect: if aspect > 0.0 { aspect } else { 1.0 },
            cull,
            clamp,
            blend_function,
            mode,
            tag_path: path,
            same_material,
        })
    }
}
