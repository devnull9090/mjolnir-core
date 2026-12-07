//! Stage an MCC Halo 4 (`"halo4_mcc"`) or Halo 2: Anniversary MP (`"halo2a_mcc"`)
//! map for the conversion pipeline: collision (`ce_pc_v7`), BSP render geometry
//! (`bsp/bsp_0.gltf`), dual-VMF hybrid lightmap preview atlas + flat page, decoded
//! DXGI textures (`textures/*.png`), unified `mat ` materials (`materials.json`),
//! placed object/sky models (`models/*.gltf`), `placement.json` (with explicit +4B
//! H2A placement stride delta), `manifest.json`, and typed `stage_ir.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Value};

use crate::detect::Game;
use crate::h2::bitmap::{write_png, Image};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::h2::render::{Gltf, Prim};
use crate::h2::stage::{game_material, sanitize, write_json, Summary};
use crate::h4::bitmap;
use crate::h4::cache::{f32_at, i16_at};
use crate::h4::collision;
use crate::h4::geometry::{self, BspGeometry};
use crate::h4::material::{
    self, is_blend_or_control_path, is_default_standin_path, Gen4MaterialRole, MaterialInfo,
};
use crate::h4::phantom;
use crate::h4::scenario;
use crate::h4::{Cache, Group};
use crate::reach::collision::BspCollision;
use crate::reach::stage::append_mesh_to_prim;
use crate::Error;

const FLAT_PAGE: &str = "h4_flat_light.png";
const FLAT_LIGHT: u8 = 176;
const ATLAS_PAGE: &str = "h4_lightmap_0.png";
const PAGE_FLAT: usize = 0;
const PAGE_ATLAS: usize = 1;

struct StagedMaterial {
    key: String,
    class: &'static str,
    alpha_mode: &'static str,
    double_sided: bool,
    base: Option<String>,
    base_scale: [f32; 2],
    summary: Value,
}

#[derive(Default)]
struct TextureBank {
    done: BTreeMap<(u32, usize), Option<String>>,
    names: BTreeMap<String, u32>,
}

impl TextureBank {
    fn stage(&mut self, cache: &mut Cache, dir: &Path, datum: u32, submap: usize) -> Option<String> {
        if let Some(existing) = self.done.get(&(datum, submap)) {
            return existing.clone();
        }
        let path = cache.map.tag_name(datum).to_string();
        let mut stem = sanitize(&path);
        if stem.is_empty() {
            stem = format!("bitm_{datum:08x}");
        }
        if submap > 0 {
            stem = format!("{stem}_{submap}");
        }
        if let Some(&other) = self.names.get(&stem) {
            if other != datum {
                stem = format!("{stem}_{datum:08x}");
            }
        }
        self.names.insert(stem.clone(), datum);
        let filename = format!("{stem}.png");
        let res = match bitmap::decode_top_mip(cache, datum, submap) {
            Ok(img) => match write_png(&dir.join("textures").join(&filename), &img) {
                Ok(()) => Some(filename),
                Err(_) => None,
            },
            Err(_) => None,
        };
        self.done.insert((datum, submap), res.clone());
        res
    }

    fn stage_gen4_water_ripple(&mut self, dir: &Path) -> Option<String> {
        let filename = "__gen4_water_ripple.png";
        if self.names.contains_key("__gen4_water_ripple") {
            return Some(filename.to_string());
        }
        const N: usize = 128;
        let tau = std::f32::consts::TAU;
        let sample_h = |ix: usize, iy: usize| -> f32 {
            let u = (ix % N) as f32 / N as f32;
            let v = (iy % N) as f32 / N as f32;
            0.40 * (tau * (2.0 * u + 1.0 * v)).sin()
                + 0.30 * (tau * (-1.0 * u + 3.0 * v)).cos()
                + 0.20 * (tau * (4.0 * u + 2.0 * v)).sin()
                + 0.12 * (tau * (-3.0 * u - 5.0 * v)).cos()
        };
        let mut rgba = Vec::with_capacity(N * N * 4);
        let strength = 2.2f32;
        for y in 0..N {
            let ym = (y + N - 1) % N;
            let yp = (y + 1) % N;
            for x in 0..N {
                let xm = (x + N - 1) % N;
                let xp = (x + 1) % N;
                let hx = (sample_h(xp, y) - sample_h(xm, y)) * 0.5 * strength;
                let hy = (sample_h(x, yp) - sample_h(x, ym)) * 0.5 * strength;
                let inv_len = 1.0 / (hx * hx + hy * hy + 1.0).sqrt();
                let nx = -hx * inv_len;
                let ny = -hy * inv_len;
                let nz = inv_len;
                rgba.push(((nx * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
                rgba.push(((ny * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
                rgba.push(((nz * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8);
                rgba.push(255);
            }
        }
        let img = Image {
            width: N as u32,
            height: N as u32,
            rgba,
        };
        write_png(&dir.join("textures").join(filename), &img).ok()?;
        self.names.insert("__gen4_water_ripple".to_string(), 0);
        Some(filename.to_string())
    }

    fn stage_terrain_splat(&mut self, cache: &mut Cache, dir: &Path, datum: u32, layer_count: usize) -> Option<String> {
        if layer_count != 2 {
            return self.stage(cache, dir, datum, 0);
        }
        let img = bitmap::decode_top_mip(cache, datum, 0).ok()?;
        if img.rgba.len() < 4 {
            return None;
        }
        let px_count = img.rgba.len() / 4;
        let mut sum_b = 0f64;
        let mut dark_rg = 0usize;
        for px in img.rgba.chunks_exact(4) {
            sum_b += f64::from(px[2]) / 255.0;
            if (u16::from(px[0]) + u16::from(px[1])) < 26 {
                dark_rg += 1;
            }
        }
        let mean_b = sum_b / (px_count as f64);
        let pct_dark = (dark_rg as f64) / (px_count as f64);
        if mean_b < 0.02 && pct_dark > 0.10 {
            let path = cache.map.tag_name(datum).to_string();
            let mut stem = sanitize(&path);
            if stem.is_empty() {
                stem = format!("bitm_{datum:08x}");
            }
            let filename = format!("{stem}__g4splat2.png");
            let mut norm_img = Image {
                width: img.width,
                height: img.height,
                rgba: Vec::with_capacity(img.rgba.len()),
            };
            for px in img.rgba.chunks_exact(4) {
                let w1 = px[0];
                let w0 = 255u8.saturating_sub(w1);
                norm_img.rgba.extend_from_slice(&[w0, w1, 0, 255]);
            }
            return write_png(&dir.join("textures").join(&filename), &norm_img)
                .ok()
                .map(|()| filename);
        }
        self.stage(cache, dir, datum, 0)
    }
}

#[derive(Default)]
struct MaterialTable {
    has_lbsp: bool,
    by_datum: BTreeMap<Option<u32>, usize>,
    list: Vec<StagedMaterial>,
    keys: BTreeMap<String, Option<u32>>,
    tex: TextureBank,
}

fn is_normal_path(low: &str) -> bool {
    low.contains("_norm")
        || low.contains("_normal")
        || low.contains("_bump")
        || low.contains("_zbump")
        || low.ends_with("_n")
        || low.ends_with("_nmp")
}

fn is_blend_mask_path(low: &str) -> bool {
    low.contains("_blend")
        || low.contains("_blnd")
        || low.contains("blendmap")
        || low.contains("_splat")
        || (low.contains("control") && (low.contains("terrain") || low.contains("terrian")))
}

fn is_control_or_spec_path(low: &str) -> bool {
    is_blend_or_control_path(low) || is_blend_mask_path(low) || is_default_standin_path(low)
}

fn is_emissive_path(low: &str) -> bool {
    low.contains("_illum") || low.contains("_emissive") || low.contains("_glow")
}

fn is_detail_path(low: &str) -> bool {
    low.contains("_detail") || low.contains("detail_")
}

fn is_cube_path(low: &str) -> bool {
    low.contains("_cube") || low.contains("cubemap") || low.contains("envmap")
}

fn is_albedo_path(low: &str) -> bool {
    !is_blend_mask_path(low)
        && !is_control_or_spec_path(low)
        && (low.contains("_diff")
            || low.contains("_albedo")
            || low.contains("_color")
            || low.contains("_base")
            || low.ends_with("_d"))
}

fn is_editor_only_marker_model(kind: &str, asset_low: &str, mp_filter: Option<&Value>) -> bool {
    if kind == "sky" {
        return false;
    }
    let norm = asset_low.replace('/', "\\");
    if [
        "objects\\multi\\spawning\\",
        "objects\\multi\\ordnance\\",
        "objects\\multi\\generic\\mp_cinematic",
        "objects\\multi\\models\\mp_hill_beacon\\",
        "objects\\multi\\models\\storm_mp_circle\\",
        "objects\\multi\\nut_blockers\\",
        "objects\\multi\\territories\\",
        "objects\\multi\\oddball\\",
        "objects\\multi\\archive\\",
        "objects\\multi\\ctf\\",
    ]
    .iter()
    .any(|prefix| norm.contains(prefix))
        || norm.contains("_invisible")
    {
        return true;
    }
    if matches!(kind, "scenery" | "crate" | "machine") {
        if let Some(f) = mp_filter {
            let spawn_flags = f.get("spawn_flags").and_then(|v| v.as_u64()).unwrap_or(0);
            if (spawn_flags & 4) != 0 {
                return true;
            }
            if let Some(modes) = f.get("game_modes").and_then(|v| v.as_array()) {
                if !modes.is_empty() && !modes.iter().any(|m| m.as_str() == Some("AllGames")) {
                    return true;
                }
            }
        }
    }
    false
}

impl MaterialTable {
    fn unique_key(&mut self, datum: Option<u32>, raw_path: &str) -> String {
        let mut key = sanitize(raw_path);
        if key.is_empty() {
            key = match datum {
                Some(d) => format!("h4_mat_{d:08x}"),
                None => "h4_untextured".to_string(),
            };
        }
        if let Some(&prev) = self.keys.get(&key) {
            if prev != datum {
                if let Some(d) = datum {
                    key = format!("{key}_{d:08x}");
                }
            }
        }
        self.keys.insert(key.clone(), datum);
        key
    }

    fn resolve(&mut self, cache: &mut Cache, dir: &Path, datum: Option<u32>) -> usize {
        if let Some(&idx) = self.by_datum.get(&datum) {
            return idx;
        }
        let mat = match datum.and_then(|d| material::parse_material(&cache.map, d)) {
            Some(info) => self.build_material(cache, dir, &info),
            None => {
                let path = datum
                    .map(|d| cache.map.tag_name(d).to_string())
                    .unwrap_or_default();
                let key = self.unique_key(datum, &path);
                StagedMaterial {
                    key,
                    class: "shad",
                    alpha_mode: "OPAQUE",
                    double_sided: false,
                    base: None,
                    base_scale: [1.0, 1.0],
                    summary: json!({
                        "tag_path": path,
                        "shader_class": "shad",
                        "base_map": Value::Null,
                        "detail": {},
                        "fogged": true,
                    }),
                }
            }
        };
        let idx = self.list.len();
        self.list.push(mat);
        self.by_datum.insert(datum, idx);
        idx
    }

    /// Classify Gen 4 `mat ` texture slots into albedo/bump/detail/self-illum using
    /// typed `mat ` / `mats` bindings and emit `h3_terrain` 4-layer splat specs for
    /// `srf_layered_*` / `srf_pbr_ca_terrain*`.
    fn build_material(
        &mut self,
        cache: &mut Cache,
        dir: &Path,
        info: &MaterialInfo,
    ) -> StagedMaterial {
        let key = self.unique_key(Some(info.datum), &info.path);
        let path_low = info.path.to_ascii_lowercase();
        let shader_low = info.material_shader.as_deref().unwrap_or("").to_ascii_lowercase();
        let detail_info = material::parse_gen4_material_detail(&cache.map, info.datum, [1.0, 1.0, 0.0, 0.0]);

        let mut base_idx: Option<usize> = None;
        let mut fallback_non_standin_idx: Option<usize> = None;
        let mut bump_datum: Option<u32> = None;
        let mut detail_datum: Option<u32> = None;
        let mut illum_datum: Option<u32> = None;

        for (idx, t) in info.textures.iter().enumerate() {
            let low = t.bitmap_path.to_ascii_lowercase();
            if is_default_standin_path(&low) || is_cube_path(&low) {
                continue;
            }
            if is_normal_path(&low) {
                if !shader_low.contains("frost") {
                    bump_datum.get_or_insert(t.bitmap_datum);
                }
            } else if is_emissive_path(&low) {
                illum_datum.get_or_insert(t.bitmap_datum);
            } else if is_detail_path(&low) {
                detail_datum.get_or_insert(t.bitmap_datum);
            } else if is_albedo_path(&low) {
                base_idx.get_or_insert(idx);
            } else if !is_control_or_spec_path(&low) {
                fallback_non_standin_idx.get_or_insert(idx);
            }
        }
        if base_idx.is_none() {
            base_idx = fallback_non_standin_idx;
        }
        if base_idx.is_none() {
            base_idx = info
                .textures
                .iter()
                .position(|t| {
                    let low = t.bitmap_path.to_ascii_lowercase();
                    !is_normal_path(&low) && !is_cube_path(&low) && !is_control_or_spec_path(&low)
                })
                .or_else(|| {
                    info.textures.iter().position(|t| {
                        let low = t.bitmap_path.to_ascii_lowercase();
                        !is_normal_path(&low) && !is_cube_path(&low)
                    })
                });
        }
        // On `srf_pbr_frost`, keep only the base layer's directly paired normal slot so frost ice normals never overwrite clean metal walls.
        if shader_low.contains("frost") {
            if let Some(bi) = base_idx {
                if let Some(nt) = info.textures.get(bi + 1) {
                    let nlow = nt.bitmap_path.to_ascii_lowercase();
                    if !is_default_standin_path(&nlow) && is_normal_path(&nlow) {
                        bump_datum = Some(nt.bitmap_datum);
                    }
                }
            }
        }

        let clean_scale = |c: [f32; 4]| -> Option<[f32; 2]> {
            (c[0].is_finite()
                && c[1].is_finite()
                && c[0].abs() >= 0.05
                && c[0].abs() <= 64.0
                && c[1].abs() >= 0.05
                && c[1].abs() <= 64.0
                && c[2].is_finite()
                && c[3].is_finite()
                && c[2].abs() <= 4.0
                && c[3].abs() <= 4.0)
                .then_some([c[0], c[1]])
        };
        let binding_xform = |slot_idx: usize| -> [f32; 4] {
            detail_info
                .as_ref()
                .and_then(|d| d.bindings.get(slot_idx))
                .map(|b| b.uv_scale_offset)
                .or_else(|| info.float_constants.get(slot_idx).copied())
                .unwrap_or([1.0, 1.0, 0.0, 0.0])
        };

        let mut base = base_idx
            .and_then(|idx| info.textures.get(idx))
            .and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));
        let mut base_scale = base_idx
            .map(binding_xform)
            .and_then(clean_scale)
            .unwrap_or([1.0, 1.0]);

        let is_invis = path_low.contains("simple_invis")
            || path_low.ends_with("\\invisible")
            || path_low.ends_with("/invisible");
        if is_invis {
            base = None;
            bump_datum = None;
            detail_datum = None;
            illum_datum = None;
        }

        let mut summary = json!({
            "tag_path": info.path,
            "shader_class": "shad",
            "base_map": base,
            "detail": {},
            "fogged": true,
        });
        if let Some(ref ms) = info.material_shader {
            summary["material_shader"] = json!(ms);
        }

        // Multi-layer terrain (`srf_layered_*` / `srf_pbr_ca_terrain*`): slot 0 is the blend/control map;
        // subsequent non-standin diffuse + paired normal slots become `h3_terrain.layers` on `M_CE_EnvironmentTerrain`.
        let mut is_terrain_splat = false;
        if !is_invis
            && (shader_low.contains("srf_layered_") || shader_low.contains("srf_pbr_ca_terrain"))
        {
            if let Some(slot0) = info.textures.first() {
                let s0_low = slot0.bitmap_path.to_ascii_lowercase();
                if is_blend_mask_path(&s0_low) || is_control_or_spec_path(&s0_low) {
                    let mut collected: Vec<(usize, Option<usize>)> = Vec::new();
                    let mut idx = 1usize;
                    while idx < info.textures.len() && collected.len() < 4 {
                        let tlow = info.textures[idx].bitmap_path.to_ascii_lowercase();
                        let is_diffuse_layer = !is_default_standin_path(&tlow)
                            && !is_cube_path(&tlow)
                            && !is_normal_path(&tlow)
                            && !is_control_or_spec_path(&tlow)
                            && !is_emissive_path(&tlow);
                        if is_diffuse_layer {
                            let bump_idx = info.textures.get(idx + 1).and_then(|nt| {
                                let nlow = nt.bitmap_path.to_ascii_lowercase();
                                (!is_default_standin_path(&nlow) && is_normal_path(&nlow))
                                    .then_some(idx + 1)
                            });
                            collected.push((idx, bump_idx));
                            idx += if bump_idx.is_some() { 2 } else { 1 };
                        } else {
                            idx += 1;
                        }
                    }
                    if collected.len() >= 2 {
                        if let Some(blend_png) = self.tex.stage_terrain_splat(
                            cache,
                            dir,
                            slot0.bitmap_datum,
                            collected.len(),
                        ) {
                            let mut layers_json = Vec::with_capacity(4);
                            for (li, &(diff_idx, maybe_bump_idx)) in collected.iter().enumerate() {
                                let diff_tex = &info.textures[diff_idx];
                                let Some(diff_png) = self.tex.stage(cache, dir, diff_tex.bitmap_datum, 0) else {
                                    layers_json.push(json!({"index": li, "on": false}));
                                    continue;
                                };
                                let dxf = binding_xform(diff_idx);
                                let sx = if dxf[0].is_finite() && dxf[0].abs() >= 0.05 { dxf[0] } else { 1.0 };
                                let sy = if dxf[1].is_finite() && dxf[1].abs() >= 0.05 { dxf[1] } else { sx };
                                let mut lobj = json!({
                                    "index": li,
                                    "on": true,
                                    "base": diff_png,
                                    "base_scale": sx,
                                });
                                if (sy / sx).abs() > 1e-4 && ((sy / sx).abs() - 1.0).abs() > 1e-3 {
                                    lobj["base_aspect"] = json!((sy / sx).abs());
                                }
                                if let Some(bidx) = maybe_bump_idx {
                                    if let Some(bump_png) = self.tex.stage(cache, dir, info.textures[bidx].bitmap_datum, 0) {
                                        let bxf = binding_xform(bidx);
                                        let bsx = if bxf[0].is_finite() && bxf[0].abs() >= 0.05 { bxf[0] } else { sx };
                                        lobj["bump"] = json!(bump_png);
                                        lobj["bump_scale"] = json!(bsx);
                                    }
                                }
                                layers_json.push(lobj);
                            }
                            while layers_json.len() < 4 {
                                layers_json.push(json!({"index": layers_json.len(), "on": false}));
                            }
                            base = Some(blend_png.clone());
                            base_scale = [1.0, 1.0];
                            summary["base_map"] = json!(base);
                            summary["h3_terrain"] = json!({
                                "blend_map": blend_png,
                                "layers": layers_json,
                                "tint": [1.0, 1.0, 1.0],
                                "mean_colour": [0.35, 0.35, 0.32],
                            });
                            bump_datum = None;
                            detail_datum = None;
                            is_terrain_splat = true;
                        }
                    }
                }
            }
        }

        if let Some(bd) = bump_datum {
            if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                summary["bump"] = json!({"map": png, "scale": 1.0});
            }
        }
        if !is_invis && shader_low.contains("frost") {
            let frost_mask = info
                .textures
                .first()
                .filter(|t| {
                    let low = t.bitmap_path.to_ascii_lowercase();
                    !is_default_standin_path(&low) && is_blend_mask_path(&low)
                })
                .and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));
            let frost_idx = info
                .textures
                .iter()
                .enumerate()
                .filter(|&(idx, t)| {
                    if Some(idx) == base_idx {
                        return false;
                    }
                    let low = t.bitmap_path.to_ascii_lowercase();
                    !is_default_standin_path(&low)
                        && !is_cube_path(&low)
                        && !is_normal_path(&low)
                        && !is_control_or_spec_path(&low)
                        && !is_emissive_path(&low)
                })
                .max_by_key(|&(_, t)| {
                    let low = t.bitmap_path.to_ascii_lowercase();
                    usize::from(low.contains("snow") || low.contains("frost") || low.contains("ice"))
                })
                .map(|(idx, _)| idx);
            let frost_albedo = frost_idx
                .and_then(|idx| info.textures.get(idx))
                .and_then(|t| self.tex.stage(cache, dir, t.bitmap_datum, 0));
            let frost_normal = frost_idx
                .and_then(|idx| info.textures.get(idx + 1))
                .filter(|nt| {
                    let nlow = nt.bitmap_path.to_ascii_lowercase();
                    !is_default_standin_path(&nlow) && is_normal_path(&nlow)
                })
                .and_then(|nt| self.tex.stage(cache, dir, nt.bitmap_datum, 0));
            let frost_tiling = frost_idx
                .map(binding_xform)
                .and_then(clean_scale)
                .unwrap_or(base_scale);
            if frost_albedo.is_some() || frost_mask.is_some() {
                let rel_scale = [
                    (frost_tiling[0] / base_scale[0].max(0.05)).clamp(0.1, 32.0),
                    (frost_tiling[1] / base_scale[1].max(0.05)).clamp(0.1, 32.0),
                ];
                summary["gen4_frost"] = json!({
                    "mask_map": frost_mask,
                    "frost_albedo": frost_albedo,
                    "frost_normal": frost_normal,
                    "frost_tiling": rel_scale,
                    "base_scale": base_scale,
                    "strength": 0.65,
                });
            }
        }
        if let Some(dd) = detail_datum {
            if let Some(png) = self.tex.stage(cache, dir, dd, 0) {
                summary["detail"] = json!({"primary": png, "primary_scale": 4.0, "primary_aspect": 1.0});
            }
        }
        if let Some(id) = illum_datum {
            if let Some(png) = self.tex.stage(cache, dir, id, 0) {
                summary["self_illum"] = json!({
                    "map": png,
                    "map_scale": 1.0,
                    "on_color": [1.5, 1.5, 1.5],
                    "off_color": [0.0, 0.0, 0.0],
                });
            }
        }

        if let Some(mut g4_ir) = material::parse_gen4_material_ir(&cache.map, info.datum, [1.0, 1.0, 0.0, 0.0]) {
            let role_datum = |role: Gen4MaterialRole| -> Option<u32> {
                detail_info.as_ref().and_then(|d| {
                    d.bindings
                        .iter()
                        .find(|b| b.role == role && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase()))
                        .or_else(|| d.bindings.iter().find(|b| b.role == role))
                        .map(|b| b.bitmap_datum)
                })
            };
            if is_invis {
                g4_ir.albedo_map = None;
                g4_ir.normal_map = None;
                g4_ir.control_map = None;
                g4_ir.detail_map = None;
                g4_ir.emissive_map = None;
            } else {
                g4_ir.albedo_map = if is_terrain_splat {
                    role_datum(Gen4MaterialRole::Albedo)
                        .and_then(|d| self.tex.stage(cache, dir, d, 0))
                        .or_else(|| base.clone())
                } else {
                    base.clone()
                        .or_else(|| role_datum(Gen4MaterialRole::Albedo).and_then(|d| self.tex.stage(cache, dir, d, 0)))
                };
                g4_ir.normal_map = if shader_low.contains("frost") {
                    bump_datum.and_then(|d| self.tex.stage(cache, dir, d, 0))
                } else {
                    bump_datum
                        .or_else(|| role_datum(Gen4MaterialRole::Normal))
                        .and_then(|d| self.tex.stage(cache, dir, d, 0))
                };
                g4_ir.control_map = if is_terrain_splat {
                    None
                } else {
                    detail_info
                        .as_ref()
                        .and_then(|d| {
                            d.bindings.iter().find(|b| {
                                b.role == Gen4MaterialRole::Control
                                    && !is_default_standin_path(&b.bitmap_path.to_ascii_lowercase())
                                    && !is_blend_mask_path(&b.bitmap_path.to_ascii_lowercase())
                            })
                        })
                        .and_then(|b| self.tex.stage(cache, dir, b.bitmap_datum, 0))
                };
                g4_ir.detail_map = detail_datum
                    .or_else(|| role_datum(Gen4MaterialRole::Detail))
                    .and_then(|d| self.tex.stage(cache, dir, d, 0));
                g4_ir.emissive_map = illum_datum
                    .or_else(|| role_datum(Gen4MaterialRole::Emissive))
                    .and_then(|d| self.tex.stage(cache, dir, d, 0));
            }
            summary["gen4_material"] = json!(g4_ir);
        }
        if self.has_lbsp {
            summary["dual_vmf"] = json!(true);
        }

        let is_sky_card = shader_low.contains("color_warp")
            || shader_low.contains("skybox_3tex")
            || shader_low.contains("skybox_gradient")
            || path_low.contains("fogcard")
            || path_low.contains("fogpod")
            || path_low.contains("sky_clouds")
            || path_low.contains("sky_bg_cards")
            || path_low.contains("cloudscroll")
            || path_low.contains("cloudswarp")
            || (path_low.contains("skybox") && path_low.contains("cloud"));

        let (class, alpha_mode, double_sided) = if is_invis {
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(3);
            summary["shader_flags"] = json!(4u32);
            summary["chicago_stages"] = json!([]);
            ("schi", "BLEND", true)
        } else if shader_low.contains("water") || path_low.contains("water") {
            let bump_file = summary
                .get("bump")
                .and_then(|v| v.get("map"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let ripple_map = bump_file.or_else(|| self.tex.stage_gen4_water_ripple(dir));
            let is_waterfall = shader_low.contains("waterfall") || path_low.contains("waterfall");
            let foam_from_detail = detail_info
                .as_ref()
                .and_then(|d| {
                    d.bindings.iter().find(|b| {
                        let bl = b.bitmap_path.to_ascii_lowercase();
                        !is_default_standin_path(&bl)
                            && (bl.contains("foam") || bl.contains("waterfall") || bl.contains("splash"))
                    })
                })
                .and_then(|b| self.tex.stage(cache, dir, b.bitmap_datum, 0));
            let foam_texture = foam_from_detail.or_else(|| is_waterfall.then(|| base.clone()).flatten());
            let watercolor_texture = (!is_waterfall).then(|| base.clone()).flatten();
            let mut h3_water = json!({
                "water_diffuse": [0.03, 0.11, 0.18],
                "water_murkiness": 1.6,
                "bankalpha_depth": 0.35,
                "watercolor_coefficient": 0.75,
                "fresnel_coefficient": 0.18,
                "reflection_coefficient": 0.72,
                "sunspot_cut": 0.015,
                "wave_slope_scale": [3.5, 3.5],
                "foam_height": 0.28,
                "foam_pow": 2.2,
                "wave_height": 0.05,
            });
            if let Some(rm) = ripple_map {
                h3_water["ripple_map"] = json!(rm);
            }
            if let Some(wc) = watercolor_texture {
                h3_water["watercolor_texture"] = json!(wc);
            }
            if let Some(ft) = foam_texture {
                h3_water["foam_texture"] = json!(ft);
            }
            summary["shader_class"] = json!("swat");
            summary["water"] = json!({"flags": 0, "h3_wave_height": 0.05});
            summary["h3_water"] = h3_water;
            summary["h3_scrolls"] = json!({
                "wave_slope_array": {"u": [1.0, 0.12], "v": [1.0, 0.04]},
                "foam_texture": {"u": [1.0, if is_waterfall { 0.0 } else { 0.08 }], "v": [1.0, if is_waterfall { -0.45 } else { 0.02 }]},
            });
            ("swat", "BLEND", true)
        } else if shader_low.contains("foliage")
            || shader_low.contains("alpha_test")
            || shader_low.contains("clip")
            || path_low.contains("foliage")
            || path_low.contains("leaf")
            || path_low.contains("leaves")
            || path_low.contains("grate")
        {
            summary["shader_class"] = json!("shad");
            summary["base_map_has_alpha"] = json!(true);
            ("shad", "MASK", true)
        } else if is_sky_card
            || shader_low.contains("glass")
            || path_low.contains("glass")
            || shader_low.contains("hologram")
            || shader_low.contains("energy")
            || shader_low.contains("shield")
            || shader_low.contains("mist")
            || shader_low.contains("fx_")
            || shader_low.contains("additive")
            || shader_low.contains("transparent")
            || path_low.contains("mist")
            || path_low.contains("beam")
            || path_low.contains("hologram")
        {
            let use_additive_sky_card = is_sky_card
                && (path_low.contains("fogpod_dark")
                    || base
                        .as_deref()
                        .is_some_and(|b| png_alpha_is_flat(&dir.join("textures").join(b))));
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(if use_additive_sky_card { 3 } else { 0 });
            summary["shader_flags"] = json!(4u32); // two-sided transparent master
            summary["chicago_stages"] = if let Some(ref b) = base {
                json!([{"map": b, "u_scale": 1.0, "v_scale": 1.0}])
            } else {
                json!([])
            };
            ("schi", "BLEND", true)
        } else {
            summary["shader_class"] = json!("shad");
            ("shad", "OPAQUE", false)
        };

        StagedMaterial {
            key,
            class,
            alpha_mode,
            double_sided,
            base,
            base_scale,
            summary,
        }
    }
}

fn stage_collision(
    cache: &mut Cache,
    sbsp_datum: u32,
    sbsp_path: &str,
    geom: &BspGeometry,
    dir: &Path,
    summary: &mut Summary,
) -> Result<(BspCollision, Value), Error> {
    let col = collision::read(cache, sbsp_datum, geom)?;
    summary.bsp_surfaces = col.bsp_surfaces;
    summary.instances = col.instances;
    summary.instance_surfaces = col.instance_surfaces;
    summary.notes.extend(col.notes.iter().cloned());

    let source_layout = match cache.map.game {
        Game::Halo2Anniversary => "halo2a_mcc",
        _ => "halo4_mcc",
    };
    let materials: Vec<Value> = col
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (game, _) = game_material(&m.global_material);
            json!({
                "index": i,
                "shader_class": m.shader_group,
                "shader_path": m.shader_path,
                "datum": u32::MAX,
                "material_type": Value::Null,
                "game_material": game,
                "h2_material": m.global_material,
            })
        })
        .collect();
    let bin_path = dir.join("bsp").join("collision_0.bin");
    std::fs::write(&bin_path, col.collision.to_bin()).map_err(|e| Error::Io(bin_path, e))?;
    let (lo, hi) = col.collision.bounds().unwrap_or(col.world_bounds);
    let counts: serde_json::Map<String, Value> = ARRAY_ORDER
        .iter()
        .zip(col.collision.counts())
        .map(|(n, c)| (n.to_string(), json!(c)))
        .collect();
    let sizes: serde_json::Map<String, Value> = ARRAY_ORDER
        .iter()
        .zip(CE_SIZES)
        .map(|(n, s)| (n.to_string(), json!(s)))
        .collect();
    let bounds = json!({"min": lo, "max": hi});
    let doc = json!({
        "layout": "ce_pc_v7",
        "source_layout": source_layout,
        "coordinate_space": "halo_wu",
        "tag_path": sbsp_path,
        "bsp_index": 0,
        "bin": "bsp/collision_0.bin",
        "array_order": ARRAY_ORDER,
        "counts": counts,
        "element_sizes": sizes,
        "world_bounds": bounds,
        "child_encoding": {"none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000"},
        "plane_encoding": {"flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"]},
        "surface_flag_bits": {"two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8},
        "materials": materials,
        "scenery_surfaces": {
            "objects": col.instances,
            "surfaces": col.instance_surfaces,
            "note": "Gen 4 instanced geometry baked to world space after the BSP's own surfaces",
        },
    });
    write_json(&dir.join("bsp").join("collision_0.json"), &doc)?;

    let info = json!({
        "collision": "bsp/collision_0.json",
        "collision_bin": "bsp/collision_0.bin",
        "collision_layout": "ce_pc_v7",
        "world_bounds": bounds,
        "collision_counts": doc["counts"],
    });
    Ok((col, info))
}

fn write_flat_lightmap(dir: &Path) -> Result<(), Error> {
    let img = Image {
        width: 4,
        height: 4,
        rgba: vec![FLAT_LIGHT, FLAT_LIGHT, FLAT_LIGHT, 255].repeat(16),
    };
    write_png(&dir.join("textures").join(FLAT_PAGE), &img)
}

/// Preview-decode Gen 4 `Lbsp + 0x3C` (`..._dualvmf_hybrid_pixel_intensity_dxt5`)
/// slice 0 into `textures/h4_lightmap_0.png` using a preview RGB×alpha envelope
/// lift pending exact Gen 4 Dual-VMF HLSL disassembly (disclosed in `notes`).
fn stage_lightmap_atlas(cache: &mut Cache, lbsp_datum: Option<u32>, dir: &Path) -> Option<String> {
    let lo = lbsp_datum.and_then(|d| cache.map.tag_offset(d))?;
    let (grp, bd) = cache.map.tagref(lo + 0x3C)?;
    if grp != Group::new(b"bitm") {
        return None;
    }
    let mut img = bitmap::decode_top_mip(cache, bd, 0).ok()?;
    for px in img.rgba.chunks_exact_mut(4) {
        let a = f32::from(px[3]) / 255.0;
        let gain = 0.35 + a * 1.85;
        for c in 0..3 {
            let v = (f32::from(px[c]) / 255.0 * gain).clamp(0.0, 1.0);
            px[c] = (v * 255.0 + 0.5) as u8;
        }
        px[3] = 255;
    }
    write_png(&dir.join("textures").join(ATLAS_PAGE), &img).ok()?;
    Some(ATLAS_PAGE.to_string())
}

fn stage_render_bsp(
    cache: &mut Cache,
    bsp: &BspGeometry,
    lbsp_datum: Option<u32>,
    dir: &Path,
    mats: &mut MaterialTable,
    notes: &mut Vec<String>,
) -> Result<Value, Error> {
    write_flat_lightmap(dir)?;
    let atlas = stage_lightmap_atlas(cache, lbsp_datum, dir);
    let mut lightmap_pages = vec![FLAT_PAGE.to_string()];
    if let Some(ref a) = atlas {
        lightmap_pages.push(a.clone());
        notes.push(format!(
            "Gen 4 dual-VMF hybrid lightmap preview staged as textures/{a} (preview RGB*alpha envelope lift pending exact Dual-VMF HLSL decode)"
        ));
    }

    let mat_indices: Vec<usize> = bsp
        .materials
        .iter()
        .map(|&d| mats.resolve(cache, dir, d))
        .collect();
    let fallback_mat = mats.resolve(cache, dir, None);

    let mut groups: BTreeMap<(usize, usize), Prim> = BTreeMap::new();

    for &mi in &bsp.clusters {
        let Some(mesh) = bsp.meshes.get(mi) else { continue };
        let use_atlas = atlas.is_some() && mesh.lightmap_uv.len() == mesh.vertices.len() && !mesh.lightmap_uv.is_empty();
        let page = if use_atlas { PAGE_ATLAS } else { PAGE_FLAT };
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = mats.list[sidx].base_scale;
            let prim = groups.entry((sidx, page)).or_default();
            append_mesh_to_prim(mesh, pi, None, scale, use_atlas, prim, 0);
        }
    }

    // Gen 4 instanced geometry shares `decl=5` meshes across distinct world positions
    // (verified: 132 shared `decl=5` meshes on `z11_valhalla.map`). Query `Lbsp + 0xC8`
    // chart transforms via `material::extract_lightmap_uv_scale_offset`.
    let mut non_identity_lm_charts = 0usize;
    for (inst_idx, inst) in bsp.instances.iter().enumerate() {
        let Some(mesh) = bsp.meshes.get(inst.mesh) else { continue };
        let uv_xform = material::extract_lightmap_uv_scale_offset(&cache.map, lbsp_datum, inst_idx);
        if (uv_xform[0] - 1.0).abs() > 1e-4
            || (uv_xform[1] - 1.0).abs() > 1e-4
            || uv_xform[2].abs() > 1e-4
            || uv_xform[3].abs() > 1e-4
        {
            non_identity_lm_charts += 1;
        }
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = mats.list[sidx].base_scale;
            let prim = groups.entry((sidx, PAGE_FLAT)).or_default();
            append_mesh_to_prim(
                mesh,
                pi,
                Some((inst.scale, inst.axes, inst.origin)),
                scale,
                false,
                prim,
                0,
            );
        }
    }

    let mut gltf = Gltf::default();
    let mut prims = Vec::new();
    let mut total_tris = 0usize;
    let mut total_verts = 0usize;
    for ((sidx, page), prim) in groups {
        if prim.indices.is_empty() {
            continue;
        }
        total_tris += prim.indices.len() / 3;
        total_verts += prim.positions.len();
        let sh = &mats.list[sidx];
        let name = format!("{}__lm{}", sh.key, page);
        let extras = json!({
            "halo": {
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "material": sh.key,
                "lightmap_index": page,
                "lightmap_texture": lightmap_pages[page],
            }
        });
        let m = gltf.material(&name, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        prims.push(gltf.primitive(&prim, m));
    }
    gltf.write(&dir.join("bsp"), "bsp_0", prims)?;
    if non_identity_lm_charts > 0 {
        notes.push(format!(
            "{non_identity_lm_charts} Gen 4 instance lightmap UV chart transform(s) decoded from Lbsp"
        ));
    }

    Ok(json!({
        "render_triangles": total_tris,
        "render_vertices": total_verts,
        "lightmap_pages": lightmap_pages,
        "clusters": bsp.clusters.len(),
        "instances": bsp.instances.len(),
    }))
}

fn resolve_object_mode(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let oo = cache.map.tag_offset(obj_datum)?;
    // Gen 4 objects reference `hlmt` at `+0x64` (100 B); `hlmt + 0x00` is `mode`.
    let (g, hlmt_d) = cache.map.tagref(oo + 0x64)?;
    if g != Group::new(b"hlmt") {
        return None;
    }
    let ho = cache.map.tag_offset(hlmt_d)?;
    let (mg, mode_d) = cache.map.tagref(ho)?;
    (mg == Group::new(b"mode")).then_some(mode_d)
}

fn stage_one_model(
    cache: &mut Cache,
    mode_datum: u32,
    jmad_datum: Option<u32>,
    mats: &mut MaterialTable,
    dir: &Path,
    cache_map: &mut BTreeMap<u32, Option<(String, bool, bool)>>,
    jmad_cache: &mut BTreeMap<u32, Option<(crate::anim::DecodedGraphSummary, bool)>>,
) -> Option<(String, bool, bool)> {
    if let Some(existing) = cache_map.get(&mode_datum) {
        return existing.clone();
    }
    let mode_path = cache.map.tag_name(mode_datum).to_string();
    let model = match geometry::read_model(cache, mode_datum) {
        Ok(m) => m,
        Err(_) => {
            cache_map.insert(mode_datum, None);
            return None;
        }
    };
    let mat_indices: Vec<usize> = model
        .materials
        .iter()
        .map(|&d| mats.resolve(cache, dir, d))
        .collect();
    let fallback_mat = mats.resolve(cache, dir, None);

    let has_skinned_verts = model
        .default_meshes
        .iter()
        .any(|&mi| model.meshes.get(mi).is_some_and(|m| !m.skin.is_empty()));
    let has_rigid_nodes = model
        .default_meshes
        .iter()
        .any(|&mi| model.meshes.get(mi).is_some_and(|m| m.skin.is_empty() && m.node != 255));
    let mut gltf_clips = Vec::new();
    if let Some(jd) = jmad_datum {
        if let Some((sum, _)) = jmad_cache
            .entry(jd)
            .or_insert_with(|| {
                crate::anim::h4_jmad::decode_graph(cache, jd, &model.joints, 32)
                    .ok()
                    .map(|g| (g, false))
            })
        {
            gltf_clips = sum.gltf_clips();
            gltf_clips.truncate(8);
        }
    }
    let skinned = !model.joints.is_empty()
        && (has_skinned_verts || (!gltf_clips.is_empty() && has_rigid_nodes));
    let used_rigid_node_skin = skinned && has_rigid_nodes;
    let joint_count = if skinned { model.joints.len() } else { 0 };

    let mut groups: BTreeMap<usize, Prim> = BTreeMap::new();
    for &mi in &model.default_meshes {
        let Some(mesh) = model.meshes.get(mi) else { continue };
        // Always transform rigid (`mesh.skin.is_empty()`) submeshes into model bind pose,
        // even inside mixed skinned + rigid models.
        let node_xf = if mesh.skin.is_empty() && mesh.node != 255 {
            model.node_poses.get(usize::from(mesh.node)).map(|&(r, t)| {
                let axes = [
                    [r[0][0], r[1][0], r[2][0]],
                    [r[0][1], r[1][1], r[2][1]],
                    [r[0][2], r[1][2], r[2][2]],
                ];
                (1.0f32, axes, t)
            })
        } else {
            None
        };
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = mats.list[sidx].base_scale;
            let prim = groups.entry(sidx).or_default();
            append_mesh_to_prim(mesh, pi, node_xf, scale, false, prim, joint_count);
        }
    }

    let mut gltf = Gltf::default();
    let mut prims = Vec::new();
    for (sidx, prim) in groups {
        if prim.indices.is_empty() {
            continue;
        }
        let sh = &mats.list[sidx];
        let extras = json!({
            "halo": {
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "material": sh.key,
            }
        });
        let m = gltf.material(&sh.key, sh.base.as_deref(), sh.alpha_mode, sh.double_sided, extras);
        prims.push(gltf.primitive(&prim, m));
    }
    if prims.is_empty() {
        cache_map.insert(mode_datum, None);
        return None;
    }

    let stem = format!("{}_{mode_datum:08x}", sanitize(&mode_path));
    let write_res = if skinned {
        gltf.write_skinned(&dir.join("models"), &stem, prims, &model.joints, 1.0, &gltf_clips)
    } else {
        gltf.write(&dir.join("models"), &stem, prims)
    };
    let out = write_res
        .ok()
        .map(|()| (format!("models/{stem}.gltf"), skinned, used_rigid_node_skin));
    cache_map.insert(mode_datum, out.clone());
    out
}

fn resolve_object_hlmt(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let oo = cache.map.tag_offset(obj_datum)?;
    let (g, hlmt_d) = cache.map.tagref(oo + 0x64)?;
    (g == Group::new(b"hlmt")).then_some(hlmt_d)
}

fn resolve_object_jmad(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let hlmt_d = resolve_object_hlmt(cache, obj_datum)?;
    let ho = cache.map.tag_offset(hlmt_d)?;
    let (jg, jmad_d) = cache.map.tagref(ho + 0x20)?;
    (jg == Group::new(b"jmad")).then_some(jmad_d)
}

pub(crate) fn is_static_world_vfx_socket(tc: &str, tag_path: &str) -> bool {
    if !matches!(tc, "scen" | "mach" | "bloc") {
        return false;
    }
    let low = tag_path.to_ascii_lowercase();
    ![
        "fx\\running\\",
        "fx/running/",
        "overheated",
        "boost",
        "headlight",
        "muzzle",
        "damage",
        "death",
        "impact",
        "firing",
        "brake",
    ]
    .iter()
    .any(|bad| low.contains(bad))
}

fn png_alpha_is_flat(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let dec = png::Decoder::new(std::io::BufReader::new(file));
    let Ok(mut reader) = dec.read_info() else {
        return false;
    };
    if reader.output_buffer_size() > 32 * 1024 * 1024 {
        return false;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let Ok(info) = reader.next_frame(&mut buf) else {
        return false;
    };
    let data = &buf[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => data.chunks_exact(4).all(|px| px[3] >= 250),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).all(|px| px[1] >= 250),
        png::ColorType::Rgb | png::ColorType::Grayscale => true,
        png::ColorType::Indexed => false,
    }
}

fn build_placements(
    cache: &mut Cache,
    dir: &Path,
    mats: &mut MaterialTable,
    world_bounds: ([f32; 3], [f32; 3]),
    notes: &mut Vec<String>,
) -> (Value, Vec<Value>, Vec<Value>) {
    let mut entries = Vec::new();
    let mut placed_vfx = Vec::new();
    let mut player_starts = Vec::new();
    let mut lifts = Vec::new();
    let mut model_cache: BTreeMap<u32, Option<(String, bool, bool)>> = BTreeMap::new();
    let mut lift_cache: BTreeMap<u32, Vec<Value>> = BTreeMap::new();
    let mut jmad_cache: BTreeMap<u32, Option<(crate::anim::DecodedGraphSummary, bool)>> = BTreeMap::new();
    let mut prop_cache: BTreeMap<u32, serde_json::Map<String, Value>> = BTreeMap::new();
    let mut dev_motion_cache: BTreeMap<u32, crate::h4::device::DeviceMotion> = BTreeMap::new();
    let mut model_meta_cache: BTreeMap<u32, Option<crate::h4::model::ModelSummary>> = BTreeMap::new();
    let (dev_placements, dev_groups) = crate::h4::device::devices(&cache.map);
    let mut has_sky_entry = false;

    let mp_summary = crate::mp_props::gen4_mp_summary(&cache.map);
    let mut mp_by_loc: BTreeMap<(String, String, [i32; 3]), Value> = BTreeMap::new();
    for p in &mp_summary.placements {
        let key = (
            p.group.clone(),
            p.asset.clone(),
            p.pos.map(|v| (v * 100.0).round() as i32),
        );
        mp_by_loc.entry(key).or_insert_with(|| p.to_mp_filter_json());
    }

    let preview_sky_lights = json!([{
        "color": [1.0, 0.96, 0.90],
        "power": 1.6,
        "yaw": 0.75,
        "pitch": 0.65,
    }]);

    // H2A MP (`groundhog`) adds +4 bytes to every scenario placement struct relative to Halo 4.
    let h2a_delta: usize = match cache.map.game {
        Game::Halo2Anniversary => 4,
        _ => 0,
    };

    if let Some(scnr_off) = cache.map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) {
        // 1. Skies (`scnr + 0xDC`, stride `0x1C`, sky `scen` TagRef @ `+0x00`).
        if let Some((sky_c, sky_p)) = cache.map.block_checked(scnr_off + 0xDC, 0x1C) {
            if sky_c > 0 {
                if let Some((_, sky_datum)) = cache.map.tagref(sky_p) {
                    let sky_name = cache.map.tag_name(sky_datum).to_string();
                    let staged = resolve_object_mode(cache, sky_datum).and_then(|md| {
                        stage_one_model(cache, md, None, mats, dir, &mut model_cache, &mut jmad_cache)
                    });
                    let mut e = json!({
                        "kind": "sky",
                        "tag_class": "scen",
                        "asset": sky_name,
                        "pos": [0.0, 0.0, 0.0],
                        "rot": [0.0, 0.0, 0.0],
                        "scale": 1.0,
                        "lights": preview_sky_lights,
                    });
                    if let Some((rel, sk, _)) = staged {
                        e["model"] = json!(rel);
                        if sk {
                            e["skeletal"] = json!(true);
                        }
                    }
                    entries.push(e);
                    has_sky_entry = true;
                }
            }
        }

        // 2. Scenario object placements (16-byte bare-tagref palettes).
        let blocks: [(&str, &str, usize, usize, usize); 7] = [
            ("scenery", "scen", 0x150, 0x17C + h2a_delta, 0x15C),
            ("vehicle", "vehi", 0x180, 0x180 + h2a_delta, 0x18C),
            ("equipment", "eqip", 0x198, 0x154 + h2a_delta, 0x1A4),
            ("weapon", "weap", 0x1B0, 0x170 + h2a_delta, 0x1BC),
            ("machine", "mach", 0x1D4, 0x184 + h2a_delta, 0x1E0),
            ("control", "ctrl", 0x204, 0x17C + h2a_delta, 0x210),
            ("crate", "bloc", 0x638, 0x178 + h2a_delta, 0x644),
        ];
        for (kind, tc, list_off, stride, pal_off) in blocks {
            let Some((pn, pat)) = cache.map.block_checked(scnr_off + pal_off, 0x10) else {
                continue;
            };
            let palette: Vec<Option<(u32, String)>> = (0..pn)
                .map(|i| {
                    let (_, d) = cache.map.tagref(pat + i * 0x10)?;
                    let name = cache.map.tag_name(d).to_string();
                    (!name.is_empty()).then_some((d, name))
                })
                .collect();
            let Some((n, at)) = cache.map.block_checked(scnr_off + list_off, stride) else {
                continue;
            };
            for i in 0..n {
                let e = at + i * stride;
                let Ok(pi) = usize::try_from(i16_at(&cache.map.data, e).unwrap_or(-1)) else {
                    continue;
                };
                let Some(Some((obj_datum, asset))) = palette.get(pi).cloned() else {
                    continue;
                };
                let pos = [
                    f32_at(&cache.map.data, e + 0x08).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x0C).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x10).unwrap_or(0.0),
                ];
                let rot = [
                    f32_at(&cache.map.data, e + 0x14).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x18).unwrap_or(0.0),
                    f32_at(&cache.map.data, e + 0x1C).unwrap_or(0.0),
                ];
                if !pos.iter().all(|v| v.is_finite()) || !rot.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let raw_scale = f32_at(&cache.map.data, e + 0x20).unwrap_or(1.0);
                let scale = if raw_scale.is_finite() && raw_scale > 0.01 && raw_scale < 100.0 {
                    raw_scale
                } else {
                    1.0
                };

                let low = asset.to_ascii_lowercase();
                if low.contains("respawn_point") || low.contains("initial_spawn_point") || low.contains("mp_spawn_point") {
                    player_starts.push(json!({
                        "pos": pos,
                        "facing": rot[0],
                        "team": 0,
                        "team_index": 0,
                        "source": asset,
                    }));
                }

                let mp_key = (
                    tc.to_string(),
                    asset.clone(),
                    pos.map(|v| (v * 100.0).round() as i32),
                );
                let mp_f = mp_by_loc.get(&mp_key);
                let skip_visual_model = is_editor_only_marker_model(kind, &low, mp_f);

                let jmad_datum = (!skip_visual_model)
                    .then(|| resolve_object_jmad(cache, obj_datum))
                    .flatten();
                let staged = if skip_visual_model {
                    None
                } else {
                    resolve_object_mode(cache, obj_datum).and_then(|md| {
                        stage_one_model(cache, md, jmad_datum, mats, dir, &mut model_cache, &mut jmad_cache)
                    })
                };
                let used_rigid = staged.as_ref().is_some_and(|m| m.2);
                let jmad_val = jmad_datum.and_then(|jd| {
                    let entry = jmad_cache
                        .entry(jd)
                        .or_insert_with(|| {
                            crate::anim::h4_jmad::decode_graph(cache, jd, &[], 32)
                                .ok()
                                .map(|g| (g, false))
                        });
                    if let Some((sum, rigid_acc)) = entry {
                        *rigid_acc |= used_rigid;
                        Some(sum.to_manifest_json_with_skin(*rigid_acc, false))
                    } else {
                        None
                    }
                });
                let pushes = lift_cache
                    .entry(obj_datum)
                    .or_insert_with(|| phantom::lifts(&cache.map, obj_datum));
                if !pushes.is_empty() {
                    lifts.push(json!({
                        "asset": asset,
                        "tag_class": tc,
                        "pos": pos,
                        "rot": rot,
                        "scale": scale,
                        "phantoms": pushes.clone(),
                    }));
                }
                let mut item = json!({
                    "kind": kind,
                    "tag_class": tc,
                    "asset": asset,
                    "pos": pos,
                    "rot": rot,
                    "scale": scale,
                });
                if let Some((rel, sk, _)) = staged {
                    item["model"] = json!(rel);
                    if sk {
                        item["skeletal"] = json!(true);
                    }
                }
                if let Some(ag) = jmad_val {
                    item["animation_graph"] = ag;
                }
                if let Some(mp_f) = mp_f {
                    item["mp_filter"] = mp_f.clone();
                }
                if matches!(tc, "scen" | "bloc") {
                    let props_map = prop_cache.entry(obj_datum).or_insert_with(|| {
                        cache
                            .map
                            .entry(obj_datum)
                            .map(|oe| crate::h4::props::extract_prop(cache, oe).to_h2_prop_json())
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default()
                    });
                    if let Some(obj) = item.as_object_mut() {
                        for (k, v) in props_map {
                            if !obj.contains_key(k) {
                                obj.insert(k.clone(), v.clone());
                            }
                        }
                    }
                }
                if matches!(tc, "mach" | "ctrl") {
                    if let Some(dp) = dev_placements.iter().find(|d| {
                        d.group == tc
                            && d.object_datum == obj_datum
                            && (d.pos[0] - pos[0]).abs() < 1e-3
                            && (d.pos[1] - pos[1]).abs() < 1e-3
                            && (d.pos[2] - pos[2]).abs() < 1e-3
                    }) {
                        if let Some(dobj) = dp.to_h2_device_json(&dev_groups).as_object() {
                            if let Some(obj) = item.as_object_mut() {
                                for (k, v) in dobj {
                                    obj.insert(k.clone(), v.clone());
                                }
                            }
                        }
                    }
                    if tc == "mach" {
                        let motion = dev_motion_cache.entry(obj_datum).or_insert_with(|| {
                            crate::h4::device::decode_machine_motion(cache, obj_datum)
                                .unwrap_or(crate::h4::device::DeviceMotion::Static)
                        });
                        match motion {
                            crate::h4::device::DeviceMotion::Gear(v) => item["h2_motion"] = v.clone(),
                            crate::h4::device::DeviceMotion::Door(v) => item["h2_door"] = v.clone(),
                            crate::h4::device::DeviceMotion::Static => {}
                        }
                    }
                }
                let mut emitted_socket_vfx = false;
                if let Some(hlmt_d) = resolve_object_hlmt(cache, obj_datum) {
                    let ms = model_meta_cache
                        .entry(obj_datum)
                        .or_insert_with(|| crate::h4::model::inspect_model(&cache.map, hlmt_d, Some(obj_datum)));
                    if let Some(ms) = ms {
                        let attached_lights: Vec<Value> = ms
                            .attached_sockets
                            .iter()
                            .filter_map(|s| s.light.as_ref().map(|l| json!(l)))
                            .collect();
                        if !attached_lights.is_empty() && item.get("lights").is_none() {
                            item["lights"] = json!(attached_lights);
                        }
                        for s in &ms.attached_sockets {
                            if matches!(s.group.as_str(), "effe" | "prt3" | "beam" | "cntl" | "ltvl")
                                && is_static_world_vfx_socket(tc, &s.tag_path)
                            {
                                let template = crate::h4::effect::suggest_niagara_template(&s.group, &s.tag_path);
                                placed_vfx.push(json!({
                                    "id": format!("placed_{}_{}_{}", tc, placed_vfx.len(), sanitize(&s.tag_path)),
                                    "tag_class": s.group,
                                    "tag_path": s.tag_path,
                                    "source_name": s.tag_path,
                                    "suggested_niagara": template,
                                    "pos": pos,
                                    "rotation_deg": [0.0, 0.0, 0.0],
                                    "scale_hint": scale.clamp(0.25, 4.0),
                                    "world_placed": true,
                                }));
                                emitted_socket_vfx = true;
                            }
                        }
                    }
                }
                if !emitted_socket_vfx && matches!(tc, "scen" | "mach" | "bloc") {
                    let iconic_template = if low.contains("man_cannon")
                        || low.contains("mancannon")
                        || low.contains("grav_lift")
                        || low.contains("launchpad")
                    {
                        Some(("NS_CE_TeleporterBeam", 1.25f32))
                    } else if low.contains("fw_power_core")
                        || low.contains("fusion_coil")
                        || low.contains("plasma_battery")
                        || low.contains("shield_door")
                    {
                        Some(("NS_CE_Sparks", 0.9f32))
                    } else if low.contains("waterfall") {
                        Some(("NS_CE_Waterfall", 1.25f32))
                    } else {
                        None
                    };
                    if let Some((template, hint)) = iconic_template {
                        placed_vfx.push(json!({
                            "id": format!("placed_{}_{}_{}", tc, placed_vfx.len(), sanitize(&asset)),
                            "tag_class": "effe",
                            "tag_path": asset,
                            "source_name": asset,
                            "suggested_niagara": template,
                            "pos": pos,
                            "rotation_deg": [0.0, 0.0, 0.0],
                            "scale_hint": (scale * hint).clamp(0.25, 4.0),
                            "world_placed": true,
                        }));
                    }
                }
                entries.push(item);
            }
        }
    }

    if !has_sky_entry {
        entries.push(json!({
            "kind": "sky",
            "tag_class": "scen",
            "asset": "",
            "pos": [0.0, 0.0, 0.0],
            "rot": [0.0, 0.0, 0.0],
            "scale": 1.0,
            "lights": preview_sky_lights,
        }));
    }

    if player_starts.is_empty() {
        let mid = [
            0.5 * (world_bounds.0[0] + world_bounds.1[0]),
            0.5 * (world_bounds.0[1] + world_bounds.1[1]),
            0.5 * (world_bounds.0[2] + world_bounds.1[2]),
        ];
        player_starts.push(json!({"pos": mid, "facing": 0.0, "team": 0, "team_index": 0}));
    }

    let staged_models = model_cache.values().filter(|v| v.is_some()).count();
    notes.push(format!("{staged_models} placed object and sky model(s) staged"));
    let atgf_cnt = cache.map.tags_of(Group::new(b"atgf")).count();
    let fogg_cnt = cache.map.tags_of(Group::new(b"fogg")).count();
    notes.push(format!(
        "sky lighting uses a neutral daylight preview default ({atgf_cnt} atgf / {fogg_cnt} fogg tag(s) present; atgf/fogg field decoding pending)"
    ));
    notes.push(
        "Gen 4 `mat ` texture roles (albedo/bump/detail/self_illum) use bitmap-path heuristic classification pending compiled `mats` parameter binding decode"
            .into(),
    );

    let object_names = scenario::extract_object_names(&cache.map);
    let trigger_volumes = scenario::extract_trigger_volumes(&cache.map);
    let soft_ceilings = scenario::extract_soft_ceilings(&cache.map);

    if !lifts.is_empty() {
        notes.push(format!("{} pushing phantom lift(s) staged", lifts.len()));
    }
    if !trigger_volumes.is_empty() {
        let kill_cnt = trigger_volumes.iter().filter(|v| v.is_kill).count();
        let safe_cnt = trigger_volumes.iter().filter(|v| v.is_safe).count();
        notes.push(format!(
            "{} trigger volume(s) staged ({kill_cnt} kill, {safe_cnt} safe)",
            trigger_volumes.len()
        ));
    }
    if !soft_ceilings.is_empty() {
        notes.push(format!("{} soft ceiling(s) staged", soft_ceilings.len()));
    }

    let tv_json: Vec<Value> = trigger_volumes
        .into_iter()
        .map(|v| {
            json!({
                "name": v.name,
                "object_name": v.object_name,
                "node_name": v.node_name,
                "forward": v.forward,
                "up": v.up,
                "position": v.position,
                "extents": v.extents,
                "is_kill": v.is_kill,
                "is_safe": v.is_safe,
            })
        })
        .collect();
    let sc_json: Vec<Value> = soft_ceilings
        .into_iter()
        .map(|c| {
            json!({
                "name": c.name,
                "kind": c.kind,
                "plane_count": c.plane_count,
                "sddt": c.sddt,
                "planes": c.planes,
            })
        })
        .collect();

    let netgame_flags = mp_summary.teleporter_netgame_flags();
    if !mp_summary.filters.is_empty() || !mp_summary.teleporter_pairs.is_empty() {
        notes.push(format!(
            "{} Gen 4 MP placement filter(s), {} teleporter pair(s) validated",
            mp_summary.filters.len(),
            mp_summary.teleporter_pairs.len()
        ));
    }
    notes.extend(mp_summary.warnings);
    let mut placement = json!({
        "units": "halo_wu",
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": netgame_flags,
        "decals": [],
        "lifts": lifts,
        "trigger_volumes": tv_json,
        "soft_ceilings": sc_json,
    });
    if !object_names.is_empty() {
        placement["object_names"] = json!(object_names);
    }
    let graphs: Vec<Value> = jmad_cache
        .into_values()
        .flatten()
        .map(|(sum, used_rigid)| sum.to_manifest_json_with_skin(used_rigid, false))
        .collect();
    (placement, graphs, placed_vfx)
}

/// Stage an MCC Halo 4 or Halo 2: Anniversary MP map into `dir`.
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();
    let scnr_inv = scenario::inspect_scenario(&cache.map);

    let sbsp_datum = scnr_inv
        .bsps
        .first()
        .map(|b| {
            if scnr_inv.bsps.len() > 1 {
                summary.notes.push(format!(
                    "{} structure BSPs; only BSP 0 is staged",
                    scnr_inv.bsps.len()
                ));
            }
            b.datum
        })
        .or_else(|| {
            cache
                .map
                .tags_of(Group::new(b"sbsp"))
                .find(|t| t.offset.is_some())
                .map(|t| t.datum)
        })
        .ok_or_else(|| Error::Format("Gen 4 map has no structure BSP (`sbsp`)".into()))?;
    let sbsp_path = cache.map.tag_name(sbsp_datum).to_string();
    let lbsp_datum = geometry::find_lbsp(&cache.map, sbsp_datum);

    let geom = geometry::read_bsp(cache, sbsp_datum, lbsp_datum)?;
    if !geom.notes.is_empty() {
        summary.notes.push(format!(
            "{} Gen 4 mesh note(s) (first: {})",
            geom.notes.len(),
            geom.notes[0]
        ));
    }
    let (col_bsp, col_info) = stage_collision(cache, sbsp_datum, &sbsp_path, &geom, dir, &mut summary)?;

    let mut notes = Vec::new();
    let mut mats = MaterialTable {
        has_lbsp: lbsp_datum.is_some(),
        ..Default::default()
    };
    let render_info = stage_render_bsp(cache, &geom, lbsp_datum, dir, &mut mats, &mut notes)?;
    let (mut placement, animation_graphs, mut placed_vfx) =
        build_placements(cache, dir, &mut mats, col_bsp.world_bounds, &mut notes);
    if let Ok((_sets, decs)) = crate::h4::decorator::placements(cache, sbsp_datum) {
        if !decs.is_empty() {
            let capped: Vec<Value> = decs.iter().take(4096).map(|d| d.to_json()).collect();
            notes.push(format!("{} Gen 4 decorator placement(s) extracted", decs.len()));
            placement["decorators"] = json!(capped);
        }
    }
    let mut sound_manifest = crate::h4::sound::extract_manifest(&cache.map);
    if !sound_manifest.sounds.is_empty()
        || !sound_manifest.emitters.is_empty()
        || !sound_manifest.sound_environments.is_empty()
        || !sound_manifest.loops.is_empty()
        || !sound_manifest.background_zones.is_empty()
        || !sound_manifest.soundbanks.is_empty()
    {
        let sounds_dir = dir.join("sounds_out");
        std::fs::create_dir_all(&sounds_dir).map_err(|e| Error::Io(sounds_dir.clone(), e))?;
        let map_path_opt = (!cache.map.path.as_os_str().is_empty()).then_some(cache.map.path.as_path());
        let audio_stats = crate::h4::sound::stage_gen4_audio_files(
            map_path_opt,
            &mut sound_manifest,
            &sounds_dir,
        );
        write_json(&sounds_dir.join("sounds.json"), &sound_manifest.to_sounds_json())?;
        notes.push(format!(
            "Gen 4 audio extracted: {} sound(s), {} soundbank(s) ({} .pck bank(s) matched), {} cluster zone(s); {} WAV(s) decoded, {} Wwise Vorbis skipped",
            sound_manifest.sounds.len(),
            sound_manifest.soundbanks.len(),
            audio_stats.matched_banks,
            sound_manifest.background_zones.len(),
            audio_stats.decoded_wavs,
            audio_stats.skipped_vorbis,
        ));
    }
    let placed_vfx_count = placed_vfx.len();
    let vfx_descs = crate::h4::effect::collect_vfx_descriptors(&cache.map);
    let vfx_hints = crate::h4::effect::collect_vfx_hints(&cache.map);
    if !placed_vfx.is_empty() || !vfx_descs.is_empty() {
        placed_vfx.extend(vfx_descs.into_iter().map(|d| json!(d)));
        placement["vfx_descriptors"] = json!(placed_vfx);
        notes.push(format!(
            "{} Gen 4 VFX descriptor(s) collected ({} world-placed)",
            placement["vfx_descriptors"].as_array().map_or(0, Vec::len),
            placed_vfx_count
        ));
    }
    let atmosphere_ext = crate::h4::atmosphere::extract_atmosphere_ir(&cache.map);
    if atmosphere_ext.is_some() {
        notes.push("Gen 4 atmosphere parameters extracted from atgf/fogg/cfxs".into());
    }
    summary.notes.extend(notes);

    if scnr_inv.soundbanks.sbnk_tag_count > 0 {
        summary.notes.push(format!(
            "Wwise audio inventory: {} `sbnk` soundbank tag(s) detected",
            scnr_inv.soundbanks.sbnk_tag_count
        ));
    }
    if scnr_inv.scripts.hsdt_tag_count > 0 || scnr_inv.scripts.hscn_tag_count > 0 {
        summary.notes.push(format!(
            "Split HaloScript inventory: {} `hsdt` / {} `hscn` tag(s) ({} scripts, {} globals)",
            scnr_inv.scripts.hsdt_tag_count,
            scnr_inv.scripts.hscn_tag_count,
            scnr_inv.scripts.total_scripts,
            scnr_inv.scripts.total_globals,
        ));
    }

    for (kind, list) in placement.as_object().into_iter().flatten() {
        if let Some(a) = list.as_array() {
            summary.placements.insert(kind.clone(), a.len());
        }
    }
    write_json(&dir.join("placement.json"), &placement)?;

    let mut materials = serde_json::Map::new();
    for sh in &mats.list {
        materials.entry(sh.key.clone()).or_insert_with(|| {
            json!({
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "alpha_mode": sh.alpha_mode,
                "double_sided": sh.double_sided,
                "base_map": sh.base,
                "shader": sh.summary,
            })
        });
    }
    write_json(&dir.join("materials.json"), &Value::Object(materials))?;

    let mut seen = BTreeSet::new();
    summary.notes.retain(|n| seen.insert(n.clone()));

    let mut bsp_entry = json!({"tag_path": sbsp_path, "gltf": "bsp/bsp_0.gltf"});
    for (k, v) in render_info
        .as_object()
        .into_iter()
        .flatten()
        .chain(col_info.as_object().into_iter().flatten())
    {
        bsp_entry[k] = v.clone();
    }
    let counts: serde_json::Map<String, Value> = summary
        .placements
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let (source_slug, game_slug) = match cache.map.game {
        Game::Halo2Anniversary => ("halo2a_mcc", "halo2a"),
        _ => ("halo4_mcc", "halo4"),
    };
    let manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": source_slug,
        "game": game_slug,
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
        "world_bounds": bsp_entry["world_bounds"].clone(),
        "bsps": [bsp_entry],
        "models": [],
        "animation_graphs": animation_graphs,
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
            "trigger_volumes": placement["trigger_volumes"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    let mut manifest = manifest;
    if let Some(ref atmo) = atmosphere_ext {
        manifest["atmosphere_ext"] = json!(atmo);
    }
    if !vfx_hints.is_empty() {
        manifest["vfx_emitters"] = json!(vfx_hints);
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    let zone_sets = json!({
        "bsps": [{"index": 0, "tag_path": sbsp_path}],
        "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 1, "bsp_indices": [0], "design_mask": 0}],
        "seams": [],
    });
    crate::ir::legacy::write_wave3_sidecars(
        dir,
        crate::h4::script::extract(&cache.map).as_ref(),
        crate::h4::scenario_ai::extract(&cache.map).as_ref(),
        crate::h4::cinematic::extract(&cache.map).as_ref(),
        Some(&zone_sets),
    )?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h4::cache::{CacheFile, HEADER_SIZE};
    use std::path::PathBuf;

    #[test]
    fn build_placements_handles_gen4_bloc_lifts_trigger_volumes_and_soft_ceilings() {
        let put_i16 = |b: &mut [u8], o: usize, v: i16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let put_u64 = |b: &mut [u8], o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
        let put_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let put_block = |b: &mut [u8], at: usize, count: u32, ptr: u32| {
            put_u32(b, at, count);
            put_u32(b, at + 4, ptr);
        };
        let put_tagref = |b: &mut [u8], at: usize, grp: &[u8; 4], datum: u32| {
            put_u32(b, at, u32::from_be_bytes(*grp));
            put_u32(b, at + 12, datum);
        };

        for (game_byte, h2a_delta, source_slug, game_slug) in [
            (3u8, 0usize, "halo4_mcc", "halo4"),
            (4u8, 4usize, "halo2a_mcc", "halo2a"),
        ] {
            let debug_off: usize = HEADER_SIZE;
            let debug_sz: usize = 0x1000;
            let tag_off: usize = debug_off + debug_sz;
            let tag_sz: usize = 0x5000;
            let total = tag_off + tag_sz;
            let mut buf = vec![0u8; total];
            let vbase: u64 = 0x1_C000_0000;
            let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
            let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
            let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

            buf[0..4].copy_from_slice(b"daeh");
            put_u32(&mut buf, 4, 13);
            put_u32(&mut buf, 8, total as u32);
            buf[0x0C] = game_byte;
            put_u64(&mut buf, 0x2D8, vbase);
            put_u64(&mut buf, 0x2E0, to_va(tag_off));
            put_u32(&mut buf, 0x4D4, debug_off as u32);
            put_u32(&mut buf, 0x4D8, debug_sz as u32);
            put_u32(&mut buf, 0x4E4, tag_off as u32);
            put_u32(&mut buf, 0x4E8, tag_sz as u32);

            let tn_buf = debug_off;
            let tn_idx = debug_off + 0x100;
            let names = [
                b"levels\\g4\\s\0".as_slice(),
                b"levels\\g4\\design\0",
                b"objects\\grav_lift\0",
                b"objects\\grav_lift_hlmt\0",
                b"objects\\grav_lift_phmo\0",
            ];
            let mut cur = 0usize;
            for (i, n) in names.iter().enumerate() {
                buf[tn_buf + cur..tn_buf + cur + n.len()].copy_from_slice(n);
                put_u32(&mut buf, tn_idx + i * 4, cur as u32);
                cur += n.len();
            }
            put_u32(&mut buf, 0x20, 5);
            put_u32(&mut buf, 0x24, tn_buf as u32);
            put_u32(&mut buf, 0x28, cur as u32);
            put_u32(&mut buf, 0x2C, tn_idx as u32);

            let sid_buf = debug_off + 0x200;
            let sid_idx = debug_off + 0x300;
            let sid_sets = debug_off + 0x380;
            let sids = [
                b"\0".as_slice(),
                b"safe_arena\0",
                b"soft_kill_wall\0",
                b"grav_crate\0",
            ];
            let mut scur = 0usize;
            for (i, s) in sids.iter().enumerate() {
                buf[sid_buf + scur..sid_buf + scur + s.len()].copy_from_slice(s);
                put_u32(&mut buf, sid_idx + i * 4, scur as u32);
                scur += s.len();
            }
            put_u32(&mut buf, sid_sets, sids.len() as u32);
            put_u32(&mut buf, 0x30, sids.len() as u32);
            put_u32(&mut buf, 0x34, sid_buf as u32);
            put_u32(&mut buf, 0x38, scur as u32);
            put_u32(&mut buf, 0x3C, sid_idx as u32);
            put_u32(&mut buf, 0x40, 1);
            put_u32(&mut buf, 0x44, sid_sets as u32);

            let ih_off = tag_off;
            let groups_off = tag_off + 0x100;
            let inst_off = tag_off + 0x200;
            let scnr_off = tag_off + 0x300;
            let sddt_off = tag_off + 0xA00;
            let bloc_off = tag_off + 0xB00;
            let hlmt_off = tag_off + 0xC00;
            let phmo_off = tag_off + 0xD00;
            let extra = tag_off + 0x1000;

            put_u32(&mut buf, ih_off, 5);
            put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
            put_u32(&mut buf, ih_off + 0x10, 5);
            put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
            buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");

            for (i, (&g, o)) in [b"scnr", b"sddt", b"bloc", b"hlmt", b"phmo"]
                .iter()
                .zip([scnr_off, sddt_off, bloc_off, hlmt_off, phmo_off])
                .enumerate()
            {
                put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(*g));
                put_u16(&mut buf, inst_off + i * 8, i as u16);
                put_u16(&mut buf, inst_off + i * 8 + 2, 0x600 + i as u16);
                put_u32(&mut buf, inst_off + i * 8 + 4, to_ptr(o));
            }

            let sddt_datum = (0x601u32 << 16) | 1;
            let bloc_datum = (0x602u32 << 16) | 2;
            let hlmt_datum = (0x603u32 << 16) | 3;
            let phmo_datum = (0x604u32 << 16) | 4;

            let sdref_off = extra;
            let objn_off = extra + 0x40;
            let tv_off = extra + 0x100;
            let safe_off = extra + 0x200;
            let bpal_off = extra + 0x300;
            let bplc_off = extra + 0x400;
            let sc_off = extra + 0x800;
            let tri_off = extra + 0x900;
            let ptype_off = extra + 0xA00;
            let pmat_off = extra + 0xB00;
            let cap_off = extra + 0xC00;

            put_block(&mut buf, scnr_off + 0x0B0, 1, to_ptr(sdref_off));
            put_tagref(&mut buf, sdref_off, b"sddt", sddt_datum);
            put_block(&mut buf, scnr_off + 0x144, 1, to_ptr(objn_off));
            put_u32(&mut buf, objn_off, 3);
            put_block(&mut buf, scnr_off + 0x328, 1, to_ptr(tv_off));
            put_u32(&mut buf, tv_off, 1);
            put_i16(&mut buf, tv_off + 0x04, 0);
            put_f32(&mut buf, tv_off + 0x10, 1.0);
            put_f32(&mut buf, tv_off + 0x24, 1.0);
            put_f32(&mut buf, tv_off + 0x3C, 30.0);
            put_f32(&mut buf, tv_off + 0x40, 30.0);
            put_f32(&mut buf, tv_off + 0x44, 15.0);
            put_block(&mut buf, scnr_off + 0x508, 1, to_ptr(safe_off));
            put_i16(&mut buf, safe_off, 0);

            // Place 2 bloc crates with stride 0x178 + h2a_delta
            let bstride = 0x178 + h2a_delta;
            put_block(&mut buf, scnr_off + 0x644, 1, to_ptr(bpal_off));
            put_tagref(&mut buf, bpal_off, b"bloc", bloc_datum);
            put_block(&mut buf, scnr_off + 0x638, 2, to_ptr(bplc_off));
            put_i16(&mut buf, bplc_off, 0);
            put_f32(&mut buf, bplc_off + 0x08, 5.0);
            put_i16(&mut buf, bplc_off + bstride, 0);
            put_f32(&mut buf, bplc_off + bstride + 0x08, 15.0);

            put_block(&mut buf, sddt_off + 0x40, 1, to_ptr(sc_off));
            put_u32(&mut buf, sc_off, 2);
            put_u16(&mut buf, sc_off + 0x04, 2); // soft_kill
            put_block(&mut buf, sc_off + 0x08, 1, to_ptr(tri_off));
            put_f32(&mut buf, tri_off, 1.0);
            put_f32(&mut buf, tri_off + 12, -50.0);

            put_tagref(&mut buf, bloc_off + 0x64, b"hlmt", hlmt_datum);
            put_tagref(&mut buf, hlmt_off + 0x30, b"phmo", phmo_datum);
            put_block(&mut buf, phmo_off + 0x38, 1, to_ptr(ptype_off));
            put_u32(&mut buf, ptype_off, 1 << 2);
            put_f32(&mut buf, ptype_off + 0x34, 90.0);
            put_f32(&mut buf, ptype_off + 0x38, 16.0);
            put_block(&mut buf, phmo_off + 0x68, 1, to_ptr(pmat_off));
            put_i16(&mut buf, pmat_off + 0x0C, 0);
            put_block(&mut buf, phmo_off + 0x8C, 1, to_ptr(cap_off));
            put_i16(&mut buf, cap_off + 0x04, 0);
            put_f32(&mut buf, cap_off + 0x40, 1.25);
            put_f32(&mut buf, cap_off + 0x60 + 8, 2.5);

            let map = CacheFile::from_image(PathBuf::from("synth_g4"), buf).unwrap();
            let mut cache = Cache::from_cache_file(map, PathBuf::new());
            let dir = std::env::temp_dir().join(format!("blam_cache_h4_stage_test_{game_byte}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("models")).unwrap();

            let mut mats = MaterialTable::default();
            let mut notes = Vec::new();
            let (placement, _graphs, _placed_vfx) = build_placements(&mut cache, &dir, &mut mats, ([-20.0; 3], [20.0; 3]), &mut notes);

            assert_eq!(placement["lifts"].as_array().unwrap().len(), 2);
            assert_eq!(placement["lifts"][0]["asset"], "objects\\grav_lift");
            assert_eq!(placement["lifts"][0]["tag_class"], "bloc");
            assert_eq!(placement["lifts"][1]["pos"], json!([15.0f32, 0.0f32, 0.0f32]));
            assert_eq!(placement["trigger_volumes"].as_array().unwrap().len(), 1);
            assert_eq!(placement["trigger_volumes"][0]["name"], "safe_arena");
            assert_eq!(placement["trigger_volumes"][0]["is_safe"], true);
            assert_eq!(placement["soft_ceilings"].as_array().unwrap().len(), 1);
            assert_eq!(placement["soft_ceilings"][0]["kind"], "soft_kill");
            assert_eq!(placement["object_names"], json!(["grav_crate"]));

            write_json(&dir.join("placement.json"), &placement).unwrap();
            write_json(
                &dir.join("manifest.json"),
                &json!({
                    "source": source_slug,
                    "game": game_slug,
                    "map_name": "synth_g4",
                    "map_type": "Multiplayer",
                    "bsps": [{"gltf": "bsp/bsp_0.gltf"}],
                }),
            )
            .unwrap();
            let ir = crate::ir::from_legacy_staging(&dir).unwrap();
            assert_eq!(ir.placements.lifts_count, 2);
            assert_eq!(ir.trigger_volumes.len(), 1);
            assert!(ir.trigger_volumes[0].is_safe);
            assert_eq!(ir.soft_ceilings.len(), 1);
            assert_eq!(ir.soft_ceilings[0].kind, "soft_kill");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn editor_marker_model_filter_hides_spawns_and_goals_keeps_gameplay_props() {
        assert!(is_editor_only_marker_model(
            "scenery",
            "objects\\multi\\spawning\\respawn_point",
            None
        ));
        assert!(is_editor_only_marker_model(
            "crate",
            "objects\\multi\\nut_blockers\\wall_l\\wall_l",
            None
        ));
        assert!(is_editor_only_marker_model(
            "machine",
            "objects\\multi\\blam\\ca_blam_crates\\ca_blam_crate_med\\ca_blam_crate_med",
            Some(&json!({"spawn_flags": 4, "game_modes": ["AllGames"]}))
        ));
        assert!(!is_editor_only_marker_model(
            "crate",
            "objects\\levels\\forge\\fw_gadgets\\fw_power_core\\fw_power_core",
            Some(&json!({"spawn_flags": 0, "game_modes": ["AllGames"]}))
        ));
        assert!(!is_editor_only_marker_model(
            "sky",
            "environments\\shared\\skies\\mp_valhalla\\mp_valhalla_sky\\mp_valhalla_sky",
            None
        ));
    }

    fn build_synth_mat_cache(bitms: &[(&str, [u8; 4], [f32; 4])], shader_path: &str, mat_path: &str) -> Vec<u8> {
        use std::io::Write;
        let put_i16 = |b: &mut [u8], o: usize, v: i16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put_u32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let put_u64 = |b: &mut [u8], o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
        let put_f32 = |b: &mut [u8], o: usize, v: f32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let debug_off: usize = HEADER_SIZE;
        let debug_sz: usize = 0x2000;
        let res_off: usize = debug_off + debug_sz;
        let res_sz: usize = 0x2000;
        let tag_off: usize = res_off + res_sz;
        let tag_sz: usize = 0x9000;
        let total = tag_off + tag_sz;
        let mut buf = vec![0u8; total];
        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };
        let put_block = |b: &mut [u8], at: usize, count: u32, ptr: u32| {
            put_u32(b, at, count);
            put_u32(b, at + 4, ptr);
        };
        let put_tagref = |b: &mut [u8], at: usize, grp: &[u8; 4], datum: u32| {
            put_u32(b, at, u32::from_be_bytes(*grp));
            put_u32(b, at + 12, datum);
        };

        buf[0..4].copy_from_slice(b"daeh");
        put_u32(&mut buf, 4, 13);
        put_u32(&mut buf, 8, total as u32);
        buf[0x0C] = 3;
        put_u64(&mut buf, 0x2D8, vbase);
        put_u64(&mut buf, 0x2E0, to_va(tag_off));
        put_u32(&mut buf, 0x4D4, debug_off as u32);
        put_u32(&mut buf, 0x4D8, debug_sz as u32);
        put_u32(&mut buf, 0x4DC, res_off as u32);
        put_u32(&mut buf, 0x4E0, res_sz as u32);
        put_u32(&mut buf, 0x4E4, tag_off as u32);
        put_u32(&mut buf, 0x4E8, tag_sz as u32);

        // Groups: 0 play, 1 zone, 2 mats, 3 mat , 4 bitm
        let ih_off = tag_off;
        let groups_off = tag_off + 0x100;
        let inst_off = tag_off + 0x200;
        let play_off = tag_off + 0x400;
        let pages_off = tag_off + 0x500;
        let segs_off = tag_off + 0xA00;
        let zone_off = tag_off + 0xD00;
        let zres_off = tag_off + 0xF00;
        let fixups_off = tag_off + 0x1300;
        let ctrl_offs_off = tag_off + 0x1500;
        let ctrl_blob_off = tag_off + 0x1700;
        let mats_off = tag_off + 0x2000;
        let mat_off = tag_off + 0x2100;
        let post_off = tag_off + 0x2200;
        let tex_blk = tag_off + 0x2300;
        let fc_blk = tag_off + 0x2600;
        let bitm_base = tag_off + 0x2800;

        let total_tags = 4 + bitms.len();
        put_u32(&mut buf, ih_off, 5);
        put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
        put_u32(&mut buf, ih_off + 0x10, total_tags as u32);
        put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
        buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");
        for (i, g) in [b"play", b"zone", b"mats", b"mat ", b"bitm"].iter().enumerate() {
            put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(**g));
        }

        let mut names = vec!["play".to_string(), "zone".to_string(), shader_path.to_string(), mat_path.to_string()];
        for (gi, (idx, fo)) in [(0usize, play_off), (1, zone_off), (2, mats_off), (3, mat_off)].iter().enumerate() {
            let e = inst_off + gi * 8;
            put_u16(&mut buf, e, *idx as u16);
            put_u16(&mut buf, e + 2, 0x700 + gi as u16);
            put_u32(&mut buf, e + 4, to_ptr(*fo));
        }

        let mut res_cursor = 0usize;
        for (bi, (bname, px_rgba, fc)) in bitms.iter().enumerate() {
            let tid = 4 + bi;
            let bo = bitm_base + bi * 0x100;
            let bsub = bo + 0xC0;
            let bhw = bo + 0xE0;
            let e = inst_off + tid * 8;
            put_u16(&mut buf, e, 4);
            put_u16(&mut buf, e + 2, 0x700 + tid as u16);
            put_u32(&mut buf, e + 4, to_ptr(bo));
            names.push((*bname).to_string());

            let b_datum = ((0x700 + tid as u32) << 16) | (tid as u32);
            // Compress 1x1 BGRA8 pixel
            let raw = [px_rgba[2], px_rgba[1], px_rgba[0], px_rgba[3]];
            let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(&raw).unwrap();
            let comp = enc.finish().unwrap();
            buf[res_off + res_cursor..res_off + res_cursor + comp.len()].copy_from_slice(&comp);

            let pe = pages_off + bi * 0x58;
            put_i16(&mut buf, pe + 0x04, -1);
            put_u32(&mut buf, pe + 0x08, res_cursor as u32);
            put_u32(&mut buf, pe + 0x0C, comp.len() as u32);
            put_u32(&mut buf, pe + 0x10, 4);
            res_cursor += comp.len();

            let se = segs_off + bi * 0x18;
            put_u32(&mut buf, se, u32::MAX);
            put_u32(&mut buf, se + 4, u32::MAX);
            put_u32(&mut buf, se + 8, 0);
            put_u16(&mut buf, se + 0x0C, u16::MAX);
            put_u16(&mut buf, se + 0x0E, u16::MAX);
            put_u16(&mut buf, se + 0x10, bi as u16);

            let ze = zres_off + bi * 0x44;
            let c_off = bi * 0x60;
            put_tagref(&mut buf, ze, b"bitm", b_datum);
            buf[ze + 0x12] = 0;
            put_u32(&mut buf, ze + 0x14, 0x5C);
            put_u16(&mut buf, ze + 0x18, 0x0007);
            put_u16(&mut buf, ze + 0x1A, bi as u16);
            put_u32(&mut buf, ze + 0x1C, 0x2000_0050);
            let fe = fixups_off + bi * 8;
            put_u32(&mut buf, fe, 0x34);
            put_u32(&mut buf, fe + 4, 0x6000_0000);
            put_block(&mut buf, ze + 0x20, 1, to_ptr(fe));
            let coe = ctrl_offs_off + bi * 4;
            put_u32(&mut buf, coe, c_off as u32);
            put_block(&mut buf, ze + 0x38, 1, to_ptr(coe));

            let cb = ctrl_blob_off + c_off;
            put_u32(&mut buf, cb + 0x28, 4);
            put_u16(&mut buf, cb + 0x3C, 1);
            put_u16(&mut buf, cb + 0x3E, 1);
            buf[cb + 0x40] = 1;
            buf[cb + 0x41] = 1;
            put_u32(&mut buf, cb + 0x4C, 87);

            put_block(&mut buf, bo + 0x7C, 1, to_ptr(bsub));
            put_block(&mut buf, bo + 0xA8, 1, to_ptr(bhw));
            put_u16(&mut buf, bsub, 1);
            put_u16(&mut buf, bsub + 2, 1);
            put_u16(&mut buf, bsub + 4, 1);
            buf[bsub + 0x10] = 1;
            put_u32(&mut buf, bhw, ((0xE163u32) << 16) | (bi as u32));

            let te = tex_blk + bi * 0x18;
            put_tagref(&mut buf, te, b"bitm", b_datum);
            buf[te + 0x13] = bi as u8;
            let fce = fc_blk + bi * 0x10;
            for (k, &fv) in fc.iter().enumerate() {
                put_f32(&mut buf, fce + k * 4, fv);
            }
        }

        put_block(&mut buf, play_off + 0x18, bitms.len() as u32, to_ptr(pages_off));
        put_block(&mut buf, play_off + 0x30, bitms.len() as u32, to_ptr(segs_off));
        put_block(&mut buf, zone_off + 0x58, bitms.len() as u32, to_ptr(zres_off));
        put_u32(&mut buf, zone_off + 0x154, (bitms.len() * 0x60) as u32);
        put_u32(&mut buf, zone_off + 0x154 + 12, to_ptr(ctrl_blob_off));

        let tn_buf = debug_off;
        let tn_idx = debug_off + 0x1000;
        let mut cur = 0usize;
        for (i, n) in names.iter().enumerate() {
            buf[tn_buf + cur..tn_buf + cur + n.len()].copy_from_slice(n.as_bytes());
            put_u32(&mut buf, tn_idx + i * 4, cur as u32);
            cur += n.len() + 1;
        }
        put_u32(&mut buf, 0x20, names.len() as u32);
        put_u32(&mut buf, 0x24, tn_buf as u32);
        put_u32(&mut buf, 0x28, cur as u32);
        put_u32(&mut buf, 0x2C, tn_idx as u32);

        let mats_datum = (0x702u32 << 16) | 2;
        put_tagref(&mut buf, mat_off, b"mats", mats_datum);
        put_block(&mut buf, mat_off + 0x1C, 1, to_ptr(post_off));
        put_block(&mut buf, post_off, bitms.len() as u32, to_ptr(tex_blk));
        put_block(&mut buf, post_off + 0x0C, bitms.len() as u32, to_ptr(fc_blk));
        buf
    }

    #[test]
    fn build_material_skips_blend_masks_for_frost_and_emits_terrain_layers() {
        let dir = std::env::temp_dir().join("blam_cache_h4_material_roles_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("textures")).unwrap();

        let frost_img = build_synth_mat_cache(
            &[
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_terrain_brtower_blend", [255, 0, 0, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_cubemap", [0, 0, 0, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_forerunner_tile_diff", [120, 120, 130, 255], [2.0, 2.0, 0.0, 0.0]),
                ("shaders\\default_bitmaps\\bitmaps\\default_normal", [128, 128, 255, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_forerunner_tile_combo", [200, 100, 50, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_ice_sheet01_diff", [210, 230, 255, 255], [32.0, 32.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_ice_sheet01_normal", [128, 128, 255, 255], [32.0, 32.0, 0.0, 0.0]),
            ],
            "shaders\\material_shaders\\materials\\srf_pbr_frost",
            "levels\\sway\\ca_lockout\\materials\\wallblend",
        );
        let map = CacheFile::from_image(PathBuf::from("synth_frost"), frost_img).unwrap();
        let mut cache = Cache::from_cache_file(map, PathBuf::new());
        let mut table = MaterialTable::default();
        let mat_datum = cache.map.singleton(Group::new(b"mat ")).unwrap().datum;
        let info = material::parse_material(&cache.map, mat_datum).unwrap();
        let staged = table.build_material(&mut cache, &dir, &info);
        assert_eq!(
            staged.base.as_deref(),
            Some("levels_sway_ca_lockout_textures_ca_lockout_forerunner_tile_diff.png")
        );
        assert_eq!(staged.base_scale, [2.0, 2.0]);
        assert!(staged.summary.get("bump").is_none());
        assert_eq!(
            staged.summary["gen4_frost"]["frost_albedo"].as_str(),
            Some("levels_sway_ca_lockout_textures_ca_lockout_ice_sheet01_diff.png")
        );
        assert_eq!(
            staged.summary["gen4_frost"]["mask_map"].as_str(),
            Some("levels_sway_ca_lockout_textures_ca_lockout_terrain_brtower_blend.png")
        );

        // 2-layer terrain with [0,0,0,255] dark blend pixels triggers normalized __g4splat2.png + h3_terrain
        let terrain_img = build_synth_mat_cache(
            &[
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_sky_terrain01_blendmap", [0, 0, 0, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_sky_terrain_mountain01_normal", [128, 128, 255, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_cubemap", [0, 0, 0, 255], [1.0, 1.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_sky_mountain_tiled01_diff", [80, 90, 100, 255], [8.0, 8.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_sky_mountain_tiled01_normal", [128, 128, 255, 255], [8.0, 8.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_snow01_diff", [240, 245, 250, 255], [10.0, 10.0, 0.0, 0.0]),
                ("levels\\sway\\ca_lockout\\textures\\ca_lockout_snow01_normal", [128, 128, 255, 255], [10.0, 10.0, 0.0, 0.0]),
            ],
            "shaders\\material_shaders\\materials\\srf_pbr_ca_terrain_2uv_2layers_ray",
            "levels\\sway\\ca_lockout\\materials\\sky_mountain",
        );
        let tmap = CacheFile::from_image(PathBuf::from("synth_terrain"), terrain_img).unwrap();
        let mut tcache = Cache::from_cache_file(tmap, PathBuf::new());
        let mut ttable = MaterialTable::default();
        let tmat_datum = tcache.map.singleton(Group::new(b"mat ")).unwrap().datum;
        let tinfo = material::parse_material(&tcache.map, tmat_datum).unwrap();
        let tstaged = ttable.build_material(&mut tcache, &dir, &tinfo);
        assert_eq!(
            tstaged.base.as_deref(),
            Some("levels_sway_ca_lockout_textures_ca_lockout_sky_terrain01_blendmap__g4splat2.png")
        );
        assert_eq!(tstaged.summary["h3_terrain"]["layers"][0]["base_scale"], json!(8.0));
        assert_eq!(tstaged.summary["h3_terrain"]["layers"][1]["base_scale"], json!(10.0));
        assert_eq!(tstaged.summary["gen4_material"]["metallic"], json!(0.0));
        assert!(tstaged.summary["gen4_material"]["control_map"].is_null());

        // Gen 4 water without a staged bump map gets a synthesized ripple normal + rich h3_water + scrolls
        let water_img = build_synth_mat_cache(
            &[("levels\\multi\\valhalla\\textures\\water_tint", [16, 48, 64, 255], [1.0, 1.0, 0.0, 0.0])],
            "shaders\\material_shaders\\materials\\water_river",
            "levels\\multi\\valhalla\\materials\\valhalla_water_river",
        );
        let wmap = CacheFile::from_image(PathBuf::from("synth_water"), water_img).unwrap();
        let mut wcache = Cache::from_cache_file(wmap, PathBuf::new());
        let mut wtable = MaterialTable::default();
        let wmat_datum = wcache.map.singleton(Group::new(b"mat ")).unwrap().datum;
        let winfo = material::parse_material(&wcache.map, wmat_datum).unwrap();
        let wstaged = wtable.build_material(&mut wcache, &dir, &winfo);
        assert_eq!(wstaged.class, "swat");
        assert_eq!(wstaged.summary["h3_water"]["ripple_map"], json!("__gen4_water_ripple.png"));
        assert_eq!(wstaged.summary["h3_scrolls"]["wave_slope_array"]["u"], json!([1.0, 0.12]));
        assert!(dir.join("textures").join("__gen4_water_ripple.png").is_file());

        // Flat-alpha dark skybox cloudscroll card promotes to Additive (framebuffer_blend_function = 3)
        let sky_img = build_synth_mat_cache(
            &[(
                "levels\\sway\\ca_lockout\\textures\\ca_spweb_skybox_cloudscroll_diff",
                [11, 11, 11, 255],
                [1.0, 1.0, 0.0, 0.0],
            )],
            "shaders\\material_shaders\\materials\\skybox_gradient",
            "levels\\sway\\ca_lockout\\materials\\ca_spweb_skybox_cloudscroll",
        );
        let smap = CacheFile::from_image(PathBuf::from("synth_sky_card"), sky_img).unwrap();
        let mut scache = Cache::from_cache_file(smap, PathBuf::new());
        let mut stable = MaterialTable::default();
        let smat_datum = scache.map.singleton(Group::new(b"mat ")).unwrap().datum;
        let sinfo = material::parse_material(&scache.map, smat_datum).unwrap();
        let sstaged = stable.build_material(&mut scache, &dir, &sinfo);
        assert_eq!(sstaged.class, "schi");
        assert_eq!(sstaged.summary["framebuffer_blend_function"], json!(3));

        // Alpha-masked PNG is detected as non-flat
        let masked_path = dir.join("textures").join("masked_alpha_test.png");
        write_png(
            &masked_path,
            &Image {
                width: 2,
                height: 2,
                rgba: vec![255, 255, 255, 0, 255, 255, 255, 128, 255, 255, 255, 255, 255, 255, 255, 64],
            },
        )
        .unwrap();
        assert!(!png_alpha_is_flat(&masked_path));

        assert!(!is_static_world_vfx_socket("vehi", "objects\\vehicles\\covenant\\storm_ghost\\fx\\running\\boost_trails"));
        assert!(!is_static_world_vfx_socket("vehi", "objects\\vehicles\\human\\storm_warthog\\fx\\running\\headlights"));
        assert!(!is_static_world_vfx_socket("scen", "objects\\vehicles\\human\\turrets\\machinegun\\fx\\overheated"));
        assert!(is_static_world_vfx_socket("mach", "environments\\multi\\man_cannon\\fx\\mancannon_beam"));
        assert!(is_static_world_vfx_socket("bloc", "objects\\props\\covenant\\fw_power_core\\fx\\idle"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
