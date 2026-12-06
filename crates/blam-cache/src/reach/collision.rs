//! MCC Halo: Reach structure BSP collision widened into CE's `ce_pc_v7` layout.
//!
//! Verified on live MCC Reach maps (`20_sword_slayer.map`, `cex_beaver_creek.map`):
//! - `structure_bsp_tag_resources` (`sbsp` resource `[0]`):
//!   - `root + 0x00`: world `collision_bsp` (9 blocks, `0x6C` bytes).
//!   - `root + 0x18`: `instanced_geometry_definitions` (stride `0x144`), each
//!     embedding its own 9-block `collision_bsp` at `def + 0x08`.
//! - `structure_bsp_cache_file_tag_resources` (`sbsp` resource `[1]`):
//!   - `root + 0x48`: `instanced_geometry_instances` (stride `0x9C`: `scale @ 0x00`,
//!     `forward/left/up @ 0x04/+0x10/+0x1C`, `origin @ 0x28`, `def_index: u16 @ 0x34`).
//! - 9-block `collision_bsp` (`0x6C` bytes — Halo 3's 8-block layout plus
//!   `bsp3d_kd_supplements` inserted at `+0x0C` with stride 128 B):
//!   - `+0x00`: `bsp3d_nodes` (8 B)
//!   - `+0x0C`: `bsp3d_kd_supplements` (128 B, skipped on CE widening)
//!   - `+0x18`: `planes` (16 B)
//!   - `+0x24`: `leaves` (8 B)
//!   - `+0x30`: `bsp2d_references` (4 B)
//!   - `+0x3C`: `bsp2d_nodes` (16 B)
//!   - `+0x48`: `surfaces` (12 B)
//!   - `+0x54`: `edges` (12 B)
//!   - `+0x60`: `vertices` (16 B)
//! - `sbsp + 0x58`: `collision_materials` (stride `0x18`: shader TagRef @ `+0x00`,
//!   `global_material_index: i16 @ +0x10`), indexing `matg + 0x48C` (stride `0x1A8`,
//!   name `string_id` at `+0x00`).

use crate::h2::collision::{Collision, TWO_SIDED};
use crate::reach::cache::{f32_at, i16_at, u32_at};
use crate::reach::{Cache, Group, RStruct};
use crate::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct CollisionMaterial {
    pub shader_group: String,
    pub shader_path: String,
    pub global_material: String,
}

#[derive(Debug, Clone, Default)]
pub struct BspCollision {
    pub collision: Collision,
    pub bsp_surfaces: usize,
    pub instances: usize,
    pub instance_surfaces: usize,
    pub materials: Vec<CollisionMaterial>,
    pub world_bounds: ([f32; 3], [f32; 3]),
    pub notes: Vec<String>,
}

pub(crate) fn child24(v: u32) -> i32 {
    if v == 0xFF_FFFF {
        -1
    } else if v & 0x80_0000 != 0 {
        (0x8000_0000 | (v & 0x7F_FFFF)) as i32
    } else {
        v as i32
    }
}

pub(crate) fn signed16(v: i16) -> i32 {
    if v == -1 {
        -1
    } else if v < 0 {
        (0x8000_0000 | (v as u16 & 0x7FFF) as u32) as i32
    } else {
        v as i32
    }
}

pub(crate) fn index16(v: u16) -> i32 {
    if v == u16::MAX {
        -1
    } else {
        v as i32
    }
}

/// Widen raw 9-block Reach / Gen 4 `collision_bsp` table byte slices into a CE
/// `ce_pc_v7` [`Collision`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn decode_collision_tables(
    bsp3d_nodes: &[u8],
    planes: &[u8],
    leaves: &[u8],
    bsp2d_refs: &[u8],
    bsp2d_nodes: &[u8],
    surfaces: &[u8],
    edges: &[u8],
    vertices: &[u8],
) -> Collision {
    let f32_le = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u16_le = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let i16_le = |b: &[u8], o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
    let u32_le = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);

    let mut c = Collision::default();
    for b in bsp3d_nodes.chunks_exact(8) {
        let w = u64::from_le_bytes(b.try_into().unwrap());
        c.bsp3d_nodes.push([
            (w & 0xFFFF) as i32,
            child24(((w >> 16) & 0xFF_FFFF) as u32),
            child24(((w >> 40) & 0xFF_FFFF) as u32),
        ]);
    }
    for b in planes.chunks_exact(16) {
        c.planes.push([f32_le(b, 0), f32_le(b, 4), f32_le(b, 8), f32_le(b, 12)]);
    }
    for b in leaves.chunks_exact(8) {
        let first = u32_le(b, 4);
        let first = if first > i32::MAX as u32 { -1 } else { first as i32 };
        c.leaves.push((u16::from(b[0]), u16_le(b, 2).min(i16::MAX as u16) as i16, first));
    }
    for b in bsp2d_refs.chunks_exact(4) {
        c.bsp2d_references.push([signed16(i16_le(b, 0)), signed16(i16_le(b, 2))]);
    }
    for b in bsp2d_nodes.chunks_exact(16) {
        c.bsp2d_nodes.push((
            [f32_le(b, 0), f32_le(b, 4), f32_le(b, 8)],
            signed16(i16_le(b, 12)),
            signed16(i16_le(b, 14)),
        ));
    }
    for b in surfaces.chunks_exact(12) {
        let p = u16_le(b, 0);
        let plane = u32::from(p & 0x7FFF) | if p & 0x8000 != 0 { 0x8000_0000 } else { 0 };
        let breakable = match i16_le(b, 8) {
            x @ 0..=127 => x as i8,
            _ => -1,
        };
        c.surfaces.push((plane as i32, index16(u16_le(b, 2)), b[10] & 0x0F, breakable, i16_le(b, 4)));
    }
    for b in edges.chunks_exact(12) {
        c.edges.push(std::array::from_fn(|k| index16(u16_le(b, k * 2))));
    }
    for b in vertices.chunks_exact(16) {
        c.vertices.push(([f32_le(b, 0), f32_le(b, 4), f32_le(b, 8)], index16(u16_le(b, 12))));
    }
    c
}

/// Read one Reach 9-block `collision_bsp` (`0x6C` bytes) from resource control data.
pub fn read_bsp_struct(bsp: RStruct<'_>) -> Collision {
    let slice = |off: usize, stride: usize| -> &[u8] {
        let cnt = bsp.u32(off) as usize;
        if cnt == 0 {
            return &[];
        }
        let Some(ptr) = bsp.pointer(off + 4) else {
            return &[];
        };
        let Some(len) = cnt.checked_mul(stride) else {
            return &[];
        };
        ptr.bytes(0, len)
    };
    decode_collision_tables(
        slice(0x00, 8),
        // +0x0C is `bsp3d_kd_supplements` (128 B) — skipped when widening to CE.
        slice(0x18, 16),
        slice(0x24, 8),
        slice(0x30, 4),
        slice(0x3C, 16),
        slice(0x48, 12),
        slice(0x54, 12),
        slice(0x60, 16),
    )
}

/// Widen raw 9-block Reach / Gen 4 wide-index (`large_collision_bsp`, 32-bit
/// indices) table byte slices into a CE `ce_pc_v7` [`Collision`].
///
/// Verified with 0.00-byte remainder on `haloreach/maps/cex_beaver_creek.map`:
/// - `+0x00`: `bsp3d_nodes` (12 B: `plane, back, front: i32`)
/// - `+0x0C`: `bsp3d_kd_supplements` (128 B, skipped)
/// - `+0x18`: `planes` (16 B: `i, j, k, d: f32`)
/// - `+0x24`: `leaves` (8 B: `flags: u8, pad: u8, bsp2d_ref_count: u16, first_bsp2d_ref: u32`)
/// - `+0x30`: `bsp2d_references` (8 B: `plane: i32, node: i32`)
/// - `+0x3C`: `bsp2d_nodes` (20 B: `i, j, d: f32, left: i32, right: i32`)
/// - `+0x48`: `surfaces` (16 B: `plane: i32, first_edge: i32, material: i16, breakable_set: i16, breakable_surf: i16, flags: u8, best_plane: u8`)
/// - `+0x54`: `edges` (24 B: `start, end, forward, reverse, left, right: i32`)
/// - `+0x60`: `vertices` (20 B: `x, y, z: f32, first_edge: i32, sink: i32`)
#[allow(clippy::too_many_arguments)]
pub(crate) fn decode_large_collision_tables(
    bsp3d_nodes: &[u8],
    planes: &[u8],
    leaves: &[u8],
    bsp2d_refs: &[u8],
    bsp2d_nodes: &[u8],
    surfaces: &[u8],
    edges: &[u8],
    vertices: &[u8],
) -> Collision {
    let f32_le = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let i32_le = |b: &[u8], o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u32_le = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u16_le = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let i16_le = |b: &[u8], o: usize| i16::from_le_bytes([b[o], b[o + 1]]);

    let mut c = Collision::default();
    for b in bsp3d_nodes.chunks_exact(12) {
        c.bsp3d_nodes.push([i32_le(b, 0), i32_le(b, 4), i32_le(b, 8)]);
    }
    for b in planes.chunks_exact(16) {
        c.planes.push([f32_le(b, 0), f32_le(b, 4), f32_le(b, 8), f32_le(b, 12)]);
    }
    for b in leaves.chunks_exact(8) {
        let first = u32_le(b, 4);
        let first = if first > i32::MAX as u32 { -1 } else { first as i32 };
        c.leaves.push((u16::from(b[0]), u16_le(b, 2).min(i16::MAX as u16) as i16, first));
    }
    for b in bsp2d_refs.chunks_exact(8) {
        c.bsp2d_references.push([i32_le(b, 0), i32_le(b, 4)]);
    }
    for b in bsp2d_nodes.chunks_exact(20) {
        c.bsp2d_nodes.push(([f32_le(b, 0), f32_le(b, 4), f32_le(b, 8)], i32_le(b, 12), i32_le(b, 16)));
    }
    for b in surfaces.chunks_exact(16) {
        let plane = i32_le(b, 0);
        let first_edge = i32_le(b, 4);
        let material = i16_le(b, 8);
        let breakable = match i16_le(b, 12) {
            x @ 0..=127 => x as i8,
            _ => -1,
        };
        c.surfaces.push((plane, first_edge, b[14] & 0x0F, breakable, material));
    }
    for b in edges.chunks_exact(24) {
        c.edges.push(std::array::from_fn(|k| i32_le(b, k * 4)));
    }
    for b in vertices.chunks_exact(20) {
        c.vertices.push(([f32_le(b, 0), f32_le(b, 4), f32_le(b, 8)], i32_le(b, 12)));
    }
    c
}

/// Read a wide-index (`large_collision_bsp`, 32-bit indices, 9 blocks) from
/// resource control data.
pub fn read_large_bsp_struct(bsp: RStruct<'_>) -> Collision {
    let slice = |off: usize, stride: usize| -> &[u8] {
        let cnt = bsp.u32(off) as usize;
        if cnt == 0 {
            return &[];
        }
        let Some(ptr) = bsp.pointer(off + 4) else {
            return &[];
        };
        let Some(len) = cnt.checked_mul(stride) else {
            return &[];
        };
        ptr.bytes(0, len)
    };
    decode_large_collision_tables(
        slice(0x00, 12),
        slice(0x18, 16),
        slice(0x24, 8),
        slice(0x30, 8),
        slice(0x3C, 20),
        slice(0x48, 16),
        slice(0x54, 24),
        slice(0x60, 20),
    )
}

/// Read the BSP's collision materials (`sbsp + 0x58`, stride `0x18`) with
/// resolved global material names from `matg + 0x48C` (stride `0x1A8`).
pub fn materials(cache: &Cache, sbsp_datum: u32) -> Vec<CollisionMaterial> {
    let Some(so) = cache.map.entry(sbsp_datum).and_then(|e| e.offset) else {
        return Vec::new();
    };
    let global_names: Vec<String> = cache
        .map
        .first(Group::new(b"matg"))
        .and_then(|t| t.offset)
        .map(|mo| {
            let (mc, mp) = cache.map.block(mo + 0x48C, 0x1A8);
            (0..mc)
                .map(|i| {
                    let sid = u32_at(&cache.map.data, mp + i * 0x1A8).unwrap_or(0);
                    cache.map.string(sid).to_string()
                })
                .collect()
        })
        .unwrap_or_default();

    let (cm_c, cm_p) = cache.map.block(so + 0x58, 0x18);
    (0..cm_c)
        .map(|i| {
            let base = cm_p + i * 0x18;
            let tr = cache.map.tagref(base);
            let shader_group = tr.map(|(g, _)| g.name()).unwrap_or_default();
            let shader_path = tr
                .and_then(|(_, d)| cache.map.entry(d))
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let gm_idx = i16_at(&cache.map.data, base + 0x10).unwrap_or(-1);
            let global_material = usize::try_from(gm_idx)
                .ok()
                .and_then(|k| global_names.get(k))
                .cloned()
                .unwrap_or_default();
            CollisionMaterial {
                shader_group,
                shader_path,
                global_material,
            }
        })
        .collect()
}

/// Read the Reach BSP collision plus baked world-space instanced geometry.
pub fn read(cache: &mut Cache, sbsp_datum: u32) -> Result<BspCollision, Error> {
    let sbsp_off = cache
        .map
        .entry(sbsp_datum)
        .and_then(|e| e.offset)
        .ok_or_else(|| Error::Format("Reach `sbsp` tag is unloaded".into()))?;
    let sbsp_res = cache.map.resources_of(sbsp_datum).to_vec();
    let col_ri = cache
        .map
        .resource_of(sbsp_datum, "structure_bsp_tag_resources")
        .or_else(|| sbsp_res.first().copied())
        .ok_or_else(|| Error::Format("Reach `sbsp` owns no collision resource".into()))?;
    let cfr_ri = cache
        .map
        .resource_of(sbsp_datum, "structure_bsp_cache_file_tag_resources")
        .or_else(|| sbsp_res.get(1).copied());

    let mut out = BspCollision {
        materials: materials(cache, sbsp_datum),
        ..Default::default()
    };

    // World bounds (`sbsp + 0xF0`), sanitized against non-finite values.
    let b = |k: usize| {
        f32_at(&cache.map.data, sbsp_off + 0xF0 + k * 4)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    out.world_bounds = ([b(0), b(2), b(4)], [b(1), b(3), b(5)]);

    let col_view = cache.resource(col_ri)?;
    let col_root = col_view
        .root()
        .ok_or_else(|| Error::Format("Reach collision resource has no root".into()))?;
    let bsp_cnt = col_root.u32(0x00) as usize;
    let large_bsp_cnt = col_root.u32(0x0C) as usize;
    if let Some(first_bsp) = col_root.pointer(0x04).filter(|_| bsp_cnt > 0) {
        if bsp_cnt > 1 {
            out.notes.push(format!("{bsp_cnt} collision BSPs; only the first is read"));
        }
        out.collision = read_bsp_struct(first_bsp);
    } else if let Some(first_large) = col_root.pointer(0x10).filter(|_| large_bsp_cnt > 0) {
        // Wide-index (`large_collision_bsp`, 32-bit indices) used on large Reach DLC maps.
        out.collision = read_large_bsp_struct(first_large);
        out.notes.push(format!("read Reach wide-index large_collision_bsp ({large_bsp_cnt} present)"));
    } else {
        out.notes.push("Reach `sbsp` has 0 world collision BSPs; collision comes from instanced geometry".into());
    }
    out.bsp_surfaces = out.collision.surfaces.len();

    // Instanced geometry definitions (`col_root + 0x18`, stride `0x144`, 9-block
    // `collision_bsp` embedded at `def + 0x08`). Cap against remaining slice length.
    let raw_def_cnt = col_root.u32(0x18) as usize;
    let defs: Vec<Collision> = match col_root.pointer(0x1C) {
        Some(arr) => {
            let avail = col_view.area(arr.area).len().saturating_sub(arr.at);
            let def_cnt = raw_def_cnt.min(avail / 0x144);
            (0..def_cnt)
                .filter_map(|i| {
                    let off = i.checked_mul(0x144)?.checked_add(0x08)?;
                    Some(read_bsp_struct(arr.at(off)))
                })
                .collect()
        }
        None => Vec::new(),
    };

    // Instanced geometry placements (`structure_bsp_cache_file_tag_resources` `root + 0x48`, stride `0x9C`).
    if let Some(cfr_ri) = cfr_ri {
        if let Ok(cfr_view) = cache.resource(cfr_ri) {
            if let Some(cfr_root) = cfr_view.root() {
                let raw_inst_cnt = cfr_root.u32(0x48) as usize;
                if let Some(arr) = cfr_root.pointer(0x4C) {
                    let avail = cfr_view.area(arr.area).len().saturating_sub(arr.at);
                    let inst_cnt = raw_inst_cnt.min(avail / 0x9C);
                    let mut missing = 0usize;
                    for i in 0..inst_cnt {
                        let Some(off) = i.checked_mul(0x9C) else { break };
                        let e = arr.at(off);
                        let raw_scale = e.f32(0x00);
                        let scale = if raw_scale.is_finite() && raw_scale != 0.0 {
                            raw_scale
                        } else {
                            1.0
                        };
                        let f = e.vec3(0x04);
                        let l = e.vec3(0x10);
                        let u = e.vec3(0x1C);
                        let p = e.vec3(0x28);
                        let finite_basis = [f, l, u]
                            .iter()
                            .all(|axis| axis.iter().all(|v| v.is_finite()));
                        if !finite_basis || !p.iter().all(|v| v.is_finite()) {
                            continue;
                        }
                        let def_idx = usize::from(e.u16(0x34));
                        let Some(def) = defs.get(def_idx) else {
                            missing += 1;
                            continue;
                        };
                        let world = |v: [f32; 3]| -> [f32; 3] {
                            std::array::from_fn(|k| {
                                p[k] + scale * (v[0] * f[k] + v[1] * l[k] + v[2] * u[k])
                            })
                        };
                        for s in 0..def.surfaces.len() {
                            let pts: Vec<[f32; 3]> = def.polygon(s).into_iter().map(world).collect();
                            let (_, _, flags, _, mat) = def.surfaces[s];
                            out.instance_surfaces +=
                                out.collision.push_standalone(&pts, (flags & 0x0E) | TWO_SIDED, mat);
                        }
                        out.instances += 1;
                    }
                    if missing > 0 {
                        out.notes.push(format!(
                            "{missing} instanced geometry placement(s) reference missing collision definitions"
                        ));
                    }
                }
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_and_large_9_block_collision_tables_widen_cleanly() {
        // Narrow 9-block tables: 1 node (plane 0, back=none, front=leaf 5), 1 plane, 1 vertex (16 B).
        let mut node = [0u8; 8];
        let w: u64 = 7u64 | (0xFF_FFFFu64 << 16) | (0x80_0005u64 << 40);
        node.copy_from_slice(&w.to_le_bytes());
        let mut plane = [0u8; 16];
        plane[8..12].copy_from_slice(&1.0f32.to_le_bytes());
        plane[12..16].copy_from_slice(&2.5f32.to_le_bytes());
        let mut vert = [0u8; 16];
        vert[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        vert[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        vert[8..12].copy_from_slice(&3.0f32.to_le_bytes());
        vert[12..14].copy_from_slice(&42u16.to_le_bytes());
        let c = decode_collision_tables(&node, &plane, &[], &[], &[], &[], &[], &vert);
        assert_eq!(c.bsp3d_nodes, vec![[7, -1, 0x8000_0005u32 as i32]]);
        assert_eq!(c.planes, vec![[0.0, 0.0, 1.0, 2.5]]);
        assert_eq!(c.vertices, vec![([1.0, 2.0, 3.0], 42)]);

        // Wide-index (`large_collision_bsp`): 2 vertices at verified 20-byte stride (`x,y,z,fe,sink`).
        let mut lverts = vec![0u8; 40];
        lverts[0..4].copy_from_slice(&(-10.0f32).to_le_bytes());
        lverts[12..16].copy_from_slice(&3i32.to_le_bytes());
        lverts[20..24].copy_from_slice(&15.0f32.to_le_bytes());
        lverts[32..36].copy_from_slice(&9i32.to_le_bytes());
        let lc = decode_large_collision_tables(&[], &plane, &[], &[], &[], &[], &[], &lverts);
        assert_eq!(lc.vertices, vec![([-10.0, 0.0, 0.0], 3), ([15.0, 0.0, 0.0], 9)]);
    }
}
