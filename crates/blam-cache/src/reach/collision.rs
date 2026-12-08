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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoweredChild {
    Solid,
    Leaf(u32),
    OrigNode(usize),
    NewNode(usize),
}

/// Flatten Reach / Gen 4 `bsp3d_supernodes` (`+0x0C`, 128 bytes each) into
/// standard CE `bsp3d_nodes` rooted at index `0`.
///
/// Reach and Gen 4 `collision_bsp` / `large_collision_bsp` split the top
/// levels of the world into 128-byte kd supernodes (`15` float split planes,
/// `16` tagged 32-bit child cells, and LSB-packed 2-bit axis dimensions at
/// `+0x7C`), leaving `bsp3d_nodes` as a forest of subtrees. Widening only
/// `bsp3d_nodes` leaves `bsp3d_nodes[0]` reaching only a single cell's tiny
/// subtree; lowering the supernode hierarchy into standard `bsp3d_nodes`
/// (with axis-aligned planes appended to `c.planes` so existing plane indices
/// remain valid) restores full BSP surface reachability at root `0`.
pub(crate) fn flatten_supernodes(c: &mut Collision, supernodes: &[u8]) {
    let sn_count = supernodes.len() / 128;
    if sn_count == 0 || c.bsp3d_nodes.is_empty() {
        return;
    }

    let orig_nodes = c.bsp3d_nodes.len();
    let leaves_len = c.leaves.len();
    let mut plane_cache: std::collections::HashMap<(u8, u32), i32> =
        std::collections::HashMap::new();
    let mut new_nodes: Vec<(i32, LoweredChild, LoweredChild)> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn lower_tree(
        supernodes: &[u8],
        sn_count: usize,
        orig_nodes: usize,
        leaves_len: usize,
        sn_idx: usize,
        tree_idx: usize,
        bounds: &mut [(f32, f32); 3],
        on_stack: &mut Vec<usize>,
        planes: &mut Vec<[f32; 4]>,
        plane_cache: &mut std::collections::HashMap<(u8, u32), i32>,
        new_nodes: &mut Vec<(i32, LoweredChild, LoweredChild)>,
    ) -> LoweredChild {
        let s = &supernodes[sn_idx * 128..(sn_idx + 1) * 128];
        if tree_idx >= 15 {
            let cell = tree_idx - 15;
            let o = 60 + cell * 4;
            let w = u32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
            if w == u32::MAX {
                return LoweredChild::Solid;
            }
            let low = (w & 0x3FFF_FFFF) as usize;
            return match w >> 30 {
                0 => {
                    if low >= sn_count || on_stack.contains(&low) {
                        LoweredChild::Solid
                    } else {
                        on_stack.push(low);
                        let res = lower_tree(
                            supernodes,
                            sn_count,
                            orig_nodes,
                            leaves_len,
                            low,
                            0,
                            bounds,
                            on_stack,
                            planes,
                            plane_cache,
                            new_nodes,
                        );
                        on_stack.pop();
                        res
                    }
                }
                1 => {
                    if low < orig_nodes {
                        LoweredChild::OrigNode(low)
                    } else {
                        LoweredChild::Solid
                    }
                }
                2 => {
                    if low < leaves_len {
                        LoweredChild::Leaf(low as u32)
                    } else {
                        LoweredChild::Solid
                    }
                }
                _ => LoweredChild::Solid,
            };
        }

        let dims = u32::from_le_bytes([s[124], s[125], s[126], s[127]]);
        let axis = ((dims >> (2 * tree_idx)) & 3) as usize;
        let po = tree_idx * 4;
        let dist = f32::from_le_bytes([s[po], s[po + 1], s[po + 2], s[po + 3]]);
        if axis >= 3 || !dist.is_finite() {
            return lower_tree(
                supernodes,
                sn_count,
                orig_nodes,
                leaves_len,
                sn_idx,
                2 * tree_idx + 1,
                bounds,
                on_stack,
                planes,
                plane_cache,
                new_nodes,
            );
        }

        let (lo, hi) = bounds[axis];
        if dist <= lo {
            return lower_tree(
                supernodes,
                sn_count,
                orig_nodes,
                leaves_len,
                sn_idx,
                2 * tree_idx + 2,
                bounds,
                on_stack,
                planes,
                plane_cache,
                new_nodes,
            );
        }
        if dist >= hi {
            return lower_tree(
                supernodes,
                sn_count,
                orig_nodes,
                leaves_len,
                sn_idx,
                2 * tree_idx + 1,
                bounds,
                on_stack,
                planes,
                plane_cache,
                new_nodes,
            );
        }

        bounds[axis].1 = dist;
        let back = lower_tree(
            supernodes,
            sn_count,
            orig_nodes,
            leaves_len,
            sn_idx,
            2 * tree_idx + 1,
            bounds,
            on_stack,
            planes,
            plane_cache,
            new_nodes,
        );
        bounds[axis].1 = hi;

        bounds[axis].0 = dist;
        let front = lower_tree(
            supernodes,
            sn_count,
            orig_nodes,
            leaves_len,
            sn_idx,
            2 * tree_idx + 2,
            bounds,
            on_stack,
            planes,
            plane_cache,
            new_nodes,
        );
        bounds[axis].0 = lo;

        if back == front {
            return back;
        }

        let plane_idx = *plane_cache
            .entry((axis as u8, dist.to_bits()))
            .or_insert_with(|| {
                let idx = planes.len() as i32;
                let mut n = [0.0f32; 3];
                n[axis] = 1.0;
                planes.push([n[0], n[1], n[2], dist]);
                idx
            });
        let slot = new_nodes.len();
        new_nodes.push((plane_idx, back, front));
        LoweredChild::NewNode(slot)
    }

    let mut bounds = [(f32::NEG_INFINITY, f32::INFINITY); 3];
    let mut on_stack = vec![0usize];
    let root = lower_tree(
        supernodes,
        sn_count,
        orig_nodes,
        leaves_len,
        0,
        0,
        &mut bounds,
        &mut on_stack,
        &mut c.planes,
        &mut plane_cache,
        &mut new_nodes,
    );

    match root {
        LoweredChild::Solid => {
            c.bsp3d_nodes.clear();
        }
        LoweredChild::OrigNode(0) => {
            debug_assert!(new_nodes.is_empty());
        }
        LoweredChild::Leaf(l) => {
            // Single open/closed leaf root: emit one dummy split node whose both sides go to `l`.
            let p_idx = *plane_cache.entry((0, 0.0f32.to_bits())).or_insert_with(|| {
                let idx = c.planes.len() as i32;
                c.planes.push([1.0, 0.0, 0.0, 0.0]);
                idx
            });
            let lc = (0x8000_0000u32 | l) as i32;
            c.bsp3d_nodes.clear();
            c.bsp3d_nodes.push([p_idx, lc, lc]);
        }
        LoweredChild::OrigNode(n) => {
            let p_idx = *plane_cache.entry((0, 0.0f32.to_bits())).or_insert_with(|| {
                let idx = c.planes.len() as i32;
                c.planes.push([1.0, 0.0, 0.0, 0.0]);
                idx
            });
            for node in &mut c.bsp3d_nodes {
                if node[1] >= 0 {
                    node[1] += 1;
                }
                if node[2] >= 0 {
                    node[2] += 1;
                }
            }
            let target = (n + 1) as i32;
            c.bsp3d_nodes.insert(0, [p_idx, target, target]);
        }
        LoweredChild::NewNode(root_slot) => {
            let prepend = new_nodes.len();
            debug_assert_eq!(root_slot, prepend - 1);
            let resolve = |ch: LoweredChild| -> i32 {
                match ch {
                    LoweredChild::Solid => -1,
                    LoweredChild::Leaf(l) => (0x8000_0000u32 | l) as i32,
                    LoweredChild::OrigNode(n) => (prepend + n) as i32,
                    LoweredChild::NewNode(s) => (prepend - 1 - s) as i32,
                }
            };
            let mut prefix = Vec::with_capacity(prepend);
            for &(plane, back, front) in new_nodes.iter().rev() {
                prefix.push([plane, resolve(back), resolve(front)]);
            }
            for node in &mut c.bsp3d_nodes {
                if node[1] >= 0 {
                    node[1] += prepend as i32;
                }
                if node[2] >= 0 {
                    node[2] += prepend as i32;
                }
            }
            prefix.append(&mut c.bsp3d_nodes);
            c.bsp3d_nodes = prefix;
        }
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
    let mut c = decode_collision_tables(
        slice(0x00, 8),
        slice(0x18, 16),
        slice(0x24, 8),
        slice(0x30, 4),
        slice(0x3C, 16),
        slice(0x48, 12),
        slice(0x54, 12),
        slice(0x60, 16),
    );
    flatten_supernodes(&mut c, slice(0x0C, 128));
    c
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
    let mut c = decode_large_collision_tables(
        slice(0x00, 12),
        slice(0x18, 16),
        slice(0x24, 8),
        slice(0x30, 8),
        slice(0x3C, 20),
        slice(0x48, 16),
        slice(0x54, 24),
        slice(0x60, 20),
    );
    flatten_supernodes(&mut c, slice(0x0C, 128));
    c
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

    fn classify_point(c: &Collision, p: [f32; 3]) -> Option<usize> {
        let mut cur = 0i32;
        for _ in 0..4096 {
            if cur == -1 {
                return None;
            }
            if cur < 0 {
                return Some((cur as u32 & 0x7FFF_FFFF) as usize);
            }
            let &[plane, back, front] = c.bsp3d_nodes.get(cur as usize)?;
            let pl = c.planes.get((plane as u32 & 0x7FFF_FFFF) as usize)?;
            let mut d = pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2] - pl[3];
            if (plane as u32) & 0x8000_0000 != 0 {
                d = -d;
            }
            cur = if d >= 0.0 { front } else { back };
        }
        None
    }

    fn reachable_surfaces_from_root(c: &Collision) -> std::collections::BTreeSet<usize> {
        let mut out = std::collections::BTreeSet::new();
        if c.bsp3d_nodes.is_empty() {
            return out;
        }
        let mut seen_nodes = std::collections::BTreeSet::new();
        let mut seen_leaves = std::collections::BTreeSet::new();
        let mut work = vec![0i32];
        while let Some(k) = work.pop() {
            if k == -1 {
                continue;
            }
            if k < 0 {
                let li = (k as u32 & 0x7FFF_FFFF) as usize;
                if !seen_leaves.insert(li) {
                    continue;
                }
                if let Some(&(_, cnt, first)) = c.leaves.get(li) {
                    for ri in 0..cnt.max(0) as usize {
                        let Some(r) = c.bsp2d_references.get(first.max(0) as usize + ri) else {
                            continue;
                        };
                        let mut s2 = vec![r[1]];
                        while let Some(n2) = s2.pop() {
                            if n2 == -1 {
                                continue;
                            }
                            if n2 < 0 {
                                out.insert((n2 as u32 & 0x7FFF_FFFF) as usize);
                            } else if let Some(&(_, l, r2)) = c.bsp2d_nodes.get(n2 as usize) {
                                s2.push(l);
                                s2.push(r2);
                            }
                        }
                    }
                }
            } else if seen_nodes.insert(k as usize) {
                if let Some(&[_, back, front]) = c.bsp3d_nodes.get(k as usize) {
                    work.push(back);
                    work.push(front);
                }
            }
        }
        out
    }

    #[test]
    fn flatten_supernodes_preserves_multi_supernode_forest_and_point_classification() {
        // Two leaves (`0`, `1`) behind disjoint bsp3d subtrees (`0`, `1`) plus solid (`-1`).
        let mut c = Collision::default();
        c.planes.push([0.0, 0.0, 1.0, 0.0]);
        c.leaves = vec![(0, 0, -1), (0, 0, -1)];
        // Original subtree 0 -> leaf 0; original subtree 1 -> leaf 1.
        c.bsp3d_nodes = vec![
            [0, -1, (0x8000_0000u32 | 0) as i32],
            [0, -1, (0x8000_0000u32 | 1) as i32],
        ];

        // Supernode 0 splits x at 10.0 on node 0 (`axis = 0`), degenerates lower nodes to x=10,
        // routing all x < 10 to subtree 0 and all x >= 10 to supernode 1.
        // Supernode 1 splits y at 5.0 on node 0 (`axis = 1`): y < 5 -> solid, y >= 5 -> leaf 1 directly.
        let mut sn = vec![0u8; 256];
        let write_u32 = |buf: &mut [u8], o: usize, v: u32| buf[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let write_f32 = |buf: &mut [u8], o: usize, v: f32| write_u32(buf, o, v.to_bits());

        // Supernode 0: all 15 split distances = 10.0 on axis 0 (dims = 0).
        for i in 0..15 {
            write_f32(&mut sn[0..128], i * 4, 10.0);
        }
        write_u32(&mut sn[0..128], 60, 0x4000_0000); // all x < 10 -> OrigNode(0)
        write_u32(&mut sn[0..128], 60 + 15 * 4, 1); // all x >= 10 -> Supernode 1

        // Supernode 1: node 0 splits on y = 5.0 (axis 1 -> bit 0..1 = 1); rest repeat y = 5.0 (axis 1).
        let mut dims1 = 0u32;
        for i in 0..15 {
            write_f32(&mut sn[128..256], i * 4, 5.0);
            dims1 |= 1u32 << (2 * i);
        }
        write_u32(&mut sn[128..256], 124, dims1);
        write_u32(&mut sn[128..256], 60, u32::MAX); // x >= 10, y < 5 -> solid
        write_u32(&mut sn[128..256], 60 + 15 * 4, 0x8000_0001); // x >= 10, y >= 5 -> leaf 1 directly

        flatten_supernodes(&mut c, &sn);
        // x < 10, z >= 0 -> leaf 0; x < 10, z < 0 -> solid
        assert_eq!(classify_point(&c, [5.0, 0.0, 1.0]), Some(0));
        assert_eq!(classify_point(&c, [5.0, 0.0, -1.0]), None);
        // x >= 10, y < 5 -> solid; x >= 10, y >= 5 -> leaf 1
        assert_eq!(classify_point(&c, [15.0, 2.0, 1.0]), None);
        assert_eq!(classify_point(&c, [15.0, 6.0, -2.0]), Some(1));
    }

    #[test]
    fn optional_live_supernode_flatten_reaches_full_bsp() {
        let mcc = std::env::var_os("MCC_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection",
                )
            });
        for (rel, is_h4) in [
            ("haloreach/maps/20_sword_slayer.map", false),
            ("haloreach/maps/cex_beaver_creek.map", false),
            ("halo4/maps/z11_valhalla.map", true),
        ] {
            let p = mcc.join(rel);
            if !p.is_file() {
                continue;
            }
            let (col, base_surfs) = if !is_h4 {
                let mut cache = Cache::open(&p, None).unwrap();
                let sbsp = cache.map.first(Group::new(b"sbsp")).unwrap().datum;
                let ri = cache.map.resource_of(sbsp, "structure_bsp_tag_resources").unwrap();
                let view = cache.resource(ri).unwrap();
                let root = view.root().unwrap();
                let c = if let Some(s) = root.pointer(0x04).filter(|_| root.u32(0x00) > 0) {
                    read_bsp_struct(s)
                } else {
                    read_large_bsp_struct(root.pointer(0x10).unwrap())
                };
                let n = c.surfaces.len();
                (c, n)
            } else {
                let mut cache = crate::h4::Cache::open(&p, None).unwrap();
                let sbsp = cache.map.tags_of(Group::new(b"sbsp")).next().unwrap().datum;
                let geom = crate::h4::geometry::read_bsp(&mut cache, sbsp, None).unwrap();
                let bc = crate::h4::collision::read(&mut cache, sbsp, &geom).unwrap();
                (bc.collision, bc.bsp_surfaces)
            };
            let reached = reachable_surfaces_from_root(&col);
            assert!(
                reached.len() >= base_surfs.saturating_sub(8),
                "{rel}: root only reaches {} / {base_surfs} base surfaces (planes={}, nodes={})",
                reached.len(),
                col.planes.len(),
                col.bsp3d_nodes.len(),
            );
            if !is_h4 {
                assert!(
                    col.planes.len() <= 0xFFFF,
                    "{rel}: base BSP planes {} overflow 16-bit table",
                    col.planes.len()
                );
            }
        }
    }
}
