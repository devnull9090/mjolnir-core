//! Stage an MCC Halo: Reach map for the conversion pipeline: collision (`ce_pc_v7`),
//! BSP render geometry (`bsp/bsp_0.gltf`), dual-VMF lightmap preview atlas + flat page,
//! decoded DXGI textures (`textures/*.png`), `materials.json` (incl. 4-layer `rmtr`
//! terrain & `rmw ` water), placed object/sky models (`models/*.gltf`),
//! `placement.json`, `manifest.json` (`"source": "haloreach_mcc"`), and typed
//! `stage_ir.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::bitmap::{write_png, Image};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::h2::render::{normalize_skin, to_gltf, Gltf, Prim, WU_TO_M};
use crate::h2::stage::{game_material, sanitize, write_json, Summary};
use crate::reach::bitmap;
use crate::reach::cache::{f32_at, i16_at};
use crate::reach::collision::{self, BspCollision};
use crate::reach::geometry::{self, BspGeometry, Mesh};
use crate::reach::shader::{self, ReachShaderInfo};
use crate::reach::{Cache, Group};
use crate::Error;

const FLAT_PAGE: &str = "reach_flat_light.png";
const FLAT_LIGHT: u8 = 176;
const ATLAS_PAGE: &str = "reach_lightmap_0.png";
const PAGE_FLAT: usize = 0;
const PAGE_ATLAS: usize = 1;

fn clean_unit(v: f32, default: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { default }
}

fn clean_nonneg(v: f32, default: f32) -> f32 {
    if v.is_finite() && v >= 0.0 { v } else { default }
}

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
        let path = cache.map.entry(datum)?.name.clone();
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
            Ok((_desc, img)) => match write_png(&dir.join("textures").join(&filename), &img) {
                Ok(()) => Some(filename),
                Err(_) => None,
            },
            Err(_) => None,
        };
        self.done.insert((datum, submap), res.clone());
        res
    }
}

#[derive(Default)]
struct ShaderTable {
    by_datum: BTreeMap<Option<u32>, usize>,
    list: Vec<StagedMaterial>,
    keys: BTreeMap<String, Option<u32>>,
    tex: TextureBank,
}

impl ShaderTable {
    fn unique_key(&mut self, datum: Option<u32>, raw_path: &str) -> String {
        let mut key = sanitize(raw_path);
        if key.is_empty() {
            key = match datum {
                Some(d) => format!("reach_shader_{d:08x}"),
                None => "reach_untextured".to_string(),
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
        let mat = match datum.and_then(|d| shader::read_shader(&cache.map, d)) {
            Some(info) => self.build_material(cache, dir, &info),
            None => {
                let path = datum
                    .and_then(|d| cache.map.entry(d))
                    .map(|e| e.name.clone())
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

    fn build_material(
        &mut self,
        cache: &mut Cache,
        dir: &Path,
        info: &ReachShaderInfo,
    ) -> StagedMaterial {
        let key = self.unique_key(Some(info.datum), &info.tag_path);
        let group = info.group.as_str();
        let path_low = info.tag_path.to_ascii_lowercase();
        let tpl_low = info.template.as_deref().unwrap_or("").to_ascii_lowercase();

        let find_tex = |names: &[&str]| -> Option<(u32, [f32; 4])> {
            for &n in names {
                if let Some(t) = info.textures.iter().find(|t| t.parameter == n) {
                    return Some((t.bitmap_datum, t.xform));
                }
            }
            None
        };

        let mut base = None;
        let mut base_scale = [1.0f32, 1.0];
        if group != "rmtr" {
            if let Some((bd, xf)) = find_tex(&[
                "base_map",
                "albedo_map",
                "diffuse_map",
                "albedo_texture",
                "color_map",
            ])
            .or_else(|| {
                info.textures
                    .iter()
                    .find(|t| {
                        let p = t.parameter.to_ascii_lowercase();
                        !p.contains("bump") && !p.contains("normal") && !p.contains("cube") && !p.contains("env")
                    })
                    .map(|t| (t.bitmap_datum, t.xform))
            }) {
                base = self.tex.stage(cache, dir, bd, 0);
                if xf[0].is_finite() && xf[0] != 0.0 && xf[1].is_finite() && xf[1] != 0.0 {
                    base_scale = [xf[0], xf[1]];
                }
            }
        }

        let mut summary = json!({
            "tag_path": info.tag_path,
            "shader_class": "shad",
            "reach_group": group,
            "base_map": base,
            "detail": {},
            "fogged": true,
        });
        if let Some(ref tpl) = info.template {
            summary["template"] = json!(tpl);
        }

        // Bump / normal map (non-terrain).
        if group != "rmtr" {
            if let Some((bd, xf)) = find_tex(&["bump_map", "normal_map"]) {
                if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                    let scale = if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 };
                    summary["bump"] = json!({"map": png, "scale": scale});
                }
            }
            if let Some((bd, xf)) = find_tex(&["detail_map", "detail_map2"]) {
                if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                    let sx = if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 };
                    let sy = if xf[1].is_finite() && xf[1] != 0.0 { xf[1] } else { sx };
                    let aspect = if sx.abs() > 1e-6 { (sy / sx).abs() } else { 1.0 };
                    summary["detail"] = json!({
                        "primary": png,
                        "primary_scale": sx,
                        "primary_aspect": aspect,
                    });
                }
            }
        }

        // Self-illumination (aligned with `ir/legacy.rs` & `ce_material_spec.py`: `on_color`).
        if let Some((bd, _)) = find_tex(&["self_illum_map", "emissive_map"]) {
            if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                let intensity = info
                    .constants
                    .get("self_illum_intensity")
                    .map(|c| clean_nonneg(c[0], 1.0))
                    .unwrap_or(1.0);
                let color = info
                    .constants
                    .get("self_illum_color")
                    .map(|c| [
                        clean_nonneg(c[0], 1.0) * intensity,
                        clean_nonneg(c[1], 1.0) * intensity,
                        clean_nonneg(c[2], 1.0) * intensity,
                    ])
                    .unwrap_or([intensity, intensity, intensity]);
                summary["self_illum"] = json!({
                    "map": png,
                    "map_scale": 1.0,
                    "on_color": color,
                    "off_color": [0.0, 0.0, 0.0],
                });
            }
        }

        // Roughness hint wired into `h3_lighting` so `ir/legacy.rs` & PBR hints read it cleanly.
        if let Some(rough) = info.constants.get("roughness") {
            let r = clean_unit(rough[0], 0.5);
            let m = r.max(0.05);
            let power = (0.27291 * m.powf(-2.1973)).clamp(1.0, 4096.0);
            summary["h3_lighting"] = json!({
                "roughness": r,
                "normal_power": power,
                "glancing_power": power,
                "normal_tint": [1.0, 1.0, 1.0],
                "glancing_tint": [1.0, 1.0, 1.0],
                "fresnel_steepness": 5.0,
                "tint_blend": 0.0,
                "anti_shadow": 0.0,
                "analytical": 0.5,
                "area": 0.05,
                "coefficient": 0.5,
                "no_mask": false,
            });
        }

        // 4-layer terrain (`rmtr`): aligned with `h3_terrain` (`base_map = blend_map`,
        // `on: true` per active layer) so both `stage_ir.json` and `ce_material_spec.py`
        // emit `M_CE_EnvironmentTerrain` and validate every layer PNG.
        if group == "rmtr" {
            let blend_png = find_tex(&["blend_map"]).and_then(|(bd, _)| self.tex.stage(cache, dir, bd, 0));
            let mut layers = Vec::with_capacity(4);
            let mut any_layer = false;
            let mut first_base = None;
            for li in 0..4usize {
                let stage_p = |this: &mut Self, cache: &mut Cache, param: &str| -> Option<(String, [f32; 4])> {
                    let t = info.textures.iter().find(|t| t.parameter == param)?;
                    let png = this.tex.stage(cache, dir, t.bitmap_datum, 0)?;
                    Some((png, t.xform))
                };
                let b_tex = stage_p(self, cache, &format!("base_map_m_{li}"));
                let d_tex = stage_p(self, cache, &format!("detail_map_m_{li}"));
                let n_tex = stage_p(self, cache, &format!("bump_map_m_{li}"));
                let dn_tex = stage_p(self, cache, &format!("detail_bump_m_{li}"))
                    .or_else(|| stage_p(self, cache, &format!("bump_detail_map_m_{li}")));
                let active = b_tex.is_some() || d_tex.is_some() || n_tex.is_some() || dn_tex.is_some();
                if active {
                    any_layer = true;
                }
                let mut lobj = json!({"index": li, "on": active});
                if let Some((f, xf)) = b_tex {
                    if first_base.is_none() {
                        first_base = Some(f.clone());
                    }
                    lobj["base"] = json!(f);
                    lobj["base_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = d_tex {
                    lobj["detail"] = json!(f);
                    lobj["detail_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = n_tex {
                    lobj["bump"] = json!(f);
                    lobj["bump_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                if let Some((f, xf)) = dn_tex {
                    lobj["detail_bump"] = json!(f);
                    lobj["detail_bump_scale"] = json!(if xf[0].is_finite() && xf[0] != 0.0 { xf[0] } else { 1.0 });
                }
                layers.push(lobj);
            }
            base = blend_png.clone().or(first_base);
            summary["base_map"] = json!(base);
            if any_layer {
                summary["h3_terrain"] = json!({
                    "blend_map": blend_png,
                    "layers": layers,
                    "tint": [1.0, 1.0, 1.0],
                });
            }
        }

        // Classify CE shader_class, alpha_mode, double_sided matching `ce_material_spec.py`:
        // - Water -> `"swat"` (`M_CE_H3Water` via `h3_water` + `water.h3_wave_height`)
        // - Glass / hologram / decal / curtain -> `"schi"` (`M_CE_TransparentAlphaTwoSided` via `shader_flags: 4`)
        // - Masked foliage/grates -> `"shad"` with `alpha_mode: "MASK"`, `double_sided: true` (`AlphaFromBase`)
        // - Opaque -> `"shad"` (`M_CE_Environment`)
        let (class, alpha_mode, double_sided) = if group == "rmw " {
            let color = info
                .constants
                .get("water_color_pure")
                .or_else(|| info.constants.get("watercolor_coefficient"))
                .map(|c| [clean_unit(c[0], 0.1), clean_unit(c[1], 0.25), clean_unit(c[2], 0.35)])
                .unwrap_or([0.1, 0.25, 0.35]);
            summary["shader_class"] = json!("swat");
            summary["water"] = json!({"flags": 0, "h3_wave_height": 0.05});
            summary["h3_water"] = json!({"water_diffuse": color, "wave_height": 0.05});
            ("swat", "BLEND", true)
        } else if group == "rmgl" || group == "rmhg" || group == "rmcs" || group == "rmd " || path_low.contains("glass") {
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(0);
            summary["shader_flags"] = json!(4u32); // two-sided bit for `ce_material_spec.py:chicago()`
            summary["chicago_stages"] = json!([{"map": base, "u_scale": 1.0, "v_scale": 1.0}]);
            ("schi", "BLEND", true)
        } else if group == "rmfl" || path_low.contains("foliage") || path_low.contains("alpha_test") || tpl_low.contains("alpha_test") {
            summary["shader_class"] = json!("shad");
            summary["base_map_has_alpha"] = json!(true);
            ("shad", "MASK", true)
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
    dir: &Path,
    summary: &mut Summary,
) -> Result<(BspCollision, Value), Error> {
    let col = collision::read(cache, sbsp_datum)?;
    summary.bsp_surfaces = col.bsp_surfaces;
    summary.instances = col.instances;
    summary.instance_surfaces = col.instance_surfaces;
    summary.notes.extend(col.notes.iter().cloned());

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
        "source_layout": "haloreach_mcc",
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
            "note": "Halo: Reach instanced geometry baked to world space after the BSP's own surfaces",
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

/// Preview-decode Reach's `Lbsp + 0x2C` dual-VMF pixel intensity bitmap (`DXGI 77 = BC3`)
/// into `textures/reach_lightmap_0.png`.
///
/// NOTE: Applies a preview RGB×alpha envelope lift (`0.35 + a * 1.85`) pending exact
/// Reach Dual-VMF HLSL pixel-shader disassembly (disclosed in staging `notes`).
fn stage_lightmap_atlas(cache: &mut Cache, lbsp_datum: Option<u32>, dir: &Path) -> Option<String> {
    let lo = lbsp_datum.and_then(|d| cache.map.entry(d)?.offset)?;
    let (_, bd) = cache.map.tagref(lo + 0x2C)?;
    let (_desc, mut img) = bitmap::decode_top_mip(cache, bd, 0).ok()?;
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

pub(crate) fn transform_determinant(scale: f32, axes: [[f32; 3]; 3]) -> f32 {
    let cx = [
        axes[1][1] * axes[2][2] - axes[1][2] * axes[2][1],
        axes[1][2] * axes[2][0] - axes[1][0] * axes[2][2],
        axes[1][0] * axes[2][1] - axes[1][1] * axes[2][0],
    ];
    let det3 = axes[0][0] * cx[0] + axes[0][1] * cx[1] + axes[0][2] * cx[2];
    scale * det3
}

pub(crate) fn append_mesh_to_prim(
    mesh: &Mesh,
    part_idx: usize,
    transform: Option<(f32, [[f32; 3]; 3], [f32; 3])>,
    uv_scale: [f32; 2],
    has_atlas: bool,
    prim: &mut Prim,
    joint_count: usize,
) {
    let part = &mesh.parts[part_idx];
    let tris = mesh.triangles(part);
    if tris.is_empty() {
        return;
    }
    let mirrored = transform.is_some_and(|(s, axes, _)| transform_determinant(s, axes) < 0.0);
    let rigid_joint = if mesh.node != 255 { mesh.node } else { 0 };
    let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
    for raw_tri in tris {
        let tri = if mirrored {
            [raw_tri[0], raw_tri[2], raw_tri[1]]
        } else {
            raw_tri
        };
        for vi in tri {
            let out_i = *remap.entry(vi).or_insert_with(|| {
                let v = &mesh.vertices[vi as usize];
                let (pos, nrm, tan, bin) = if let Some((s, axes, origin)) = transform {
                    let xf_v = |p: [f32; 3]| -> [f32; 3] {
                        std::array::from_fn(|k| {
                            origin[k] + s * (p[0] * axes[0][k] + p[1] * axes[1][k] + p[2] * axes[2][k])
                        })
                    };
                    let sign_s = if s < 0.0 { -1.0 } else { 1.0 };
                    let sign_det = if mirrored { -1.0 } else { 1.0 };
                    let cross3 = |a: [f32; 3], b: [f32; 3]| [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    // Normal transforms by inverse-transpose A^-T = cof(M) / (s * det(M)),
                    // whose unit direction is sign(s * det(M)) * normalize(cof(M) * n).
                    let cof = [
                        cross3(axes[1], axes[2]),
                        cross3(axes[2], axes[0]),
                        cross3(axes[0], axes[1]),
                    ];
                    let xf_dir = |basis: [[f32; 3]; 3], sign: f32, d: [f32; 3]| -> [f32; 3] {
                        let r: [f32; 3] = std::array::from_fn(|k| {
                            sign * (d[0] * basis[0][k] + d[1] * basis[1][k] + d[2] * basis[2][k])
                        });
                        let l = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
                        if l < 1e-6 { [0.0, 0.0, 1.0] } else { [r[0] / l, r[1] / l, r[2] / l] }
                    };
                    (
                        xf_v(v.position),
                        xf_dir(cof, sign_det, v.normal),
                        xf_dir(axes, sign_s, v.tangent),
                        xf_dir(axes, sign_s, v.binormal),
                    )
                } else {
                    (v.position, v.normal, v.tangent, v.binormal)
                };
                let gpos = to_gltf(pos).map(|c| c * WU_TO_M);
                let gnrm = to_gltf(nrm);
                let gtan = to_gltf(tan);
                let gbin = to_gltf(bin);
                let cx = [
                    gnrm[1] * gtan[2] - gnrm[2] * gtan[1],
                    gnrm[2] * gtan[0] - gnrm[0] * gtan[2],
                    gnrm[0] * gtan[1] - gnrm[1] * gtan[0],
                ];
                let sign = if cx[0] * gbin[0] + cx[1] * gbin[1] + cx[2] * gbin[2] < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                let lm = if has_atlas {
                    mesh.lightmap_uv.get(vi as usize).copied().unwrap_or([0.5, 0.5])
                } else {
                    [0.5, 0.5]
                };
                let idx = prim.positions.len() as u32;
                prim.positions.push(gpos);
                prim.normals.push(gnrm);
                prim.tangents.push([gtan[0], gtan[1], gtan[2], sign]);
                prim.uv0.push([v.uv[0] * uv_scale[0], v.uv[1] * uv_scale[1]]);
                prim.uv1.push(lm);
                prim.incident.push([0.0, 0.0, 0.0]);
                // For skinned models, EVERY primitive must carry JOINTS_0/WEIGHTS_0;
                // rigid submeshes bind cleanly to their rigid node joint.
                if joint_count > 0 {
                    let (j, w) = if !mesh.skin.is_empty() {
                        mesh.skin.get(vi as usize).copied().unwrap_or(([rigid_joint, 0, 0, 0], [255, 0, 0, 0]))
                    } else {
                        ([rigid_joint, 0, 0, 0], [255, 0, 0, 0])
                    };
                    let (nj, nw) = normalize_skin(j, w, joint_count);
                    prim.joints.push(nj);
                    prim.weights.push(nw);
                }
                idx
            });
            prim.indices.push(out_i);
        }
    }
}

fn stage_render_bsp(
    cache: &mut Cache,
    bsp: &BspGeometry,
    lbsp_datum: Option<u32>,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Result<Value, Error> {
    write_flat_lightmap(dir)?;
    let atlas = stage_lightmap_atlas(cache, lbsp_datum, dir);
    let mut lightmap_pages = vec![FLAT_PAGE.to_string()];
    if let Some(ref a) = atlas {
        lightmap_pages.push(a.clone());
        notes.push(format!(
            "Reach dual-VMF lightmap preview staged as textures/{a} (preview RGB*alpha envelope lift pending exact Dual-VMF HLSL decode)"
        ));
    }

    let mat_indices: Vec<usize> = bsp
        .materials
        .iter()
        .map(|&d| shaders.resolve(cache, dir, d))
        .collect();
    let fallback_mat = shaders.resolve(cache, dir, None);

    let mut groups: BTreeMap<(usize, usize), Prim> = BTreeMap::new();

    // 1. Clusters.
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
            let scale = shaders.list[sidx].base_scale;
            let prim = groups.entry((sidx, page)).or_default();
            append_mesh_to_prim(mesh, pi, None, scale, use_atlas, prim, 0);
        }
    }

    // 2. Instanced geometry (flat lightmap page; shared instances lack per-instance atlas charts).
    for inst in &bsp.instances {
        let Some(mesh) = bsp.meshes.get(inst.mesh) else { continue };
        for (pi, part) in mesh.parts.iter().enumerate() {
            if !part.is_drawn() {
                continue;
            }
            let sidx = usize::try_from(part.material)
                .ok()
                .and_then(|k| mat_indices.get(k).copied())
                .unwrap_or(fallback_mat);
            let scale = shaders.list[sidx].base_scale;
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
        let sh = &shaders.list[sidx];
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

    Ok(json!({
        "render_triangles": total_tris,
        "render_vertices": total_verts,
        "lightmap_pages": lightmap_pages,
        "clusters": bsp.clusters.len(),
        "instances": bsp.instances.len(),
    }))
}

fn resolve_object_mode(cache: &Cache, obj_datum: u32) -> Option<u32> {
    let oo = cache.map.entry(obj_datum)?.offset?;
    // Reach objects reference `hlmt` at `+0x64` (100 B); `hlmt + 0x00` is `mode`.
    let (g, hlmt_d) = cache.map.tagref(oo + 0x64)?;
    if g != Group::new(b"hlmt") {
        return None;
    }
    let ho = cache.map.entry(hlmt_d)?.offset?;
    let (mg, mode_d) = cache.map.tagref(ho)?;
    (mg == Group::new(b"mode")).then_some(mode_d)
}

fn stage_one_model(
    cache: &mut Cache,
    mode_datum: u32,
    shaders: &mut ShaderTable,
    dir: &Path,
    cache_map: &mut BTreeMap<u32, Option<(String, bool)>>,
) -> Option<(String, bool)> {
    if let Some(existing) = cache_map.get(&mode_datum) {
        return existing.clone();
    }
    let mode_path = cache.map.entry(mode_datum)?.name.clone();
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
        .map(|&d| shaders.resolve(cache, dir, d))
        .collect();
    let fallback_mat = shaders.resolve(cache, dir, None);

    let skinned = model
        .default_meshes
        .iter()
        .any(|&mi| model.meshes.get(mi).is_some_and(|m| !m.skin.is_empty()))
        && !model.joints.is_empty();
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
            let scale = shaders.list[sidx].base_scale;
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
        let sh = &shaders.list[sidx];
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
        gltf.write_skinned(&dir.join("models"), &stem, prims, &model.joints, 1.0, &[])
    } else {
        gltf.write(&dir.join("models"), &stem, prims)
    };
    let out = write_res.ok().map(|()| (format!("models/{stem}.gltf"), skinned));
    cache_map.insert(mode_datum, out.clone());
    out
}

fn build_placements(
    cache: &mut Cache,
    dir: &Path,
    shaders: &mut ShaderTable,
    world_bounds: ([f32; 3], [f32; 3]),
    notes: &mut Vec<String>,
) -> Value {
    let mut entries = Vec::new();
    let mut player_starts = Vec::new();
    let mut model_cache: BTreeMap<u32, Option<(String, bool)>> = BTreeMap::new();
    let mut has_sky_entry = false;

    // Preview daylight directional sun placed inside the `"kind": "sky"` entry so
    // `ir/legacy.rs` and `ce_material_spec.py` read a valid directional sun.
    let preview_sky_lights = json!([{
        "color": [1.0, 0.96, 0.90],
        "power": 1.6,
        "yaw": 0.75,
        "pitch": 0.65,
    }]);

    if let Some(scnr_off) = cache.map.first(Group::new(b"scnr")).and_then(|t| t.offset) {
        // 1. Skies (`scnr + 0x088`, TagRef to sky `scen`).
        let (sky_c, sky_p) = cache.map.block(scnr_off + 0x088, 0x10);
        if sky_c > 0 {
            if let Some((_, sky_datum)) = cache.map.tagref(sky_p) {
                let sky_name = cache
                    .map
                    .entry(sky_datum)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                let staged = resolve_object_mode(cache, sky_datum)
                    .and_then(|md| stage_one_model(cache, md, shaders, dir, &mut model_cache));
                let mut e = json!({
                    "kind": "sky",
                    "tag_class": "scen",
                    "asset": sky_name,
                    "pos": [0.0, 0.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "scale": 1.0,
                    "lights": preview_sky_lights,
                });
                if let Some((rel, sk)) = staged {
                    e["model"] = json!(rel);
                    if sk {
                        e["skeletal"] = json!(true);
                    }
                }
                entries.push(e);
                has_sky_entry = true;
            }
        }

        // 2. Scenario object placement blocks (verified strides on live Reach maps).
        const BLOCKS: &[(&str, &str, usize, usize, usize)] = &[
            ("scenery", "scen", 0x0FC, 0xDC, 0x108),
            ("vehicle", "vehi", 0x12C, 0xD0, 0x138),
            ("equipment", "eqip", 0x144, 0xB4, 0x150),
            ("weapon", "weap", 0x15C, 0xD0, 0x168),
            ("machine", "mach", 0x180, 0xE4, 0x18C),
            ("control", "ctrl", 0x1B0, 0xDC, 0x1BC),
            ("crate", "bloc", 0x600, 0xD8, 0x60C),
        ];
        for &(kind, tc, list_off, stride, pal_off) in BLOCKS {
            let (pn, pat) = cache.map.block(scnr_off + pal_off, 0x20);
            let palette: Vec<Option<(u32, String)>> = (0..pn)
                .map(|i| {
                    let (_, d) = cache.map.tagref(pat + i * 0x20)?;
                    let name = cache.map.entry(d)?.name.clone();
                    Some((d, name))
                })
                .collect();
            let (n, at) = cache.map.block(scnr_off + list_off, stride);
            for i in 0..n {
                let e = at + i * stride;
                let Ok(pi) = usize::try_from(i16_at(&cache.map.data, e).unwrap_or(-1)) else {
                    continue;
                };
                let Some(Some((obj_datum, asset))) = palette.get(pi).cloned() else {
                    continue;
                };
                if asset.is_empty() {
                    continue;
                }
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

                // Reach MP maps place Megalo spawn points as scenery/crates.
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

                let staged = resolve_object_mode(cache, obj_datum)
                    .and_then(|md| stage_one_model(cache, md, shaders, dir, &mut model_cache));
                let mut item = json!({
                    "kind": kind,
                    "tag_class": tc,
                    "asset": asset,
                    "pos": pos,
                    "rot": rot,
                    "scale": scale,
                });
                if let Some((rel, sk)) = staged {
                    item["model"] = json!(rel);
                    if sk {
                        item["skeletal"] = json!(true);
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
    let atgf_cnt = cache.map.tags.iter().filter(|t| t.group == Group::new(b"atgf") && t.offset.is_some()).count();
    let fogg_cnt = cache.map.tags.iter().filter(|t| t.group == Group::new(b"fogg") && t.offset.is_some()).count();
    notes.push(format!(
        "sky lighting uses a neutral daylight preview default ({atgf_cnt} atgf / {fogg_cnt} fogg tag(s) present; atgf/fogg field decoding pending)"
    ));

    json!({
        "units": "halo_wu",
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": [],
        "decals": [],
        "trigger_volumes": [],
    })
}

/// Match `Lbsp` to `sbsp_path` by tag name first, falling back to the first
/// populated `Lbsp` only when no name match exists.
fn find_lbsp(cache: &Cache, sbsp_path: &str) -> Option<u32> {
    cache
        .map
        .tags
        .iter()
        .find(|t| {
            t.group == Group::new(b"Lbsp")
                && t.offset.is_some()
                && t.name == sbsp_path
                && !cache.map.resources_of(t.datum).is_empty()
        })
        .or_else(|| {
            cache.map.tags.iter().find(|t| {
                t.group == Group::new(b"Lbsp")
                    && t.offset.is_some()
                    && !cache.map.resources_of(t.datum).is_empty()
            })
        })
        .map(|t| t.datum)
}

/// Stage an MCC Halo: Reach map into `dir`.
pub fn stage(cache: &mut Cache, dir: &Path) -> Result<Summary, Error> {
    for sub in ["bsp", "collision", "models", "textures"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| Error::Io(dir.join(sub), e))?;
    }
    let mut summary = Summary::default();

    // Find primary `sbsp` (from `scnr + 0x50` stride `0xAC`, or first loaded `sbsp`).
    let sbsp_datum = cache
        .map
        .first(Group::new(b"scnr"))
        .and_then(|t| t.offset)
        .and_then(|so| {
            let (bn, bat) = cache.map.block(so + 0x50, 0xAC);
            if bn > 1 {
                summary.notes.push(format!("{bn} structure BSPs; only BSP 0 is staged"));
            }
            (bn > 0).then(|| cache.map.tagref(bat).map(|(_, d)| d)).flatten()
        })
        .or_else(|| {
            cache
                .map
                .tags
                .iter()
                .find(|t| t.group == Group::new(b"sbsp") && t.offset.is_some())
                .map(|t| t.datum)
        })
        .ok_or_else(|| Error::Format("Reach map has no structure BSP (`sbsp`)".into()))?;
    let sbsp_path = cache
        .map
        .entry(sbsp_datum)
        .map(|e| e.name.clone())
        .unwrap_or_default();

    let lbsp_datum = find_lbsp(cache, &sbsp_path);

    let (col_bsp, col_info) = stage_collision(cache, sbsp_datum, &sbsp_path, dir, &mut summary)?;
    let geom = geometry::read_bsp(cache, sbsp_datum, lbsp_datum)?;
    if !geom.notes.is_empty() {
        summary.notes.push(format!(
            "{} Reach mesh note(s) (first: {})",
            geom.notes.len(),
            geom.notes[0]
        ));
    }

    let mut notes = Vec::new();
    let mut shaders = ShaderTable::default();
    let render_info = stage_render_bsp(cache, &geom, lbsp_datum, dir, &mut shaders, &mut notes)?;
    let placement = build_placements(cache, dir, &mut shaders, col_bsp.world_bounds, &mut notes);
    summary.notes.extend(notes);

    for (kind, list) in placement.as_object().into_iter().flatten() {
        if let Some(a) = list.as_array() {
            summary.placements.insert(kind.clone(), a.len());
        }
    }
    write_json(&dir.join("placement.json"), &placement)?;

    let mut materials = serde_json::Map::new();
    for sh in &shaders.list {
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
    let manifest = json!({
        "generator": concat!("mjolnir cache stage (blam-cache ", env!("CARGO_PKG_VERSION"), ")"),
        "source": "haloreach_mcc",
        "game": "haloreach",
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
        "placements": {
            "counts": counts,
            "player_starts": placement["player_starts"].as_array().map(|a| a.len()).unwrap_or(0),
            "netgame_flags": placement["netgame_flags"].as_array().map(|a| a.len()).unwrap_or(0),
            "decals": placement["decals"].as_array().map(|a| a.len()).unwrap_or(0),
            "trigger_volumes": placement["trigger_volumes"].as_array().map(|a| a.len()).unwrap_or(0),
        },
        "notes": summary.notes,
    });
    write_json(&dir.join("manifest.json"), &manifest)?;
    crate::ir::write_stage_ir(dir)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reach::geometry::{Part, Vertex};

    #[test]
    fn mixed_rigid_and_skinned_append_and_mirrored_winding_work() {
        let mesh = Mesh {
            vertices: vec![
                Vertex { position: [0.0, 0.0, 0.0], uv: [0.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [1.0, 0.0, 0.0], uv: [1.0, 0.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
                Vertex { position: [0.0, 1.0, 0.0], uv: [0.0, 1.0], normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], binormal: [0.0, 1.0, 0.0] },
            ],
            parts: vec![Part { material: 0, first: 0, count: 3, kind: 0 }],
            indices: vec![0, 1, 2],
            index_type: 3,
            node: 2,
            ..Mesh::default()
        };
        // Rigid mesh appended into a skinned model (joint_count=4) must still emit JOINTS_0/WEIGHTS_0 bound to joint 2!
        let mut prim = Prim::default();
        append_mesh_to_prim(&mesh, 0, None, [1.0, 1.0], false, &mut prim, 4);
        assert_eq!(prim.joints.len(), prim.positions.len());
        assert_eq!(prim.joints[0], [2, 0, 0, 0]);
        assert_eq!(prim.weights[0], [255, 0, 0, 0]);

        // 1. Negative scale with proper rotation (s=-1, M=I): winding flips, normal flips to -Z (glTF -Y), tangent flips to -X!
        let mut mprim = Prim::default();
        let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        append_mesh_to_prim(&mesh, 0, Some((-1.0, ident, [0.0; 3])), [1.0, 1.0], false, &mut mprim, 0);
        assert!((mprim.positions[1][0] - 0.0).abs() < 1e-4 && (mprim.positions[2][0] + WU_TO_M).abs() < 1e-4);
        assert!((mprim.normals[0][1] + 1.0).abs() < 1e-4);
        assert!((mprim.tangents[0][0] + 1.0).abs() < 1e-4);

        // 2. Reflected basis with positive scale (s=+1, M=diag(-1, 1, 1)): winding flips, Halo normal +Z stays +Z (glTF +Y), tangent flips to -X and w=-1!
        let mut rprim = Prim::default();
        let refl = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        append_mesh_to_prim(&mesh, 0, Some((1.0, refl, [0.0; 3])), [1.0, 1.0], false, &mut rprim, 0);
        assert!((rprim.positions[1][0] - 0.0).abs() < 1e-4 && (rprim.positions[2][0] + WU_TO_M).abs() < 1e-4);
        assert!((rprim.normals[0][1] - 1.0).abs() < 1e-4);
        assert!((rprim.tangents[0][0] + 1.0).abs() < 1e-4 && (rprim.tangents[0][3] + 1.0).abs() < 1e-4);

        // 3. Negative scale with reflected basis (s=-1, M=diag(-1, 1, 1) -> proper 180 deg X rotation, det=+1):
        // winding unchanged, Halo normal +Z -> -Z (glTF -Y), Halo tangent +X -> +X!
        let mut pprim = Prim::default();
        append_mesh_to_prim(&mesh, 0, Some((-1.0, refl, [0.0; 3])), [1.0, 1.0], false, &mut pprim, 0);
        assert!((pprim.positions[1][0] - WU_TO_M).abs() < 1e-4);
        assert!((pprim.normals[0][1] + 1.0).abs() < 1e-4);
        assert!((pprim.tangents[0][0] - 1.0).abs() < 1e-4 && (pprim.tangents[0][3] - 1.0).abs() < 1e-4);

        // clean_unit sanitizes NaN instead of propagating it!
        assert_eq!(clean_unit(f32::NAN, 0.5), 0.5);
    }
}
