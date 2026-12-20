//! Halo 1 render geometry extraction: structure BSP (`sbsp` -> `bsp/bsp_0.gltf`)
//! and `mod2` (gbxmodel -> `models/*.gltf`) in canonical glTF coordinates
//! `(x, z, -y) * 3.048` (+Y up metres).

use std::path::Path;

use serde_json::json;

use crate::h1::cache::Struct;
use crate::h1::shader::ShaderTable;
use crate::h1::Cache;
use crate::h2::render::{normalize_skin, to_gltf, Gltf, GltfJoint, Prim, WU_TO_M};
use crate::Error;

/// A `mod2`'s skeleton for a skinned glTF: its nodes (`+0xB8`, stride
/// `0x9C`: parent `+0x24`, translation `+0x28`, rotation `+0x34`), then each
/// marker instance (`+0xAC`, stride `0x40`, instances `+0x34` stride `0x20`:
/// node `+0x02`, translation `+0x04`, rotation `+0x10`) as a child of its
/// node named `marker_<name>`, or `marker_<name>_<k>` when the marker has
/// more than one instance. Rotations are stored conjugated
/// (`h1_quat_matrix`), so they are conjugated back here. Returns the joints
/// and how many of them are nodes (the rest are markers, which no vertex
/// hangs on).
fn mod2_skeleton(root: &Struct<'_>) -> (Vec<GltfJoint>, usize) {
    let conj = |s: &Struct<'_>, off: usize| [-s.f32(off), -s.f32(off + 4), -s.f32(off + 8), s.f32(off + 12)];
    let mut joints: Vec<GltfJoint> = root
        .block(0xB8, 0x9C)
        .iter()
        .map(|n| GltfJoint { name: n.cstr(0, 32), parent: n.i16(0x24), t: n.vec3(0x28), r: conj(&n, 0x34) })
        .collect();
    let nodes = joints.len();
    for m in root.block(0xAC, 0x40).iter() {
        let name = m.cstr(0, 32);
        let instances = m.block(0x34, 0x20);
        for (k, inst) in instances.iter().enumerate() {
            let node = inst.u8(0x02) as usize;
            if node >= nodes {
                continue;
            }
            let label = if instances.count > 1 { format!("marker_{name}_{k}") } else { format!("marker_{name}") };
            joints.push(GltfJoint { name: label, parent: node as i16, t: inst.vec3(0x04), r: conj(&inst, 0x10) });
        }
    }
    (joints, nodes)
}

/// A 68-byte vertex ends in two node indices and two weights. Resolve the
/// part's local indices before checking the model's node count. The glTF
/// writer uses byte indices, so an absent (-1) or unrepresentable node
/// must never wrap to a different joint.
fn mod2_skin(vertex: &[u8], local: &[u8], count: usize) -> ([u8; 4], [u8; 4]) {
    let node = |off| {
        let raw = u8::try_from(read_u16_le(vertex, off)?).ok()?;
        let joint = if local.is_empty() { raw } else { *local.get(raw as usize)? };
        ((joint as usize) < count).then_some(joint)
    };
    let weight = |off| {
        let w = read_f32_le(vertex, off).filter(|w| w.is_finite()).unwrap_or(0.0);
        (w.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    match (node(0x38), node(0x3A)) {
        (Some(a), Some(b)) if a != b => normalize_skin([a, b, 0, 0], [weight(0x3C), weight(0x40), 0, 0], count),
        (a, b) => ([a.or(b).unwrap_or(0), 0, 0, 0], [255, 0, 0, 0]),
    }
}

fn read_f32_le(b: &[u8], off: usize) -> Option<f32> {
    let end = off.checked_add(4)?;
    Some(f32::from_le_bytes(b.get(off..end)?.try_into().ok()?))
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    Some(u16::from_le_bytes(b.get(off..end)?.try_into().ok()?))
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 && l.is_finite() {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn tangent_handedness(gn: [f32; 3], gt: [f32; 3], gb: [f32; 3]) -> f32 {
    let cx = gn[1] * gt[2] - gn[2] * gt[1];
    let cy = gn[2] * gt[0] - gn[0] * gt[2];
    let cz = gn[0] * gt[1] - gn[1] * gt[0];
    if cx * gb[0] + cy * gb[1] + cz * gb[2] < 0.0 {
        -1.0
    } else {
        1.0
    }
}

/// Staged Halo 1 structure BSP render output (`bsp/bsp_0.gltf` + lightmap pages
/// + per-primitive `(gltf_material_index, sbsp_surface_indices)` for `bsp/clusters_0.json`).
pub struct StagedBsp {
    pub lightmap_pages: Vec<String>,
    pub prim_surfaces: Vec<(usize, Vec<i32>)>,
}

/// Stage Halo 1 structure BSP render geometry and lightmap bitmap pages into
/// `bsp/bsp_0.gltf` + `textures/`.
pub fn stage_bsp(
    cache: &mut Cache,
    bsp_file_offset: usize,
    bsp_va: u32,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Result<StagedBsp, Error> {
    stage_bsp_indexed(0, cache, bsp_file_offset, bsp_va, dir, shaders, notes)
}

/// Stage Halo 1 structure BSP `bsp_idx` render geometry and lightmap bitmap pages into
/// `bsp/bsp_{bsp_idx}.gltf` + `textures/`.
pub fn stage_bsp_indexed(
    bsp_idx: usize,
    cache: &mut Cache,
    bsp_file_offset: usize,
    bsp_va: u32,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Result<StagedBsp, Error> {
    if bsp_file_offset
        .checked_add(0x18)
        .is_none_or(|end| end > cache.map.data.len())
    {
        return Err(Error::Format(format!(
            "Halo 1 sbsp header at {bsp_file_offset:#x} out of bounds"
        )));
    }
    let hdr = Struct {
        data: &cache.map.data,
        base_va: bsp_va,
        base_offset: bsp_file_offset,
        at: bsp_file_offset,
    };
    if hdr.slice(0x14, 4) != Some(b"psbs") {
        return Err(Error::Format(format!(
            "Halo 1 sbsp at {bsp_file_offset:#x} missing 'psbs' signature"
        )));
    }
    let root_va = hdr.u32(0x00);
    let hdr_rv_off = hdr.u32(0x08) as usize;
    let hdr_lv_off = hdr.u32(0x10) as usize;

    let Some(sbsp) = cache.map.bsp_struct(bsp_va, bsp_file_offset, root_va) else {
        return Err(Error::Format("Halo 1 sbsp root_va out of bounds".into()));
    };

    let lm_bitm_datum = sbsp.tagref(0x00).map(|r| r.datum);
    let surfaces_blk = sbsp.block(0xF8, 6);
    let surf_start_off = surfaces_blk.start;
    let surf_count = surfaces_blk.count;

    struct MatBatch {
        lm_index: i16,
        shader_datum: u32,
        surf_start: usize,
        surf_cnt: usize,
        rvc: usize,
        lvc: usize,
        v_file_off: Option<usize>,
        l_file_off: Option<usize>,
    }

    let mut batches = Vec::new();
    let mut lm_indices = Vec::new();
    for lm in sbsp.block(0x104, 0x20).iter() {
        let bidx = lm.i16(0x00);
        if bidx >= 0 && !lm_indices.contains(&bidx) {
            lm_indices.push(bidx);
        }
        for m in lm.block(0x14, 0x100).iter() {
            let shader_datum = m.tagref(0x00).map(|r| r.datum).unwrap_or(0);
            let surf_start = m.i32(0x14).max(0) as usize;
            let surf_cnt = m.i32(0x18).max(0) as usize;
            let rvc = m.u32(0xB4) as usize;
            let r_off = m.u32(0xB8) as usize;
            let lvc = m.u32(0xC8) as usize;
            let l_off = m.u32(0xCC) as usize;

            // Prefer `uncompressed_vertices` TagData (+0xD8 size, +0xE4 VA in BSP space,
            // where lightmap vertices follow rendered vertices at + rvc * 56) when present;
            // fall back to BSP header raw vertex pool (`hdr_rv_off >= 0x800`, MCC PC).
            let uncomp_sz = m.u32(0xD8) as usize;
            let uncomp_va = m.u32(0xE4);
            let uncomp_base = (uncomp_sz > 0)
                .then(|| sbsp.resolve_va(uncomp_va))
                .flatten();

            let (v_file_off, l_file_off) = if let Some(ub) = uncomp_base {
                let r_bytes = rvc.checked_mul(56);
                let l_off_opt = r_bytes.and_then(|rb| ub.checked_add(rb));
                (Some(ub), l_off_opt)
            } else if hdr_rv_off >= 0x800 {
                let v = hdr_rv_off.checked_add(r_off);
                let l_base = if hdr_lv_off >= 0x800 { hdr_lv_off } else { hdr_rv_off };
                let l = l_base.checked_add(l_off);
                (v, l)
            } else {
                (None, None)
            };

            if surf_cnt > 0 && rvc > 0 {
                batches.push(MatBatch {
                    lm_index: bidx,
                    shader_datum,
                    surf_start,
                    surf_cnt,
                    rvc,
                    lvc,
                    v_file_off,
                    l_file_off,
                });
            }
        }
    }

    // Stage lightmap bitmap pages.
    let mut lm_pages = Vec::new();
    let mut lm_page_by_idx = std::collections::BTreeMap::new();
    if let Some(lm_d) = lm_bitm_datum {
        for &bidx in &lm_indices {
            if let Some(png) = shaders.tex.stage_2d(cache, lm_d, bidx as usize, dir, notes) {
                lm_page_by_idx.insert(bidx, png.clone());
                lm_pages.push(png);
            }
        }
    }

    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();
    let mut prim_surfaces: Vec<(usize, Vec<i32>)> = Vec::new();
    let expected_batches = batches.len();
    // One primitive per material (a shader on a lightmap page), in the order
    // the materials first appear: the sbsp may hold several batches of one,
    // and the merged scene and the cluster table (`clusters_<n>.json`
    // `primitives`) are both read by material primitive and triangle index.
    let mut merged: Vec<(usize, Prim, Vec<i32>)> = Vec::new();
    let mut merged_at: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();

    for b in batches {
        let sh_idx = shaders.ensure(cache, b.shader_datum, dir, notes);
        let sh = &shaders.list[sh_idx];
        let mat_name = if b.lm_index >= 0 {
            format!("{}__lm{}", sh.key, b.lm_index)
        } else {
            sh.key.clone()
        };
        let lm_file = lm_page_by_idx.get(&b.lm_index).cloned();
        let lm_idx_opt = (b.lm_index >= 0).then_some(b.lm_index);
        // Match `h2/render.rs` & `ce_material_spec.py` `extras.halo` contract exactly.
        let extras = json!({
            "halo": {
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "material": sh.key,
                "lightmap_index": lm_idx_opt,
                "lightmap_texture": lm_file,
            }
        });
        let base_map = sh.base_map.clone();
        let alpha_mode = sh.alpha_mode;
        let double_sided = sh.double_sided;

        let data = &cache.map.data;
        let surf_end = surf_start_off.checked_add(surf_count.checked_mul(6).unwrap_or(usize::MAX));
        let Some(surf_bytes) = surf_end.and_then(|e| data.get(surf_start_off..e)) else {
            continue;
        };
        let Some(v_start) = b.v_file_off else {
            notes.push(format!("sbsp material {}: no valid vertex buffer offset", sh.key));
            continue;
        };
        let Some(v_end) = b.rvc.checked_mul(56).and_then(|n| v_start.checked_add(n)) else {
            notes.push(format!("sbsp material {} vertex span overflow", sh.key));
            continue;
        };
        if v_end > data.len() {
            notes.push(format!("sbsp material {} vertices out of range", sh.key));
            continue;
        }
        let l_start_valid = b.l_file_off.filter(|&ls| {
            b.lvc == b.rvc
                && b.lvc
                    .checked_mul(20)
                    .and_then(|n| ls.checked_add(n))
                    .is_some_and(|e| e <= data.len())
        });

        let mut prim = Prim {
            positions: Vec::with_capacity(b.rvc),
            normals: Vec::with_capacity(b.rvc),
            tangents: Vec::with_capacity(b.rvc),
            uv0: Vec::with_capacity(b.rvc),
            uv1: Vec::with_capacity(b.rvc),
            incident: Vec::with_capacity(b.rvc),
            ..Default::default()
        };

        for vi in 0..b.rvc {
            let vo = v_start + vi * 56;
            let (Some(px), Some(py), Some(pz)) = (read_f32_le(data, vo), read_f32_le(data, vo + 4), read_f32_le(data, vo + 8)) else {
                break;
            };
            let (Some(nx), Some(ny), Some(nz)) = (read_f32_le(data, vo + 12), read_f32_le(data, vo + 16), read_f32_le(data, vo + 20)) else {
                break;
            };
            let (Some(bx), Some(by), Some(bz)) = (read_f32_le(data, vo + 24), read_f32_le(data, vo + 28), read_f32_le(data, vo + 32)) else {
                break;
            };
            let (Some(tx), Some(ty), Some(tz)) = (read_f32_le(data, vo + 36), read_f32_le(data, vo + 40), read_f32_le(data, vo + 44)) else {
                break;
            };
            let (Some(u), Some(v)) = (read_f32_le(data, vo + 48), read_f32_le(data, vo + 52)) else {
                break;
            };

            let gp = to_gltf([px, py, pz]).map(|c| c * WU_TO_M);
            let gn = normalize3(to_gltf([nx, ny, nz]));
            let gb = normalize3(to_gltf([bx, by, bz]));
            let gt = normalize3(to_gltf([tx, ty, tz]));
            let tw = tangent_handedness(gn, gt, gb);
            prim.positions.push(gp);
            prim.normals.push(gn);
            prim.tangents.push([gt[0], gt[1], gt[2], tw]);
            prim.uv0.push([u, v]);
            if let Some(ls) = l_start_valid {
                let lo = ls + vi * 20;
                let ix = read_f32_le(data, lo).unwrap_or(0.0);
                let iy = read_f32_le(data, lo + 4).unwrap_or(0.0);
                let iz = read_f32_le(data, lo + 8).unwrap_or(0.0);
                let lu = read_f32_le(data, lo + 12).unwrap_or(0.0);
                let lv = read_f32_le(data, lo + 16).unwrap_or(0.0);
                prim.uv1.push([lu, lv]);
                prim.incident.push(to_gltf([ix, iy, iz]));
            } else {
                prim.uv1.push([0.0, 0.0]);
                prim.incident.push([0.0, 0.0, 0.0]);
            }
        }

        let v_len = prim.positions.len();
        let surf_hi = b.surf_start.saturating_add(b.surf_cnt).min(surf_count);
        let mut tri_surfaces = Vec::with_capacity(surf_hi.saturating_sub(b.surf_start));
        for si in b.surf_start..surf_hi {
            let so = si * 6;
            let (Some(i0), Some(i1), Some(i2)) = (
                read_u16_le(surf_bytes, so).map(u32::from),
                read_u16_le(surf_bytes, so + 2).map(u32::from),
                read_u16_le(surf_bytes, so + 4).map(u32::from),
            ) else {
                break;
            };
            if (i0 as usize) < v_len && (i1 as usize) < v_len && (i2 as usize) < v_len {
                // Halo 1 BSP surfaces wind clockwise relative to glTF's CCW expectation; flip.
                prim.indices.extend_from_slice(&[i0, i2, i1]);
                tri_surfaces.push(si as i32);
            }
        }
        if !prim.indices.is_empty() {
            let mat_id = gltf.material(&mat_name, base_map.as_deref(), alpha_mode, double_sided, extras);
            match merged_at.get(&mat_id) {
                Some(&at) => {
                    let (_, into, surfaces) = &mut merged[at];
                    append_prim(into, prim);
                    surfaces.extend(tri_surfaces);
                }
                None => {
                    merged_at.insert(mat_id, merged.len());
                    merged.push((mat_id, prim, tri_surfaces));
                }
            }
        }
    }
    for (mat_id, prim, tri_surfaces) in merged {
        primitives.push(gltf.primitive(&prim, mat_id));
        prim_surfaces.push((mat_id, tri_surfaces));
    }

    if expected_batches > 0 && primitives.is_empty() {
        return Err(Error::Format(
            "Halo 1 sbsp produced zero render primitives despite non-empty material batches".into(),
        ));
    }

    let stem = format!("bsp_{bsp_idx}");
    gltf.write(&dir.join("bsp"), &stem, primitives)?;
    Ok(StagedBsp { lightmap_pages: lm_pages, prim_surfaces })
}

/// Stage a static Halo 1 `mod2` (gbxmodel) tag into `models/<stem>.gltf`.
pub fn stage_mod2(
    cache: &mut Cache,
    mod2_datum: u32,
    out_stem: &str,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
) -> Result<Option<String>, Error> {
    Ok(stage_model(cache, mod2_datum, out_stem, dir, shaders, notes, false)?.map(|m| m.path))
}

#[derive(Clone)]
pub(super) struct StagedModel {
    pub path: String,
    pub skeletal: bool,
}

/// `skinned` writes its nodes and markers as glTF nodes and each vertex's
/// node weights as `JOINTS_0`/`WEIGHTS_0` (a machine's: the scene tools move
/// the part each node carries by the device animation and place a sound at
/// its marker); otherwise the model is one static mesh.
pub(super) fn stage_model(
    cache: &mut Cache,
    mod2_datum: u32,
    out_stem: &str,
    dir: &Path,
    shaders: &mut ShaderTable,
    notes: &mut Vec<String>,
    skinned: bool,
) -> Result<Option<StagedModel>, Error> {
    let v_base = cache.map.model_vertices_offset;
    let i_base = cache.map.model_indices_offset;
    if v_base < 0x800 || i_base < 0x800 {
        return Ok(None);
    }

    let Some((_, root)) = cache.map.tag(mod2_datum) else {
        return Ok(None);
    };
    let u_scale = {
        let s = root.f32(0x30);
        if s.is_finite() && s != 0.0 { s } else { 1.0 }
    };
    let v_scale = {
        let s = root.f32(0x34);
        if s.is_finite() && s != 0.0 { s } else { 1.0 }
    };
    let model_shaders: Vec<u32> = root
        .block(0xDC, 0x20)
        .iter()
        .map(|s| s.tagref(0x00).map(|r| r.datum).unwrap_or(0))
        .collect();

    let (skeleton, node_count) = if skinned { mod2_skeleton(&root) } else { (Vec::new(), 0) };
    let geoms = root.block(0xD0, 0x30);
    let mut geom_indices = Vec::new();
    for reg in root.block(0xC4, 0x4C).iter() {
        if let Some(perm) = reg.block(0x40, 0x58).get(0) {
            // `mod2` permutation LOD geometry indices: superlow (+0x40), low (+0x42),
            // medium (+0x44), high (+0x46), superhigh (+0x48). Select highest valid LOD.
            let chosen = [
                perm.i16(0x48),
                perm.i16(0x46),
                perm.i16(0x44),
                perm.i16(0x42),
                perm.i16(0x40),
            ]
            .into_iter()
            .find(|&g| g >= 0 && (g as usize) < geoms.count);
            if let Some(g_idx) = chosen {
                let gi = g_idx as usize;
                if !geom_indices.contains(&gi) {
                    geom_indices.push(gi);
                }
            }
        }
    }
    if geom_indices.is_empty() {
        geom_indices.extend(0..geoms.count);
    }

    struct ModPart {
        shader_datum: u32,
        tri_cnt: usize,
        idx_cnt: usize,
        idx_off: usize,
        vert_cnt: usize,
        vert_off: usize,
        /// The part's local node table (`+0x6B` count, `+0x6C` indices),
        /// when its flags (`+0x00` bit 1) say its vertices index it.
        local_nodes: Vec<u8>,
    }
    let mut parts = Vec::new();
    for gi in geom_indices {
        let Some(g) = geoms.get(gi) else { continue };
        for p in g.block(0x24, 0x84).iter() {
            let sh_i = p.i16(0x04);
            let shader_datum = usize::try_from(sh_i)
                .ok()
                .and_then(|i| model_shaders.get(i).copied())
                .unwrap_or(0);
            // `mod2` part `+0x48` stores triangle-strip triangle count (= raw u16 index count - 2).
            let tri_cnt = p.u32(0x48) as usize;
            let idx_cnt = tri_cnt.saturating_add(2);
            let idx_off = p.u32(0x4C) as usize;
            let vert_cnt = p.u32(0x58) as usize;
            let vert_off = p.u32(0x64) as usize;
            let local_nodes = if node_count > 0 && p.u32(0x00) & 2 != 0 {
                let n = (p.u8(0x6B) as usize).min(22);
                (0..n).map(|k| p.u8(0x6C + k)).collect()
            } else {
                Vec::new()
            };
            if tri_cnt >= 1 && vert_cnt > 0 {
                parts.push(ModPart {
                    shader_datum,
                    tri_cnt,
                    idx_cnt,
                    idx_off,
                    vert_cnt,
                    vert_off,
                    local_nodes,
                });
            }
        }
    }

    let mut gltf = Gltf::default();
    let mut primitives = Vec::new();

    for part in parts {
        let Some(v_start) = v_base.checked_add(part.vert_off) else { continue };
        let Some(v_end) = part.vert_cnt.checked_mul(68).and_then(|n| v_start.checked_add(n)) else { continue };
        let Some(i_start) = i_base.checked_add(part.idx_off) else { continue };
        let Some(i_end) = part.idx_cnt.checked_mul(2).and_then(|n| i_start.checked_add(n)) else { continue };
        if v_end > cache.map.data.len() || i_end > cache.map.data.len() {
            continue;
        }
        let sh_idx = shaders.ensure(cache, part.shader_datum, dir, notes);
        let sh = &shaders.list[sh_idx];
        let extras = json!({
            "halo": {
                "tag_path": sh.summary["tag_path"],
                "shader_class": sh.class,
                "material": sh.key,
            }
        });
        let mat_id = gltf.material(&sh.key, sh.base_map.as_deref(), sh.alpha_mode, sh.double_sided, extras);

        let data = &cache.map.data;
        let mut prim = Prim {
            positions: Vec::with_capacity(part.vert_cnt),
            normals: Vec::with_capacity(part.vert_cnt),
            tangents: Vec::with_capacity(part.vert_cnt),
            uv0: Vec::with_capacity(part.vert_cnt),
            uv1: Vec::with_capacity(part.vert_cnt),
            incident: Vec::with_capacity(part.vert_cnt),
            ..Default::default()
        };
        for vi in 0..part.vert_cnt {
            let vo = v_start + vi * 68;
            let (Some(px), Some(py), Some(pz)) = (read_f32_le(data, vo), read_f32_le(data, vo + 4), read_f32_le(data, vo + 8)) else {
                break;
            };
            let (Some(nx), Some(ny), Some(nz)) = (read_f32_le(data, vo + 12), read_f32_le(data, vo + 16), read_f32_le(data, vo + 20)) else {
                break;
            };
            let (Some(bx), Some(by), Some(bz)) = (read_f32_le(data, vo + 24), read_f32_le(data, vo + 28), read_f32_le(data, vo + 32)) else {
                break;
            };
            let (Some(tx), Some(ty), Some(tz)) = (read_f32_le(data, vo + 36), read_f32_le(data, vo + 40), read_f32_le(data, vo + 44)) else {
                break;
            };
            let (Some(u), Some(v)) = (read_f32_le(data, vo + 48), read_f32_le(data, vo + 52)) else {
                break;
            };
            let gn = normalize3(to_gltf([nx, ny, nz]));
            let gb = normalize3(to_gltf([bx, by, bz]));
            let gt = normalize3(to_gltf([tx, ty, tz]));
            let tw = tangent_handedness(gn, gt, gb);
            prim.positions.push(to_gltf([px, py, pz]).map(|c| c * WU_TO_M));
            prim.normals.push(gn);
            prim.tangents.push([gt[0], gt[1], gt[2], tw]);
            prim.uv0.push([u * u_scale, v * v_scale]);
            prim.uv1.push([0.0, 0.0]);
            prim.incident.push([0.0, 0.0, 0.0]);
            if node_count > 0 {
                let (j, w) = mod2_skin(&data[vo..vo + 68], &part.local_nodes, node_count);
                prim.joints.push(j);
                prim.weights.push(w);
            }
        }

        let v_len = prim.positions.len();
        for k in 0..part.tri_cnt {
            let (Some(a), Some(b), Some(c)) = (
                read_u16_le(data, i_start + k * 2).map(u32::from),
                read_u16_le(data, i_start + (k + 1) * 2).map(u32::from),
                read_u16_le(data, i_start + (k + 2) * 2).map(u32::from),
            ) else {
                break;
            };
            if a == 0xFFFF || b == 0xFFFF || c == 0xFFFF || a == b || b == c || a == c {
                continue;
            }
            if (a as usize) >= v_len || (b as usize) >= v_len || (c as usize) >= v_len {
                continue;
            }
            if k % 2 == 0 {
                prim.indices.extend_from_slice(&[a, c, b]);
            } else {
                prim.indices.extend_from_slice(&[a, b, c]);
            }
        }
        if !prim.indices.is_empty() {
            primitives.push(gltf.primitive(&prim, mat_id));
        }
    }

    if primitives.is_empty() {
        return Ok(None);
    }
    if node_count > 0 {
        gltf.write_skinned(&dir.join("models"), out_stem, primitives, &skeleton, 1.0, &[])?;
    } else {
        gltf.write(&dir.join("models"), out_stem, primitives)?;
    }
    Ok(Some(StagedModel { path: format!("models/{out_stem}.gltf"), skeletal: node_count > 0 }))
}

/// `more`'s vertices and triangles added after `into`'s (the vertex streams
/// a BSP batch fills; its triangles keep their order).
fn append_prim(into: &mut Prim, more: Prim) {
    let base = into.positions.len() as u32;
    into.positions.extend(more.positions);
    into.normals.extend(more.normals);
    into.tangents.extend(more.tangents);
    into.uv0.extend(more.uv0);
    into.uv1.extend(more.uv1);
    into.incident.extend(more.incident);
    into.indices.extend(more.indices.into_iter().map(|i| i + base));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_skin_resolves_local_indices_and_rejects_invalid_influences() {
        let mut vertex = [0; 68];
        vertex[0x3A..0x3C].copy_from_slice(&1i16.to_le_bytes());
        vertex[0x3C..0x40].copy_from_slice(&0.25f32.to_le_bytes());
        vertex[0x40..].copy_from_slice(&0.75f32.to_le_bytes());
        assert_eq!(mod2_skin(&vertex, &[3, 2], 4), ([3, 2, 0, 0], [64, 191, 0, 0]));
        assert_eq!(mod2_skin(&vertex, &[], 4), ([0, 1, 0, 0], [64, 191, 0, 0]));
        assert_eq!(mod2_skin(&vertex, &[3], 4), ([3, 0, 0, 0], [255, 0, 0, 0]));
        vertex[0x38..0x3A].copy_from_slice(&(-1i16).to_le_bytes());
        assert_eq!(mod2_skin(&vertex, &[3, 2], 4), ([2, 0, 0, 0], [255, 0, 0, 0]));
        assert_eq!(mod2_skin(&vertex, &[3, 4], 4), ([0; 4], [255, 0, 0, 0]));
    }

    #[test]
    fn machine_markers_and_attached_loops_share_the_node_rest_pose() {
        // Synthetic CE scenario. Its virtual addresses equal file offsets.
        let mut b = vec![0u8; 0x2000];
        let word = |b: &mut [u8], i: usize, v: u32| b[i..i + 4].copy_from_slice(&v.to_le_bytes());
        let block = |b: &mut [u8], i, count, addr| {
            word(b, i, count);
            word(b, i + 4, addr);
        };
        b[..4].copy_from_slice(b"daeh");
        word(&mut b, 4, 609);
        word(&mut b, 8, 0x2000);
        block(&mut b, 0x10, 0x800, 0x1800);
        b[0x7FC..0x800].copy_from_slice(b"toof");
        word(&mut b, 0x800, 0x828);
        word(&mut b, 0x804, 1);
        word(&mut b, 0x80C, 4);
        b[0x824..0x828].copy_from_slice(b"sgat");
        for (i, (group, addr)) in [(b"rncs", 0xA00), (b"hcam", 0x1000), (b"2dom", 0x1300), (b"dnsl", 0x1800)]
            .into_iter().enumerate()
        {
            let tag = 0x828 + i * 32;
            b[tag..tag + 4].copy_from_slice(group);
            word(&mut b, tag + 12, i as u32 + 1);
            word(&mut b, tag + 20, addr);
        }
        block(&mut b, 0xA00 + 0x294, 1, 0x1900); // machine at z=10
        word(&mut b, 0x1910, 10f32.to_bits());
        block(&mut b, 0xA00 + 0x2A0, 1, 0x1940);
        word(&mut b, 0x194C, 2);
        word(&mut b, 0x1000 + 0x28 + 12, 3);
        block(&mut b, 0x1000 + 0x140, 1, 0x1200);
        b[0x1200..0x1204].copy_from_slice(b"dnsl");
        word(&mut b, 0x120C, 4);
        b[0x1210..0x1213].copy_from_slice(b"tip");
        block(&mut b, 0x1300 + 0xB8, 1, 0x1400); // node at z=4
        b[0x1400..0x1403].copy_from_slice(b"arm");
        word(&mut b, 0x1424, 0xFFFF);
        word(&mut b, 0x1430, 4f32.to_bits());
        let s = std::f32::consts::FRAC_1_SQRT_2;
        word(&mut b, 0x143C, (-s).to_bits());
        word(&mut b, 0x1440, s.to_bits());
        block(&mut b, 0x1300 + 0xAC, 1, 0x1500);
        b[0x1500..0x1503].copy_from_slice(b"tip");
        block(&mut b, 0x1534, 2, 0x1540);
        for (i, z) in [(0x1540, 2f32), (0x1560, 5f32)] {
            word(&mut b, i + 12, z.to_bits());
            word(&mut b, i + 28, 1f32.to_bits());
        }
        let mut map = crate::h1::CacheFile::from_bytes("machine.map".into(), b).unwrap();
        let (joints, nodes) = mod2_skeleton(&map.tag(3).unwrap().1);
        assert_eq!((nodes, joints.len()), (1, 3));
        assert_eq!(joints[0].name, "arm");
        assert_eq!(joints[0].r, [0.0, 0.0, s, s]);
        assert_eq!(joints[1].name, "marker_tip_0");
        assert_eq!(joints[2].name, "marker_tip_1");
        assert_eq!((joints[1].parent, joints[2].parent), (0, 0));
        let emitters = crate::h1::sound::extract_manifest(&map).emitters;
        assert_eq!(emitters.len(), 2);
        assert_eq!(emitters[0].pos, [0.0, 0.0, 16.0]);
        assert_eq!(emitters[1].pos, [0.0, 0.0, 19.0]);
        map.data[0x1210] = 0; // no marker: one loop at the placement
        let bare = crate::h1::sound::extract_manifest(&map).emitters;
        assert_eq!(bare.len(), 1);
        assert_eq!(bare[0].pos, [0.0, 0.0, 10.0]);
    }

    #[test]
    fn a_second_batch_follows_the_first_with_its_indices_moved() {
        let tri = |x: f32| Prim {
            positions: vec![[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            uv0: vec![[0.0, 0.0]; 3],
            uv1: vec![[0.0, 0.0]; 3],
            incident: vec![[0.0, 0.0, 0.0]; 3],
            indices: vec![0, 2, 1],
            ..Default::default()
        };
        let mut a = tri(1.0);
        append_prim(&mut a, tri(2.0));
        assert_eq!(a.positions.len(), 6);
        assert_eq!(a.indices, vec![0, 2, 1, 3, 5, 4]);
        assert_eq!(a.positions[3][0], 2.0);
        assert_eq!(a.uv1.len(), 6);
    }
}
