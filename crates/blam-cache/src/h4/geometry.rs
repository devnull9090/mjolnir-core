//! Gen 4 (`Halo 4 MCC` and `H2A MP / groundhog`) render geometry decoder.
//!
//! Binary-proven from `halo4.dll` (`FUN_180397104`, `D3D11_INPUT_ELEMENT_DESC`
//! table at `0x180d60590`) and `groundhog.dll` (`FUN_180397684`, table at
//! `0x180d62d40`), verified on live `z11_valhalla.map` and `ca_lockout.map`:
//! - `render_geometry` sits at `Lbsp + 0x13C` (`meshes @ +0x140`, `bounds @ +0x158`)
//!   and `mode + 0x64` (`meshes @ +0x68`, `bounds @ +0x80`, `res_handle @ +0xF8`):
//!   - `meshes` block: stride `0x70` (112 B):
//!     - `+0x00`: `parts` block, stride `0x18` (24 B): `material: i16 @ +0x00`,
//!       `first: u32 @ +0x04`, `count: u32 @ +0x08`, `part_type: u8 @ +0x10`.
//!     - `+0x18`: `vbs: [i16; 9]` (`vb0 @ +0x18`, `vb1 @ +0x1A`), `+0x2A`: `ib: i16`,
//!       `+0x30`: `rigid_node: u8`, `+0x31`: `vertex_type: u8`, `+0x34`: `index_type: u8`.
//!   - `compression_bounds` block: stride `0x34` (52 B), identical to Reach.
//! - `sbsp + 0x154`: clusters (stride `0x80`, `mesh_index: u16 @ +0x34`).
//! - `sbsp + 0x160`: render materials (stride `0x2C`, `mat ` TagRef @ `+0x00`).
//! - `structure_bsp_cache_file_tag_resources` (`sbsp` resource `[1]`):
//!   `root + 0x30` -> `Area::Primary` instanced geometry placements, stride `0x94` (148 B):
//!   `scale @ +0x00`, `forward/left/up @ +0x04/+0x10/+0x1C`, `origin @ +0x28`,
//!   `def_index: u16 @ +0x34`, `mesh_index: u16 @ +0x3C`.

use std::collections::BTreeMap;

use crate::h2::render::GltfJoint;
use crate::h4::cache::{f32_at, i16_at, u16_at, u32_at};
use crate::h4::{Area, Cache, CacheFile, Group};
use crate::reach::geometry::{decode_vertex_buffer, Bounds, Instance, Mesh, ModelGeometry, Part};
use crate::Error;

pub struct BspGeometry {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Option<u32>>,
    pub clusters: Vec<usize>,
    pub instances: Vec<Instance>,
    pub notes: Vec<String>,
}

fn f32_le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u16_le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn unorm16(b: &[u8], o: usize) -> f32 {
    f32::from(u16_le(b, o)) / 65535.0
}

fn clean_f(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn read_bounds(map: &CacheFile, bounds_block_off: usize) -> Vec<Bounds> {
    let Some((bc, bp)) = map.block_checked(bounds_block_off, 0x34) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(bc);
    for i in 0..bc {
        let o = bp + i * 0x34;
        let f = |k: usize| f32_at(&map.data, o + 4 + k * 4).unwrap_or(0.0);
        out.push(Bounds {
            position: [[f(0), f(1)], [f(2), f(3)], [f(4), f(5)]],
            uv: [[f(6), f(7)], [f(8), f(9)]],
        });
    }
    out
}

#[derive(Clone, Copy)]
struct VbMeta {
    count: usize,
    decl: i16,
    stride: usize,
    data_ref_off: usize,
}

#[derive(Clone, Copy)]
struct IbMeta {
    prim_type: u8,
    flags: u32,
    data_ref_off: usize,
}

/// Decode all meshes inside a Gen 4 `render_geometry` struct (`meshes_off`,
/// `bounds_off`) backed by `zone` resource `rg_res`.
pub fn read_meshes(
    cache: &mut Cache,
    meshes_block_off: usize,
    bounds_block_off: usize,
    rg_res: usize,
    notes: &mut Vec<String>,
) -> Result<Vec<Mesh>, Error> {
    // 1. Collect VB/IB metadata from control data once (zero page I/O).
    let (vb_metas, ib_metas) = {
        let meta = cache.resource_meta(rg_res)?;
        let ro = meta
            .root_offset()
            .ok_or_else(|| Error::Format(format!("Gen 4 geometry resource {rg_res} has no root")))?;
        let mut vbs = Vec::new();
        if let Some(arr) = meta.fixup_at(ro + 0x1C).filter(|l| l.area == Area::Control) {
            let max_cnt = meta.control.len().saturating_sub(arr.offset) / 12;
            let cnt = (meta.u32(ro + 0x18).unwrap_or(0) as usize).min(max_cnt);
            vbs.reserve(cnt);
            for i in 0..cnt {
                let item = arr
                    .offset
                    .checked_add(i * 12)
                    .and_then(|o| meta.fixup_at(o))
                    .filter(|def| def.area == Area::Control)
                    .and_then(|def| {
                        let count = meta.u32(def.offset)? as usize;
                        let decl = meta.u16(def.offset.checked_add(4)?)? as i16;
                        let stride = usize::try_from(meta.u16(def.offset.checked_add(6)?)? as i16).ok()?;
                        Some(VbMeta {
                            count,
                            decl,
                            stride,
                            data_ref_off: def.offset.checked_add(8)?,
                        })
                    });
                vbs.push(item);
            }
        }
        let mut ibs = Vec::new();
        if let Some(arr) = meta.fixup_at(ro + 0x28).filter(|l| l.area == Area::Control) {
            let max_cnt = meta.control.len().saturating_sub(arr.offset) / 12;
            let cnt = (meta.u32(ro + 0x24).unwrap_or(0) as usize).min(max_cnt);
            ibs.reserve(cnt);
            for i in 0..cnt {
                let item = arr
                    .offset
                    .checked_add(i * 12)
                    .and_then(|o| meta.fixup_at(o))
                    .filter(|def| def.area == Area::Control)
                    .and_then(|def| {
                        let prim_type = (meta.u32(def.offset)? & 0xFF) as u8;
                        let flags = meta.u32(def.offset.checked_add(4)?).unwrap_or(0);
                        Some(IbMeta {
                            prim_type,
                            flags,
                            data_ref_off: def.offset.checked_add(8)?,
                        })
                    });
                ibs.push(item);
            }
        }
        (vbs, ibs)
    };

    // 2. Parse mesh descriptors from tag data before inflating pages.
    let bounds = read_bounds(&cache.map, bounds_block_off);
    let Some((mc, mp)) = cache.map.block_checked(meshes_block_off, 0x70) else {
        return Ok(Vec::new());
    };

    struct RawMeshDesc {
        parts: Vec<Part>,
        vb0: i16,
        vb1: i16,
        ib: i16,
        node: u8,
        vertex_type: u8,
        index_type: u8,
    }

    let mut descs = Vec::with_capacity(mc);
    for i in 0..mc {
        let m = mp + i * 0x70;
        let parts = if let Some((pc, pp)) = cache.map.block_checked(m, 0x18) {
            (0..pc)
                .map(|pi| {
                    let p = pp + pi * 0x18;
                    Part {
                        material: i16_at(&cache.map.data, p).unwrap_or(-1),
                        first: u32_at(&cache.map.data, p + 4).unwrap_or(0) as usize,
                        count: u32_at(&cache.map.data, p + 8).unwrap_or(0) as usize,
                        kind: cache.map.data.get(p + 0x10).copied().unwrap_or(0),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let vb0 = i16_at(&cache.map.data, m + 0x18).unwrap_or(-1);
        let vb1 = i16_at(&cache.map.data, m + 0x1A).unwrap_or(-1);
        // Gen 4 reserves 9 VB i16 slots (`+0x18..+0x2A`) and places the primary IB at `+0x2A`.
        let ib = i16_at(&cache.map.data, m + 0x2A).unwrap_or(-1);
        let node = cache.map.data.get(m + 0x30).copied().unwrap_or(255);
        let vertex_type = cache.map.data.get(m + 0x31).copied().unwrap_or(0);
        let index_type = cache.map.data.get(m + 0x34).copied().unwrap_or(3);
        descs.push(RawMeshDesc {
            parts,
            vb0,
            vb1,
            ib,
            node,
            vertex_type,
            index_type,
        });
    }

    // 3. Cache decoded VB/IB reads in case multiple meshes share buffers.
    let mut vb_cache: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut ib_cache: BTreeMap<usize, (u8, Vec<u32>)> = BTreeMap::new();

    let mut out = Vec::with_capacity(descs.len());
    for (i, d) in descs.into_iter().enumerate() {
        let mut mesh = Mesh {
            parts: d.parts,
            index_type: d.index_type,
            vertex_type: d.vertex_type,
            node: d.node,
            ..Mesh::default()
        };
        if mesh.parts.is_empty() && d.vb0 < 0 {
            out.push(mesh);
            continue;
        }
        if let Ok(vb_idx) = usize::try_from(d.vb0) {
            if let Some(Some(vm)) = vb_metas.get(vb_idx).copied() {
                if !vb_cache.contains_key(&vb_idx) {
                    if let Ok(Some(bytes)) = cache.read_resource_data(rg_res, vm.data_ref_off) {
                        vb_cache.insert(vb_idx, bytes);
                    }
                }
                if let Some(bytes) = vb_cache.get(&vb_idx) {
                    let b_idx = if bounds.len() == 1 { 0 } else { i };
                    let b = bounds.get(b_idx).copied();
                    match decode_vertex_buffer(vm.decl, vm.stride, vm.count, bytes, b) {
                        Ok((verts, lm, skin)) => {
                            mesh.declaration = (vm.decl, vm.stride);
                            mesh.vertices = verts;
                            mesh.lightmap_uv = lm;
                            mesh.skin = skin;
                        }
                        Err(e) => notes.push(format!("Gen4 mesh {i}: {e}")),
                    }
                }
            }
        }
        if mesh.lightmap_uv.is_empty() {
            if let Ok(vb1_idx) = usize::try_from(d.vb1) {
                if let Some(Some(vm)) = vb_metas.get(vb1_idx).copied() {
                    if vm.decl == 4 && vm.stride >= 4 && vm.count == mesh.vertices.len() {
                        if !vb_cache.contains_key(&vb1_idx) {
                            if let Ok(Some(bytes)) = cache.read_resource_data(rg_res, vm.data_ref_off) {
                                vb_cache.insert(vb1_idx, bytes);
                            }
                        }
                        if let Some(bytes) = vb_cache.get(&vb1_idx) {
                            mesh.lightmap_uv = bytes
                                .chunks_exact(vm.stride)
                                .take(vm.count)
                                .map(|v| [unorm16(v, 0), unorm16(v, 2)])
                                .collect();
                        }
                    }
                }
            }
        }
        if let Ok(ib_idx) = usize::try_from(d.ib) {
            if !ib_cache.contains_key(&ib_idx) {
                if let Some(Some(im)) = ib_metas.get(ib_idx).copied() {
                    if let Ok(Some(bytes)) = cache.read_resource_data(rg_res, im.data_ref_off) {
                        let indices: Vec<u32> = if (im.flags & 1) != 0 {
                            bytes
                                .chunks_exact(4)
                                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                                .collect()
                        } else {
                            bytes
                                .chunks_exact(2)
                                .map(|c| u32::from(u16::from_le_bytes([c[0], c[1]])))
                                .collect()
                        };
                        ib_cache.insert(ib_idx, (im.prim_type, indices));
                    }
                }
            }
            if let Some((pt, indices)) = ib_cache.get(&ib_idx) {
                if *pt != 0 {
                    mesh.index_type = *pt;
                }
                mesh.indices = indices.clone();
            }
        } else if mesh.indices.is_empty() && mesh.vertices.len() >= 3 && !mesh.parts.is_empty() {
            // Unindexed decorator triangle strips (`ib = -1`, `decl = 24`): filter strip
            // restart joins by vertex position equality and emit a triangle list (`index_type = 3`).
            let mut list_indices = Vec::new();
            for part in &mut mesh.parts {
                let start = part.first.min(mesh.vertices.len());
                let end = start.saturating_add(part.count).min(mesh.vertices.len());
                let out_first = list_indices.len();
                for k in start..end.saturating_sub(2) {
                    let i0 = k as u32;
                    let i1 = (k + 1) as u32;
                    let i2 = (k + 2) as u32;
                    let p0 = mesh.vertices[k].position;
                    let p1 = mesh.vertices[k + 1].position;
                    let p2 = mesh.vertices[k + 2].position;
                    if p0 == p1 || p1 == p2 || p0 == p2 {
                        continue;
                    }
                    if (k - start) % 2 == 0 {
                        list_indices.extend_from_slice(&[i0, i1, i2]);
                    } else {
                        list_indices.extend_from_slice(&[i0, i2, i1]);
                    }
                }
                part.first = out_first;
                part.count = list_indices.len() - out_first;
            }
            mesh.index_type = 3;
            mesh.indices = list_indices;
        }
        out.push(mesh);
    }
    Ok(out)
}

/// Find the matching `Lbsp` tag for `sbsp_datum` (by matching tag path, or the
/// first `Lbsp` holding a render-geometry resource).
pub fn find_lbsp(map: &CacheFile, sbsp_datum: u32) -> Option<u32> {
    let sbsp_name = map.tag_name(sbsp_datum);
    map.tags_of(Group::new(b"Lbsp"))
        .find(|t| t.offset.is_some() && t.name == sbsp_name && !map.resources_of(t.datum).is_empty())
        .or_else(|| {
            map.tags_of(Group::new(b"Lbsp"))
                .find(|t| t.offset.is_some() && !map.resources_of(t.datum).is_empty())
        })
        .map(|t| t.datum)
}

/// Read the active Gen 4 structure BSP's render geometry (clusters, instances,
/// materials, meshes).
pub fn read_bsp(
    cache: &mut Cache,
    sbsp_datum: u32,
    lbsp_datum: Option<u32>,
) -> Result<BspGeometry, Error> {
    let lbsp_datum = lbsp_datum
        .or_else(|| find_lbsp(&cache.map, sbsp_datum))
        .ok_or_else(|| Error::Format("Gen 4 map has no `Lbsp` with render geometry".into()))?;
    let lbsp_off = cache
        .map
        .tag_offset(lbsp_datum)
        .ok_or_else(|| Error::Format("Gen 4 `Lbsp` tag is unloaded".into()))?;
    let rg_res = cache
        .map
        .resources_of(lbsp_datum)
        .iter()
        .copied()
        .max_by_key(|&r| cache.map.resources.get(r).map(|x| x.control_size).unwrap_or(0))
        .ok_or_else(|| Error::Format("Gen 4 `Lbsp` has no geometry resource".into()))?;

    let mut notes = Vec::new();
    let meshes = read_meshes(cache, lbsp_off + 0x140, lbsp_off + 0x158, rg_res, &mut notes)?;

    let sbsp_off = cache
        .map
        .tag_offset(sbsp_datum)
        .ok_or_else(|| Error::Format("Gen 4 `sbsp` tag is unloaded".into()))?;

    // Render materials (`sbsp + 0x160`, stride `0x2C`, `mat ` TagRef @ `+0x00`).
    let materials: Vec<Option<u32>> = cache
        .map
        .block_checked(sbsp_off + 0x160, 0x2C)
        .map(|(mc, mp)| {
            (0..mc)
                .map(|i| cache.map.tagref(mp + i * 0x2C).map(|(_, d)| d))
                .collect()
        })
        .unwrap_or_default();

    // Clusters (`sbsp + 0x154`, stride `0x80`, `mesh_index: u16 @ +0x34`).
    let clusters: Vec<usize> = cache
        .map
        .block_checked(sbsp_off + 0x154, 0x80)
        .map(|(cc, cp)| {
            (0..cc)
                .filter_map(|i| u16_at(&cache.map.data, cp + i * 0x80 + 0x34).map(usize::from))
                .collect()
        })
        .unwrap_or_default();

    // Instanced geometry placements (`sbsp` `structure_bsp_cache_file_tag_resources` `root + 0x30` in `Area::Primary`, stride `0x94`).
    let mut instances = Vec::new();
    let cfr_ri = cache
        .map
        .resource_of(sbsp_datum, "structure_bsp_cache_file_tag_resources")
        .or_else(|| cache.map.resources_of(sbsp_datum).get(1).copied());
    if let Some(cfr_ri) = cfr_ri {
        let maybe_loc = cache.resource_meta(cfr_ri).ok().and_then(|m| {
            let ro = m.root_offset()?;
            let cnt = m.u32(ro + 0x30)? as usize;
            let loc = m.fixup_at(ro + 0x34)?;
            Some((cnt, loc))
        });
        if let Some((cnt, loc)) = maybe_loc {
            if let Some(byte_len) = cnt.checked_mul(0x94) {
                if let Ok(bytes) = cache.read_location(cfr_ri, loc, byte_len) {
                    instances.reserve(cnt);
                    for i in 0..cnt {
                        let b = i * 0x94;
                        if b + 0x40 > bytes.len() {
                            break;
                        }
                        let raw_scale = f32_le(&bytes, b);
                        let scale = if raw_scale.is_finite() && raw_scale != 0.0 {
                            raw_scale
                        } else {
                            1.0
                        };
                        let f = [f32_le(&bytes, b + 0x04), f32_le(&bytes, b + 0x08), f32_le(&bytes, b + 0x0C)];
                        let l = [f32_le(&bytes, b + 0x10), f32_le(&bytes, b + 0x14), f32_le(&bytes, b + 0x18)];
                        let u = [f32_le(&bytes, b + 0x1C), f32_le(&bytes, b + 0x20), f32_le(&bytes, b + 0x24)];
                        let origin = [f32_le(&bytes, b + 0x28), f32_le(&bytes, b + 0x2C), f32_le(&bytes, b + 0x30)];
                        let def_index = usize::from(u16_le(&bytes, b + 0x34));
                        let mesh = usize::from(u16_le(&bytes, b + 0x3C));
                        let finite_basis = [f, l, u]
                            .iter()
                            .all(|axis| axis.iter().all(|v| v.is_finite()));
                        if finite_basis && origin.iter().all(|v| v.is_finite()) && mesh < meshes.len() {
                            instances.push(Instance {
                                scale,
                                axes: [f, l, u],
                                origin,
                                def_index,
                                mesh,
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(BspGeometry {
        meshes,
        materials,
        clusters,
        instances,
        notes,
    })
}

fn quat_to_mat3(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = crate::h2::door::norm(q);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)],
        [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)],
        [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)],
    ]
}

fn mul_mat3(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])
    })
}

fn mul_mat3_vec(a: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| a[r][0] * v[0] + a[r][1] * v[1] + a[r][2] * v[2])
}

/// Read a Gen 4 `mode` render model (`regions @ +0x0C`, `nodes @ +0x30`,
/// `materials @ +0x48`, `render_geometry @ +0x64` -> `meshes @ +0x68`, `bounds @ +0x80`).
pub fn read_model(cache: &mut Cache, mode_datum: u32) -> Result<ModelGeometry, Error> {
    let mode_off = cache
        .map
        .entry(mode_datum)
        .filter(|e| e.group == Group::new(b"mode"))
        .and_then(|e| e.offset)
        .ok_or_else(|| Error::Format(format!("Gen 4 mode {mode_datum:#x} not loaded")))?;
    let rg_res = u32_at(&cache.map.data, mode_off + 0xF8)
        .filter(|&h| h != u32::MAX && h != 0)
        .map(|h| (h & 0xFFFF) as usize)
        .filter(|&ri| ri < cache.map.resources.len())
        .or_else(|| cache.map.resources_of(mode_datum).first().copied())
        .ok_or_else(|| Error::Format(format!("Gen 4 mode {mode_datum:#x} has no geometry resource")))?;

    let mut notes = Vec::new();
    let meshes = read_meshes(cache, mode_off + 0x68, mode_off + 0x80, rg_res, &mut notes)?;

    let materials: Vec<Option<u32>> = cache
        .map
        .block_checked(mode_off + 0x48, 0x2C)
        .map(|(mc, mp)| {
            (0..mc)
                .map(|i| cache.map.tagref(mp + i * 0x2C).map(|(_, d)| d))
                .collect()
        })
        .unwrap_or_default();

    let mut default_meshes = Vec::new();
    if let Some((rc, rp)) = cache.map.block_checked(mode_off + 0x0C, 0x10) {
        for i in 0..rc {
            let Some((pc, pp)) = cache.map.block_checked(rp + i * 0x10 + 4, 0x18) else {
                continue;
            };
            if pc == 0 {
                continue;
            }
            let first = i16_at(&cache.map.data, pp + 4).unwrap_or(-1);
            let count = i16_at(&cache.map.data, pp + 6).unwrap_or(0);
            if first >= 0 && count > 0 {
                for k in 0..count as usize {
                    let mi = first as usize + k;
                    if mi < meshes.len() && !default_meshes.contains(&mi) {
                        default_meshes.push(mi);
                    }
                }
            }
        }
    }
    if default_meshes.is_empty() {
        default_meshes = (0..meshes.len()).collect();
    }

    let mut joints = Vec::new();
    let mut node_poses: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::new();
    if let Some((nc, np)) = cache.map.block_checked(mode_off + 0x30, 0x60) {
        joints.reserve(nc);
        node_poses.reserve(nc);
        for i in 0..nc {
            let o = np + i * 0x60;
            let name = cache
                .map
                .string_id(u32_at(&cache.map.data, o).unwrap_or(0))
                .unwrap_or_default();
            let parent = i16_at(&cache.map.data, o + 4).unwrap_or(-1);
            let t = [
                clean_f(f32_at(&cache.map.data, o + 12).unwrap_or(0.0)),
                clean_f(f32_at(&cache.map.data, o + 16).unwrap_or(0.0)),
                clean_f(f32_at(&cache.map.data, o + 20).unwrap_or(0.0)),
            ];
            let q = [
                clean_f(f32_at(&cache.map.data, o + 24).unwrap_or(0.0)),
                clean_f(f32_at(&cache.map.data, o + 28).unwrap_or(0.0)),
                clean_f(f32_at(&cache.map.data, o + 32).unwrap_or(0.0)),
                clean_f(f32_at(&cache.map.data, o + 36).unwrap_or(1.0)),
            ];
            let r_local = quat_to_mat3(q);
            let (r_world, t_world) = if parent >= 0 && (parent as usize) < node_poses.len() {
                let (pr, pt) = node_poses[parent as usize];
                let rt = mul_mat3_vec(pr, t);
                (mul_mat3(pr, r_local), [pt[0] + rt[0], pt[1] + rt[1], pt[2] + rt[2]])
            } else {
                (r_local, t)
            };
            node_poses.push((r_world, t_world));
            joints.push(GltfJoint {
                name: if name.is_empty() { format!("node_{i}") } else { name },
                parent,
                t,
                r: crate::h2::door::norm(q),
            });
        }
    }

    Ok(ModelGeometry {
        meshes,
        default_meshes,
        materials,
        joints,
        node_poses,
        notes,
    })
}
