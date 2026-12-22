//! Halo 1 shader tag readers (`senv`, `soso`, `schi`, `scex`, `sgla`, `swat`,
//! `spla`, `smet`, `sotr`) emitting `materials.json` entries compatible with
//! `tools/level/ce_material_spec.py` and `crate::ir::legacy`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Value};

use crate::h1::bitmap;
use crate::h1::cache::Group;
use crate::h1::Cache;
use crate::h2::bitmap::{write_dds, write_png};
use crate::h2::stage::sanitize;

/// Staged Halo 1 shader summary.
pub struct StagedShader {
    pub key: String,
    pub class: String,
    pub alpha_mode: &'static str,
    pub double_sided: bool,
    pub base_map: Option<String>,
    pub summary: Value,
}

/// Texture deduplication cache for a Halo 1 staging pass.
#[derive(Default)]
pub struct TextureStager {
    staged_2d: BTreeMap<(u32, usize), Option<String>>,
    staged_alpha: BTreeMap<(u32, usize), bool>,
    staged_cube: BTreeMap<(u32, usize), Option<Vec<String>>>,
    used_names: BTreeMap<String, u32>,
}

impl TextureStager {
    /// Returns whether a previously staged 2D bitmap contained any non-opaque alpha (`a < 255`).
    pub fn has_alpha(&self, datum: u32, index: usize) -> bool {
        self.staged_alpha.get(&(datum, index)).copied().unwrap_or(false)
    }
    /// Stage submap `index` of bitmap tag `datum` as PNG (and `.dds` mip chain
    /// beside it when the bitmap uses faded mips, e.g. CE detail maps).
    pub fn stage_2d(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        index: usize,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> Option<String> {
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        if let Some(existing) = self.staged_2d.get(&(datum, index)) {
            return existing.clone();
        }
        let path = cache
            .map
            .entry(datum)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("bitm_{datum:08x}"));
        // Every level the tag ships: the mipmaps are the tag's own (faded
        // towards grey on detail maps, cut for alpha-tested ones), so they go
        // out beside the PNG for the import to keep, as halo2ue wrote them.
        let result = bitmap::decode_2d(cache, datum, index, true).and_then(|levels| {
            let raw_stem = texture_stem(&path);
            let base_stem = if raw_stem.is_empty() {
                format!("bitm_{datum:08x}")
            } else {
                raw_stem
            };
            let stem = if index == 0 { base_stem } else { format!("{base_stem}_{index}") };
            let mut name = format!("{stem}.png");
            if self.used_names.get(&name).is_some_and(|&other| other != datum) {
                name = format!("{stem}_{:04x}.png", datum & 0xFFFF);
            }
            let png_path = dir.join("textures").join(&name);
            let has_alpha = levels[0].rgba.chunks_exact(4).any(|p| p[3] < 255);
            write_png(&png_path, &levels[0])?;
            if levels.len() > 1 {
                let dds_path = dir.join("textures").join(name.replace(".png", ".dds"));
                write_dds(&dds_path, &levels)?;
            }
            self.used_names.insert(name.clone(), datum);
            self.staged_alpha.insert((datum, index), has_alpha);
            Ok(name)
        });
        let out = match result {
            Ok(name) => Some(name),
            Err(e) => {
                notes.push(format!("bitmap {path}: {e}"));
                None
            }
        };
        self.staged_2d.insert((datum, index), out.clone());
        out
    }

    /// Stage a Halo 1 decal bitmap, baking multiply (`fb_blend == 1`, gain 1.0)
    /// or double-multiply (`fb_blend == 2`, gain 2.0) into black + alpha,
    /// returning `(png_filename, width, height)`.
    pub fn stage_decal(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        fb_blend: u16,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> Option<(String, u32, u32)> {
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        let sub = bitmap::submaps(cache, datum).into_iter().next()?;
        let (w, h) = (sub.width as u32, sub.height as u32);
        if !matches!(fb_blend, 1 | 2) {
            let png = self.stage_2d(cache, datum, 0, dir, notes)?;
            return Some((png, w, h));
        }
        let cache_key = (datum, 10_000 + fb_blend as usize);
        if let Some(existing) = self.staged_2d.get(&cache_key) {
            return existing.clone().map(|f| (f, w, h));
        }
        let path = cache
            .map
            .entry(datum)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("bitm_{datum:08x}"));
        let gain = if fb_blend == 2 { 2.0f32 } else { 1.0f32 };
        let result = bitmap::decode_2d(cache, datum, 0, false).and_then(|mut levels| {
            for lvl in &mut levels {
                for p in lvl.rgba.chunks_exact_mut(4) {
                    let luma = 0.299 * (p[0] as f32 / 255.0)
                        + 0.587 * (p[1] as f32 / 255.0)
                        + 0.114 * (p[2] as f32 / 255.0);
                    let a = (1.0 - gain * luma).max(0.0) * (p[3] as f32 / 255.0);
                    p.copy_from_slice(&[0, 0, 0, (a * 255.0).round().clamp(0.0, 255.0) as u8]);
                }
            }
            let raw_stem = texture_stem(&path);
            let base_stem = if raw_stem.is_empty() {
                format!("bitm_{datum:08x}")
            } else {
                raw_stem
            };
            let suffix = if fb_blend == 2 { "__dec_dm" } else { "__dec_m" };
            let mut name = format!("{base_stem}{suffix}.png");
            if self.used_names.get(&name).is_some_and(|&other| other != datum) {
                name = format!("{base_stem}_{:04x}{suffix}.png", datum & 0xFFFF);
            }
            write_png(&dir.join("textures").join(&name), &levels[0])?;
            self.used_names.insert(name.clone(), datum);
            Ok(name)
        });
        let out = match result {
            Ok(name) => Some(name),
            Err(e) => {
                notes.push(format!("decal bitmap {path}: {e}"));
                None
            }
        };
        self.staged_2d.insert(cache_key, out.clone());
        out.map(|f| (f, w, h))
    }

    /// Stage a 6-face cubemap as `<stem>__face0..5.png` in D3D order.
    pub fn stage_cube(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        index: usize,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if datum == 0 || datum == u32::MAX {
            return None;
        }
        if let Some(existing) = self.staged_cube.get(&(datum, index)) {
            return existing.clone();
        }
        let path = cache
            .map
            .entry(datum)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("cube_{datum:08x}"));
        let result = bitmap::decode_cube(cache, datum, index).and_then(|faces| {
            let raw_stem = texture_stem(&path);
            let stem = if raw_stem.is_empty() {
                format!("cube_{datum:08x}")
            } else {
                raw_stem
            };
            let mut names = Vec::with_capacity(6);
            for (fi, face) in faces.iter().enumerate() {
                let name = if index == 0 { format!("{stem}__face{fi}.png") } else { format!("{stem}_{index}__face{fi}.png") };
                write_png(&dir.join("textures").join(&name), face)?;
                names.push(name);
            }
            Ok(names)
        });
        let out = match result {
            Ok(names) => Some(names),
            Err(e) => {
                notes.push(format!("cubemap {path}: {e}"));
                None
            }
        };
        self.staged_cube.insert((datum, index), out.clone());
        out
    }
}

/// Shader deduplication table for a Halo 1 staging pass.
#[derive(Default)]
pub struct ShaderTable {
    pub tex: TextureStager,
    pub by_datum: BTreeMap<u32, usize>,
    pub list: Vec<StagedShader>,
    used_keys: BTreeMap<String, u32>,
}

fn clean_scale(v: f32) -> f32 {
    if v.is_finite() && v != 0.0 {
        v
    } else {
        1.0
    }
}

fn clamp01(v: f32, default: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        default
    }
}

fn clean_vec3(v: [f32; 3], default: [f32; 3]) -> [f32; 3] {
    [
        if v[0].is_finite() { v[0] } else { default[0] },
        if v[1].is_finite() { v[1] } else { default[1] },
        if v[2].is_finite() { v[2] } else { default[2] },
    ]
}

fn insert_radiosity_header(summary: &mut Value, cache: &Cache, datum: u32) {
    let Some((_, root)) = cache.map.tag(datum) else { return };
    let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
    if !summary["tag"].is_object() {
        summary["tag"] = json!({});
    }
    if let Some(obj) = summary["tag"].as_object_mut() {
        obj.insert("radiosity_flags".into(), json!(root.u16(0x00)));
        obj.insert("detail_level".into(), json!(root.u16(0x02)));
        obj.insert("power".into(), json!(clean_f(root.f32(0x04))));
        obj.insert("color_of_emitted_light".into(), json!(clean_vec3(root.vec3(0x08), [0.0, 0.0, 0.0])));
        obj.insert("tint_color".into(), json!(clean_vec3(root.vec3(0x14), [0.0, 0.0, 0.0])));
        obj.insert("material_type".into(), json!(root.u16(0x22)));
        obj.insert("shader_type".into(), json!(root.u16(0x24)));
    }
}

fn empty_env_summary(tag_path: &str, class: &str) -> Value {
    json!({
        "tag_path": tag_path,
        "shader_class": class,
        "shader_type": 0,
        "shader_flags": 0,
        "base_map": Value::Null,
        "fogged": true,
        "detail": {},
        "bump": {},
        "self_illum": {},
        "specular": { "flags": 0, "brightness": 0.0 },
    })
}

impl ShaderTable {
    pub fn ensure(&mut self, cache: &mut Cache, datum: u32, dir: &Path, notes: &mut Vec<String>) -> usize {
        if let Some(&idx) = self.by_datum.get(&datum) {
            return idx;
        }
        let sh = self.stage_shader(cache, datum, dir, notes);
        let idx = self.list.len();
        self.list.push(sh);
        self.by_datum.insert(datum, idx);
        idx
    }

    /// Use full sanitized tag path as the material key (matching `halo2ue` and
    /// `merge_ce_collision.py`), falling back to `shader_<datum>` when empty.
    fn unique_key(&mut self, datum: u32, tag_path: &str) -> String {
        let base = sanitize(tag_path);
        let mut key = if base.is_empty() {
            format!("shader_{datum:08x}")
        } else {
            base
        };
        if self.used_keys.get(&key).is_some_and(|&other| other != datum) {
            key = format!("{key}_{:04x}", datum & 0xFFFF);
        }
        self.used_keys.insert(key.clone(), datum);
        key
    }

    fn stage_shader(&mut self, cache: &mut Cache, datum: u32, dir: &Path, notes: &mut Vec<String>) -> StagedShader {
        let Some((entry_group, tag_path)) = cache.map.entry(datum).map(|e| (e.group, e.name.clone())) else {
            return StagedShader {
                key: format!("halo_shader_missing_{datum:08x}"),
                class: "senv".into(),
                alpha_mode: "OPAQUE",
                double_sided: true,
                base_map: None,
                summary: empty_env_summary("", "senv"),
            };
        };
        let key = self.unique_key(datum, &tag_path);

        let mut sh = if entry_group == Group::new(b"senv") {
            self.stage_senv(cache, datum, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"soso") {
            self.stage_soso(cache, datum, entry_group, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"smet") {
            self.stage_smet(cache, datum, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"schi") || entry_group == Group::new(b"scex") || entry_group == Group::new(b"sotr") {
            self.stage_chicago(cache, datum, entry_group, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"sgla") {
            self.stage_sgla(cache, datum, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"swat") {
            self.stage_swat(cache, datum, key, tag_path, dir, notes)
        } else if entry_group == Group::new(b"spla") {
            self.stage_spla(cache, datum, key, tag_path, dir, notes)
        } else {
            notes.push(format!("shader {tag_path} ({}): fallback opaque mapping", entry_group.name()));
            StagedShader {
                key,
                class: entry_group.name(),
                alpha_mode: "OPAQUE",
                double_sided: false,
                base_map: None,
                summary: empty_env_summary(&tag_path, &entry_group.name()),
            }
        };
        insert_radiosity_header(&mut sh.summary, cache, datum);
        sh
    }

    fn stage_senv(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "senv".into(),
                alpha_mode: "OPAQUE",
                double_sided: false,
                base_map: None,
                summary: empty_env_summary(&tag_path, "senv"),
            };
        };
        let bitm = Group::new(b"bitm");
        let env_flags = root.u16(0x28);
        let shader_type = root.u16(0x2A);
        let diffuse_flags = root.u16(0x6C);
        let base_ref = root.tagref_group(0x88, bitm);
        let det_func = root.u16(0xB0);
        let prim_scale = clean_scale(root.f32(0xB4));
        let prim_ref = root.tagref_group(0xB8, bitm);
        let sec_scale = clean_scale(root.f32(0xC8));
        let sec_ref = root.tagref_group(0xCC, bitm);
        let micro_func = root.u16(0xF4);
        let micro_scale = clean_scale(root.f32(0xF8));
        let micro_ref = root.tagref_group(0xFC, bitm);
        let material_color = {
            let c = root.vec3(0x10C);
            if c.iter().all(|v| v.is_finite()) && c.iter().any(|&v| v > 0.0) {
                c
            } else {
                [1.0, 1.0, 1.0]
            }
        };
        let bump_scale = clean_scale(root.f32(0x124));
        let bump_ref = root.tagref_group(0x128, bitm);
        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
        let u_anim_fn = root.u16(0x150);
        let u_anim_period = clean_f(root.f32(0x154));
        let u_anim_scale = clean_f(root.f32(0x158));
        let v_anim_fn = root.u16(0x15C);
        let v_anim_period = clean_f(root.f32(0x160));
        let v_anim_scale = clean_f(root.f32(0x164));
        // Verified on live H1 MCC senv tags (damnation, chillout, sidewinder):
        // self-illum 3 channels (stride 0x3C = 60 B each, 3 * 0x3C = 0xB4 = 0x250 - 0x19C)
        // at +0x19C (primary), +0x1D8 (secondary), +0x214 (plasma);
        // each channel: on RGB +0x00, off RGB +0x0C, function u16 +0x18, period f32 +0x1C, phase f32 +0x20.
        let read_si_ch = |base_off: usize| -> Value {
            json!({
                "on": clean_vec3(root.vec3(base_off), [0.0, 0.0, 0.0]),
                "off": clean_vec3(root.vec3(base_off + 0x0C), [0.0, 0.0, 0.0]),
                "function": root.u16(base_off + 0x18),
                "period": clean_f(root.f32(base_off + 0x1C)),
                "phase": clean_f(root.f32(base_off + 0x20)),
            })
        };
        let si_pri_on = clean_vec3(root.vec3(0x19C), [0.0, 0.0, 0.0]);
        let si_channels = [read_si_ch(0x19C), read_si_ch(0x1D8), read_si_ch(0x214)];
        let si_scale = clean_scale(root.f32(0x250));
        let si_ref = root.tagref_group(0x254, bitm);
        let spec_flags = root.u16(0x27C);
        let spec_bright = root.f32(0x290);
        let spec_perp = clean_vec3(root.vec3(0x2A8), [1.0, 1.0, 1.0]);
        let spec_para = clean_vec3(root.vec3(0x2B4), [1.0, 1.0, 1.0]);
        let refl_type = root.u16(0x2D2);
        // `lightmap_brightness_scale` sits at +0x2D4 (immediately after reflection_type u16 at +0x2D2);
        // +0x2D8..+0x2F4 is 28 B of zero padding before perpendicular_brightness at +0x2F4.
        let refl_lbs = clamp01(root.f32(0x2D4), 1.0);
        let refl_perp = root.f32(0x2F4);
        let refl_para = root.f32(0x2F8);
        let refl_cube = root.tagref_group(0x324, bitm);

        let dims_of = |cache: &Cache, r: Option<u32>| -> Value {
            r.and_then(|d| bitmap::submaps(cache, d).into_iter().next())
                .map(|s| json!({ "width": s.width, "height": s.height }))
                .unwrap_or(Value::Null)
        };
        let base_dims = dims_of(cache, base_ref);
        let prim_dims = dims_of(cache, prim_ref);
        let sec_dims = dims_of(cache, sec_ref);
        let micro_dims = dims_of(cache, micro_ref);

        let base = base_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let prim = prim_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let sec = sec_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let micro = micro_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let bump = bump_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let si_map = si_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let cube = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));

        let base_has_alpha = base_ref.is_some_and(|d| self.tex.has_alpha(d, 0));
        // Halo 1 `senv` `flags & 1` (`alpha_tested`) tests `Bump.a > 0x7F` (falling back
        // to `base_has_alpha` only when no bump map is bound). Keep `base_map_has_alpha`
        // tracking the base bitmap's own alpha for blended-ground grass detection.
        let bump_has_alpha = bump_ref.is_some_and(|d| self.tex.has_alpha(d, 0));
        let alpha_tested = (env_flags & 1) != 0 && if bump_ref.is_some() { bump_has_alpha } else { base_has_alpha };
        let alpha_mode = if alpha_tested { "MASK" } else { "OPAQUE" };
        let double_sided = false;
        let bump_own = bump_ref.is_some_and(|d| crate::h1::bitmap::map_owned(cache, d));

        let mut summary = json!({
            "tag_path": tag_path,
            "shader_class": "senv",
            "shader_type": shader_type,
            "shader_flags": env_flags,
            "base_map": base,
            "base_map_has_alpha": base_has_alpha,
            "fogged": true,
            "detail": {
                "function": det_func,
                "primary": prim,
                "primary_scale": prim_scale,
                "secondary": sec,
                "secondary_scale": sec_scale,
                "micro": micro,
                "micro_scale": micro_scale,
                "micro_function": micro_func,
            },
            "bump": { "map": bump, "scale": bump_scale, "map_owned": bump_own },
            "self_illum": {
                "map": si_map,
                "map_scale": si_scale,
                "on_color": si_pri_on,
                "channels": si_map.as_ref().map(|_| json!(si_channels)),
            },
            "specular": {
                "flags": spec_flags,
                "brightness": clamp01(spec_bright, 0.0),
                "perpendicular_color": spec_perp,
                "parallel_color": spec_para,
            },
            "tag": {
                "diffuse_flags": diffuse_flags,
                "material_color": material_color,
                "u_animation_function": u_anim_fn,
                "u_animation_period": u_anim_period,
                "u_animation_scale": u_anim_scale,
                "v_animation_function": v_anim_fn,
                "v_animation_period": v_anim_period,
                "v_animation_scale": v_anim_scale,
                "base_map": base_dims,
                "primary_detail_map": prim_dims,
                "secondary_detail_map": sec_dims,
                "micro_detail_map": micro_dims,
                "lightmap_brightness_scale": refl_lbs,
            },
        });
        if let Some(faces) = cube {
            summary["reflection"] = json!({
                "cube_map": faces,
                "type": refl_type,
                "perp_brightness": clamp01(refl_perp, 0.0),
                "para_brightness": clamp01(refl_para, 0.0),
                "lightmap_brightness_scale": refl_lbs,
            });
        }
        StagedShader {
            key,
            class: "senv".into(),
            alpha_mode,
            double_sided,
            base_map: base,
            summary,
        }
    }

    fn stage_soso(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        group: Group,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: group.name(),
                alpha_mode: "OPAQUE",
                double_sided: false,
                base_map: None,
                summary: empty_env_summary(&tag_path, &group.name()),
            };
        };
        let bitm = Group::new(b"bitm");
        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
        // Binary-verified on live H1 MCC soso tags (bloodgulch, chillout, damnation):
        // flags +0x28, change_color_source +0x4C, self_illum (+0x70 color_source, +0x72 fn,
        // +0x74 period, +0x78 lower RGB, +0x84 upper RGB), map_u/v_scale +0x9C/+0xA0,
        // base +0xA4, multipurpose +0xBC, detail_function +0xD4, detail_mask +0xD6,
        // detail_scale +0xD8, detail_map +0xDC, detail_map_v_scale +0xEC,
        // u/v/rot anims +0xFC..+0x134, reflection falloff/cutoff +0x13C/+0x140,
        // perp brightness/tint +0x144/+0x148, para brightness/tint +0x154/+0x158, cube +0x164.
        let model_flags = root.u16(0x28);
        let change_color_source = root.u16(0x4C);
        let si_color_source = root.u16(0x70);
        let si_fn = root.u16(0x72);
        let si_period = clean_f(root.f32(0x74));
        let si_lower = clean_vec3(root.vec3(0x78), [0.0, 0.0, 0.0]);
        let si_upper = clean_vec3(root.vec3(0x84), [0.0, 0.0, 0.0]);
        let map_u_scale = clean_scale(root.f32(0x9C));
        let map_v_scale = clean_scale(root.f32(0xA0));
        let base_ref = root.tagref_group(0xA4, bitm);
        let multi_ref = root.tagref_group(0xBC, bitm);
        let det_func = root.u16(0xD4);
        let det_mask = root.u16(0xD6);
        let det_scale = clean_scale(root.f32(0xD8));
        let det_ref = root.tagref_group(0xDC, bitm);
        let det_v_scale = clean_scale(root.f32(0xEC));
        let u_anim_fn = root.u16(0xFE);
        let u_anim_period = clean_f(root.f32(0x100));
        let u_anim_phase = clean_f(root.f32(0x104));
        let u_anim_scale = clean_f(root.f32(0x108));
        let v_anim_fn = root.u16(0x10E);
        let v_anim_period = clean_f(root.f32(0x110));
        let v_anim_phase = clean_f(root.f32(0x114));
        let v_anim_scale = clean_f(root.f32(0x118));
        let r_anim_fn = root.u16(0x11E);
        let r_anim_period = clean_f(root.f32(0x120));
        let r_anim_phase = clean_f(root.f32(0x124));
        let r_anim_scale = clean_f(root.f32(0x128));
        let r_anim_center = [clean_f(root.f32(0x12C)), clean_f(root.f32(0x130))];
        let refl_falloff = clean_f(root.f32(0x13C));
        let refl_cutoff = clean_f(root.f32(0x140));
        let refl_perp = root.f32(0x144);
        let refl_perp_tint = clean_vec3(root.vec3(0x148), [1.0, 1.0, 1.0]);
        let refl_para = root.f32(0x154);
        let refl_para_tint = clean_vec3(root.vec3(0x158), [1.0, 1.0, 1.0]);
        let refl_cube = root.tagref_group(0x164, bitm);

        let base = base_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let multi = multi_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let detail = det_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let cube = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));

        // H1 soso flags: bit 1 = two_sided, bit 2 = NOT alpha-tested (inverted!).
        // Only mark MASK when the base texture actually carries non-opaque alpha
        // so opaque DXT1 rocks/scenery remain OPAQUE (matching Halo 1's rasterizer).
        let base_has_alpha = base_ref.is_some_and(|d| self.tex.has_alpha(d, 0));
        let double_sided = model_flags & 2 != 0;
        let alpha_tested = group == Group::new(b"soso") && (model_flags & 4) == 0 && base_has_alpha;
        let alpha_mode = if alpha_tested { "MASK" } else { "OPAQUE" };

        let mut summary = json!({
            "tag_path": tag_path,
            "shader_class": group.name(),
            "shader_flags": model_flags,
            "base_map": base,
            "base_map_has_alpha": base_has_alpha,
            "fogged": true,
            "model": {
                "flags": model_flags,
                "multipurpose": multi,
                "detail_scale": det_scale,
                "detail_mask": det_mask,
                "change_color_source": change_color_source,
                "self_illum": {
                    "lower": si_lower,
                    "upper": si_upper,
                    "function": si_fn,
                    "period": si_period,
                },
                "reflection_falloff": refl_falloff,
                "reflection_cutoff": refl_cutoff,
            },
            "detail": {
                "function": det_func,
                "primary": detail,
                "primary_scale": det_scale,
                "secondary": Value::Null,
                "secondary_scale": 1.0,
                "micro": Value::Null,
                "micro_scale": 1.0,
                "micro_function": 0,
            },
            "bump": {},
            "self_illum": {},
            "specular": {
                "flags": 0,
                "brightness": 0.0,
                "perpendicular_color": refl_perp_tint,
                "parallel_color": refl_para_tint,
            },
            "tag": {
                "map_u_scale": map_u_scale,
                "map_v_scale": map_v_scale,
                "detail_map_v_scale": det_v_scale,
                "self_illumination_color_source": si_color_source,
                "u_animation_function": u_anim_fn,
                "u_animation_period": u_anim_period,
                "u_animation_phase": u_anim_phase,
                "u_animation_scale": u_anim_scale,
                "v_animation_function": v_anim_fn,
                "v_animation_period": v_anim_period,
                "v_animation_phase": v_anim_phase,
                "v_animation_scale": v_anim_scale,
                "rotation_animation_function": r_anim_fn,
                "rotation_animation_period": r_anim_period,
                "rotation_animation_phase": r_anim_phase,
                "rotation_animation_scale": r_anim_scale,
                "rotation_animation_center": r_anim_center,
            },
        });
        if let Some(faces) = cube {
            summary["reflection"] = json!({
                "cube_map": faces,
                "type": 0,
                "perp_brightness": clamp01(refl_perp, 0.0),
                "para_brightness": clamp01(refl_para, 0.0),
                "lightmap_brightness_scale": 0.0,
            });
        }
        StagedShader {
            key,
            class: group.name(),
            alpha_mode,
            double_sided,
            base_map: base,
            summary,
        }
    }

    /// `smet` (`shader_transparent_meter`, size `0x104`): `flags: u16 @ 0x28`,
    /// `map: TagRef @ 0x4C`. Kept strictly within `0x104` so it never reads past
    /// the tag into adjacent tag data.
    fn stage_smet(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "smet".into(),
                alpha_mode: "OPAQUE",
                double_sided: false,
                base_map: None,
                summary: empty_env_summary(&tag_path, "smet"),
            };
        };
        let bitm = Group::new(b"bitm");
        let flags = u32::from(root.u16(0x28));
        let meter_source = root.u16(0x2A);
        let double_sided = (flags & 4) != 0;
        let map_ref = root.tagref_group(0x4C, bitm);
        let clean_unit_f = |v: f32, d: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { d };
        let grad_min = clean_vec3(root.vec3(0x7C), [1.0, 1.0, 1.0]);
        let grad_max = clean_vec3(root.vec3(0x88), [1.0, 1.0, 1.0]);
        let bg_col = clean_vec3(root.vec3(0x94), [0.0, 0.0, 0.0]);
        let flash_col = clean_vec3(root.vec3(0xA0), [0.0, 0.0, 0.0]);
        let tint_col = clean_vec3(root.vec3(0xAC), [1.0, 1.0, 1.0]);
        let meter_trans = clean_unit_f(root.f32(0xB8), 1.0);
        let bg_trans = clean_unit_f(root.f32(0xBC), 0.0);
        let opacity_source = root.u16(0xC0);
        let base_map = map_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let ce_blend = if bg_trans >= 0.9 { 3u32 } else { 0u32 };
        let stages = if let Some(ref b) = base_map {
            json!([{"map": b, "u_scale": 1.0, "v_scale": 1.0, "color_function": 0, "alpha_function": 0}])
        } else {
            json!([])
        };
        let tag_maps = json!([{
            "map": { "file": base_map },
            "map_u_scale": 1.0,
            "map_v_scale": 1.0,
            "color_function": 0,
            "alpha_function": 0,
        }]);
        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "smet",
            "shader_flags": flags,
            "framebuffer_blend_function": ce_blend,
            "base_map": base_map,
            "chicago_stages": stages,
            "fogged": true,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": {
                "flags": flags,
                "framebuffer_blend_function": ce_blend,
                "maps": tag_maps,
            },
            "meter": {
                "gradient_min": grad_min,
                "gradient_max": grad_max,
                "background": bg_col,
                "flash": flash_col,
                "tint": tint_col,
                "meter_transparency": meter_trans,
                "background_transparency": bg_trans,
                "meter_source": meter_source,
                "opacity_source": opacity_source,
            },
        });
        StagedShader {
            key,
            class: "smet".into(),
            alpha_mode: "BLEND",
            double_sided,
            base_map,
            summary,
        }
    }

    fn stage_chicago(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        group: Group,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "schi".into(),
                alpha_mode: "BLEND",
                double_sided: true,
                base_map: None,
                summary: empty_env_summary(&tag_path, "schi"),
            };
        };
        let bitm = Group::new(b"bitm");
        // Verified against `tools/level/mcc_tags.py`:
        // +0x29: u8 flags, +0x2A: u16 first_map_type, +0x2C: u16 framebuffer_blend_function,
        // +0x2E: fade_mode.
        let flags = u32::from(root.u8(0x29));
        let first_map_type = root.u16(0x2A);
        let fb_blend = root.u16(0x2C);
        let fade_mode = root.u16(0x2E);
        let is_sotr = group == Group::new(b"sotr");
        let is_scex = group == Group::new(b"scex");

        struct ChicagoMapRow {
            bitmap: Option<u32>,
            flags: u16,
            u_scale: f32,
            v_scale: f32,
            u_offset: f32,
            v_offset: f32,
            rotation: f32,
            color_fn: u16,
            alpha_fn: u16,
            u_anim_fn: u16,
            u_anim_period: f32,
            u_anim_phase: f32,
            u_anim_scale: f32,
            v_anim_fn: u16,
            v_anim_period: f32,
            v_anim_phase: f32,
            v_anim_scale: f32,
            r_anim_fn: u16,
            r_anim_period: f32,
            r_anim_phase: f32,
            r_anim_scale: f32,
            r_anim_center: [f32; 2],
        }

        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };

        let map_entries: Vec<ChicagoMapRow> = if is_sotr {
            // `sotr` maps block at +0x54, elem size 0x64 (100 B, `mcc_tags.py:GENERIC_MAP`):
            // +0x00 flags, +0x04..+0x14 u/v scale/offset, +0x14 rotation, +0x1C map TagRef,
            // +0x2C..+0x3C u_anim, +0x3C..+0x4C v_anim, +0x4C..+0x5C rot_anim, +0x5C center.
            root.block(0x54, 0x64)
                .iter()
                .map(|m| ChicagoMapRow {
                    bitmap: m.tagref_group(0x1C, bitm),
                    flags: m.u16(0x00),
                    u_scale: clean_scale(m.f32(0x04)),
                    v_scale: clean_scale(m.f32(0x08)),
                    u_offset: clean_f(m.f32(0x0C)),
                    v_offset: clean_f(m.f32(0x10)),
                    rotation: clean_f(m.f32(0x14)),
                    color_fn: 0,
                    alpha_fn: 0,
                    u_anim_fn: m.u16(0x2E),
                    u_anim_period: clean_f(m.f32(0x30)),
                    u_anim_phase: clean_f(m.f32(0x34)),
                    u_anim_scale: clean_f(m.f32(0x38)),
                    v_anim_fn: m.u16(0x3E),
                    v_anim_period: clean_f(m.f32(0x40)),
                    v_anim_phase: clean_f(m.f32(0x44)),
                    v_anim_scale: clean_f(m.f32(0x48)),
                    r_anim_fn: m.u16(0x4E),
                    r_anim_period: clean_f(m.f32(0x50)),
                    r_anim_phase: clean_f(m.f32(0x54)),
                    r_anim_scale: clean_f(m.f32(0x58)),
                    r_anim_center: [clean_f(m.f32(0x5C)), clean_f(m.f32(0x60))],
                })
                .collect()
        } else {
            // `schi` maps at +0x54 (elem 0xDC); `scex` falls back to two-stage maps at +0x60.
            // +0x00 flags, +0x2C color_fn, +0x2E alpha_fn, +0x54..+0x64 u/v/rot, +0x6C map,
            // +0xA4 u_anim, +0xB4 v_anim, +0xC4 rot_anim, +0xD4 center.
            let blk = {
                let b4 = root.block(0x54, 0xDC);
                if b4.count == 0 && is_scex {
                    root.block(0x60, 0xDC)
                } else {
                    b4
                }
            };
            blk.iter()
                .map(|m| ChicagoMapRow {
                    bitmap: m.tagref_group(0x6C, bitm),
                    flags: m.u16(0x00),
                    u_scale: clean_scale(m.f32(0x54)),
                    v_scale: clean_scale(m.f32(0x58)),
                    u_offset: clean_f(m.f32(0x5C)),
                    v_offset: clean_f(m.f32(0x60)),
                    rotation: clean_f(m.f32(0x64)),
                    color_fn: m.u16(0x2C),
                    alpha_fn: m.u16(0x2E),
                    u_anim_fn: m.u16(0xA6),
                    u_anim_period: clean_f(m.f32(0xA8)),
                    u_anim_phase: clean_f(m.f32(0xAC)),
                    u_anim_scale: clean_f(m.f32(0xB0)),
                    v_anim_fn: m.u16(0xB6),
                    v_anim_period: clean_f(m.f32(0xB8)),
                    v_anim_phase: clean_f(m.f32(0xBC)),
                    v_anim_scale: clean_f(m.f32(0xC0)),
                    r_anim_fn: m.u16(0xC6),
                    r_anim_period: clean_f(m.f32(0xC8)),
                    r_anim_phase: clean_f(m.f32(0xCC)),
                    r_anim_scale: clean_f(m.f32(0xD0)),
                    r_anim_center: [clean_f(m.f32(0xD4)), clean_f(m.f32(0xD8))],
                })
                .collect()
        };

        // For native `sotr` (`shader_transparent_generic`), also stage the
        // Xbox register-combiner stages block (`+0x60`, stride `0x70` = 112 B,
        // `tools/level/mcc_tags.py:GENERIC_STAGE`) so `ce_material_spec.py`
        // evaluates full 7-stage `GENERIC_CODE` directly from MCC `.map` tags.
        let sotr_stages: Vec<Value> = if is_sotr {
            root.block(0x60, 0x70)
                .iter()
                .map(|st| {
                    let argb = |off: usize| [clean_f(st.f32(off)), clean_f(st.f32(off + 4)), clean_f(st.f32(off + 8)), clean_f(st.f32(off + 12))];
                    json!({
                        "flags": st.u16(0x00),
                        "color0_source": st.u16(0x04),
                        "color0_animation_function": st.u16(0x06),
                        "color0_animation_period": clean_f(st.f32(0x08)),
                        "color0_animation_lower_bound": argb(0x0C),
                        "color0_animation_upper_bound": argb(0x1C),
                        "color1": argb(0x2C),
                        "color_input_a": st.u16(0x3C), "color_input_a_mapping": st.u16(0x3E),
                        "color_input_b": st.u16(0x40), "color_input_b_mapping": st.u16(0x42),
                        "color_input_c": st.u16(0x44), "color_input_c_mapping": st.u16(0x46),
                        "color_input_d": st.u16(0x48), "color_input_d_mapping": st.u16(0x4A),
                        "color_output_ab": st.u16(0x4C),
                        "color_output_ab_function": st.u16(0x4E),
                        "color_output_cd": st.u16(0x50),
                        "color_output_cd_function": st.u16(0x52),
                        "color_output_ab_cd_mux_sum": st.u16(0x54),
                        "color_output_mapping": st.u16(0x56),
                        "alpha_input_a": st.u16(0x58), "alpha_input_a_mapping": st.u16(0x5A),
                        "alpha_input_b": st.u16(0x5C), "alpha_input_b_mapping": st.u16(0x5E),
                        "alpha_input_c": st.u16(0x60), "alpha_input_c_mapping": st.u16(0x62),
                        "alpha_input_d": st.u16(0x64), "alpha_input_d_mapping": st.u16(0x66),
                        "alpha_output_ab": st.u16(0x68),
                        "alpha_output_cd": st.u16(0x6A),
                        "alpha_output_ab_cd_mux_sum": st.u16(0x6C),
                        "alpha_output_mapping": st.u16(0x6E),
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut maps = Vec::new();
        let mut base = None;
        for (mi, row) in map_entries.into_iter().enumerate() {
            let (file, faces) = if mi == 0 && first_map_type != 0 {
                (None, row.bitmap.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes)))
            } else {
                (row.bitmap.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes)), None)
            };
            if base.is_none() {
                base = file.clone();
            }
            let mut map_obj = json!({ "file": file });
            if let Some(f) = faces {
                map_obj["faces"] = json!(f);
            }
            maps.push(json!({
                "flags": row.flags,
                "map": map_obj,
                "map_u_scale": row.u_scale,
                "map_v_scale": row.v_scale,
                "map_u_offset": row.u_offset,
                "map_v_offset": row.v_offset,
                "map_rotation": row.rotation,
                "color_function": row.color_fn,
                "alpha_function": row.alpha_fn,
                "u_animation_function": row.u_anim_fn,
                "u_animation_period": row.u_anim_period,
                "u_animation_phase": row.u_anim_phase,
                "u_animation_scale": row.u_anim_scale,
                "v_animation_function": row.v_anim_fn,
                "v_animation_period": row.v_anim_period,
                "v_animation_phase": row.v_anim_phase,
                "v_animation_scale": row.v_anim_scale,
                "rotation_animation_function": row.r_anim_fn,
                "rotation_animation_period": row.r_anim_period,
                "rotation_animation_phase": row.r_anim_phase,
                "rotation_animation_scale": row.r_anim_scale,
                "rotation_animation_center": row.r_anim_center,
            }));
        }

        let mut tag_val = json!({
            "flags": flags,
            "first_map_type": first_map_type,
            "framebuffer_blend_function": fb_blend,
            "framebuffer_fade_mode": fade_mode,
            "maps": maps,
        });
        if is_sotr {
            // Preserve map-flag schema provenance (`GENERIC_MAP` bits 0..2 vs
            // `CHICAGO_MAP` bits 0..3) so `chicago()` fallback remaps clamps cleanly.
            tag_val["is_generic"] = json!(true);
        }
        if !sotr_stages.is_empty() {
            tag_val["stages"] = json!(sotr_stages);
        }

        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "schi",
            "shader_flags": flags,
            "framebuffer_blend_function": fb_blend,
            "base_map": base,
            "fogged": true,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": tag_val,
        });
        StagedShader {
            key,
            class: "schi".into(),
            alpha_mode: "BLEND",
            double_sided: flags & 4 != 0,
            base_map: base,
            summary,
        }
    }

    fn stage_sgla(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "sgla".into(),
                alpha_mode: "BLEND",
                double_sided: false,
                base_map: None,
                summary: empty_env_summary(&tag_path, "sgla"),
            };
        };
        let bitm = Group::new(b"bitm");
        let flags = root.u16(0x28);
        let bg_tint = clean_vec3(root.vec3(0x54), [0.0, 0.0, 0.0]);
        let bg_tint_scale = clean_scale(root.f32(0x60));
        let bg_tint_ref = root.tagref_group(0x64, bitm);
        let refl_type = root.u16(0x8A);
        let perp_b = root.f32(0x8C);
        let perp_t = clean_vec3(root.vec3(0x90), [1.0, 1.0, 1.0]);
        let para_b = root.f32(0x9C);
        let para_t = clean_vec3(root.vec3(0xA0), [1.0, 1.0, 1.0]);
        let refl_cube = root.tagref_group(0xAC, bitm);
        let bump_scale = clean_scale(root.f32(0xBC));
        let bump_ref = root.tagref_group(0xC0, bitm);
        let diff_scale = clean_scale(root.f32(0x154));
        let diff_ref = root.tagref_group(0x158, bitm);
        let diff_det_scale = clean_scale(root.f32(0x168));
        let diff_det_ref = root.tagref_group(0x16C, bitm);

        let bg_tint_map = bg_tint_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let base = diff_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let diff_detail = diff_det_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let bump = bump_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let faces = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));

        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "sgla",
            "shader_flags": flags,
            "base_map": base,
            "detail": {},
            "bump": { "map": bump, "scale": bump_scale },
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": {
                "flags": flags,
                // Must serialize `null` when absent: `merge_ce_scene.py:extra_passes`
                // checks `bool(t.get("background_tint_map"))` and emits a black
                // `M_CE_GlassTint` pass if an empty `{"file": null}` object is present.
                "background_tint_map": bg_tint_map.map(|f| json!({ "file": f })),
                "background_tint_map_scale": bg_tint_scale,
                "diffuse_map": { "file": base },
                "diffuse_map_scale": diff_scale,
                "diffuse_detail_map": diff_detail.map(|f| json!({ "file": f })),
                "diffuse_detail_map_scale": diff_det_scale,
                "bump_map": { "file": bump },
                "bump_map_scale": bump_scale,
                "reflection_map": faces.map(|f| json!({"faces": f})),
                "reflection_type": refl_type,
                "perpendicular_brightness": clamp01(perp_b, 0.25),
                "parallel_brightness": clamp01(para_b, 0.8),
                "perpendicular_tint_color": perp_t,
                "parallel_tint_color": para_t,
                "background_tint_color": bg_tint,
            },
        });
        StagedShader {
            key,
            class: "sgla".into(),
            alpha_mode: "BLEND",
            double_sided: flags & 4 != 0,
            base_map: base,
            summary,
        }
    }

    fn stage_swat(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "swat".into(),
                alpha_mode: "BLEND",
                double_sided: true,
                base_map: None,
                summary: empty_env_summary(&tag_path, "swat"),
            };
        };
        let bitm = Group::new(b"bitm");
        let flags = root.u16(0x28);
        let base_ref = root.tagref_group(0x4C, bitm);
        let perp_b = root.f32(0x6C);
        let perp_t = root.vec3(0x70);
        let para_b = root.f32(0x7C);
        let para_t = root.vec3(0x80);
        let refl_cube = root.tagref_group(0x9C, bitm);
        let ripple_angle = root.f32(0xBC);
        let ripple_vel = root.f32(0xC0);
        let ripple_scale = clean_scale(root.f32(0xC4));
        let ripple_ref = root.tagref_group(0xC8, bitm);
        let ripple_mips = root.u16(0xD8);
        let ripple_fade = root.f32(0xDC);
        let ripple_bias = root.f32(0xE0);

        let mut ripple_indices = BTreeSet::new();
        ripple_indices.insert(0usize);
        let ripples: Vec<Value> = root
            .block(0x124, 0x4C)
            .iter()
            .map(|r| {
                let mi = r.u16(0x3A) as usize;
                ripple_indices.insert(mi);
                json!({
                    "contribution_factor": r.f32(0x04),
                    "animation_angle": r.f32(0x28),
                    "animation_velocity": r.f32(0x2C),
                    "map_offset": [r.f32(0x30), r.f32(0x34)],
                    "map_repeats": r.u16(0x38),
                    "map_index": mi,
                })
            })
            .collect();

        let base = base_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let faces = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));
        let mut ripple_files = serde_json::Map::new();
        if let Some(rd) = ripple_ref {
            let sub_count = bitmap::submaps(cache, rd).len();
            for mi in ripple_indices {
                if mi < sub_count {
                    let f = self.tex.stage_2d(cache, rd, mi, dir, notes);
                    ripple_files.insert(mi.to_string(), json!({ "file": f }));
                }
            }
        }

        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "swat",
            "shader_flags": flags,
            "base_map": base,
            "fogged": true,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": {
                "flags": flags,
                "reflection_map": faces.map(|f| json!({"faces": f})),
                "view_perpendicular_brightness": clamp01(perp_b, 0.1),
                "view_parallel_brightness": clamp01(para_b, 0.8),
                "view_perpendicular_tint_color": perp_t,
                "view_parallel_tint_color": para_t,
                "ripple_animation_angle": ripple_angle,
                "ripple_animation_velocity": ripple_vel,
                "ripple_scale": ripple_scale,
                "ripple_mipmap_levels": ripple_mips.max(1),
                "ripple_mipmap_fade_factor": if ripple_fade.is_finite() { ripple_fade } else { 0.0 },
                "ripple_mipmap_detail_bias": if ripple_bias.is_finite() { ripple_bias } else { 0.0 },
                "ripples": ripples,
                "ripple_map_files": Value::Object(ripple_files),
            },
        });
        StagedShader {
            key,
            class: "swat".into(),
            alpha_mode: "BLEND",
            double_sided: true,
            base_map: base,
            summary,
        }
    }

    fn stage_spla(
        &mut self,
        cache: &mut Cache,
        datum: u32,
        key: String,
        tag_path: String,
        dir: &Path,
        notes: &mut Vec<String>,
    ) -> StagedShader {
        let Some((_, root)) = cache.map.tag(datum) else {
            return StagedShader {
                key,
                class: "spla".into(),
                alpha_mode: "BLEND",
                double_sided: true,
                base_map: None,
                summary: empty_env_summary(&tag_path, "spla"),
            };
        };
        let bitm = Group::new(b"bitm");
        // Binary-verified on live H1 MCC `spla` (`characters\cyborg\shaders\shield hit`):
        // +0x60 perp_brightness, +0x64 perp_tint_color, +0x70 para_brightness, +0x74 para_tint_color,
        // +0xC0 primary_animation_period, +0xC4 primary_animation_direction, +0xD0 primary_noise_map_scale,
        // +0xD4 primary_noise_map, +0x108 secondary_animation_period, +0x10C secondary_animation_direction,
        // +0x118 secondary_noise_map_scale, +0x11C secondary_noise_map.
        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
        let intensity_src = root.u16(0x2A);
        let offset_amount = clean_f(root.f32(0x48));
        let offset_exponent = clean_f(root.f32(0x4C));
        let perp_b = clamp01(root.f32(0x60), 1.0);
        let perp_t = clean_vec3(root.vec3(0x64), [1.0, 1.0, 1.0]);
        let para_b = clamp01(root.f32(0x70), 1.0);
        let para_t = clean_vec3(root.vec3(0x74), [1.0, 1.0, 1.0]);
        let pri_period = clean_scale(root.f32(0xC0));
        let pri_dir = clean_vec3(root.vec3(0xC4), [0.0, 0.0, 0.0]);
        let pri_scale = clean_scale(root.f32(0xD0));
        let primary_noise = root.tagref_group(0xD4, bitm);
        let sec_period = clean_scale(root.f32(0x108));
        let sec_dir = clean_vec3(root.vec3(0x10C), [0.0, 0.0, 0.0]);
        let sec_scale = clean_scale(root.f32(0x118));
        let secondary_noise = root.tagref_group(0x11C, bitm);
        let pri_path = primary_noise.and_then(|d| cache.map.entry(d).map(|e| e.name.clone()));
        let sec_path = secondary_noise.and_then(|d| cache.map.entry(d).map(|e| e.name.clone()));
        let base = primary_noise.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let secondary = secondary_noise.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "spla",
            "shader_flags": 4,
            "framebuffer_blend_function": 3,
            "base_map": base,
            "fogged": false,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": {
                "intensity_source": intensity_src,
                "offset_amount": offset_amount,
                "offset_exponent": offset_exponent,
                "perpendicular_brightness": perp_b,
                "perpendicular_tint_color": perp_t,
                "parallel_brightness": para_b,
                "parallel_tint_color": para_t,
                "primary_animation_period": pri_period,
                "primary_animation_direction": pri_dir,
                "primary_noise_map_scale": pri_scale,
                "primary_noise_map": { "file": base, "path": pri_path },
                "secondary_animation_period": sec_period,
                "secondary_animation_direction": sec_dir,
                "secondary_noise_map_scale": sec_scale,
                "secondary_noise_map": { "file": secondary, "path": sec_path },
            },
        });
        StagedShader {
            key,
            class: "spla".into(),
            alpha_mode: "BLEND",
            double_sided: true,
            base_map: base,
            summary,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h1::cache::Struct;

    /// Halo 1 `senv` self-illumination channels are 0x3C (60 B) each
    /// (`0x19C`, `0x1D8`, `0x214` -> `0x250` `si_scale`), and
    /// `lightmap_brightness_scale` sits at `+0x2D4` (not `+0x2DC` padding).
    #[test]
    fn h1_senv_self_illum_stride_and_lbs_offset() {
        assert_eq!(0x19C + 3 * 0x3C, 0x250);
        let mut buf = vec![0u8; 0x340];
        let put_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put_f32(&mut buf, 0x1D8, 0.25); // secondary on.r
        put_f32(&mut buf, 0x214, 0.78); // plasma on.r
        put_f32(&mut buf, 0x214 + 0x1C, 2.0); // plasma period
        put_f32(&mut buf, 0x2D4, 0.25); // lightmap_brightness_scale
        let s = Struct { data: &buf, base_va: 0, base_offset: 0, at: 0 };
        assert!((s.vec3(0x1D8)[0] - 0.25).abs() < 1e-6);
        assert!((s.vec3(0x214)[0] - 0.78).abs() < 1e-6);
        assert!((s.f32(0x214 + 0x1C) - 2.0).abs() < 1e-6);
        assert!((clamp01(s.f32(0x2D4), 1.0) - 0.25).abs() < 1e-6);
        // Padding at 0x2DC stays zero and is NOT read as lightmap_brightness_scale.
        assert_eq!(s.f32(0x2DC), 0.0);
    }

    #[test]
    fn clean_vec3_sanitizes_non_finite_values() {
        assert_eq!(clean_vec3([f32::NAN, 0.5, f32::INFINITY], [1.0, 1.0, 1.0]), [1.0, 0.5, 1.0]);
    }

    #[test]
    fn h1_smet_and_spla_field_bounds_and_offsets() {
        let mut buf = vec![0u8; 0x140];
        let w_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        w_u16(&mut buf, 0x28, 4);
        w_u16(&mut buf, 0x2A, 2);
        w_f32(&mut buf, 0x48, 0.05);
        w_f32(&mut buf, 0x4C, 2.5);
        w_f32(&mut buf, 0x60, 0.9);
        w_f32(&mut buf, 0xB8, 0.75);
        w_f32(&mut buf, 0xBC, 0.25);
        w_u16(&mut buf, 0xC0, 3);
        let s = Struct { data: &buf, base_va: 0, base_offset: 0, at: 0 };
        assert_eq!(s.u16(0x28), 4);
        assert_eq!(s.u16(0x2A), 2);
        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };
        assert!((clean_f(s.f32(0x48)) - 0.05).abs() < 1e-6);
        assert!((clean_f(s.f32(0x4C)) - 2.5).abs() < 1e-6);
        assert!((clamp01(s.f32(0x60), 1.0) - 0.9).abs() < 1e-6);
        assert!((s.f32(0xB8) - 0.75).abs() < 1e-6);
        assert!((s.f32(0xBC) - 0.25).abs() < 1e-6);
        assert_eq!(s.u16(0xC0), 3);
    }
}

/// A staged texture's file stem: the bitmap tag's whole path, as halo2ue
/// and the Halo 2 stager name it (`levels\test\x\bitmaps\y` becomes
/// `levels_test_x_bitmaps_y`). The name is the same on every map that holds
/// the tag, which map settings, the loader's texture tables and the cooked
/// `T_<stem>` assets all rely on.
fn texture_stem(path: &str) -> String {
    sanitize(path)
}

#[cfg(test)]
mod texture_stem_tests {
    use super::texture_stem;

    #[test]
    fn the_whole_tag_path_names_the_texture() {
        assert_eq!(
            texture_stem("levels\\test\\timberland\\bitmaps\\timberland stream"),
            "levels_test_timberland_bitmaps_timberland_stream"
        );
        assert_ne!(texture_stem("levels\\a30\\bitmaps\\detail grass"), texture_stem("levels\\b30\\bitmaps\\detail grass"));
    }
}
