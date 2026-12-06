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
    staged_cube: BTreeMap<(u32, usize), Option<Vec<String>>>,
    used_names: BTreeMap<String, u32>,
}

impl TextureStager {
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
        let faded = bitmap::has_faded_mips(cache, datum);
        let result = bitmap::decode_2d(cache, datum, index, faded).and_then(|levels| {
            let raw_stem = sanitize(path.rsplit('\\').next().unwrap_or(&path));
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
            write_png(&png_path, &levels[0])?;
            if faded && levels.len() > 1 {
                let dds_path = dir.join("textures").join(name.replace(".png", ".dds"));
                write_dds(&dds_path, &levels)?;
            }
            self.used_names.insert(name.clone(), datum);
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
            let raw_stem = sanitize(path.rsplit('\\').next().unwrap_or(&path));
            let stem = if raw_stem.is_empty() {
                format!("cube_{datum:08x}")
            } else {
                raw_stem
            };
            let mut names = Vec::with_capacity(6);
            for (fi, face) in faces.iter().enumerate() {
                let name = format!("{stem}_{:04x}__face{fi}.png", datum & 0xFFFF);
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

        if entry_group == Group::new(b"senv") {
            return self.stage_senv(cache, datum, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"soso") {
            return self.stage_soso(cache, datum, entry_group, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"smet") {
            return self.stage_smet(cache, datum, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"schi") || entry_group == Group::new(b"scex") || entry_group == Group::new(b"sotr") {
            return self.stage_chicago(cache, datum, entry_group, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"sgla") {
            return self.stage_sgla(cache, datum, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"swat") {
            return self.stage_swat(cache, datum, key, tag_path, dir, notes);
        }
        if entry_group == Group::new(b"spla") {
            return self.stage_spla(cache, datum, key, tag_path, dir, notes);
        }

        notes.push(format!("shader {tag_path} ({}): fallback opaque mapping", entry_group.name()));
        StagedShader {
            key,
            class: entry_group.name(),
            alpha_mode: "OPAQUE",
            double_sided: false,
            base_map: None,
            summary: empty_env_summary(&tag_path, &entry_group.name()),
        }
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
        let base_ref = root.tagref_group(0x88, bitm);
        let det_func = root.u16(0xB0);
        let prim_scale = clean_scale(root.f32(0xB4));
        let prim_ref = root.tagref_group(0xB8, bitm);
        let sec_scale = clean_scale(root.f32(0xC8));
        let sec_ref = root.tagref_group(0xCC, bitm);
        let micro_func = root.u16(0xF4);
        let micro_scale = clean_scale(root.f32(0xF8));
        let micro_ref = root.tagref_group(0xFC, bitm);
        let bump_scale = clean_scale(root.f32(0x124));
        let bump_ref = root.tagref_group(0x128, bitm);
        // Verified on live H1 MCC senv tags (bloodgulch, boardingaction):
        // self-illum primary on-color at +0x19C, map scale +0x250, map +0x254;
        // specular flags +0x27C, brightness +0x290;
        // reflection type +0x2D2, perp/para brightness +0x2F4/+0x2F8, cube +0x324.
        let si_pri_on = root.vec3(0x19C);
        let si_scale = clean_scale(root.f32(0x250));
        let si_ref = root.tagref_group(0x254, bitm);
        let spec_flags = root.u16(0x27C);
        let spec_bright = root.f32(0x290);
        let refl_type = root.u16(0x2D2);
        let refl_perp = root.f32(0x2F4);
        let refl_para = root.f32(0x2F8);
        let refl_cube = root.tagref_group(0x324, bitm);

        let base = base_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let prim = prim_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let sec = sec_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let micro = micro_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let bump = bump_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let si_map = si_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let cube = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));

        let alpha_tested = env_flags & 1 != 0;
        let alpha_mode = if alpha_tested { "MASK" } else { "OPAQUE" };
        let double_sided = alpha_tested;

        let mut summary = json!({
            "tag_path": tag_path,
            "shader_class": "senv",
            "shader_type": shader_type,
            "shader_flags": env_flags,
            "base_map": base,
            "base_map_has_alpha": alpha_tested || shader_type == 1,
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
            "bump": { "map": bump, "scale": bump_scale },
            "self_illum": {
                "map": si_map,
                "map_scale": si_scale,
                "on_color": si_pri_on,
                "channels": si_map.as_ref().map(|_| json!([{ "on": si_pri_on }])),
            },
            "specular": {
                "flags": spec_flags,
                "brightness": clamp01(spec_bright, 0.0),
            },
        });
        if let Some(faces) = cube {
            summary["reflection"] = json!({
                "cube_map": faces,
                "type": refl_type,
                "perp_brightness": clamp01(refl_perp, 0.0),
                "para_brightness": clamp01(refl_para, 0.0),
                "lightmap_brightness_scale": 0.0,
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
        let model_flags = root.u16(0x28);
        let base_ref = root.tagref_group(0xA4, bitm);
        let multi_ref = root.tagref_group(0xBC, bitm);
        let det_scale = clean_scale(root.f32(0xD8));
        let det_ref = root.tagref_group(0xDC, bitm);
        // Verified live on bloodgulch soso: perp brightness +0x144, para brightness +0x154,
        // reflection cube TagRef +0x164 (datum at +0x170).
        let refl_perp = root.f32(0x144);
        let refl_para = root.f32(0x154);
        let refl_cube = root.tagref_group(0x164, bitm);

        let base = base_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let multi = multi_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let detail = det_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let cube = refl_cube.and_then(|d| self.tex.stage_cube(cache, d, 0, dir, notes));

        // H1 soso flags: bit 1 = two_sided, bit 2 = NOT alpha-tested (inverted!).
        let double_sided = model_flags & 2 != 0;
        let alpha_tested = group == Group::new(b"soso") && (model_flags & 4) == 0;
        let alpha_mode = if alpha_tested { "MASK" } else { "OPAQUE" };

        let mut summary = json!({
            "tag_path": tag_path,
            "shader_class": group.name(),
            "shader_flags": model_flags,
            "base_map": base,
            "fogged": true,
            "model": {
                "flags": model_flags,
                "multipurpose": multi,
                "detail_scale": det_scale,
            },
            "detail": {
                "function": 0,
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
            "specular": { "flags": 0, "brightness": 0.0 },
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
        let map_ref = root.tagref_group(0x4C, bitm);
        let base_map = map_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "smet",
            "shader_flags": flags,
            "base_map": base_map,
            "fogged": true,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
        });
        StagedShader {
            key,
            class: "smet".into(),
            alpha_mode: "OPAQUE",
            double_sided: false,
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
        // +0x29: u8 flags, +0x2C: u16 framebuffer_blend_function, +0x2E: fade_mode.
        let flags = u32::from(root.u8(0x29));
        let fb_blend = root.u16(0x2C);
        let fade_mode = root.u16(0x2E);
        let is_sotr = group == Group::new(b"sotr");
        let is_scex = group == Group::new(b"scex");

        struct ChicagoMapRow {
            bitmap: Option<u32>,
            u_scale: f32,
            v_scale: f32,
            u_offset: f32,
            v_offset: f32,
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
        }

        let clean_f = |v: f32| if v.is_finite() { v } else { 0.0 };

        let map_entries: Vec<ChicagoMapRow> = if is_sotr {
            // `sotr` maps block at +0x54, elem size 0x64 (100 B, `mcc_tags.py:GENERIC_MAP`):
            // +0x1C map TagRef (16 B),
            // +0x2C..+0x3C u_anim (source u16, fn u16 @ 0x2E, period f32 @ 0x30, phase @ 0x34, scale @ 0x38),
            // +0x3C..+0x4C v_anim (source u16, fn u16 @ 0x3E, period f32 @ 0x40, phase @ 0x44, scale @ 0x48).
            root.block(0x54, 0x64)
                .iter()
                .map(|m| ChicagoMapRow {
                    bitmap: m.tagref_group(0x1C, bitm),
                    u_scale: clean_scale(m.f32(0x04)),
                    v_scale: clean_scale(m.f32(0x08)),
                    u_offset: clean_f(m.f32(0x0C)),
                    v_offset: clean_f(m.f32(0x10)),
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
                })
                .collect()
        } else {
            // `schi` maps at +0x54 (elem 0xDC); `scex` falls back to two-stage maps at +0x60.
            // +0xA4..+0xB4 u_anim (fn @ 0xA6, period @ 0xA8, phase @ 0xAC, scale @ 0xB0),
            // +0xB4..+0xC4 v_anim (fn @ 0xB6, period @ 0xB8, phase @ 0xBC, scale @ 0xC0).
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
                    u_scale: clean_scale(m.f32(0x54)),
                    v_scale: clean_scale(m.f32(0x58)),
                    u_offset: clean_f(m.f32(0x5C)),
                    v_offset: clean_f(m.f32(0x60)),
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
                })
                .collect()
        };

        let mut maps = Vec::new();
        let mut base = None;
        for row in map_entries {
            let file = row.bitmap.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
            if base.is_none() {
                base = file.clone();
            }
            maps.push(json!({
                "map": { "file": file },
                "map_u_scale": row.u_scale,
                "map_v_scale": row.v_scale,
                "map_u_offset": row.u_offset,
                "map_v_offset": row.v_offset,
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
            }));
        }

        let summary = json!({
            "tag_path": tag_path,
            "shader_class": "schi",
            "shader_flags": flags,
            "framebuffer_blend_function": fb_blend,
            "base_map": base,
            "fogged": fb_blend == 0,
            "detail": {},
            "bump": {},
            "self_illum": {},
            "specular": { "flags": 0, "brightness": 0.0 },
            "tag": {
                "flags": flags,
                "framebuffer_blend_function": fb_blend,
                "framebuffer_fade_mode": fade_mode,
                "maps": maps,
            },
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
        let bg_tint = root.vec3(0x54);
        let refl_type = root.u16(0x8A);
        let perp_b = root.f32(0x8C);
        let perp_t = root.vec3(0x90);
        let para_b = root.f32(0x9C);
        let para_t = root.vec3(0xA0);
        let refl_cube = root.tagref_group(0xAC, bitm);
        let bump_scale = clean_scale(root.f32(0xBC));
        let bump_ref = root.tagref_group(0xC0, bitm);
        let diff_scale = clean_scale(root.f32(0x154));
        let diff_ref = root.tagref_group(0x158, bitm);

        let base = diff_ref.and_then(|d| self.tex.stage_2d(cache, d, 0, dir, notes));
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
                "diffuse_map": { "file": base },
                "diffuse_map_scale": diff_scale,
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

        let mut ripple_indices = BTreeSet::new();
        ripple_indices.insert(0usize);
        let ripples: Vec<Value> = root
            .block(0x104, 0x4C)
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
        let primary_noise = root.tagref_group(0xD4, bitm);
        let secondary_noise = root.tagref_group(0x11C, bitm);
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
                "primary_noise_map": { "file": base },
                "secondary_noise_map": { "file": secondary },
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
