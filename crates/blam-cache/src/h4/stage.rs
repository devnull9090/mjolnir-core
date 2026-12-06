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
use crate::h4::material::{self, MaterialInfo};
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
}

#[derive(Default)]
struct MaterialTable {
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
}

fn is_control_or_spec_path(low: &str) -> bool {
    low.contains("_spec")
        || low.contains("_rough")
        || low.contains("_control")
        || low.contains("_mask")
        || low.contains("_ao")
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
    low.contains("_diff")
        || low.contains("_albedo")
        || low.contains("_color")
        || low.contains("_base")
        || low.ends_with("_d")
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
    /// a bitmap-path heuristic fallback pending `mats` compiled parameter-table decoding.
    fn build_material(
        &mut self,
        cache: &mut Cache,
        dir: &Path,
        info: &MaterialInfo,
    ) -> StagedMaterial {
        let key = self.unique_key(Some(info.datum), &info.path);
        let path_low = info.path.to_ascii_lowercase();
        let shader_low = info.material_shader.as_deref().unwrap_or("").to_ascii_lowercase();

        let mut base_datum: Option<u32> = None;
        let mut bump_datum: Option<u32> = None;
        let mut detail_datum: Option<u32> = None;
        let mut illum_datum: Option<u32> = None;

        for t in &info.textures {
            let low = t.bitmap_path.to_ascii_lowercase();
            if low.contains("default_") || is_cube_path(&low) {
                continue;
            }
            if is_normal_path(&low) {
                bump_datum.get_or_insert(t.bitmap_datum);
            } else if is_emissive_path(&low) {
                illum_datum.get_or_insert(t.bitmap_datum);
            } else if is_detail_path(&low) {
                detail_datum.get_or_insert(t.bitmap_datum);
            } else if is_albedo_path(&low) {
                base_datum.get_or_insert(t.bitmap_datum);
            } else if !is_control_or_spec_path(&low) && base_datum.is_none() {
                base_datum = Some(t.bitmap_datum);
            }
        }
        if base_datum.is_none() {
            base_datum = info
                .textures
                .iter()
                .find(|t| {
                    let low = t.bitmap_path.to_ascii_lowercase();
                    !is_normal_path(&low) && !is_cube_path(&low)
                })
                .map(|t| t.bitmap_datum);
        }

        let base = base_datum.and_then(|d| self.tex.stage(cache, dir, d, 0));
        // Heuristic fallback for UV tiling from float_constants[0] when sane.
        let base_scale = info
            .float_constants
            .first()
            .filter(|c| {
                c[0].is_finite()
                    && c[1].is_finite()
                    && c[0].abs() >= 0.05
                    && c[0].abs() <= 64.0
                    && c[1].abs() >= 0.05
                    && c[1].abs() <= 64.0
                    && c[2].is_finite()
                    && c[3].is_finite()
                    && c[2].abs() <= 4.0
                    && c[3].abs() <= 4.0
            })
            .map(|c| [c[0], c[1]])
            .unwrap_or([1.0, 1.0]);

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

        if let Some(bd) = bump_datum {
            if let Some(png) = self.tex.stage(cache, dir, bd, 0) {
                summary["bump"] = json!({"map": png, "scale": 1.0});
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

        let (class, alpha_mode, double_sided) = if shader_low.contains("water") || path_low.contains("water") {
            summary["shader_class"] = json!("swat");
            summary["water"] = json!({"flags": 0, "h3_wave_height": 0.05});
            summary["h3_water"] = json!({"water_diffuse": [0.1, 0.25, 0.35], "wave_height": 0.05});
            ("swat", "BLEND", true)
        } else if shader_low.contains("glass")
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
            summary["shader_class"] = json!("schi");
            summary["framebuffer_blend_function"] = json!(0);
            summary["shader_flags"] = json!(4u32); // two-sided transparent master
            summary["chicago_stages"] = json!([{"map": base, "u_scale": 1.0, "v_scale": 1.0}]);
            ("schi", "BLEND", true)
        } else if shader_low.contains("foliage")
            || shader_low.contains("alpha_test")
            || path_low.contains("foliage")
            || path_low.contains("leaf")
            || path_low.contains("leaves")
            || path_low.contains("grate")
        {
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
    // (verified: 132 shared `decl=5` meshes on `z11_valhalla.map`), so stage instances
    // on `PAGE_FLAT` pending per-instance atlas chart scale/offset decoding.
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
    mats: &mut MaterialTable,
    dir: &Path,
    cache_map: &mut BTreeMap<u32, Option<(String, bool)>>,
) -> Option<(String, bool)> {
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
    mats: &mut MaterialTable,
    world_bounds: ([f32; 3], [f32; 3]),
    notes: &mut Vec<String>,
) -> Value {
    let mut entries = Vec::new();
    let mut player_starts = Vec::new();
    let mut model_cache: BTreeMap<u32, Option<(String, bool)>> = BTreeMap::new();
    let mut has_sky_entry = false;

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
                    let staged = resolve_object_mode(cache, sky_datum)
                        .and_then(|md| stage_one_model(cache, md, mats, dir, &mut model_cache));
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
        }

        // 2. Scenario object placements (16-byte bare-tagref palettes).
        let blocks: [(&str, &str, usize, usize, usize); 6] = [
            ("scenery", "scen", 0x150, 0x17C + h2a_delta, 0x15C),
            ("vehicle", "vehi", 0x180, 0x180 + h2a_delta, 0x18C),
            ("equipment", "eqip", 0x198, 0x154 + h2a_delta, 0x1A4),
            ("weapon", "weap", 0x1B0, 0x170 + h2a_delta, 0x1BC),
            ("machine", "mach", 0x1D4, 0x184 + h2a_delta, 0x1E0),
            ("control", "ctrl", 0x204, 0x17C + h2a_delta, 0x210),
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

                let staged = resolve_object_mode(cache, obj_datum)
                    .and_then(|md| stage_one_model(cache, md, mats, dir, &mut model_cache));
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
    let atgf_cnt = cache.map.tags_of(Group::new(b"atgf")).count();
    let fogg_cnt = cache.map.tags_of(Group::new(b"fogg")).count();
    notes.push(format!(
        "sky lighting uses a neutral daylight preview default ({atgf_cnt} atgf / {fogg_cnt} fogg tag(s) present; atgf/fogg field decoding pending)"
    ));
    notes.push(
        "Gen 4 `mat ` texture roles (albedo/bump/detail/self_illum) use bitmap-path heuristic classification pending compiled `mats` parameter binding decode"
            .into(),
    );

    json!({
        "units": "halo_wu",
        "entries": entries,
        "player_starts": player_starts,
        "netgame_flags": [],
        "decals": [],
        "trigger_volumes": [],
    })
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
    let mut mats = MaterialTable::default();
    let render_info = stage_render_bsp(cache, &geom, lbsp_datum, dir, &mut mats, &mut notes)?;
    let placement = build_placements(cache, dir, &mut mats, col_bsp.world_bounds, &mut notes);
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
