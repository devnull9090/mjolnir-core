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

use crate::h2::bitmap::{write_png, Image};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::h2::render::{to_gltf, Gltf, Prim, WU_TO_M};
use crate::h2::stage::{game_material, sanitize, summary_materials, write_json, Summary};
use crate::h3::geometry::{Bsp, Mesh, Part};
use crate::h3::{bitmap, collision, geometry, scenario, shader, Cache, Group};
use crate::Error;

/// The page every surface is lit by until the lightmaps are converted, and
/// its brightness (CE's pages sit near 70%).
const FLAT_PAGE: &str = "h3_flat_light.png";
const FLAT_LIGHT: u8 = 176;
/// The lightmap atlas's page, and the mean its lit texels are scaled to.
const ATLAS_PAGE: &str = "h3_lightmap_0.png";
const ATLAS_MEAN: f32 = 0.6;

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
}

/// MCC Halo 3 stores a cube's faces in the order MCC Halo 2 does (+X, +Y,
/// -X, -Y, +Z, -Z): the index of each D3D face (+X, -X, +Y, -Y, +Z, -Z).
/// Assumed from Halo 2, not yet checked on a Halo 3 cube.
const CUBE_STORED_FOR_D3D: [usize; 6] = [0, 2, 1, 3, 4, 5];

impl Textures {
    fn stage(&mut self, cache: &mut Cache, bitm: u32, image: usize, dir: &Path, notes: &mut Vec<String>) -> Option<String> {
        self.stage_mapped(cache, bitm, image, dir, notes, "", &mut |_| {})
    }

    /// The bitmap's first layer written as a PNG, changed by `f` when
    /// `suffix` is not empty (and named with it).
    fn stage_mapped(
        &mut self,
        cache: &mut Cache,
        bitm: u32,
        image: usize,
        dir: &Path,
        notes: &mut Vec<String>,
        suffix: &str,
        f: &mut dyn FnMut(&mut Image),
    ) -> Option<String> {
        let key = (bitm, image, suffix.to_string());
        if let Some(done) = self.done.get(&key) {
            return done.clone();
        }
        let path = cache.tag(bitm).map(|t| t.name().to_string()).unwrap_or_default();
        let result = bitmap::decode(cache, bitm, image).and_then(|decoded| {
            let mut img = decoded.layers.into_iter().next().ok_or_else(|| Error::Format("no image".into()))?;
            f(&mut img);
            let stem = sanitize(path.rsplit('\\').next().unwrap_or(&path));
            let stem = if image == 0 { stem } else { format!("{stem}_{image}") };
            let mut name = format!("{stem}{suffix}.png");
            // Two bitmaps with one file name in different folders.
            if self.names.get(&name).is_some_and(|&other| other != bitm) {
                name = format!("{stem}_{:04x}{suffix}.png", bitm & 0xFFFF);
            }
            write_png(&dir.join("textures").join(&name), &img)?;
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
        self.tex.stage(self.cache, t.bitmap_datum?, t.image.max(0) as usize, self.dir, self.notes)
    }
    fn mapped(&mut self, t: &bitmap::ShaderTexture, suffix: &str, f: &mut dyn FnMut(&mut Image)) -> Option<String> {
        self.tex.stage_mapped(self.cache, t.bitmap_datum?, t.image.max(0) as usize, self.dir, self.notes, suffix, f)
    }
    fn pixels(&mut self, t: &bitmap::ShaderTexture) -> Option<Image> {
        bitmap::decode(self.cache, t.bitmap_datum?, t.image.max(0) as usize).ok()?.layers.into_iter().next()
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
    fn solid(&mut self, rgba: [u8; 4]) -> Option<String> {
        let name = format!("h3_solid_{:02x}{:02x}{:02x}{:02x}.png", rgba[0], rgba[1], rgba[2], rgba[3]);
        let img = Image { width: 4, height: 4, rgba: rgba.repeat(16) };
        write_png(&self.dir.join("textures").join(&name), &img).ok()?;
        Some(name)
    }
}

fn material(cache: &mut Cache, shader: Option<u32>, dir: &Path, tex: &mut Textures, notes: &mut Vec<String>) -> Material {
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
    let c = shader::convert(&sh, &mut Staging { cache, tex, dir, notes });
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

/// Add a part's triangles to a primitive, in glTF space.
fn add_part(prim: &mut Prim, mesh: &Mesh, part: &Part, frame: Frame, base_scale: [f32; 2], lit: bool) {
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    for t in mesh.triangles(part) {
        for i in t {
            let next = prim.positions.len() as u32;
            let out = *remap.entry(i).or_insert_with(|| {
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
                prim.uv1.push(if lit { mesh.lightmap_uv.get(i as usize).copied().unwrap_or([0.5, 0.5]) } else { [0.5, 0.5] });
                prim.incident.push([0.0; 3]);
                prim.order.push(i);
                prim.node.push([0.0]);
                next
            });
            prim.indices.push(out);
        }
    }
}

/// The lightmap BSP's light as one page, and its mean over the lit texels.
///
/// The tag's first bitmap (+0xE0) is an array of layer pairs, a pair per
/// spherical-harmonic coefficient. In a pair's first layer the colour
/// channels hold the coefficient's chroma and alpha its luminance (measured
/// on guardian: alpha is 0 wherever the atlas is unused, and small where it
/// is lit, the range being a high dynamic one). The page is the constant
/// term alone, chroma x luminance, scaled so the lit texels average
/// [`ATLAS_MEAN`], as the pages of the other games do; the directional terms
/// are left out. Unlit texels take their lit neighbours' light, so a chart's
/// edge does not filter to black.
fn light_atlas(cache: &mut Cache, lightmap: u32, notes: &mut Vec<String>) -> Option<(Image, [u8; 3])> {
    let bitmap = {
        let tag = cache.tag(lightmap)?;
        let b = tag.root.tagref(0xE0)?;
        (b.group() == Group::new(b"bitm")).then(|| b.datum())?
    };
    let decoded = match bitmap::decode(cache, bitmap, 0) {
        Ok(d) => d,
        Err(e) => {
            notes.push(format!("the lightmap bitmap did not decode: {e}"));
            return None;
        }
    };
    let first = decoded.layers.first()?;
    let (w, h) = (first.width as usize, first.height as usize);
    let mut light: Vec<Option<[f32; 3]>> = first
        .rgba
        .chunks_exact(4)
        .map(|p| (p[3] > 0).then(|| std::array::from_fn(|k| p[k] as f32 / 255.0 * p[3] as f32 / 255.0)))
        .collect();
    let lit: Vec<[f32; 3]> = light.iter().flatten().copied().collect();
    if lit.is_empty() {
        return None;
    }
    let mean = lit.iter().map(|c| (c[0] + c[1] + c[2]) / 3.0).sum::<f32>() / lit.len() as f32;
    let gain = if mean > 0.0 { ATLAS_MEAN / mean } else { 1.0 };
    for _ in 0..4 {
        let from = light.clone();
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
                    light[y * w + x] = Some(sum.map(|v| v / n));
                }
            }
        }
    }
    let byte = |v: f32| (v * gain * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut total = [0.0f64; 3];
    for c in &lit {
        for k in 0..3 {
            total[k] += (c[k] * gain).min(1.0) as f64;
        }
    }
    let average: [u8; 3] = std::array::from_fn(|k| (total[k] / lit.len() as f64 * 255.0).round() as u8);
    let rgba = light
        .iter()
        .flat_map(|c| match c {
            Some(c) => [byte(c[0]), byte(c[1]), byte(c[2]), 255],
            None => [average[0], average[1], average[2], 255],
        })
        .collect();
    Some((Image { width: first.width, height: first.height, rgba }, average))
}

/// Write `bsp/bsp_0.gltf` and `bsp/instances.json`; the manifest fields.
fn stage_render(
    cache: &mut Cache,
    bsp: &Bsp,
    lightmap: Option<u32>,
    dir: &Path,
    notes: &mut Vec<String>,
) -> Result<(Value, Vec<Material>), Error> {
    let atlas = lightmap.and_then(|l| light_atlas(cache, l, notes));
    let mut tex = Textures::default();
    // One material per distinct shader tag.
    let mut index: BTreeMap<Option<u32>, usize> = BTreeMap::new();
    let mut shaders: Vec<Material> = Vec::new();
    let slots: Vec<usize> = bsp
        .materials
        .iter()
        .map(|&d| {
            *index.entry(d).or_insert_with(|| {
                shaders.push(material(cache, d, dir, &mut tex, notes));
                shaders.len() - 1
            })
        })
        .collect();
    let mut order: Vec<(usize, usize)> = Vec::new();
    // A primitive per (shader, lightmap page): page 1 is the atlas, page 0
    // the flat one.
    let mut prims: BTreeMap<(usize, usize), Prim> = BTreeMap::new();
    let has_atlas = atlas.is_some();
    let mut add = |mesh: &Mesh, frame: Frame, own: bool| {
        let lit = own && has_atlas && mesh.lightmap_uv.len() == mesh.vertices.len() && !mesh.vertices.is_empty();
        let key = |s: usize| (s, usize::from(lit));
        for part in &mesh.parts {
            let Some(&s) = usize::try_from(part.material).ok().and_then(|m| slots.get(m)) else { continue };
            if !shaders[s].drawn {
                continue;
            }
            if !prims.contains_key(&key(s)) {
                order.push(key(s));
            }
            add_part(prims.entry(key(s)).or_default(), mesh, part, frame, shaders[s].base_scale, lit);
        }
    };
    for &m in &bsp.clusters {
        if let Some(mesh) = bsp.meshes.get(m) {
            add(mesh, Frame::IDENTITY, true);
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
        let mut names: Vec<&str> = mesh
            .parts
            .iter()
            .filter_map(|p| usize::try_from(p.material).ok().and_then(|m| slots.get(m)))
            .map(|&s| shaders[s].key.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        placed.push(json!({
            "index": i, "name": inst.name, "definition": inst.mesh,
            "scale": inst.scale, "forward": inst.axes[0], "left": inst.axes[1], "up": inst.axes[2],
            "pos": inst.origin, "min": lo, "max": hi, "shaders": names,
        }));
        add(mesh, frame, false);
    }
    let listing = dir.join("bsp").join("instances.json");
    let text = serde_json::to_string(&json!({"units": "halo_wu", "instances": placed})).unwrap_or_default();
    std::fs::write(&listing, text).map_err(|e| Error::Io(listing.clone(), e))?;

    // The flat page takes the atlas's mean light, so what it lights sits with
    // the lightmapped clusters.
    let level = atlas.as_ref().map(|(_, mean)| *mean).unwrap_or([FLAT_LIGHT; 3]);
    let flat = Image { width: 4, height: 4, rgba: [level[0], level[1], level[2], 255].repeat(16) };
    write_png(&dir.join("textures").join(FLAT_PAGE), &flat)?;
    let mut pages = vec![FLAT_PAGE];
    match &atlas {
        Some((image, _)) => {
            write_png(&dir.join("textures").join(ATLAS_PAGE), image)?;
            pages.push(ATLAS_PAGE);
            notes.push(format!(
                "lighting: the clusters take the lightmap's constant term ({ATLAS_PAGE}); instance geometry is lit by its mean ({FLAT_PAGE})"
            ));
        }
        None => notes.push(format!("lightmaps are not converted: every surface is lit by one flat page ({FLAT_PAGE})")),
    }

    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    for &(s, page) in &order {
        let p = &prims[&(s, page)];
        let sh = &shaders[s];
        let extras = json!({"halo": {
            "tag_path": sh.summary["tag_path"], "shader_class": sh.class, "material": sh.key,
            "lightmap_index": page, "lightmap_texture": pages[page],
        }});
        let m = gltf.material(&format!("{}__lm{page}", sh.key), sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        vertices += p.positions.len();
        triangles += p.indices.len() / 3;
        primitives.push(gltf.primitive(p, m));
    }
    gltf.write(&dir.join("bsp"), "bsp_0", primitives)?;
    Ok((
        json!({"surfaces": order.len(), "vertices": vertices, "triangles": triangles, "lightmap_pages": pages}),
        shaders,
    ))
}

/// Write `bsp/collision_0.json` and its `.bin`; the manifest fields.
fn stage_collision(cache: &mut Cache, sbsp: u32, path: &str, dir: &Path, summary: &mut Summary) -> Result<Value, Error> {
    let col = collision::read(cache, sbsp)?;
    summary.bsp_surfaces = col.bsp_surfaces;
    summary.instances = col.instances;
    summary.instance_surfaces = col.instance_surfaces;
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
    let bin = dir.join("bsp").join("collision_0.bin");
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
        "bsp_index": 0,
        "bin": "bsp/collision_0.bin",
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
    write_json(&dir.join("bsp").join("collision_0.json"), &meta)?;
    Ok(json!({
        "collision": "bsp/collision_0.json",
        "collision_bin": "bsp/collision_0.bin",
        "collision_counts": counts,
        "collision_materials": summary_materials(&meta),
        "world_bounds": {"min": lo, "max": hi, "units": "halo_wu"},
    }))
}

/// Stage the map into `dir` (which must not hold an earlier staging).
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();
    let bsps: Vec<(u32, Option<u32>)> =
        scenario::structure_bsps(cache).iter().map(|(s, l)| (s.datum(), l.map(|t| t.datum()))).collect();
    if bsps.len() > 1 {
        summary.notes.push(format!("{} structure BSPs; only BSP 0 is staged", bsps.len()));
    }
    let (sbsp, lightmap) = match bsps.first() {
        Some(&(s, l)) => (s, l),
        // No BSP block read: the map's only sbsp and lightmap BSP tags.
        None => (
            cache.first(Group::new(b"sbsp")).map(|t| t.datum()).ok_or_else(|| Error::Format("the map has no structure BSP".into()))?,
            cache.first(Group::new(b"Lbsp")).map(|t| t.datum()),
        ),
    };
    let sbsp_path = cache.tag(sbsp).map(|t| t.name().to_string()).unwrap_or_default();

    let collision_info = stage_collision(cache, sbsp, &sbsp_path, dir, &mut summary)?;
    let geometry = geometry::bsp(cache, sbsp, lightmap)?;
    let skipped = geometry.notes.len();
    if skipped > 0 {
        summary.notes.push(format!("{skipped} mesh(es) without decoded vertices (first: {})", geometry.notes[0]));
    }
    let mut notes = Vec::new();
    let (render, shaders) = stage_render(cache, &geometry, lightmap, dir, &mut notes)?;
    summary.notes.extend(notes);

    let placement = scenario::placements(cache)?;
    for (kind, list) in placement.as_object().into_iter().flatten() {
        if let Some(a) = list.as_array() {
            summary.placements.insert(kind.clone(), a.len());
        }
    }
    write_json(&dir.join("placement.json"), &placement)?;

    let mut materials = serde_json::Map::new();
    for sh in &shaders {
        materials.entry(sh.key.clone()).or_insert_with(|| {
            json!({"tag_path": sh.summary["tag_path"], "shader_class": sh.class, "alpha_mode": sh.alpha_mode,
                   "double_sided": sh.double_sided, "base_map": sh.base, "shader": sh.summary})
        });
    }
    write_json(&dir.join("materials.json"), &Value::Object(materials))?;

    let mut seen = std::collections::BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));
    let mut bsp = json!({"tag_path": sbsp_path, "gltf": "bsp/bsp_0.gltf"});
    for (k, v) in render.as_object().into_iter().flatten().chain(collision_info.as_object().into_iter().flatten()) {
        bsp[k] = v.clone();
    }
    let counts: serde_json::Map<String, Value> = summary.placements.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": "halo3_mcc",
        "game": "halo3",
        "map_name": cache.map.name,
        "scenario": cache.map.scenario,
        "map_type": "Multiplayer",
        "units": "meters",
        "world_unit_meters": 3.048,
        "gltf_up_axis": "Y",
        "coordinate_contract": {
            "halo_wu_to_gltf_m": "(x, z, -y) * 3.048",
            "halo_wu_to_ue_cm": "(x, -y, z) * 304.8",
            "yaw_ue_deg": "-degrees(yaw_halo)",
            "halo_wu_to_blam_wu": "identity",
        },
        "world_bounds": bsp["world_bounds"].clone(),
        "bsps": [bsp],
        "models": [],
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    write_json(&dir.join("manifest.json"), &manifest)?;
    Ok(summary)
}
