//! Stage an MCC Halo 3 map for the conversion pipeline: the staging
//! directory the Halo 2 stager writes (`crate::h2::stage`), in the same
//! units, axes and JSON vocabulary, so every later step reads it unchanged.
//!
//! What is Halo 3's own is folded in here:
//!
//! - **Collision** comes from the BSP's collision resource, widened into
//!   the CE layout with instanced geometry baked onto the tail
//!   ([`super::collision`]).
//! - **Render geometry** comes from the lightmap BSP tag's buffers
//!   ([`super::geometry`]): clusters as stored, instances placed by their
//!   frames, one primitive per shader and lightmap page.
//! - **Materials** are built from the shader's named parameters
//!   ([`super::bitmap::shader`]): Halo 3 keeps the names, so no template
//!   table is needed.
//! - **Lighting**: the clusters take the constant term of the lightmap's
//!   spherical harmonic array (`h3_lightmap_0.png`, see `light_atlas`).
//!   Instance geometry, which the map lights per vertex, draws on one flat
//!   page of the atlas's mean (`h3_flat_light.png`); the directional terms
//!   are not converted.
//! - `manifest.json` says `"source": "halo3_mcc"`.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::bitmap::{write_dds, write_png, Image};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::h2::render::{normalize_skin, to_gltf, Gltf, Prim, WU_TO_M};
use crate::h2::stage::{game_material, sanitize, summary_materials, write_json, Summary};
use crate::h3::geometry::{Bsp, Mesh, Part};
use crate::h3::lighting::{self, InstanceLight};
use crate::h3::{bitmap, collision, decal, device, geometry, model, scenario, script, shader, sky, Cache, Group};
use crate::Error;

/// The page every surface is lit by until the lightmaps are converted, and
/// its brightness (CE's pages sit near 70%).
const FLAT_PAGE: &str = "h3_flat_light.png";
const FLAT_LIGHT: u8 = 176;
const PAGE_FLAT: usize = 0;
const PAGE_ATLAS: usize = 1;
const PAGE_VERTEX: usize = 2;

/// A shader as the staging describes it.
struct Material {
    key: String,
    class: &'static str,
    alpha_mode: &'static str,
    double_sided: bool,
    base: Option<String>,
    base_scale: [f32; 2],
    drawn: bool,
    summary: Value,
}

/// Staged textures by (bitmap datum, image): the PNG's name, or `None`
/// when it could not be decoded.
/// Staged copies too, by (bitmap datum, image, suffix).
#[derive(Default)]
struct Textures {
    done: BTreeMap<(u32, usize, String), Option<String>>,
    names: BTreeMap<String, u32>,
    cubes: BTreeMap<(u32, usize, String), Option<Vec<String>>>,
    /// The scenario sky's own light, for dynamic environment maps.
    sky: Option<sky::SkyLight>,
    /// The level's own cubemaps averaged into one cube (D3D face order),
    /// which dynamic environment maps take before the sky (`level_cube`).
    level_cube: Option<Vec<Vec<[f32; 3]>>>,
    sky_cubes: BTreeMap<String, Option<Vec<String>>>,
    level_cubes: BTreeMap<String, Option<(Vec<String>, f32)>>,
}

/// Faces of the averaged level cube, in pixels a side.
const LEVEL_CUBE: usize = 32;

/// The level's cubemaps averaged into one cube, in D3D face order.
///
/// Halo 3 bakes cubemaps at points through the level (a BSP's
/// `<scenario>_<bsp>_cubemaps` bitmap, one cube per image: Guardian has one
/// at 128 and 25 at 32) and hands `dynamic` environment maps the nearest
/// ones, so indoors a surface reflects the room around it. CE gives a
/// material one cube, so the level's cubes are averaged texel by texel
/// into one: a reflection of the level's own walls and light. The sky it
/// replaced made indoor bevels shine bright blue where MCC's are grey.
///
/// A texel's radiance is its colour (decoded from sRGB where the texture
/// is sRGB, as the sampler does) times its alpha times 256, as the game's
/// environment-mapping pixel shaders decode both cubes they blend:
/// the alpha is an intensity scale (Guardian's sits near 0.06, so the
/// colours as stored were some 15 times too dark and the Forerunner metal
/// lost the sheen MCC gives it). The faces hold that radiance, linear.
fn level_cube(cache: &mut Cache, sbsp_path: &str) -> Option<Vec<Vec<[f32; 3]>>> {
    let stem = sbsp_path.rsplit('\\').next().unwrap_or(sbsp_path);
    let dir = sbsp_path.rsplit_once('\\').map_or("", |(d, _)| d);
    let suffix = format!("_{stem}_cubemaps");
    let datum = cache
        .map
        .tags
        .iter()
        .find(|t| t.group == Group::new(b"bitm") && t.name.ends_with(&suffix) && t.name.rsplit_once('\\').map_or("", |(d, _)| d) == dir)?
        .datum;
    let mut sum = vec![[0.0f32; 3]; 6 * LEVEL_CUBE * LEVEL_CUBE];
    let mut count = 0usize;
    for image in 0..256 {
        let Ok(b) = bitmap::decode(cache, datum, image) else { break };
        if b.kind != 2 || b.layers.len() != 6 {
            continue;
        }
        // An sRGB texture (Guardian's are BC3 sRGB) is sampled through the
        // curve, so its colour is linear only once decoded; the alpha never
        // is. Read as linear, the cube stood three to seven times too bright
        // and the BSP's metal reflected about four times MCC's.
        let channel: Vec<f32> = (0..256u32)
            .map(|v| {
                let s = v as f32 / 255.0;
                if !b.srgb {
                    s
                } else if s <= 0.040_45 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            })
            .collect();
        for (k, &f) in CUBE_STORED_FOR_D3D.iter().enumerate() {
            let l = &b.layers[f];
            let (w, h) = (l.width as usize, l.height as usize);
            for y in 0..LEVEL_CUBE {
                for x in 0..LEVEL_CUBE {
                    // A box over the source texels this texel covers.
                    let (x0, x1) = (x * w / LEVEL_CUBE, ((x + 1) * w / LEVEL_CUBE).max(x * w / LEVEL_CUBE + 1));
                    let (y0, y1) = (y * h / LEVEL_CUBE, ((y + 1) * h / LEVEL_CUBE).max(y * h / LEVEL_CUBE + 1));
                    let mut c = [0.0f32; 3];
                    for sy in y0..y1.min(h) {
                        for sx in x0..x1.min(w) {
                            let px = &l.rgba[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4];
                            let scale = px[3] as f32 / 255.0 * CUBE_INTENSITY_RANGE;
                            for ch in 0..3 {
                                c[ch] += channel[px[ch] as usize] * scale;
                            }
                        }
                    }
                    let n = ((x1.min(w) - x0) * (y1.min(h) - y0)).max(1) as f32;
                    let s = &mut sum[(k * LEVEL_CUBE + y) * LEVEL_CUBE + x];
                    for ch in 0..3 {
                        s[ch] += c[ch] / n;
                    }
                }
            }
        }
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some(
        (0..6)
            .map(|k| sum[k * LEVEL_CUBE * LEVEL_CUBE..(k + 1) * LEVEL_CUBE * LEVEL_CUBE].iter().map(|c| c.map(|v| v / count as f32)).collect())
            .collect(),
    )
}

/// The range a level cubemap texel's alpha scales its colour over.
const CUBE_INTENSITY_RANGE: f32 = 256.0;

/// What a level cube's radiance is drawn at against the masters' lightmap
/// mask. Halo 3 weights a dynamic reflection by the baked light along it,
/// 0.4231 times the probe's constant term, which is 0.4231 / (pi x 0.2821)
/// of the irradiance that term gives; the masters weight it by the page,
/// which holds the irradiance times the exposure (lighting.rs).
pub(crate) const LEVEL_CUBE_LIGHT: f32 = 0.4231 / (std::f32::consts::PI * 0.282_095) / lighting::EXPOSURE;

/// Faces of a sky cube map, in pixels a side.
const SKY_CUBE: usize = 64;

/// The direction (Halo axes) through texel (u, v) in -1..1 of D3D cube face
/// `face` (+X, -X, +Y, -Y, +Z, -Z), v down the face.
fn cube_direction(face: usize, u: f32, v: f32) -> [f32; 3] {
    match face {
        0 => [1.0, -v, -u],
        1 => [-1.0, -v, u],
        2 => [u, 1.0, v],
        3 => [u, -1.0, -v],
        4 => [u, -v, 1.0],
        _ => [-u, -v, -1.0],
    }
}

/// MCC Halo 3 stores a cube's faces in the order MCC Halo 2 does (+X, +Y,
/// -X, -Y, +Z, -Z): the index of each D3D face (+X, -X, +Y, -Y, +Z, -Z).
/// Assumed from Halo 2, not yet checked on a Halo 3 cube.
const CUBE_STORED_FOR_D3D: [usize; 6] = [0, 2, 1, 3, 4, 5];

/// The bitmap curve Halo 3 calls linear: the texture holds linear light.
const CURVE_LINEAR: u8 = 3;

/// Whether a shader parameter is a colour (a base or detail map), as
/// against a bump, mask, blend or alpha map whose values are data.
fn colour_parameter(name: &str) -> bool {
    name.starts_with("base_map")
        || (name.starts_with("detail_map") && !name.contains("bump"))
        || matches!(name, "watercolor_texture" | "foam_texture" | "foam_texture_detail" | "spec_tint_map")
}

/// Colour stored as linear light, re-encoded with the sRGB curve the rest
/// of the pipeline (and CE's shaders) take every colour texture to have.
///
/// Halo 3 samples a linear-curve texture with no gamma decode and lights
/// with the value as it is. A detail map is then multiplied by 2^2.2, so
/// its "no change" is 0.218 stored linear (0.5 once encoded), which is
/// where these maps sit: Sandbox's stone_laminate_detail averages 0.224.
/// Read as sRGB and doubled, as CE's detail is, it darkened its surface to
/// about a fifth; a linear base map read as sRGB came out as dark.
fn encode_srgb(img: &mut Image) {
    let table: Vec<u8> = (0..256)
        .map(|v| {
            let l = v as f32 / 255.0;
            let s = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0).round().clamp(0.0, 255.0) as u8
        })
        .collect();
    for p in img.rgba.chunks_exact_mut(4) {
        for c in &mut p[..3] {
            *c = table[*c as usize];
        }
    }
}

/// Bitmap usages (the tag's first word) whose stored levels Halo 3 faded
/// to the bitmap's average as they shrink: 3 detail bump, 4 detail map.
/// Sandbox's stone_laminate_detail loses all its variation by the 16x16
/// level, where a box filter keeps about half. Unreal's own mips keep it,
/// so the detail's 22 cm repeat reads as a grid of dots at a distance.
const FADED_USAGES: [u32; 2] = [3, 4];

fn faded_levels(cache: &Cache, bitm: u32) -> bool {
    cache.tag(bitm).is_some_and(|t| FADED_USAGES.contains(&t.root.u32(0)))
}

/// Whether a staged copy's edit works texel by texel, so it can be made to
/// every level alike: none, a tint (`__t`) or a solid alpha.
fn per_texel(suffix: &str) -> bool {
    suffix.is_empty() || suffix.starts_with("__t") || suffix == "__a255"
}

/// The bitmap's first layer, as colour when `colour` says it is one.
fn decode_first(cache: &mut Cache, bitm: u32, image: usize, colour: bool) -> Result<(Image, bool), Error> {
    let curve = cache.tag(bitm).and_then(|t| bitmap::infos(&t).get(image).map(|i| i.curve));
    let decoded = bitmap::decode(cache, bitm, image)?;
    let encode = colour && curve == Some(CURVE_LINEAR) && !decoded.srgb;
    let mut img = decoded.layers.into_iter().next().ok_or_else(|| Error::Format("no image".into()))?;
    if encode {
        encode_srgb(&mut img);
    }
    Ok((img, encode))
}

impl Textures {
    /// The bitmap's first layer written as a PNG, changed by `f` when
    /// `suffix` is not empty (and named with it). As `colour`, a linear
    /// bitmap is written with the sRGB curve (and named `__srgb`).
    #[allow(clippy::too_many_arguments)]
    fn stage_mapped(
        &mut self,
        cache: &mut Cache,
        bitm: u32,
        image: usize,
        colour: bool,
        dir: &Path,
        notes: &mut Vec<String>,
        suffix: &str,
        f: &mut dyn FnMut(&mut Image),
    ) -> Option<String> {
        let key = (bitm, image, format!("{suffix}{}", if colour { "#colour" } else { "" }));
        if let Some(done) = self.done.get(&key) {
            return done.clone();
        }
        let path = cache.tag(bitm).map(|t| t.name().to_string()).unwrap_or_default();
        let result = decode_first(cache, bitm, image, colour).and_then(|(mut img, encoded)| {
            f(&mut img);
            let levels_too = per_texel(suffix) && faded_levels(cache, bitm);
            let suffix = if encoded { format!("__srgb{suffix}") } else { suffix.to_string() };
            let suffix = suffix.as_str();
            let stem = sanitize(path.rsplit('\\').next().unwrap_or(&path));
            let stem = if image == 0 { stem } else { format!("{stem}_{image}") };
            let mut name = format!("{stem}{suffix}.png");
            // Two bitmaps with one file name in different folders.
            if self.names.get(&name).is_some_and(|&other| other != bitm) {
                name = format!("{stem}_{:04x}{suffix}.png", bitm & 0xFFFF);
            }
            write_png(&dir.join("textures").join(&name), &img)?;
            if levels_too {
                // The import takes a DDS beside the PNG, mips and all.
                let mut levels = bitmap::decode_levels(cache, bitm, image)?;
                for l in &mut levels {
                    if encoded {
                        encode_srgb(l);
                    }
                    f(l);
                }
                if levels.len() > 1 {
                    write_dds(&dir.join("textures").join(name.replace(".png", ".dds")), &levels)?;
                }
            }
            self.names.insert(name.clone(), bitm);
            Ok(name)
        });
        let out = match result {
            Ok(name) => Some(name),
            Err(e) => {
                notes.push(format!("bitmap {path}: {e}"));
                None
            }
        };
        self.done.insert(key, out.clone());
        out
    }
}

/// The shader conversion's view of the stager.
struct Staging<'a> {
    cache: &'a mut Cache,
    tex: &'a mut Textures,
    dir: &'a Path,
    notes: &'a mut Vec<String>,
}

impl shader::Stager for Staging<'_> {
    fn texture(&mut self, t: &bitmap::ShaderTexture) -> Option<String> {
        self.mapped(t, "", &mut |_| {})
    }
    fn mapped(&mut self, t: &bitmap::ShaderTexture, suffix: &str, f: &mut dyn FnMut(&mut Image)) -> Option<String> {
        let colour = colour_parameter(&t.name);
        self.tex.stage_mapped(self.cache, t.bitmap_datum?, t.image.max(0) as usize, colour, self.dir, self.notes, suffix, f)
    }
    fn pixels(&mut self, t: &bitmap::ShaderTexture) -> Option<Image> {
        decode_first(self.cache, t.bitmap_datum?, t.image.max(0) as usize, colour_parameter(&t.name)).ok().map(|(img, _)| img)
    }
    fn cube(&mut self, t: &bitmap::ShaderTexture, gain: [f32; 3]) -> Option<Vec<String>> {
        let (bitm, image) = (t.bitmap_datum?, t.image.max(0) as usize);
        let suffix = format!("{:03}{:03}{:03}", (gain[0] * 100.0) as u32, (gain[1] * 100.0) as u32, (gain[2] * 100.0) as u32);
        let key = (bitm, image, suffix.clone());
        if let Some(done) = self.tex.cubes.get(&key) {
            return done.clone();
        }
        let result = bitmap::decode(self.cache, bitm, image).and_then(|decoded| {
            if decoded.kind != 2 || decoded.layers.len() != 6 {
                return Err(Error::Format(format!("{} is not a cube map", t.bitmap)));
            }
            let stem = format!("{}__c{suffix}", sanitize(t.bitmap.rsplit('\\').next().unwrap_or(&t.bitmap)));
            let mut names = Vec::new();
            for (k, &f) in CUBE_STORED_FOR_D3D.iter().enumerate() {
                let mut face = decoded.layers[f].clone();
                for p in face.rgba.chunks_exact_mut(4) {
                    for (c, g) in p[..3].iter_mut().zip(gain) {
                        *c = (*c as f32 * g).round().min(255.0) as u8;
                    }
                }
                let name = format!("{stem}__face{k}.png");
                write_png(&self.dir.join("textures").join(&name), &face)?;
                names.push(name);
            }
            Ok(names)
        });
        let out = match result {
            Ok(n) => Some(n),
            Err(e) => {
                self.notes.push(format!("cube {}: {e}", t.bitmap));
                None
            }
        };
        self.tex.cubes.insert(key, out.clone());
        out
    }
    fn level_cube(&mut self, gain: [f32; 3]) -> Option<(Vec<String>, f32)> {
        let faces = self.tex.level_cube.as_ref()?;
        let suffix = format!("{:03}{:03}{:03}", (gain[0] * 100.0) as u32, (gain[1] * 100.0) as u32, (gain[2] * 100.0) as u32);
        if let Some(done) = self.tex.level_cubes.get(&suffix) {
            return done.clone();
        }
        // Radiance times the gain (linear) in the display terms the masters
        // read a cube in, over its 95th percentile so the cube keeps its
        // detail below white; that is the brightness it is drawn at (the
        // masters saturate only after it).
        let shown: Vec<Vec<[f32; 3]>> = faces
            .iter()
            .map(|f| f.iter().map(|c| [0, 1, 2].map(|ch| (c[ch] * gain[ch] * LEVEL_CUBE_LIGHT).max(0.0).powf(1.0 / 2.2))).collect())
            .collect();
        let mut all: Vec<f32> = shown.iter().flatten().flat_map(|c| c.iter().copied()).collect();
        all.sort_by(|a, b| a.total_cmp(b));
        let brightness = all.get(all.len() * 95 / 100).copied().unwrap_or(1.0).max(1.0);
        let mut names = Vec::new();
        for (k, face) in shown.iter().enumerate() {
            let img = Image {
                width: LEVEL_CUBE as u32,
                height: LEVEL_CUBE as u32,
                rgba: face
                    .iter()
                    .flat_map(|c| c.map(|v| ((v / brightness).clamp(0.0, 1.0) * 255.0).round() as u8).into_iter().chain([255]))
                    .collect(),
            };
            let name = format!("h3_level_cube__c{suffix}__face{k}.png");
            if write_png(&self.dir.join("textures").join(&name), &img).is_err() {
                self.tex.level_cubes.insert(suffix, None);
                return None;
            }
            names.push(name);
        }
        let out = Some((names, brightness));
        self.tex.level_cubes.insert(suffix, out.clone());
        out
    }

    fn sky_cube(&mut self, gain: [f32; 3]) -> Option<Vec<String>> {
        let suffix = format!("{:03}{:03}{:03}", (gain[0] * 100.0) as u32, (gain[1] * 100.0) as u32, (gain[2] * 100.0) as u32);
        if let Some(done) = self.tex.sky_cubes.get(&suffix) {
            return done.clone();
        }
        let light = self.tex.sky.as_ref()?;
        let mut names = Vec::new();
        for face in 0..6 {
            let mut img = Image { width: SKY_CUBE as u32, height: SKY_CUBE as u32, rgba: vec![255; SKY_CUBE * SKY_CUBE * 4] };
            for (i, px) in img.rgba.chunks_exact_mut(4).enumerate() {
                let u = ((i % SKY_CUBE) as f32 + 0.5) / SKY_CUBE as f32 * 2.0 - 1.0;
                let v = ((i / SKY_CUBE) as f32 + 0.5) / SKY_CUBE as f32 * 2.0 - 1.0;
                // On the dome's scale (sky_material), then tinted.
                let shown = lighting::page_value(light.radiance(cube_direction(face, u, v)).map(|c| c * std::f32::consts::PI));
                for k in 0..3 {
                    px[k] = (shown[k] as f32 * gain[k]).round().min(255.0) as u8;
                }
            }
            let name = format!("h3_sky_cube__c{suffix}__face{face}.png");
            if write_png(&self.dir.join("textures").join(&name), &img).is_err() {
                self.tex.sky_cubes.insert(suffix, None);
                return None;
            }
            names.push(name);
        }
        self.tex.sky_cubes.insert(suffix, Some(names.clone()));
        Some(names)
    }
    fn solid(&mut self, rgba: [u8; 4]) -> Option<String> {
        let name = format!("h3_solid_{:02x}{:02x}{:02x}{:02x}.png", rgba[0], rgba[1], rgba[2], rgba[3]);
        let img = Image { width: 4, height: 4, rgba: rgba.repeat(16) };
        write_png(&self.dir.join("textures").join(&name), &img).ok()?;
        Some(name)
    }
}

fn material(cache: &mut Cache, shader: Option<u32>, dir: &Path, tex: &mut Textures, notes: &mut Vec<String>, is_sky: bool) -> Material {
    let missing = || Material {
        key: "halo_shader_missing".into(),
        class: "shad",
        alpha_mode: "OPAQUE",
        double_sided: true,
        base: None,
        base_scale: [1.0, 1.0],
        drawn: true,
        summary: json!({"tag_path": "", "shader_class": "shad", "shader_type": 0, "shader_flags": 0,
                        "base_map": Value::Null, "detail": {}, "bump": {}, "self_illum": {}, "specular": {}}),
    };
    let Some(datum) = shader else { return missing() };
    let Some(tag) = cache.tag(datum) else { return missing() };
    let path = tag.name().to_string();
    let group = tag.group().name();
    let key = sanitize(path.rsplit('\\').next().unwrap_or(&path));
    let Some(sh) = bitmap::shader(cache, &tag) else {
        notes.push(format!("shader {path} ({group}): parameters not read"));
        return Material { key, summary: json!({"tag_path": path, "shader_class": "shad", "h3_group": group, "shader_type": 0,
            "shader_flags": 0, "base_map": Value::Null, "detail": {}, "bump": {}, "self_illum": {}, "specular": {}}), ..missing() };
    };
    // The class, maps and summary by the render method's own fields
    // (super::shader).
    let c = shader::convert_with_sky(&sh, &mut Staging { cache, tex, dir, notes }, is_sky);
    notes.extend(c.notes);
    Material {
        key,
        class: c.class,
        alpha_mode: c.alpha_mode,
        double_sided: c.double_sided,
        base: c.base,
        base_scale: c.base_scale,
        drawn: c.drawn,
        summary: c.summary,
    }
}

/// A frame placing mesh-space geometry in the world.
#[derive(Clone, Copy)]
struct Frame {
    scale: f32,
    axes: [[f32; 3]; 3],
    origin: [f32; 3],
}

impl Frame {
    const IDENTITY: Frame = Frame { scale: 1.0, axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: [0.0; 3] };
    fn point(&self, v: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|k| self.origin[k] + self.scale * (v[0] * self.axes[0][k] + v[1] * self.axes[1][k] + v[2] * self.axes[2][k]))
    }
    fn dir(&self, v: [f32; 3]) -> [f32; 3] {
        let d: [f32; 3] = std::array::from_fn(|k| v[0] * self.axes[0][k] + v[1] * self.axes[1][k] + v[2] * self.axes[2][k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if l < 1e-12 { [0.0, 0.0, 1.0] } else { [d[0] / l, d[1] / l, d[2] / l] }
    }
}

/// Where a part's triangles take their lightmap coordinates from.
enum Uv1<'a> {
    /// One place on the page (the flat page).
    Flat,
    /// One coordinate per vertex of the mesh.
    PerVertex(&'a [[f32; 2]]),
    /// One coordinate per vertex into the light's atlas, which also gives
    /// each vertex the light its bump map turns against (`_INCIDENT`).
    Atlas(&'a [[f32; 2]], &'a lighting::Light),
    /// Each triangle's own three, from a per-vertex light page (vertices
    /// are then not shared between triangles), with each corner's bump
    /// light (`incident`).
    PerTriangle(&'a mut dyn FnMut([u32; 3]) -> ([[f32; 2]; 3], [[f32; 3]; 3])),
}

/// The direction the baked light mostly comes from (towards it), its length
/// the directional share of the light (`lighting::bump_light`'s weight), in
/// Halo axes. The material leans it to within `lighting::BUMP_TILT` of the
/// normal for the bump term (`incident_raw`, the masters' `IncidentRaw`)
/// and aims the specular lobe along it as it is: Halo 3's analytical
/// specular takes the dominant light's own direction. Leaned before
/// staging, the lobe could only light a face seen nearly head-on, and
/// Guardian's metal lacked MCC's broad sheen.
fn incident(sh: &lighting::Sh, n: [f32; 3]) -> [f32; 3] {
    let (_, w, _) = lighting::bump_light(sh, n);
    lighting::dominant(sh).map(|v| v * w)
}

/// Where a vertex's bump light comes from.
#[derive(Clone, Copy)]
enum Light<'a> {
    None,
    /// The atlas's coefficients at its lightmap coordinate.
    Atlas(&'a lighting::Light),
    /// Already worked out (`incident`, Halo axes).
    Given([f32; 3]),
}

/// How far a chicago overlay is lifted off the face under it, world units
/// (about 6 mm).
const OVERLAY_LIFT: f32 = 0.002;

/// Lift a render model's chicago overlay (a strip drawn over the model's
/// own faces) a little along its normals. Halo 3 draws transparents with a
/// depth bias, so an overlay modelled flush with its face, or tilted a
/// millimetre behind it at one edge (Sandbox's block glyph strips), still
/// covers the face; ours have no bias, so such an edge would be cut off or
/// flicker. Other surfaces stay where they are.
fn lift_overlay(sh: &Material, prim: &mut Prim) {
    if sh.class != "schi" {
        return;
    }
    let d = OVERLAY_LIFT * WU_TO_M;
    for (p, n) in prim.positions.iter_mut().zip(&prim.normals) {
        for k in 0..3 {
            p[k] += n[k] * d;
        }
    }
}

/// Add a part's triangles to a primitive, in glTF space.
fn add_part(prim: &mut Prim, mesh: &Mesh, part: &Part, frame: Frame, base_scale: [f32; 2], mut uv1: Uv1<'_>, joint_count: usize) {
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    let push = |prim: &mut Prim, i: u32, lm: [f32; 2], light: Light<'_>| -> u32 {
        let next = prim.positions.len() as u32;
        let v = &mesh.vertices[i as usize];
        let (n, tg, b) = (frame.dir(v.normal), frame.dir(v.tangent), frame.dir(v.binormal));
        let c = [n[1] * tg[2] - n[2] * tg[1], n[2] * tg[0] - n[0] * tg[2], n[0] * tg[1] - n[1] * tg[0]];
        let w = if c[0] * b[0] + c[1] * b[1] + c[2] * b[2] < 0.0 { -1.0 } else { 1.0 };
        let p = to_gltf(frame.point(v.position));
        prim.positions.push([p[0] * WU_TO_M, p[1] * WU_TO_M, p[2] * WU_TO_M]);
        prim.normals.push(to_gltf(n));
        let tg = to_gltf(tg);
        prim.tangents.push([tg[0], tg[1], tg[2], w]);
        prim.uv0.push([v.uv[0] * base_scale[0], v.uv[1] * base_scale[1]]);
        prim.uv1.push(lm);
        // The bump's light; none where the light is unknown.
        let inc = match light {
            Light::Atlas(l) => l.at(lm).map_or([0.0; 3], |sh| incident(sh, n)),
            Light::Given(inc) => inc,
            Light::None => [0.0; 3],
        };
        prim.incident.push(to_gltf(inc));
        prim.order.push(i);
        // The node the vertex hangs on (`_NODE`, for a moving machine's
        // parts): a skinned vertex's first node, a rigid mesh's own node.
        let node = match mesh.skin.get(i as usize) {
            Some((nodes, _)) => nodes[0],
            None if mesh.vertex_type == 1 && mesh.node != 255 => mesh.node,
            None => 0,
        };
        prim.node.push([node as f32]);
        if joint_count > 0 {
            let (raw_j, raw_w) = mesh
                .skin
                .get(i as usize)
                .copied()
                .unwrap_or(([node, 0, 0, 0], [255, 0, 0, 0]));
            let (nj, nw) = normalize_skin(raw_j, raw_w, joint_count);
            prim.joints.push(nj);
            prim.weights.push(nw);
        }
        next
    };
    for t in mesh.triangles(part) {
        match &mut uv1 {
            Uv1::PerTriangle(f) => {
                let (lm, inc) = f(t);
                for (k, &i) in t.iter().enumerate() {
                    let out = push(prim, i, lm[k], Light::Given(inc[k]));
                    prim.indices.push(out);
                }
            }
            Uv1::Flat | Uv1::PerVertex(_) | Uv1::Atlas(..) => {
                for i in t {
                    let (lm, light) = match &uv1 {
                        Uv1::PerVertex(uv) => (uv.get(i as usize).copied().unwrap_or([0.5, 0.5]), Light::None),
                        Uv1::Atlas(uv, light) => (uv.get(i as usize).copied().unwrap_or([0.5, 0.5]), Light::Atlas(light)),
                        _ => ([0.5, 0.5], Light::None),
                    };
                    let out = match remap.get(&i) {
                        Some(&o) => o,
                        None => {
                            let o = push(prim, i, lm, light);
                            remap.insert(i, o);
                            o
                        }
                    };
                    prim.indices.push(out);
                }
            }
        }
    }
}

/// Write `bsp/bsp_0.gltf` and `bsp/instances.json`; the manifest fields.
///
/// Lighting (see [`lighting`]): the clusters and the instances the atlas
/// lights draw on the atlas page (`h3_lightmap_0.png`), baked from the
/// coefficients for each surface's own normal; the instances lit per
/// vertex on a page of per-triangle cells (`h3_vertex_light.png`); anything
/// else on a flat page of the baked mean (`h3_flat_light.png`).
fn stage_render(
    cache: &mut Cache,
    bsp_idx: usize,
    bsp: &Bsp,
    lightmap: Option<u32>,
    dir: &Path,
    table: &mut Shaders,
    notes: &mut Vec<String>,
) -> Result<Value, Error> {
    let atlas_page = format!("h3_lightmap_{bsp_idx}.png");
    let atlas_probes = format!("h3_lightmap_{bsp_idx}.probes");
    let dominant_page_name = format!("h3_dominant_{bsp_idx}.png");
    let intensity_page_name = format!("h3_intensity_{bsp_idx}.png");
    let vertex_page = if bsp_idx == 0 {
        "h3_vertex_light.png".to_string()
    } else {
        format!("h3_vertex_light_{bsp_idx}.png")
    };
    let vertex_dominant_page = if bsp_idx == 0 {
        "h3_vertex_dominant.png".to_string()
    } else {
        format!("h3_vertex_dominant_{bsp_idx}.png")
    };
    let vertex_intensity_page = if bsp_idx == 0 {
        "h3_vertex_intensity.png".to_string()
    } else {
        format!("h3_vertex_intensity_{bsp_idx}.png")
    };
    let light = match lightmap.map(|l| lighting::read(cache, l)) {
        Some(Ok(l)) => {
            notes.extend(l.notes.iter().cloned());
            Some(l)
        }
        Some(Err(e)) => {
            notes.push(format!("the lightmap did not read: {e}"));
            None
        }
        None => None,
    };
    let slots: Vec<usize> = bsp.materials.iter().map(|&d| table.slot(cache, d, dir, notes)).collect();
    let shaders = &table.list;
    let drawn_parts = |mesh: &Mesh| -> Vec<(Part, usize)> {
        mesh.parts
            .iter()
            .filter(|p| p.is_drawn())
            .filter_map(|p| usize::try_from(p.material).ok().and_then(|m| slots.get(m)).map(|&s| (*p, s)))
            .filter(|&(_, s)| shaders[s].drawn)
            .collect()
    };

    // How each instance is lit, and the pages' sizes.
    let has_atlas = light.as_ref().is_some_and(|l| l.width > 0);
    let mut how: Vec<usize> = Vec::with_capacity(bsp.instances.len());
    let mut vertex_triangles = 0usize;
    for (i, inst) in bsp.instances.iter().enumerate() {
        let Some(mesh) = bsp.meshes.get(inst.mesh) else {
            how.push(PAGE_FLAT);
            continue;
        };
        let page = match light.as_ref().and_then(|l| l.instances.get(i)) {
            Some(InstanceLight::Vertices(v)) if v.len() == mesh.vertices.len() => PAGE_VERTEX,
            Some(InstanceLight::Atlas(Some(uv))) if has_atlas && uv.len() == mesh.vertices.len() => PAGE_ATLAS,
            _ => PAGE_FLAT,
        };
        if page == PAGE_VERTEX {
            vertex_triangles += drawn_parts(mesh).iter().map(|(p, _)| mesh.triangles(p).len()).sum::<usize>();
        }
        how.push(page);
    }
    // The atlas's probes as they are, for what stands on the level: Halo 3
    // lights a placed object with the whole probe of the surface under it,
    // not that surface's own irradiance (tools/level/merge_ce_scene.py
    // `h3_object_lighting`). Two u32 (width, height), then per texel the
    // five RGB triples of `lighting::Sh` as f32, NaN where the atlas is
    // unused.
    if let Some(l) = light.as_ref().filter(|_| has_atlas) {
        let mut bytes = Vec::with_capacity(8 + l.texels.len() * 60);
        bytes.extend((l.width as u32).to_le_bytes());
        bytes.extend((l.height as u32).to_le_bytes());
        for texel in &l.texels {
            for k in 0..15 {
                bytes.extend(texel.map_or(f32::NAN, |sh| sh[k / 3][k % 3]).to_le_bytes());
            }
        }
        let path = dir.join(&atlas_probes);
        std::fs::write(&path, bytes).map_err(|e| Error::Io(path.clone(), e))?;
    }
    // The simple lights the placed objects carry, added to the pages'
    // light where they fall (crate::h3::dynamic_light).
    let lamps = crate::h3::dynamic_light::placed(cache);
    if !lamps.is_empty() {
        notes.push(format!("{} simple light(s) on placed objects, added to the light pages", lamps.len()));
    }
    let mut atlas = light.as_ref().filter(|_| has_atlas).map(|l| lighting::AtlasPage::new(l, &lamps));
    let mut vpage = (vertex_triangles > 0).then(|| lighting::VertexPage::new(vertex_triangles));

    let mut order: Vec<(usize, usize)> = Vec::new();
    let mut prims: BTreeMap<(usize, usize), Prim> = BTreeMap::new();
    let mut counts = [0usize; 3];
    for &m in &bsp.clusters {
        let Some(mesh) = bsp.meshes.get(m) else { continue };
        let page = if has_atlas && mesh.lightmap_uv.len() == mesh.vertices.len() && !mesh.vertices.is_empty() { PAGE_ATLAS } else { PAGE_FLAT };
        counts[page] += 1;
        for (part, s) in drawn_parts(mesh) {
            if let (PAGE_ATLAS, Some(a)) = (page, atlas.as_mut()) {
                for t in mesh.triangles(&part) {
                    a.triangle(
                        t.map(|i| mesh.lightmap_uv[i as usize]),
                        t.map(|i| mesh.vertices[i as usize].normal),
                        t.map(|i| mesh.vertices[i as usize].position),
                    );
                }
            }
            if !prims.contains_key(&(s, page)) {
                order.push((s, page));
            }
            let uv1 = match (page, light.as_ref()) {
                (PAGE_ATLAS, Some(l)) => Uv1::Atlas(&mesh.lightmap_uv, l),
                (PAGE_ATLAS, None) => Uv1::PerVertex(&mesh.lightmap_uv),
                _ => Uv1::Flat,
            };
            add_part(prims.entry((s, page)).or_default(), mesh, &part, Frame::IDENTITY, shaders[s].base_scale, uv1, 0);
        }
    }
    let mut placed = Vec::new();
    for (i, inst) in bsp.instances.iter().enumerate() {
        let Some(mesh) = bsp.meshes.get(inst.mesh).filter(|m| !m.vertices.is_empty()) else { continue };
        let frame = Frame { scale: inst.scale, axes: inst.axes, origin: inst.origin };
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &mesh.vertices {
            let p = frame.point(v.position);
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let parts = drawn_parts(mesh);
        let mut names: Vec<&str> = parts.iter().map(|&(_, s)| shaders[s].key.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        placed.push(json!({
            "index": i, "name": inst.name, "definition": inst.mesh,
            "scale": inst.scale, "forward": inst.axes[0], "left": inst.axes[1], "up": inst.axes[2],
            "pos": inst.origin, "min": lo, "max": hi, "shaders": names,
        }));
        let page = how[i];
        counts[page] += 1;
        let inst_light = light.as_ref().and_then(|l| l.instances.get(i));
        for (part, s) in parts {
            if !prims.contains_key(&(s, page)) {
                order.push((s, page));
            }
            let prim = prims.entry((s, page)).or_default();
            match (page, inst_light) {
                (PAGE_ATLAS, Some(InstanceLight::Atlas(Some(uv)))) => {
                    if let Some(a) = atlas.as_mut() {
                        for t in mesh.triangles(&part) {
                            a.triangle(
                                t.map(|i| uv[i as usize]),
                                t.map(|i| frame.dir(mesh.vertices[i as usize].normal)),
                                t.map(|i| frame.point(mesh.vertices[i as usize].position)),
                            );
                        }
                    }
                    let uv1 = match light.as_ref() {
                        Some(l) => Uv1::Atlas(uv, l),
                        None => Uv1::PerVertex(uv),
                    };
                    add_part(prim, mesh, &part, frame, shaders[s].base_scale, uv1, 0);
                }
                (PAGE_VERTEX, Some(InstanceLight::Vertices(sh))) => {
                    let page = vpage.as_mut().expect("counted above");
                    let mut cell = |t: [u32; 3]| {
                        let n = t.map(|i| frame.dir(mesh.vertices[i as usize].normal));
                        let sh = t.map(|i| &sh[i as usize]);
                        let at = t.map(|i| frame.point(mesh.vertices[i as usize].position));
                        let lm = page.triangle(sh, n, at, &lamps);
                        (lm, std::array::from_fn(|k| incident(sh[k], n[k])))
                    };
                    add_part(prim, mesh, &part, frame, shaders[s].base_scale, Uv1::PerTriangle(&mut cell), 0);
                }
                _ => add_part(prim, mesh, &part, frame, shaders[s].base_scale, Uv1::Flat, 0),
            }
        }
    }
    let inst_name = if bsp_idx == 0 {
        "instances.json".to_string()
    } else {
        format!("instances_{bsp_idx}.json")
    };
    let listing = dir.join("bsp").join(inst_name);
    let text = serde_json::to_string(&json!({"units": "halo_wu", "instances": placed})).unwrap_or_default();
    std::fs::write(&listing, text).map_err(|e| Error::Io(listing.clone(), e))?;

    // The pages. The flat one takes the atlas's mean light, so what it
    // lights sits with the rest.
    let flat_page_name = if bsp_idx == 0 {
        FLAT_PAGE.to_string()
    } else {
        format!("h3_flat_light_{bsp_idx}.png")
    };
    let mut pages = vec![flat_page_name.clone(), atlas_page.clone(), vertex_page.clone()];
    let mut level = [FLAT_LIGHT; 3];
    let mut dominant_page: Option<&str> = None;
    if let Some(a) = atlas {
        let (dw, dh, drgba) = a.dominant_page();
        write_png(&dir.join("textures").join(&dominant_page_name), &Image { width: dw, height: dh, rgba: drgba })?;
        let (iw, ih, irgba) = a.intensity_page();
        write_png(&dir.join("textures").join(&intensity_page_name), &Image { width: iw, height: ih, rgba: irgba })?;
        dominant_page = Some(dominant_page_name.as_str());
        let (w, h, rgba, mean) = a.finish();
        // Flat surfaces are drawn from the page as it stands (no exact
        // split, nothing divided out), so their page keeps `page_value`.
        level = lighting::page_value(mean);
        write_png(&dir.join("textures").join(&atlas_page), &Image { width: w, height: h, rgba })?;
    } else {
        pages[PAGE_ATLAS] = flat_page_name.clone();
    }
    if let Some(v) = &vpage {
        let (w, h) = (v.width as u32, v.height as u32);
        let p = v.finish();
        write_png(&dir.join("textures").join(&vertex_page), &Image { width: w, height: h, rgba: p.light })?;
        write_png(&dir.join("textures").join(&vertex_dominant_page), &Image { width: w, height: h, rgba: p.dominant })?;
        write_png(&dir.join("textures").join(&vertex_intensity_page), &Image { width: w, height: h, rgba: p.intensity })?;
    } else {
        pages[PAGE_VERTEX] = flat_page_name.clone();
    }
    let flat = Image { width: 4, height: 4, rgba: [level[0], level[1], level[2], 255].repeat(16) };
    write_png(&dir.join("textures").join(&flat_page_name), &flat)?;
    notes.push(format!(
        "lighting: {} cluster(s) and atlas-lit instance(s) on {atlas_page}, {} instance(s) lit per vertex on {vertex_page} ({vertex_triangles} triangles), {} on {flat_page_name}",
        counts[PAGE_ATLAS], counts[PAGE_VERTEX], counts[PAGE_FLAT]
    ));

    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    for &(s, page) in &order {
        let p = &prims[&(s, page)];
        let sh = &shaders[s];
        let extras = json!({"halo": {
            "tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key,
            "lightmap_index": page, "lightmap_texture": pages[page],
            "incident_raw": page != PAGE_FLAT,
            // What a master that reads the page raw multiplies it by to undo
            // the headroom (`lighting::PAGE_HEADROOM`); the exact split
            // divides it out itself.
            "lightmap_gain": if page == PAGE_FLAT { 1.0 } else { 1.0 / lighting::PAGE_HEADROOM },
            "dominant_texture": match page {
                PAGE_ATLAS => dominant_page,
                PAGE_VERTEX if vpage.is_some() => Some(vertex_dominant_page.as_str()),
                _ => None,
            },
            "intensity_texture": match page {
                PAGE_ATLAS => dominant_page.map(|_| intensity_page_name.as_str()),
                PAGE_VERTEX if vpage.is_some() => Some(vertex_intensity_page.as_str()),
                _ => None,
            },
        }});
        let m = gltf.material(&format!("{}__lm{page}", sh.key), sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        vertices += p.positions.len();
        triangles += p.indices.len() / 3;
        primitives.push(gltf.primitive(p, m));
    }
    let stem = format!("bsp_{bsp_idx}");
    gltf.write(&dir.join("bsp"), &stem, primitives)?;
    pages.sort();
    pages.dedup();
    Ok(json!({"surfaces": order.len(), "vertices": vertices, "triangles": triangles, "lightmap_pages": pages}))
}

/// Every shader staged so far, one material per distinct shader tag, shared
/// by the BSP and the models so `materials.json` lists them all.
#[derive(Default)]
struct Shaders {
    tex: Textures,
    index: BTreeMap<Option<u32>, usize>,
    sky_index: BTreeMap<Option<u32>, usize>,
    list: Vec<Material>,
}

impl Shaders {
    fn slot(&mut self, cache: &mut Cache, shader: Option<u32>, dir: &Path, notes: &mut Vec<String>) -> usize {
        if let Some(&i) = self.index.get(&shader) {
            return i;
        }
        let m = material(cache, shader, dir, &mut self.tex, notes, false);
        self.list.push(m);
        self.index.insert(shader, self.list.len() - 1);
        self.list.len() - 1
    }

    fn slot_sky(&mut self, cache: &mut Cache, shader: Option<u32>, dir: &Path, notes: &mut Vec<String>) -> usize {
        if let Some(&i) = self.sky_index.get(&shader) {
            return i;
        }
        let m = material(cache, shader, dir, &mut self.tex, notes, true);
        self.list.push(m);
        self.sky_index.insert(shader, self.list.len() - 1);
        self.list.len() - 1
    }
}

/// Write a render model as `models/<object>[_x<scale>]__<class>.gltf` (glTF
/// metres, the object's own origin), its meshes in their rest pose, a
/// primitive per shader; its relative path, or `None` when nothing is
/// drawn. Placed objects take no lightmap of their own:
/// tools/level/merge_ce_scene.py lights them from the BSP under them.
#[allow(clippy::too_many_arguments)]
#[derive(Clone)]
struct StagedModelInfo {
    gltf: String,
    skeletal: bool,
    has_rigid_node_skin: bool,
    has_per_mesh_node_map: bool,
}

fn stage_model(
    cache: &mut Cache,
    table: &mut Shaders,
    mode: u32,
    object: &str,
    class: &str,
    scale: f32,
    dir: &Path,
    notes: &mut Vec<String>,
) -> Result<Option<StagedModelInfo>, Error> {
    let rel = format!("models/{}{}__{class}.gltf", sanitize(object), crate::h2::stage::scale_suffix(scale));
    let model = match model::read(cache, mode) {
        Ok(m) => m,
        Err(e) => {
            notes.push(format!("{object}: its render model not read: {e}"));
            return Ok(None);
        }
    };
    for n in model.notes.iter().take(3) {
        notes.push(format!("{object}: {n}"));
    }
    let slots: Vec<usize> = model
        .materials
        .iter()
        .map(|&d| if class == "sky" { table.slot_sky(cache, d, dir, notes) } else { table.slot(cache, d, dir, notes) })
        .collect();
    let joint_count = if class == "sky" { 0 } else { model.nodes.len() };
    let clips = if joint_count > 0 {
        device::decode_object_clips(cache, object, class, &model.nodes, 8)
    } else {
        Vec::new()
    };
    let shaders = &table.list;
    let has_per_mesh_node_map = model.per_mesh_node_map.iter().any(|m| !m.is_empty());
    let mut order: Vec<usize> = Vec::new();
    let mut prims: BTreeMap<usize, Prim> = BTreeMap::new();
    let mut has_skin_data = false;
    let mut used_rigid_node_skin = false;
    for piece in &model.pieces {
        let Some(mesh) = model.meshes.get(piece.mesh).filter(|m| !m.vertices.is_empty()) else { continue };
        if mesh.skin.is_empty() && mesh.vertex_type == 1 && mesh.node != 255 && joint_count > 1 {
            used_rigid_node_skin = true;
        }
        if !mesh.skin.is_empty() || (mesh.vertex_type == 1 && mesh.node != 255 && joint_count > 1) {
            has_skin_data = true;
        }
        let (r, t) = piece.pose;
        let frame = Frame {
            scale,
            axes: std::array::from_fn(|j| std::array::from_fn(|k| r[k][j])),
            origin: std::array::from_fn(|k| t[k] * scale),
        };
        for part in mesh.parts.iter().filter(|p| p.is_drawn()) {
            let Some(&s) = usize::try_from(part.material).ok().and_then(|m| slots.get(m)) else { continue };
            if !shaders[s].drawn {
                continue;
            }
            if !prims.contains_key(&s) {
                order.push(s);
            }
            add_part(prims.entry(s).or_default(), mesh, part, frame, shaders[s].base_scale, Uv1::Flat, joint_count);
        }
    }
    order.retain(|s| !prims[s].indices.is_empty());
    if order.is_empty() {
        return Ok(None);
    }
    let emit_skin = joint_count > 0 && (has_skin_data || !clips.is_empty());
    if !emit_skin {
        for p in prims.values_mut() {
            p.joints.clear();
            p.weights.clear();
        }
    }
    // A sky is lit by its own light (crate::h3::sky): each surface's
    // material is a copy coloured by it.
    let mut own: BTreeMap<usize, Material> = BTreeMap::new();
    if class == "sky" {
        if let Some(light) = cache.tag(mode).and_then(|t| sky::SkyLight::read(t.root)) {
            let stem = sanitize(object.rsplit('\\').next().unwrap_or(object));
            for s in &order {
                let Some(prim) = prims.get_mut(s) else { continue };
                if let Some(m) = sky_material(&light, &shaders[*s], prim, &stem, dir, notes) {
                    own.insert(*s, m);
                }
            }
        }
    }
    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();
    for s in &order {
        let sh = own.get(s).unwrap_or(&shaders[*s]);
        if class != "sky" {
            if let Some(p) = prims.get_mut(s) {
                lift_overlay(sh, p);
            }
        }
        let extras = json!({"halo": {"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key}});
        let m = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        primitives.push(gltf.primitive(&prims[s], m));
    }
    let stem = rel.trim_start_matches("models/").trim_end_matches(".gltf").to_string();
    if emit_skin {
        gltf.write_skinned(&dir.join("models"), &stem, primitives, &model.nodes, scale, &clips)?;
    } else {
        gltf.write(&dir.join("models"), &stem, primitives)?;
    }
    table.list.extend(own.into_values());
    Ok(Some(StagedModelInfo {
        gltf: rel,
        skeletal: emit_skin,
        has_rigid_node_skin: emit_skin && used_rigid_node_skin,
        has_per_mesh_node_map: emit_skin && has_per_mesh_node_map,
    }))
}

/// A sky surface's material, lit by the sky's own light: a surface with no
/// texture of its own (the stager's solid colour: the plain dome) takes
/// the sky's colour in each direction, baked over its texture coordinates
/// and left out of the fog (the samples already are the sky as seen); any
/// other is its base times the probe's light for its faces (their mean,
/// by area), as a copy of the base. `None` keeps the shader's own.
fn sky_material(light: &sky::SkyLight, sh: &Material, prim: &mut Prim, stem: &str, dir: &Path, notes: &mut Vec<String>) -> Option<Material> {
    let base = sh.base.as_deref();
    let halo = |p: [f32; 3]| [p[0], -p[2], p[1]];
    let tris: Vec<[usize; 3]> = prim.indices.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    let mut m = Material { key: format!("{}__{stem}", sh.key), summary: sh.summary.clone(), base: sh.base.clone(), ..*sh };
    // No texture of its own: a solid colour the stager made, or no base
    // map at all (a default-albedo shader, Sandbox's dome).
    if base.is_none_or(|b| b.starts_with("h3_solid_")) {
        // A dome drawn through an atmosphere setting of its own keeps its
        // shader's colour: the level scatters that setting's light in
        // front of it (the masters' H3_ATMOSPHERE), which is where a clear
        // day's blue comes from (riverworld's dome is a night sky of stars).
        if sh.summary["h3_atmosphere"]["setting"].is_number() {
            return None;
        }
        let uv_ok = prim.uv0.iter().all(|uv| uv.iter().all(|&c| (-0.001..=1.001).contains(&c)));
        if !uv_ok {
            // Its own coordinates tile (they drew nothing): new ones from
            // each vertex's direction, looking down on the sky (the zenith
            // at the centre, the horizon at half the radius, straight down
            // at the edge), which has no seam anywhere above the ground.
            prim.uv0 = prim
                .positions
                .iter()
                .map(|&p| {
                    let d = halo(p);
                    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
                    let r = (std::f32::consts::FRAC_PI_2 - (d[2] / len).clamp(-1.0, 1.0).asin()) / std::f32::consts::PI;
                    let az = d[1].atan2(d[0]);
                    [0.5 + 0.5 * r * az.cos(), 0.5 + 0.5 * r * az.sin()]
                })
                .collect();
            notes.push(format!("{}: sky dome texture coordinates leave 0..1; given new ones by direction", sh.key));
        }
        const SIZE: usize = 512;
        let mut rgb = vec![[0f32; 3]; SIZE * SIZE];
        let mut set = vec![false; SIZE * SIZE];
        for t in &tris {
            let uv = t.map(|i| [prim.uv0[i][0] * SIZE as f32, prim.uv0[i][1] * SIZE as f32]);
            let pos = t.map(|i| halo(prim.positions[i]));
            let (x0, x1) = (uv.iter().map(|p| p[0]).fold(f32::MAX, f32::min), uv.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
            let (y0, y1) = (uv.iter().map(|p| p[1]).fold(f32::MAX, f32::min), uv.iter().map(|p| p[1]).fold(f32::MIN, f32::max));
            let den = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]);
            if den.abs() < 1e-9 {
                continue;
            }
            for py in (y0.floor().max(0.0) as usize)..(y1.ceil().min(SIZE as f32) as usize) {
                for px in (x0.floor().max(0.0) as usize)..(x1.ceil().min(SIZE as f32) as usize) {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let b1 = ((x - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (y - uv[0][1])) / den;
                    let b2 = ((uv[1][0] - uv[0][0]) * (y - uv[0][1]) - (x - uv[0][0]) * (uv[1][1] - uv[0][1])) / den;
                    let b0 = 1.0 - b1 - b2;
                    if b0 < -1e-4 || b1 < -1e-4 || b2 < -1e-4 {
                        continue;
                    }
                    let p: [f32; 3] = std::array::from_fn(|k| b0 * pos[0][k] + b1 * pos[1][k] + b2 * pos[2][k]);
                    rgb[py * SIZE + px] = light.radiance(p);
                    set[py * SIZE + px] = true;
                }
            }
        }
        // Spread the edges a few texels, so filtering at a seam finds sky.
        for _ in 0..4 {
            let was = set.clone();
            for i in 0..SIZE * SIZE {
                if was[i] {
                    continue;
                }
                let (x, y) = (i % SIZE, i / SIZE);
                let near = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]
                    .into_iter()
                    .find(|&(nx, ny)| nx < SIZE && ny < SIZE && was[ny * SIZE + nx]);
                if let Some((nx, ny)) = near {
                    rgb[i] = rgb[ny * SIZE + nx];
                    set[i] = true;
                }
            }
        }
        // On the lightmap pages' scale: the sky as a white surface lit by
        // its own radiance from every side (irradiance π L) would be drawn.
        let mut img = Image { width: SIZE as u32, height: SIZE as u32, rgba: vec![255; SIZE * SIZE * 4] };
        for (px, c) in img.rgba.chunks_exact_mut(4).zip(&rgb) {
            let shown = lighting::page_value(c.map(|v| v * std::f32::consts::PI));
            px[..3].copy_from_slice(&shown);
        }
        let name = format!("{stem}__sky_dome.png");
        if let Err(e) = write_png(&dir.join("textures").join(&name), &img) {
            notes.push(format!("{name}: {e}"));
            return None;
        }
        m.base = Some(name.clone());
        m.base_scale = [1.0, 1.0];
        m.summary["base_map"] = json!(name);
        m.summary["fogged"] = json!(false);
        m.summary["h3_sky"] = json!("the sky's own colour by direction");
        return Some(m);
    }
    // Only a surface the engine lights takes the probe's light: a shader
    // with a material model and no glow of its own (a halogram, the sun's
    // glowing disc and the like keep their colour).
    let option = |name: &str| {
        sh.summary["h3_options"].as_array().into_iter().flatten().find(|o| o[0] == name).and_then(|o| o[1].as_str()).map(str::to_string)
    };
    let lit_group = matches!(sh.summary["h3_group"].as_str(), Some("rmsh" | "rmtr" | "rmfl"));
    let glows = option("self_illumination").is_some_and(|s| s != "off");
    if !lit_group || glows || option("material_model").as_deref() == Some("none") {
        return None;
    }
    // The probe's light for the surface's faces, area-weighted.
    let (mut sum, mut area) = ([0f32; 3], 0f32);
    for t in &tris {
        let p = t.map(|i| halo(prim.positions[i]));
        let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let c = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let a = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        let n = t.iter().fold([0f32; 3], |acc, &i| {
            let n = halo(prim.normals[i]);
            [acc[0] + n[0], acc[1] + n[1], acc[2] + n[2]]
        });
        let lit = if sh.double_sided {
            // Overhead cloud canopies and sky sun rays face downward toward
            // the viewer; evaluating only the downward hemisphere darkened
            // them 3x against the sky. Use the lit face of two-sided sheets.
            let a = light.lit(n);
            let b = light.lit([-n[0], -n[1], -n[2]]);
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
        } else {
            light.lit(n)
        };
        for k in 0..3 {
            sum[k] += lit[k] * a;
        }
        area += a;
    }
    if area <= 0.0 {
        return None;
    }
    // Only the diffuse share of the light lights the base (the sky's sea:
    // 0.1, its look mostly the reflection).
    let diffuse = sh.summary["h3_diffuse_coefficient"].as_f64().map_or(1.0, |c| c.clamp(0.0, 1.0) as f32);
    // `lit` is irradiance over π: back to irradiance, on the pages' scale.
    let gain = lighting::page_value(sum.map(|v| v / area * diffuse * std::f32::consts::PI)).map(|v| v as f32 / 255.0);
    let base = base?;
    let src = dir.join("textures").join(base);
    let mut img = read_png(&src)?;
    for px in img.rgba.chunks_exact_mut(4) {
        for k in 0..3 {
            px[k] = (px[k] as f32 * gain[k]).round().min(255.0) as u8;
        }
    }
    let name = format!("{}__sky_lit.png", base.trim_end_matches(".png"));
    write_png(&dir.join("textures").join(&name), &img).ok()?;
    m.base = Some(name.clone());
    m.summary["base_map"] = json!(name);
    m.summary["h3_sky"] = json!({"lit": gain});
    // A transparent (chicago) surface draws its stage maps, not its base:
    // the lit copy goes there too, or Guardian's fog plane draws its plain
    // grey mask unlit.
    for stage in m.summary["tag"]["maps"].as_array_mut().into_iter().flatten() {
        if stage["map"]["file"].as_str() == Some(base) {
            stage["map"]["file"] = json!(name);
        }
    }
    Some(m)
}

/// A staged PNG, as RGBA8.
fn read_png(path: &Path) -> Option<Image> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let rgba = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf[..info.buffer_size()].to_vec(),
        (png::ColorType::Rgb, png::BitDepth::Eight) => buf[..info.buffer_size()].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Some(Image { width: info.width, height: info.height, rgba })
}

/// Each placed object's and the sky's model, staged once per (model,
/// scale) and named in its entry (`model`), from the render model path the
/// entry carries. Only what tools/level/merge_ce_scene.py draws (scenery,
/// crates, machines and controls placed in every game, the sky) is staged.
fn stage_models(
    cache: &mut Cache,
    table: &mut Shaders,
    placement: &mut Value,
    dir: &Path,
    notes: &mut Vec<String>,
) -> Result<(usize, Vec<Value>), Error> {
    let modes: BTreeMap<String, u32> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"mode") && t.offset.is_some())
        .map(|t| (t.name.clone(), t.datum))
        .collect();
    let mut done: BTreeMap<(u32, String, String), Option<StagedModelInfo>> = BTreeMap::new();
    let mut anim_graphs: BTreeMap<String, Value> = BTreeMap::new();
    let mut staged = 0;
    let Some(entries) = placement["entries"].as_array_mut() else { return Ok((0, Vec::new())) };
    for e in entries.iter_mut() {
        let kind = e["kind"].as_str().unwrap_or("").to_string();
        let kind = kind.as_str();
        if !matches!(kind, "scenery" | "sky") {
            continue;
        }
        // Props only: an item the netgame does not place (a pickup
        // with no multiplayer type) is not drawn as a fixed model.
        if kind == "scenery" && !matches!(e["tag_class"].as_str(), Some("scen" | "bloc" | "mach" | "ctrl")) {
            continue;
        }
        // A prop of some game types only (the territory, hill and flag
        // boundary objects) is left out, as the Halo 2 stager leaves its
        // game-type props: the level draws every model in every game.
        let every_game = e["game_types"].as_array().is_none_or(|g| g.is_empty() || g.iter().any(|t| t == "AllGames"));
        if kind == "scenery" && !every_game {
            continue;
        }
        let Some(&mode) = e["render_model"].as_str().and_then(|p| modes.get(p)) else { continue };
        let object = e["asset"].as_str().unwrap_or("").to_string();
        let class = if kind == "sky" { "sky".to_string() } else { e["tag_class"].as_str().unwrap_or("scen").to_string() };
        let scale = e["scale"].as_f64().unwrap_or(1.0) as f32;
        let key = (mode, object.clone(), format!("{class}{}", crate::h2::stage::scale_suffix(scale)));
        let rel = match done.get(&key) {
            Some(r) => r.clone(),
            None => {
                let r = stage_model(cache, table, mode, &object, &class, scale, dir, notes)?;
                done.insert(key, r.clone());
                r
            }
        };
        if let Some(info) = rel {
            e["model"] = json!(info.gltf);
            if info.skeletal {
                e["skeletal"] = json!(true);
            }
            if info.skeletal || info.has_rigid_node_skin || info.has_per_mesh_node_map {
                let summary = device::object_jmad_summary(
                    cache,
                    &object,
                    &class,
                    info.has_rigid_node_skin,
                    info.has_per_mesh_node_map,
                )
                .unwrap_or_else(|| {
                    json!({
                        "tag_path": e["render_model"].as_str().unwrap_or(&object),
                        "engine": "halo3",
                        "node_count": 0,
                        "animation_count": 0,
                        "frame_event_count": 0,
                        "codecs": [],
                        "has_rigid_node_skin": info.has_rigid_node_skin,
                        "has_per_mesh_node_map": info.has_per_mesh_node_map,
                    })
                });
                if let Some(tp) = summary["tag_path"].as_str().map(str::to_string) {
                    anim_graphs
                        .entry(tp)
                        .and_modify(|prev| {
                            let r = prev["has_rigid_node_skin"].as_bool().unwrap_or(false)
                                || info.has_rigid_node_skin;
                            let pm = prev["has_per_mesh_node_map"].as_bool().unwrap_or(false)
                                || info.has_per_mesh_node_map;
                            prev["has_rigid_node_skin"] = json!(r);
                            prev["has_per_mesh_node_map"] = json!(pm);
                        })
                        .or_insert_with(|| summary.clone());
                }
                e["animation_graph"] = summary;
            }
            staged += 1;
        }
        // A sky whose dome took the sky's own colour (sky_material): its
        // samples are the sky as seen, atmosphere and all, so the level
        // draws no fog over it (gen_ce_level.py's sky_fog).
        if kind == "sky" {
            let stem = sanitize(object.rsplit('\\').next().unwrap_or(&object));
            if dir.join("textures").join(format!("{stem}__sky_dome.png")).is_file() {
                e["sky_dome"] = json!(true);
            }
            if let Some(light) = cache.tag(mode).and_then(|t| sky::SkyLight::read(t.root)) {
                let (faces_rgba, upper_mean, upper_luma) = light.bake_ue_env_cubemap(SKY_CUBE);
                let mut face_names = Vec::with_capacity(6);
                let mut ok = true;
                for (k, rgba) in faces_rgba.into_iter().enumerate() {
                    let fname = format!("h3_sky_env__face{k}.png");
                    let img = Image { width: SKY_CUBE as u32, height: SKY_CUBE as u32, rgba };
                    if write_png(&dir.join("textures").join(&fname), &img).is_err() {
                        ok = false;
                        break;
                    }
                    face_names.push(fname);
                }
                if ok {
                    e["h3_sky_env"] = json!({
                        "faces": face_names,
                        "upper_mean": upper_mean,
                        "upper_luma": upper_luma,
                    });
                }
            }
        }
    }
    Ok((staged, anim_graphs.into_values().collect()))
}

/// The decorator set's material: its texture, cut at half alpha, as an
/// alpha-tested environment shader. A set names a bitmap, not a shader, so
/// the summary is built here in the form `shader::convert` gives an
/// alpha-tested `rmsh`. Its slot is keyed by the set's own datum, which no
/// shader tag shares.
/// The masked masters' alpha test (build_ce_materials.py's
/// opacity_mask_clip_value).
const MASK_CLIP: f32 = 0.5;

/// `top` and its mip chain for an alpha test at `clip`: each level a 2 x 2
/// box of the one above, its alpha then scaled so the share of texels that
/// pass the test stays the top level's. Averaged alone, a frond's alpha
/// falls under the test a few levels down and the decorators thin out with
/// distance (Guardian's ferns were sparse tufts beside MCC's full fronds).
fn coverage_mips(top: Image, clip: f32) -> Vec<Image> {
    let cut = (clip * 255.0).round() as u8;
    let coverage = |img: &Image, s: f32| {
        let n = img.rgba.chunks_exact(4).filter(|p| (p[3] as f32 * s).min(255.0) >= cut as f32).count();
        n as f32 / (img.rgba.len() / 4).max(1) as f32
    };
    let want = coverage(&top, 1.0);
    let mut levels = vec![top];
    loop {
        let up = levels.last().unwrap();
        if up.width <= 1 && up.height <= 1 {
            break;
        }
        let (w, h) = ((up.width / 2).max(1), (up.height / 2).max(1));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let mut sum = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(up.width - 1);
                        let sy = (y * 2 + dy).min(up.height - 1);
                        sum += up.rgba[((sy * up.width + sx) * 4 + c) as usize] as u32;
                    }
                    rgba[((y * w + x) * 4 + c) as usize] = ((sum + 2) / 4) as u8;
                }
            }
        }
        let mut img = Image { width: w, height: h, rgba };
        // The alpha scale that brings the coverage back (it only grows as
        // the scale does).
        let (mut lo, mut hi) = (0.0f32, 16.0f32);
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if coverage(&img, mid) < want {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        for p in img.rgba.chunks_exact_mut(4) {
            p[3] = (p[3] as f32 * hi).round().min(255.0) as u8;
        }
        levels.push(img);
    }
    levels
}

fn decorator_material(cache: &mut Cache, table: &mut Shaders, set: u32, dir: &Path, notes: &mut Vec<String>) -> usize {
    if let Some(&i) = table.index.get(&Some(set)) {
        return i;
    }
    let (path, texture, two_sided) = match cache.tag(set) {
        Some(t) => (t.name().to_string(), t.root.tagref(0x20).map(|b| b.datum()), t.root.u8(0x30) & 1 != 0),
        None => (String::new(), None, true),
    };
    let base = texture.and_then(|b| table.tex.stage_mapped(cache, b, 0, true, dir, notes, "", &mut |_| {}));
    // Alpha-tested, so its mips keep the top level's coverage (a DDS beside
    // the PNG, which the import takes whole). The decorator shaders keep a
    // texel whose alpha (times the distance fade, 1 near) reaches 0.3; the
    // master cuts at MASK_CLIP, so alpha is scaled by MASK_CLIP / 0.3 first,
    // as Halo 3 scales it for its alpha-to-coverage path.
    if let (Some(name), Some(b)) = (&base, texture) {
        if let Ok((mut img, _)) = decode_first(cache, b, 0, true) {
            for p in img.rgba.chunks_exact_mut(4) {
                p[3] = (p[3] as f32 * MASK_CLIP / DECORATOR_ALPHA_TEST).round().min(255.0) as u8;
            }
            let path = dir.join("textures").join(name.replace(".png", ".dds"));
            if let Err(e) = write_dds(&path, &coverage_mips(img, MASK_CLIP)) {
                notes.push(format!("decorator mips {name}: {e}"));
            }
        }
    }
    let summary = json!({
        "tag_path": path, "h3_group": "dctr", "shader_class": "shad", "shader_type": 0, "shader_flags": 0,
        "base_map": base, "base_map_has_alpha": true, "albedo_color": [1.0, 1.0, 1.0],
        "detail": {"function": 0, "primary": Value::Null, "primary_scale": 1.0, "secondary": Value::Null,
                   "secondary_scale": 1.0, "micro": Value::Null, "micro_scale": 1.0, "micro_function": 0},
        "bump": {"map": Value::Null, "scale": 1.0},
        "self_illum": {"map": Value::Null, "map_scale": 1.0, "on_color": [1.0, 1.0, 1.0], "channels": Value::Null},
        "specular": {"flags": 0, "brightness": 0.0},
    });
    table.list.push(Material {
        key: format!("{}__decorator", sanitize(path.rsplit('\\').next().unwrap_or(&path))),
        class: "shad",
        alpha_mode: "MASK",
        double_sided: two_sided,
        base,
        base_scale: [1.0, 1.0],
        drawn: true,
        summary,
    });
    table.index.insert(Some(set), table.list.len() - 1);
    table.list.len() - 1
}

/// The `dctr` render type drawn by `rasterizer\shaders\decorator_shaded`:
/// the one whose pixel shader takes the set's third constant (`contrast`)
/// with the sun. Guardian's ferns, creepers and hanging vines are this type;
/// its small hanging vines (type 0, the default shader, which has no
/// contrast) carry zero there.
const SHADED_DECORATOR: u8 = 5;

/// The alpha a decorator's pixel shaders keep a texel at (every decorator
/// shader's discard: alpha times the fade below 0.3).
const DECORATOR_ALPHA_TEST: f32 = 0.3;

/// The BSP's decorators as scenery entries, one glTF per set and variant
/// (`models/<set>__decorator<variant>.gltf`, the model's own units), placed
/// by each instance's basis and scale as the Halo 2 stager places its
/// decorators, and lit flat by their own baked light (`light`).
///
/// The stored light is the irradiance over pi: against the lightmap at the
/// nearest level vertex its luminance is 3.1 times smaller on Bunkerworld's
/// open ground (p10 to p90 2.9 to 3.5) and 3.6 to 4.3 on Zanzibar,
/// Riverworld and Guardian, whose nearest vertex is often another face. So
/// it is taken times pi and drawn on the lightmap pages' own curve
/// (`lighting::page_value`): a fern then matches the floor it grows on.
/// Returns the placements and models staged.
fn stage_decorators(cache: &mut Cache, table: &mut Shaders, sbsp: u32, placement: &mut Value, dir: &Path, notes: &mut Vec<String>) -> Result<(usize, usize), Error> {
    use crate::h3::decorator;
    let placements = decorator::placements(cache, sbsp)?;
    if placements.is_empty() {
        return Ok((0, 0));
    }
    let sets = decorator::sets(cache, sbsp)?;
    let datums: Vec<Option<u32>> = cache
        .tag(sbsp)
        .map(|t| t.root.block(0x1CC, 0x10).iter().map(|r| r.tagref(0).map(|t| t.datum())).collect())
        .unwrap_or_default();
    for s in &sets {
        for n in &s.notes {
            notes.push(format!("decorator set {}: {n}", s.tag));
        }
    }
    // The light the decorators' shading turns to: the sky model's sun (its
    // last light sample, `sky::last_light_direction`), straight down when
    // the sky has none, as the engine does.
    let sun = scenario::sky_render_model(cache).and_then(|t| sky::last_light_direction(t.root)).unwrap_or([0.0, 0.0, -1.0]);
    let mut models: BTreeMap<(usize, u8), Option<String>> = BTreeMap::new();
    let mut entries = Vec::new();
    for p in &placements {
        let (Some(set), Some(&Some(datum))) = (sets.get(p.set), datums.get(p.set)) else { continue };
        let rel = match models.get(&(p.set, p.variant)) {
            Some(r) => r.clone(),
            None => {
                let r = match set.variants.get(p.variant as usize).filter(|v| !v.triangles.is_empty()) {
                    Some(v) => {
                        let m = decorator_material(cache, table, datum, dir, notes);
                        let rel = format!("models/{}__decorator{}.gltf", sanitize(&set.tag), p.variant);
                        write_decorator_variant(v, &table.list[m], &rel, dir)?;
                        Some(rel)
                    }
                    None => None,
                };
                models.insert((p.set, p.variant), r.clone());
                r
            }
        };
        let Some(rel) = rel else { continue };
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| decorator::rotate(p.rotation, a));
        let linear = p.light().map(|v| v * std::f32::consts::PI);
        let light = lighting::page_value(linear).map(|v| v as f32 / 255.0);
        let mut entry = json!({
            "kind": "scenery", "asset": format!("{}:{}", set.tag, p.variant), "tag_class": "dctr",
            "model": rel, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
            "pos": p.position, "rot": [0.0, 0.0, 0.0], "basis": axes,
            "scale": if p.scale > 0.0 { p.scale } else { 1.0 },
            "decorator": true, "light": light,
        });
        if set.render_type == SHADED_DECORATOR {
            // The shaded decorator shader lights a texel by its light times
            // contrast.x + contrast.y x sat(n . sun), n the way from the
            // model's origin to the vertex turned into the world: the merge
            // bakes that per vertex (tools/level/merge_ce_scene.py) from the
            // linear light, before the page's shoulder.
            entry["shade"] = json!({"contrast": [set.constants[2][0], set.constants[2][1]], "sun": sun, "linear": linear});
        }
        entries.push(entry);
    }
    let staged = models.values().filter(|m| m.is_some()).count();
    let placed = entries.len();
    if let Some(list) = placement["entries"].as_array_mut() {
        list.extend(entries);
    }
    Ok((placed, staged))
}

/// The effect scenery's light volumes (`light_volume`) as scenery entries:
/// one glTF per placed object (`models/<object>__ltvl.gltf`, the object's
/// own space), a card per profile along each volume's axis that the
/// light volume master turns about the axis to face the camera (`_BILLBOARD`,
/// as Halo 2's sprites), its profile's colour, alpha and intensity a texel
/// of the volume's ramp (`textures/<volume>__ramp.png`, a texel per card,
/// the card's number in its V's whole part). Returns the placements staged.
fn stage_light_volumes(cache: &mut Cache, table: &mut Shaders, placement: &mut Value, dir: &Path, notes: &mut Vec<String>) -> Result<usize, Error> {
    use crate::h3::light_volume;
    let placed = light_volume::placements(cache);
    // The scale is in the model (the merge scales a placement's billboard
    // offsets, not its positions, without a basis): one per object and scale.
    let mut models: BTreeMap<(String, u32), Option<String>> = BTreeMap::new();
    let mut entries = Vec::new();
    for p in &placed {
        let key = (p.object.clone(), p.scale.to_bits());
        let rel = match models.get(&key) {
            Some(r) => r.clone(),
            None => {
                let r = write_light_volumes(cache, table, p, dir, notes)?;
                models.insert(key, r.clone());
                r
            }
        };
        let Some(rel) = rel else { continue };
        entries.push(json!({
            "kind": "scenery", "asset": p.object, "tag_class": "ltvl",
            "model": rel, "skeletal": false, "origin_offset": [0.0, 0.0, 0.0],
            "pos": p.pos, "rot": p.rot, "scale": 1.0,
            // Unlit: the master draws the profile's own colour.
            "light": [1.0, 1.0, 1.0],
        }));
    }
    let count = entries.len();
    if let Some(list) = placement["entries"].as_array_mut() {
        list.extend(entries);
    }
    Ok(count)
}

/// Stage H3 persistent `lens` tag attachments (`h3_attachments` with `group == "lens"`)
/// into flare-only light entries (`power: 0.0`, `intensity: 0.0`) so `flare_decor` can
/// emit billboard lens flares without fabricating dynamic lights.
fn stage_h3_lens_flares(
    cache: &mut Cache,
    table: &mut Shaders,
    placement: &mut Value,
    dir: &Path,
    notes: &mut Vec<String>,
) -> usize {
    let mut staged_flares: BTreeMap<String, Option<Value>> = BTreeMap::new();
    let Some(entries) = placement["entries"].as_array_mut() else {
        return 0;
    };
    let mut added = 0usize;
    for entry in entries.iter_mut() {
        let Some(atts) = entry.get("h3_attachments").and_then(|v| v.as_array()).cloned() else {
            continue;
        };
        let mut extra_lights = Vec::new();
        for att in atts {
            if att.get("group").and_then(|v| v.as_str()) != Some("lens") {
                continue;
            }
            let Some(tag_name) = att.get("tag").and_then(|v| v.as_str()) else {
                continue;
            };
            let flare = staged_flares.entry(tag_name.to_string()).or_insert_with(|| {
                let lens_datum = cache
                    .map
                    .tags
                    .iter()
                    .find(|t| t.group == Group::new(b"lens") && t.name == tag_name)?
                    .datum;
                let lens_tag = cache.tag(lens_datum)?;
                let bitm_ref = lens_tag.root.tagref(0x24)?;
                if bitm_ref.group() != Group::new(b"bitm") {
                    return None;
                }
                let png = table.tex.stage_mapped(
                    cache,
                    bitm_ref.datum(),
                    0,
                    true,
                    dir,
                    notes,
                    "",
                    &mut |_| {},
                )?;
                Some(json!({
                    "tag_path": tag_name,
                    "horizontal_scale": 1.0,
                    "vertical_scale": 1.0,
                    "reflections": [{
                        "bitmap": png,
                        "position": 0.0,
                        "radius": [0.35, 0.35],
                        "brightness": [1.0, 1.0],
                        "tint_argb": [1.0, 1.0, 1.0, 1.0],
                    }],
                }))
            });
            let Some(flare_val) = flare.clone() else {
                continue;
            };
            let offset = att.get("offset").cloned().unwrap_or_else(|| json!([0.0, 0.0, 0.0]));
            extra_lights.push(json!({
                "tag_path": tag_name,
                "marker": att.get("marker").and_then(|v| v.as_str()).unwrap_or(""),
                "offset": offset,
                "color_rgb": [1.0, 1.0, 1.0],
                "power": 0.0,
                "intensity": 0.0,
                "lens_flare": flare_val,
            }));
            added += 1;
        }
        if !extra_lights.is_empty() {
            if let Some(arr) = entry.get_mut("lights").and_then(|v| v.as_array_mut()) {
                arr.extend(extra_lights);
            } else {
                entry["lights"] = json!(extra_lights);
            }
        }
    }
    added
}

/// A placed object's light volumes as one glTF, a primitive per volume.
fn write_light_volumes(
    cache: &mut Cache,
    table: &mut Shaders,
    placed: &crate::h3::light_volume::Placed,
    dir: &Path,
    notes: &mut Vec<String>,
) -> Result<Option<String>, Error> {
    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();
    for system in &placed.systems {
        let axis = {
            let f = system.forward;
            let l = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
            if l > 1e-6 { f.map(|v| v / l) } else { [0.0, 0.0, 1.0] }
        };
        // Any direction across the axis: the master turns each card.
        let across = {
            let t = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            let c = [axis[1] * t[2] - axis[2] * t[1], axis[2] * t[0] - axis[0] * t[2], axis[0] * t[1] - axis[1] * t[0]];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            c.map(|v| v / l)
        };
        for v in &system.volumes {
            let Some(shader) = &v.shader else {
                notes.push(format!("{}: light volume {} has no render method", system.tag, v.name));
                continue;
            };
            let n = v.profiles.max(1);
            // Profile i stands i / density along the volume (`light_volume`).
            let span = v.length * v.density;
            let at = |i: usize| if span > 0.0 { i as f32 / span } else if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
            let scale = placed.scale;
            // The ramp: colour, and alpha times intensity over the volume's
            // brightest (`peak`, the master's scale).
            let weight: Vec<f32> = (0..n).map(|i| (v.alpha.at(at(i)) * v.intensity.at(at(i))).max(0.0)).collect();
            let peak = weight.iter().copied().fold(0.0f32, f32::max);
            if peak <= 0.0 {
                continue;
            }
            let mut rgba = Vec::with_capacity(n * 4);
            for (i, w) in weight.iter().enumerate() {
                let c = v.colour.at(at(i));
                rgba.extend(c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8));
                rgba.push((w / peak * 255.0).round() as u8);
            }
            let key = format!("{}__{}", sanitize(system.tag.rsplit('\\').next().unwrap_or(&system.tag)), sanitize(&v.name));
            let ramp = format!("{key}__ramp.png");
            write_png(&dir.join("textures").join(&ramp), &Image { width: n as u32, height: 1, rgba })?;
            let glow = shader.textures.iter().find(|t| t.name == "base_map").and_then(|t| t.bitmap_datum.map(|b| (b, t.image.max(0) as usize)));
            let base = glow.and_then(|(b, i)| table.tex.stage_mapped(cache, b, i, true, dir, notes, "", &mut |_| {}));
            let fog = shader.options.iter().any(|(c, o)| c == "fog" && o == "on");
            // The volume's vertex shader gives its colour a glow's share of
            // the exposure (scenario.rs `illum_scale`) under every blend
            // mode but `multiply`, which takes no exposure at all.
            let blend = shader.option("blend_mode").unwrap_or("additive");
            if !matches!(blend, "additive" | "add_src_times_srcalpha") {
                notes.push(format!("{}: light volume {} blends {blend}; drawn added", system.tag, v.name));
            }
            // What the master sizes and dims each card by (world units, at
            // this placement's scale): the profile length, the distance
            // between profiles, the mean thickness and the brightness ratio.
            let thickness = (0..n).map(|i| v.thickness.at(at(i)).max(0.0)).sum::<f32>() / n as f32;
            let distance = if v.density > 0.0 { 1.0 / v.density } else { v.length / n as f32 };
            let summary = json!({
                "tag_path": system.tag, "h3_group": "ltvl", "shader_class": "ltvl",
                "base_map": base,
                "light_volume": {
                    "ramp": ramp, "profiles": n, "peak": peak, "fog": fog,
                    "blend_mode": blend, "glow_exposure": blend != "multiply",
                    "profile_length": v.profile_length * placed.scale, "profile_distance": distance * placed.scale,
                    "thickness": thickness * placed.scale, "brightness_ratio": v.brightness_ratio,
                },
            });
            let material = Material {
                key: key.clone(),
                class: "ltvl",
                alpha_mode: "BLEND",
                double_sided: true,
                base: base.clone(),
                base_scale: [1.0, 1.0],
                drawn: true,
                summary,
            };
            let mut prim = Prim::default();
            for i in 0..n {
                let t = at(i);
                let centre: [f32; 3] = std::array::from_fn(|k| (system.origin[k] + axis[k] * (v.offset + t * v.length)) * scale);
                let (half_long, half_wide) = (v.profile_length / 2.0 * scale, v.thickness.at(t).max(0.0) / 2.0 * scale);
                let first = prim.positions.len() as u32;
                for (along, side) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let pos: [f32; 3] =
                        std::array::from_fn(|k| centre[k] + axis[k] * along * half_long + across[k] * side * half_wide);
                    prim.positions.push(to_gltf(pos).map(|c| c * WU_TO_M));
                    prim.normals.push(to_gltf(axis));
                    let a = to_gltf(across);
                    prim.tangents.push([a[0], a[1], a[2], 1.0]);
                    // V's whole part is the card, its fraction the way along.
                    prim.uv0.push([(side + 1.0) / 2.0, i as f32 + 0.001 + (along + 1.0) / 2.0 * 0.998]);
                    prim.uv1.push([0.5, 0.5]);
                    prim.incident.push([0.0; 3]);
                    let back = to_gltf(across.map(|c| -c * side * half_wide));
                    prim.billboard.push([back[0] * WU_TO_M, back[1] * WU_TO_M, back[2] * WU_TO_M, side * half_wide * WU_TO_M]);
                }
                prim.indices.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
            }
            let extras = json!({"halo": {"tag_path": system.tag, "shader_class": "ltvl", "material": key, "billboard": true}});
            let m = gltf.material(&key, base.as_deref(), "BLEND", true, extras);
            primitives.push(gltf.primitive(&prim, m));
            if !table.list.iter().any(|x| x.key == key) {
                table.list.push(material);
            }
        }
    }
    for (si, system) in placed.particles.iter().enumerate() {
        for (ei, e) in system.emitters.iter().enumerate() {
            if let Some(prim) = particle_cards(cache, table, placed, system, e, (si, ei), dir, notes, &mut gltf)? {
                primitives.push(prim);
            }
        }
    }
    if primitives.is_empty() {
        return Ok(None);
    }
    let stem = format!("{}{}__ltvl", sanitize(&placed.object), crate::h2::stage::scale_suffix(placed.scale));
    gltf.write(&dir.join("models"), &stem, primitives)?;
    Ok(Some(format!("models/{stem}.gltf")))
}

/// Most cards an emitter is baked with. A size is in the units of the
/// particle tag's sprite rectangle (`Particles::sprite`).
const MOST_PARTICLES: usize = 128;

/// An emitter of a placed object's looping effect as cards the particle
/// master animates (`M_CE_H3Particle`): as many as live at once (its rate
/// times its longest life), every corner at the emitter, its normal the
/// emitter's direction, and UV0 (corner u, corner v + 2 x the card's
/// number). The master gives each card a life, a start, a speed, a size
/// and a heading in the cone from the card's number and its cycle, and
/// moves and turns its corners there. The particle's colour and alpha over
/// its life are a ramp (`<key>__ramp.png`, a texel per sample).
#[allow(clippy::too_many_arguments)]
fn particle_cards(
    cache: &mut Cache,
    table: &mut Shaders,
    placed: &crate::h3::light_volume::Placed,
    system: &crate::h3::effect::Particles,
    e: &crate::h3::effect::Emitter,
    (si, ei): (usize, usize),
    dir: &Path,
    notes: &mut Vec<String>,
    gltf: &mut Gltf,
) -> Result<Option<Value>, Error> {
    let Some(shader) = &system.shader else {
        notes.push(format!("{}: particle {} has no render method", placed.object, system.tag));
        return Ok(None);
    };
    // Support both additive and alpha-blended Halo 3 particle sprites,
    // including billboard alpha masks (`diffuse_plus_billboard_alpha`) and
    // 1D palette LUT sprites (`palettized`, `palettized_plus_billboard_alpha`).
    // Distortion particles still require scene-colour refraction and are left out.
    let blend_mode = shader.option("blend_mode");
    let albedo = shader.option("albedo");
    let additive = matches!(blend_mode, Some("additive" | "add_src_times_srcalpha" | "add_src_times_dstalpha"));
    let alpha_blended = matches!(blend_mode, Some("alpha_blend" | "pre_multiplied_alpha"));
    let supported_albedo = matches!(
        albedo,
        None | Some(
            "diffuse_only"
                | "diffuse_plus_sprite_alpha"
                | "diffuse_plus_billboard_alpha"
                | "palettized"
                | "palettized_plus_billboard_alpha"
        )
    );
    let distorts = shader.option("specialized_rendering").is_some_and(|o| o.contains("distortion"));
    if (!additive && !alpha_blended) || !supported_albedo || distorts {
        notes.push(format!(
            "{}: particle {} ({:?}, {:?}, {:?}) not staged: unsupported particle blend/albedo",
            placed.object,
            system.tag,
            blend_mode,
            albedo,
            shader.option("specialized_rendering")
        ));
        return Ok(None);
    }
    // Its own lighting (the light where it stands) and constant
    // self-illumination colour are not drawn yet.
    for category in ["lighting", "self_illumination"] {
        if let Some(o) = shader.option(category).filter(|o| *o != "none") {
            notes.push(format!("{}: particle {} has {category} {o}, which is not drawn", placed.object, system.tag));
        }
    }
    let find_tex = |name: &str| {
        shader
            .textures
            .iter()
            .find(|t| t.name == name)
            .and_then(|t| t.bitmap_datum.map(|b| (b, t.image.max(0) as usize)))
    };
    let stage = |name: &str, table: &mut Shaders, cache: &mut Cache, notes: &mut Vec<String>| {
        find_tex(name).and_then(|(b, i)| table.tex.stage_mapped(cache, b, i, true, dir, notes, "", &mut |_| {}))
    };
    let base = if matches!(albedo, Some("palettized" | "palettized_plus_billboard_alpha")) {
        let pal_img = find_tex("palette").and_then(|(b, i)| decode_first(cache, b, i, true).ok().map(|(img, _)| img));
        match (find_tex("base_map"), pal_img) {
            (Some((b, i)), Some(pal)) if pal.width > 0 && pal.height > 0 => {
                let pal_w = pal.width as usize;
                let suffix = format!("__pal{:04x}", find_tex("palette").map(|(pb, _)| pb & 0xFFFF).unwrap_or(0));
                table.tex.stage_mapped(cache, b, i, false, dir, notes, &suffix, &mut |img| {
                    for p in img.rgba.chunks_exact_mut(4) {
                        let idx = (p[0] as usize * (pal_w - 1) + 127) / 255;
                        let off = idx * 4;
                        p[0] = pal.rgba[off];
                        p[1] = pal.rgba[off + 1];
                        p[2] = pal.rgba[off + 2];
                        p[3] = ((p[3] as u32 * pal.rgba[off + 3] as u32 + 127) / 255) as u8;
                    }
                })
            }
            _ => stage("base_map", table, cache, notes),
        }
    } else {
        stage("base_map", table, cache, notes)
    };
    let alpha_map = match albedo {
        Some("diffuse_plus_sprite_alpha" | "diffuse_plus_billboard_alpha" | "palettized_plus_billboard_alpha") => {
            stage("alpha_map", table, cache, notes)
        }
        _ => None,
    };
    let combine_alpha = matches!(albedo, Some("diffuse_plus_billboard_alpha" | "palettized_plus_billboard_alpha"));
    let black_point = shader.option("black_point") == Some("on");
    let depth_fade = (shader.option("depth_fade") == Some("on"))
        .then(|| shader.constant("depth_fade_range").map(|c| c[0]).unwrap_or(0.15))
        .unwrap_or(0.0);
    let count = ((e.rate * e.life.0.max(e.life.1)).ceil() as usize).clamp(1, MOST_PARTICLES);
    let key = format!(
        "{}__{}__p{si}_{ei}",
        sanitize(placed.object.rsplit('\\').next().unwrap_or(&placed.object)),
        sanitize(system.tag.rsplit('\\').next().unwrap_or(&system.tag))
    );
    // The ramp: colour and alpha over the life, the alpha over its peak.
    let peak = e.alpha_over_age.iter().copied().fold(0.0f32, f32::max).max(1e-6);
    let mut rgba = Vec::with_capacity(e.tint.len() * 4);
    for (c, a) in e.tint.iter().zip(&e.alpha_over_age) {
        rgba.extend(c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8));
        rgba.push((a.max(0.0) / peak * 255.0).round() as u8);
    }
    let ramp = format!("{key}__ramp.png");
    write_png(&dir.join("textures").join(&ramp), &Image { width: e.tint.len() as u32, height: 1, rgba })?;
    // The size over the life at four places (0, 1/3, 2/3, 1).
    let n = e.size_over_age.len().max(1);
    let size_curve: Vec<f32> = (0..4).map(|i| e.size_over_age.get(i * (n - 1) / 3).copied().unwrap_or(1.0)).collect();
    // Project Halo 3 emitter self-acceleration into PARTICLE_WPO_CODE's exact
    // Unreal orthonormal basis (A = UE direction, T = cross(A, ref), B = cross(A, T))
    // so rotated effect placements accelerate in the right world direction.
    let to_ue = |v: [f32; 3]| [v[0], -v[1], v[2]];
    let dot3 = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross3 = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let norm3 = |v: [f32; 3]| {
        let l = dot3(v, v).sqrt();
        if l > 1e-6 { v.map(|c| c / l) } else { [1.0, 0.0, 0.0] }
    };
    let ue_a = norm3(to_ue(e.direction));
    let ue_ref = if ue_a[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let ue_t = norm3(cross3(ue_a, ue_ref));
    let ue_b = cross3(ue_a, ue_t);
    let proj_acc = |v: [f32; 3]| {
        let u = to_ue(v);
        [dot3(u, ue_a), dot3(u, ue_t), dot3(u, ue_b)]
    };
    let accel_lo = proj_acc(e.accel.0);
    let accel_hi = proj_acc(e.accel.1);
    let summary = json!({
        "tag_path": system.tag, "h3_group": "prt3", "shader_class": "h3prt",
        "base_map": base,
        "particle": {
            "ramp": ramp, "alpha_map": alpha_map, "count": count,
            "combine_alpha": combine_alpha, "black_point": black_point, "depth_fade": depth_fade,
            "billboard": system.billboard, "aspect": system.aspect,
            "sprite": system.sprite, "frame": system.frame,
            "gain": system.intensity * peak, "intensity": system.intensity, "alpha_peak": peak,
            "colour": system.colour,
            "life": [e.life.0, e.life.1], "speed": [e.speed.0, e.speed.1],
            "accel_lo": accel_lo, "accel_hi": accel_hi,
            "size": [e.size.0, e.size.1],
            "size_curve": size_curve, "radius": [e.radius.0, e.radius.1], "cone": [e.cone.0, e.cone.1],
            "alpha": [e.alpha.0, e.alpha.1],
            "additive": additive,
            // The particle vertex shader gives `additive` and
            // `add_src_times_srcalpha` a glow's share of the exposure
            // (scenario.rs `illum_scale`); the other blends take all of it.
            "glow_exposure": matches!(blend_mode, Some("additive" | "add_src_times_srcalpha")),
        },
    });
    if !table.list.iter().any(|x| x.key == key) {
        table.list.push(Material {
            key: key.clone(),
            class: "h3prt",
            alpha_mode: "BLEND",
            double_sided: true,
            base: base.clone(),
            base_scale: [1.0, 1.0],
            drawn: true,
            summary,
        });
    }
    let scale = placed.scale;
    let n = to_gltf(e.direction);
    let t = {
        let a = if e.direction[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let c = [e.direction[1] * a[2] - e.direction[2] * a[1], e.direction[2] * a[0] - e.direction[0] * a[2], e.direction[0] * a[1] - e.direction[1] * a[0]];
        let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-6);
        to_gltf(c.map(|v| v / l))
    };
    let at = to_gltf(e.origin.map(|v| v * scale)).map(|c| c * WU_TO_M);
    let mut prim = Prim::default();
    for k in 0..count {
        let first = prim.positions.len() as u32;
        for (u, v) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            prim.positions.push(at);
            prim.normals.push(n);
            prim.tangents.push([t[0], t[1], t[2], 1.0]);
            prim.uv0.push([u, v + 2.0 * k as f32]);
            prim.uv1.push([0.5, 0.5]);
            prim.incident.push([0.0; 3]);
        }
        prim.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    let extras = json!({"halo": {"tag_path": system.tag, "shader_class": "h3prt", "material": key}});
    let m = gltf.material(&key, base.as_deref(), "BLEND", true, extras);
    Ok(Some(gltf.primitive(&prim, m)))
}

/// One decorator variant as a glTF: its triangles in glTF metres, drawn
/// with the set's material.
fn write_decorator_variant(v: &crate::h3::decorator::Variant, sh: &Material, rel: &str, dir: &Path) -> Result<(), Error> {
    let mut prim = Prim::default();
    for ((p, n), uv) in v.positions.iter().zip(&v.normals).zip(&v.uvs) {
        let q = to_gltf(*p);
        prim.positions.push(q.map(|c| c * WU_TO_M));
        let n = to_gltf(*n);
        prim.normals.push(n);
        // Any tangent across the normal: the cutout has no bump map.
        let t = if n[0].abs() < 0.9 { [0.0, -n[2], n[1]] } else { [n[2], 0.0, -n[0]] };
        let l = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt().max(1e-6);
        prim.tangents.push([t[0] / l, t[1] / l, t[2] / l, 1.0]);
        prim.uv0.push(*uv);
        prim.uv1.push([0.5, 0.5]);
        prim.incident.push([0.0; 3]);
    }
    prim.indices = v.triangles.iter().flatten().copied().collect();
    let mut gltf = Gltf::default();
    let extras = json!({"halo": {"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key}});
    let m = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
    let primitives = vec![gltf.primitive(&prim, m)];
    let stem = rel.trim_start_matches("models/").trim_end_matches(".gltf");
    gltf.write(&dir.join("models"), stem, primitives)
}

/// Write `bsp/collision_{bsp_idx}.json` and its `.bin`; the manifest fields.
fn stage_collision(
    cache: &mut Cache,
    bsp_idx: usize,
    sbsp: u32,
    path: &str,
    dir: &Path,
    summary: &mut Summary,
) -> Result<Value, Error> {
    let col = match collision::read(cache, sbsp) {
        Ok(c) => c,
        Err(e) if bsp_idx > 0 => {
            summary.notes.push(format!(
                "Halo 3 BSP {bsp_idx} ({path}) has no world collision ({e}); staged render-only"
            ));
            collision::BspCollision::default()
        }
        Err(e) => return Err(e),
    };
    summary.bsp_surfaces += col.bsp_surfaces;
    summary.instances += col.instances;
    summary.instance_surfaces += col.instance_surfaces;
    summary.notes.extend(col.notes.iter().cloned());
    let materials: Vec<Value> = col
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (game, exact) = game_material(&m.global_material);
            if !exact {
                summary.notes.push(format!("material {i} ({}): {:?} -> {game}", m.shader_path, m.global_material));
            }
            json!({
                "index": i, "shader_class": "shad", "shader_path": m.shader_path, "datum": 4294967295u32,
                "material_type": Value::Null, "game_material": game, "h2_material": m.global_material,
            })
        })
        .collect();
    let bin_name = format!("collision_{bsp_idx}.bin");
    let json_name = format!("collision_{bsp_idx}.json");
    let bin = dir.join("bsp").join(&bin_name);
    std::fs::write(&bin, col.collision.to_bin()).map_err(|e| Error::Io(bin.clone(), e))?;
    let (lo, hi) = col.collision.bounds().unwrap_or(col.world_bounds);
    let counts: serde_json::Map<String, Value> =
        ARRAY_ORDER.iter().zip(col.collision.counts()).map(|(n, c)| (n.to_string(), json!(c))).collect();
    let sizes: serde_json::Map<String, Value> = ARRAY_ORDER.iter().zip(CE_SIZES).map(|(n, s)| (n.to_string(), json!(s))).collect();
    let meta = json!({
        "layout": "ce_pc_v7",
        "source_layout": "h3_mcc",
        "coordinate_space": "halo_wu",
        "tag_path": path,
        "bsp_index": bsp_idx,
        "bin": format!("bsp/{bin_name}"),
        "array_order": ARRAY_ORDER,
        "counts": counts,
        "element_sizes": sizes,
        "world_bounds": {"min": lo, "max": hi},
        "child_encoding": {"none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000"},
        "plane_encoding": {"flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"]},
        "surface_flag_bits": {"two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8},
        "materials": materials,
        "scenery_surfaces": {
            "objects": col.instances,
            "surfaces": col.instance_surfaces,
            "note": "Halo 3 instanced geometry baked to world space after the BSP's own surfaces; mjolnir level collision links them into the tree",
        },
    });
    write_json(&dir.join("bsp").join(&json_name), &meta)?;
    Ok(json!({
        "collision": format!("bsp/{json_name}"),
        "collision_bin": format!("bsp/{bin_name}"),
        "collision_counts": counts,
        "collision_materials": summary_materials(&meta),
        "world_bounds": {"min": lo, "max": hi, "units": "halo_wu"},
    }))
}

/// Below this elevation (degrees) the atmosphere's sun cannot be the light
/// the lightmaps were baked with: it grazes level ground.
const HORIZON_SUN_PITCH: f32 = 10.0;

/// The sky's sun raised to the lightmap's own elevation when the atmosphere
/// puts it on the horizon.
///
/// The atmosphere's pitch is the sun the sky's scattering is drawn for, and
/// on most maps the lightmaps were lit from there too (scenario.rs `sun`).
/// Sandbox's is 0 degrees, a sunset behind its storm, and its dim colour
/// lights nothing; its lightmaps come from overhead (their dominant light
/// stands at 72 degrees on the sun's azimuth). As the level's sun, the
/// horizon left every dune MCC draws lit in the towers' and walls' shadows
/// half a map long (2026-12-03). The azimuth stays the atmosphere's, which
/// the lightmaps agree with on every map checked (examples/h3_sun_check.rs);
/// the elevation becomes the lightmap's average dominant direction.
fn raise_horizon_sun(cache: &mut Cache, lightmap: u32, placement: &mut Value, notes: &mut Vec<String>) {
    let Some(entries) = placement["entries"].as_array_mut() else { return };
    let Some(sky) = entries.iter_mut().find(|e| e["kind"] == "sky") else { return };
    let Some(light) = sky["lights"].get_mut(0) else { return };
    let pitch = light["pitch"].as_f64().unwrap_or(1.0) as f32;
    if pitch.to_degrees() >= HORIZON_SUN_PITCH {
        return;
    }
    let Ok(lit) = lighting::read(cache, lightmap) else { return };
    let mut sum = [0.0f64; 3];
    for d in lit.texels.iter().flatten().map(lighting::dominant) {
        for k in 0..3 {
            sum[k] += d[k] as f64;
        }
    }
    let n = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
    if n <= 0.0 {
        return;
    }
    let elevation = (sum[2] / n).asin() as f32;
    if elevation.to_degrees() <= HORIZON_SUN_PITCH {
        return;
    }
    light["pitch"] = json!(elevation);
    light["atmosphere_pitch"] = json!(pitch);
    notes.push(format!(
        "sun: the atmosphere's is at {:.0} degrees, on the horizon; raised to the lightmap's dominant light at {:.0}",
        pitch.to_degrees(),
        elevation.to_degrees()
    ));
}

/// Stage the map into `dir` (which must not hold an earlier staging).
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();
    let mut bsps: Vec<(u32, Option<u32>)> =
        scenario::structure_bsps(cache).iter().map(|(s, l)| (s.datum(), l.map(|t| t.datum()))).collect();
    if bsps.is_empty() {
        let sbsp = cache
            .first(Group::new(b"sbsp"))
            .map(|t| t.datum())
            .ok_or_else(|| Error::Format("the map has no structure BSP".into()))?;
        let lightmap = cache.first(Group::new(b"Lbsp")).map(|t| t.datum());
        bsps.push((sbsp, lightmap));
    }
    let primary_sbsp = bsps[0].0;
    let primary_sbsp_path = cache.tag(primary_sbsp).map(|t| t.name().to_string()).unwrap_or_default();
    let primary_lightmap = bsps[0].1;

    let mut notes = Vec::new();
    let mut table = Shaders::default();
    // Dynamic environment maps reflect the level's own cubemaps, or the
    // sky without them (shader::reflection).
    table.tex.sky = scenario::sky_render_model(cache).and_then(|t| sky::SkyLight::read(t.root));
    table.tex.level_cube = level_cube(cache, &primary_sbsp_path);
    if table.tex.level_cube.is_some() {
        notes.push("dynamic environment maps reflect the level's averaged cubemaps".into());
    }

    let mut bsp_entries = Vec::with_capacity(bsps.len());
    for (bsp_idx, &(sbsp, lightmap)) in bsps.iter().enumerate() {
        let sbsp_path = cache.tag(sbsp).map(|t| t.name().to_string()).unwrap_or_default();
        let collision_info = stage_collision(cache, bsp_idx, sbsp, &sbsp_path, dir, &mut summary)?;
        let geometry = geometry::bsp(cache, sbsp, lightmap)?;
        let skipped = geometry.notes.len();
        if skipped > 0 {
            summary.notes.push(format!("{skipped} mesh(es) on BSP {bsp_idx} without decoded vertices (first: {})", geometry.notes[0]));
        }
        let render = stage_render(cache, bsp_idx, &geometry, lightmap, dir, &mut table, &mut notes)?;
        if let Some(sbsp_tag) = cache.tag(sbsp) {
            let clusters_doc = scenario::extract_clusters_json(&sbsp_tag, bsp_idx);
            write_json(&dir.join(format!("bsp/clusters_{bsp_idx}.json")), &clusters_doc)?;
        }
        let mut bsp = json!({"index": bsp_idx, "tag_path": sbsp_path, "gltf": format!("bsp/bsp_{bsp_idx}.gltf")});
        for (k, v) in render.as_object().into_iter().flatten().chain(collision_info.as_object().into_iter().flatten()) {
            bsp[k] = v.clone();
        }
        bsp_entries.push(bsp);
    }

    let mut placement = scenario::placements(cache)?;
    if let Some(l) = primary_lightmap {
        raise_horizon_sun(cache, l, &mut placement, &mut notes);
    }
    let (moving, doors) = device::stage(cache, &mut placement, dir, &mut notes)?;
    if moving > 0 {
        notes.push(format!("{moving} moving machine placement(s) staged, {doors} of them in parts (h2_door)"));
    }
    let (models, anim_graphs) = stage_models(cache, &mut table, &mut placement, dir, &mut notes)?;
    notes.push(format!("{models} placed object and sky model(s) staged"));
    let (mut total_dec, mut total_dec_models) = (0usize, 0usize);
    for &(sbsp, _) in &bsps {
        let (decorators, decorator_models) = stage_decorators(cache, &mut table, sbsp, &mut placement, dir, &mut notes)?;
        total_dec += decorators;
        total_dec_models += decorator_models;
    }
    if total_dec > 0 {
        notes.push(format!("{total_dec} decorator placement(s) staged through {total_dec_models} decorator model(s)"));
    }
    let volumes = stage_light_volumes(cache, &mut table, &mut placement, dir, &mut notes)?;
    if volumes > 0 {
        notes.push(format!("{volumes} light volume placement(s) staged"));
    }
    let flares = stage_h3_lens_flares(cache, &mut table, &mut placement, dir, &mut notes);
    if flares > 0 {
        notes.push(format!("{flares} attached lens flare(s) staged"));
    }
    summary.notes.extend(notes);
    stage_prop_metadata(cache, &mut placement, &mut summary.notes);
    stage_object_collision(cache, &mut placement, dir, &mut summary.notes)?;
    let shaders = &table.list;
    let mut decal_notes = Vec::new();
    placement["decals"] = json!(decal::stage(cache, dir, &mut decal_notes)?);
    summary.notes.extend(decal_notes);
    let scripts_summary = script::stage(cache, &mut placement, dir, &mut summary.notes)?;

    // Synthesize canonical `vfx_descriptors` and `weather` from placed Halo 3 tags so
    // `gen_ce_level.py` (staged_niagara_fx / sky_and_weather) consumes H3 effects uniformly.
    let mut vfx_descriptors: Vec<Value> = Vec::new();
    let mut vfx_hints: Vec<Value> = Vec::new();
    let mut seen_vfx_hints = std::collections::BTreeSet::new();
    let mut wx_found: Option<String> = None;
    if let Some(entries_arr) = placement["entries"].as_array() {
        for (ei, e) in entries_arr.iter().enumerate() {
            let base_pos = e["pos"].as_array();
            if let Some(atts) = e["h3_attachments"].as_array() {
                for (ai, att) in atts.iter().enumerate() {
                    let grp = att["group"].as_str().unwrap_or("");
                    let tag_name = att["tag"].as_str().unwrap_or("");
                    if tag_name.is_empty() {
                        continue;
                    }
                    let ox = att["offset"][0].as_f64().unwrap_or(0.0);
                    let oy = att["offset"][1].as_f64().unwrap_or(0.0);
                    let oz = att["offset"][2].as_f64().unwrap_or(0.0);
                    let px = base_pos.and_then(|p| p.first()?.as_f64()).unwrap_or(0.0) + ox;
                    let py = base_pos.and_then(|p| p.get(1)?.as_f64()).unwrap_or(0.0) + oy;
                    let pz = base_pos.and_then(|p| p.get(2)?.as_f64()).unwrap_or(0.0) + oz;
                    vfx_descriptors.push(json!({
                        "id": format!("h3_att_{ei}_{ai}"),
                        "source_name": tag_name,
                        "tag_class": grp,
                        "pos": [px, py, pz],
                    }));
                    if seen_vfx_hints.insert((tag_name.to_string(), grp.to_string())) {
                        vfx_hints.push(json!({"source_name": tag_name, "tag_class": grp}));
                    }
                }
            }
            if wx_found.is_none() {
                if let Some(wx) = e["h3_atmosphere"]["weather"].as_str().filter(|s| !s.is_empty()) {
                    wx_found = Some(wx.to_string());
                }
            }
        }
    }
    if let Some(wx) = wx_found {
        if placement.get("weather").is_none() {
            placement["weather"] = json!([{
                "name": wx,
                "palette": [{"index": 0, "tag_path": wx, "name": wx}],
                "systems": [{"system": wx}],
            }]);
        }
    }
    if !vfx_descriptors.is_empty() {
        summary.notes.push(format!("{} Halo 3 placed VFX attachment(s) staged", vfx_descriptors.len()));
        placement["vfx_descriptors"] = json!(vfx_descriptors);
    }

    for (kind, list) in placement.as_object().into_iter().flatten() {
        if let Some(a) = list.as_array() {
            summary.placements.insert(kind.clone(), a.len());
        }
    }
    // Sounds before the placement is written: the devices' sounds go into
    // their entries.
    summary.notes.extend(crate::h3::sound::stage(cache, dir, &mut placement)?);
    write_json(&dir.join("placement.json"), &placement)?;

    let mut materials = serde_json::Map::new();
    for sh in shaders {
        materials.entry(sh.key.clone()).or_insert_with(|| {
            json!({"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "alpha_mode": sh.alpha_mode,
                   "double_sided": sh.double_sided, "base_map": sh.base, "shader": sh.summary})
        });
    }
    write_json(&dir.join("materials.json"), &Value::Object(materials))?;

    let mut seen = std::collections::BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));
    let (zone_sets, world_bounds) = crate::ir::legacy::build_zone_sets_and_world_bounds(
        &bsp_entries,
        scenario::extract_zone_sets(cache, bsps.len()),
    );
    let counts: serde_json::Map<String, Value> = summary.placements.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let mut manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": "halo3_mcc",
        "game": "halo3",
        "map_name": cache.map.name,
        "scenario": cache.map.scenario,
        "map_type": scenario::map_type_name(cache),
        "units": "meters",
        "world_unit_meters": 3.048,
        "gltf_up_axis": "Y",
        "coordinate_contract": {
            "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
            "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
            "yaw_ue_deg": "-degrees(yaw_halo)",
            "halo_wu_to_blam_wu": "identity",
        },
        "world_bounds": world_bounds,
        "bsps": bsp_entries,
        "models": [],
        "animation_graphs": anim_graphs,
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
            "trigger_volumes": placement["trigger_volumes"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    if let Some(sc) = scripts_summary {
        manifest["scripts"] = sc;
    }
    if !vfx_hints.is_empty() {
        manifest["vfx_emitters"] = json!(vfx_hints);
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    crate::ir::legacy::write_wave3_sidecars(
        dir,
        None,
        crate::h3::scenario_ai::extract(cache).as_ref(),
        crate::h3::cinematic::extract(cache).as_ref(),
        Some(&zone_sets),
    )?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

/// Attach destructible physics, damage vitality/responses, and object functions
/// from `crate::h3::props` to placed `scen` / `bloc` entries.
fn stage_prop_metadata(cache: &Cache, placement: &mut Value, notes: &mut Vec<String>) {
    let mut by_key: std::collections::HashMap<(String, String), u32> = std::collections::HashMap::new();
    for t in cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"scen") || t.group == Group::new(b"bloc"))
    {
        if let Some(tag) = cache.tag(t.datum) {
            by_key.insert((tag.group().name().to_string(), tag.name().to_string()), t.datum);
        }
    }
    let mut prop_cache: std::collections::HashMap<u32, serde_json::Map<String, Value>> = std::collections::HashMap::new();
    let mut enriched = 0usize;
    for e in placement["entries"].as_array_mut().into_iter().flatten() {
        let tc = e["tag_class"].as_str().unwrap_or("").to_string();
        let asset = e["asset"].as_str().unwrap_or("").to_string();
        if !matches!(tc.as_str(), "scen" | "bloc") || asset.is_empty() {
            continue;
        }
        let Some(&datum) = by_key.get(&(tc, asset)) else {
            continue;
        };
        let props_map = prop_cache.entry(datum).or_insert_with(|| {
            cache
                .tag(datum)
                .map(|obj| crate::h3::props::extract_prop(cache, &obj).to_h2_prop_json())
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default()
        });
        if !props_map.is_empty() {
            if let Some(obj) = e.as_object_mut() {
                let mut touched = false;
                for (k, v) in props_map {
                    if !obj.contains_key(k) {
                        obj.insert(k.clone(), v.clone());
                        touched = true;
                    }
                }
                if touched {
                    enriched += 1;
                }
            }
        }
    }
    if enriched > 0 {
        notes.push(format!("{enriched} H3 scen/bloc placement(s) enriched with prop physics/damage metadata"));
    }
}

/// Each placed piece of scenery's collision model as `collision/<name>.json`
/// (object space, world units, scaled by the placement), named in its
/// entry's `collision`: tools/level/merge_ce_collision.py adds the
/// triangles to the structure BSP, the simulation's only collision for
/// them (Guardian's man cannons and crates). Placements for some games
/// only and equipment stay out.
fn stage_object_collision(cache: &Cache, placement: &mut Value, dir: &Path, notes: &mut Vec<String>) -> Result<(), Error> {
    let mut by_name: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    for e in &cache.map.tags {
        if let Some(t) = cache.tag(e.datum) {
            let g = t.group().name();
            if matches!(g.as_str(), "coll" | "mode" | "scen" | "bloc" | "mach" | "ctrl") {
                by_name.insert(format!("{}.{g}", t.name()), e.datum);
            }
        }
    }
    let mut written: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    let (mut placed, mut objects) = (0, 0);
    for e in placement["entries"].as_array_mut().into_iter().flatten() {
        // The BSP is the same in every game, so only what every game
        // places goes in (not King's hill markers or a flag's base), and
        // only objects that stand (equipment is picked up).
        let every_game = e["game_types"][0] == "AllGames";
        let stands = matches!(e["tag_class"].as_str(), Some("scen" | "bloc" | "mach" | "ctrl"));
        if e["kind"] != "scenery" || !every_game || !stands {
            continue;
        }
        // Devices that move (device::stage marked them) carry their
        // collision on the simulation machine; in the static BSP it would
        // stand where the part started.
        if e.get("h2_door").is_some() || e.get("h2_motion").is_some() {
            continue;
        }
        let asset_name = e["asset"].as_str().unwrap_or("");
        let coll_opt = e["collision_model"].as_str().map(str::to_string);
        let Some(coll) = coll_opt.clone().or_else(|| (!asset_name.is_empty()).then(|| asset_name.to_string())) else {
            continue;
        };
        // Stage unscaled object-space collision because `h3/scenario.rs` already
        // emits `"scale"` on `placement.json` entries and `merge_ce_collision.py`
        // applies entry scale uniformly across engines.
        let rel = format!("collision/{}.json", sanitize(&coll));
        let staged = match written.get(&rel) {
            Some(r) => r.clone(),
            None => {
                let poses = e["render_model"]
                    .as_str()
                    .and_then(|m| by_name.get(&format!("{m}.mode")))
                    .and_then(|&d| cache.tag(d))
                    .map(|t| crate::h3::model::node_poses(t.root))
                    .unwrap_or_default();
                let mut tris = if coll_opt.is_some() {
                    by_name
                        .get(&format!("{coll}.coll"))
                        .and_then(|&d| cache.tag(d))
                        .map(|t| collision::model_triangles(t.root, &poses, 1.0))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                if tris.is_empty() {
                    let tc_name = e["tag_class"].as_str().unwrap_or("");
                    tris = by_name
                        .get(&format!("{asset_name}.{tc_name}"))
                        .and_then(|&d| cache.tag(d))
                        .map(|t| crate::h3::phantom::solid_triangles(&t))
                        .unwrap_or_default();
                }
                let r = if tris.is_empty() {
                    None
                } else {
                    write_json(&dir.join(&rel), &json!({"tag_path": coll, "units": "halo_wu", "triangles": tris}))?;
                    objects += 1;
                    Some(rel.clone())
                };
                written.insert(rel, r.clone());
                r
            }
        };
        if let Some(r) = staged {
            e["collision"] = json!(r);
            placed += 1;
        }
    }
    notes.push(format!("{placed} scenery placement(s) collide through {objects} staged collision model(s)"));
    Ok(())
}
