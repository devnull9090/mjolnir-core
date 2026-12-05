//! The structure BSP's collision, widened into the CE element layout the
//! staging carries (the same [`Collision`] the Halo 2 stager writes).
//!
//! Measured on the installed MCC maps (guardian first, then every other map
//! through `examples/h3_collision`). The collision is not in the `sbsp` tag:
//! it is the tag's resource of type `structure_bsp_tag_resources`, whose
//! control data holds the block headers and whose tables sit in the
//! resource's primary page.
//!
//! Resource root (0x30 bytes, four blocks):
//!
//! | offset | block |
//! |---|---|
//! | +0x00 | collision BSPs, 0x60 each (one on every map seen) |
//! | +0x0C | a second kind of collision BSP, empty on every map seen (taken to be the wide-index form; refused when it is the only one) |
//! | +0x18 | instanced geometry definitions, 0xC4 each |
//! | +0x24 | empty |
//!
//! A collision BSP is eight blocks, 12 bytes apart, in Halo 2's order. The
//! element sizes are the distances between consecutive tables in the page:
//!
//! | table | bytes | fields |
//! |---|---|---|
//! | bsp3d nodes | 8 | u16 plane, u24 back, u24 front (0xFFFFFF none, bit 23 leaf) |
//! | planes | 16 | f32 i, j, k, d |
//! | leaves | 8 | u8 flags, u8, u16 2D reference count, u32 first 2D reference |
//! | bsp2d references | 4 | i16 plane (sign = flipped), i16 node (sign = surface) |
//! | bsp2d nodes | 16 | f32 i, j, d, i16 left, i16 right (sign = surface) |
//! | surfaces | 12 | u16 plane (0x8000 = flipped), u16 first edge, i16 material, i16, i16 breakable surface, u8 flags, u8 |
//! | edges | 12 | u16 start, end, forward, reverse, left, right |
//! | vertices | 16 | f32 x, y, z, u16 first edge, u16 pad |
//!
//! Only the leaves and surfaces differ from Halo 2 (4 and 8 bytes there).
//! The surface flag bits are taken to be Halo 2's (two sided, invisible,
//! climbable, breakable in bits 0-3): not checked against the game.
//!
//! On all 26 scenario maps every index is in range and every polygon closes.
//! Polygons lie within 6e-4 wu of their planes, except a few of the last
//! BSP surfaces on three maps (1 on sandbox, 18 on s3d_edge, 8 on
//! s3d_waterfall), which are far off theirs in the file itself and are kept
//! as stored.
//!
//! An instanced geometry definition (0xC4): u32 checksum, bounding sphere
//! (centre, radius), then its own collision BSP at +0x14 in the layout
//! above. The placements are in the tag:
//!
//! | sbsp offset | block |
//! |---|---|
//! | +0x28 | collision materials, 24 bytes: shader reference, i16 global material index at +0x10 |
//! | +0x40 | world bounds: x min, x max, y min, y max, z min, z max |
//! | +0x1C0 | instances, 120 bytes: f32 scale, forward, left, up, position, i16 definition at +0x34, name string id at +0x54 |
//!
//! A collision material's global material index counts into the `matg`
//! tag's materials block (+0x464, 0x170 each, name string id first).

use crate::h2::collision::{Collision, TWO_SIDED};
use crate::h3::{Cache, Group, RStruct, Struct};
use crate::Error;

const RESOURCE: &str = "structure_bsp_tag_resources";

/// One of the sbsp's collision materials.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The shader's group (`rmsh`, `rmtr`...) and tag path; empty when the
    /// reference is null.
    pub shader_group: String,
    pub shader_path: String,
    /// The global material's name (`hard_metal_thick`), or empty when the
    /// index names none.
    pub global_material: String,
}

/// A structure BSP's collision, ready for staging.
#[derive(Debug, Clone, Default)]
pub struct BspCollision {
    /// The BSP's own collision, then the instanced geometry as a tail of
    /// standalone triangles in world space.
    pub collision: Collision,
    /// Surfaces of the BSP itself (the tail starts here).
    pub bsp_surfaces: usize,
    /// Instances baked, and the triangles they added.
    pub instances: usize,
    pub instance_surfaces: usize,
    /// What a surface's material index counts into.
    pub materials: Vec<Material>,
    /// The tag's world bounds, `(min, max)`.
    pub world_bounds: ([f32; 3], [f32; 3]),
    pub notes: Vec<String>,
}

fn child24(v: u32) -> i32 {
    if v == 0xFF_FFFF {
        -1
    } else if v & 0x80_0000 != 0 {
        (0x8000_0000 | (v & 0x7F_FFFF)) as i32
    } else {
        v as i32
    }
}

fn signed16(v: i16) -> i32 {
    if v == -1 {
        -1
    } else if v < 0 {
        (0x8000_0000 | (v as u16 & 0x7FFF) as u32) as i32
    } else {
        v as i32
    }
}

fn index16(v: u16) -> i32 {
    if v == u16::MAX {
        -1
    } else {
        v as i32
    }
}

// The collision BSP's eight blocks, read the same from a resource's
// control data (the structure BSP) and from tag data (a collision model).
macro_rules! read_collision_bsp {
    ($bsp:expr) => {{
        let bsp = $bsp;
    let mut c = Collision::default();
    for e in bsp.block(0x00, 8).iter() {
        let b = e.bytes(0, 8);
        if b.len() < 8 {
            break;
        }
        let w = u64::from_le_bytes(b.try_into().unwrap());
        c.bsp3d_nodes.push([
            (w & 0xFFFF) as i32,
            child24(((w >> 16) & 0xFF_FFFF) as u32),
            child24(((w >> 40) & 0xFF_FFFF) as u32),
        ]);
    }
    for e in bsp.block(0x0C, 16).iter() {
        c.planes.push([e.f32(0), e.f32(4), e.f32(8), e.f32(12)]);
    }
    for e in bsp.block(0x18, 8).iter() {
        let first = e.u32(4);
        let first = if first > i32::MAX as u32 { -1 } else { first as i32 };
        c.leaves.push((e.u8(0) as u16, e.u16(2).min(i16::MAX as u16) as i16, first));
    }
    for e in bsp.block(0x24, 4).iter() {
        c.bsp2d_references.push([signed16(e.i16(0)), signed16(e.i16(2))]);
    }
    for e in bsp.block(0x30, 16).iter() {
        c.bsp2d_nodes.push(([e.f32(0), e.f32(4), e.f32(8)], signed16(e.i16(12)), signed16(e.i16(14))));
    }
    for e in bsp.block(0x3C, 12).iter() {
        let p = e.u16(0);
        let plane = (p & 0x7FFF) as u32 | if p & 0x8000 != 0 { 0x8000_0000 } else { 0 };
        let breakable = match e.i16(8) {
            b @ 0..=127 => b as i8,
            _ => -1,
        };
        c.surfaces.push((plane as i32, index16(e.u16(2)), e.u8(10) & 0x0F, breakable, e.i16(4)));
    }
    for e in bsp.block(0x48, 12).iter() {
        c.edges.push(std::array::from_fn(|k| index16(e.u16(k * 2))));
    }
    for e in bsp.block(0x54, 16).iter() {
        c.vertices.push((e.vec3(0), index16(e.u16(12))));
    }
    c
}};
}

/// The collision BSP whose eight blocks start at `bsp` (control data).
pub fn read_bsp(bsp: RStruct<'_>) -> Collision {
    read_collision_bsp!(bsp)
}

/// The collision BSP whose eight blocks start at `bsp` in tag data: a
/// collision model's (`coll`) BSP, at +0x04 of its 0x64-byte element.
pub fn read_tag_bsp(bsp: Struct<'_>) -> Collision {
    read_collision_bsp!(bsp)
}

/// The sbsp's collision materials with their global material names.
pub fn materials(cache: &Cache, sbsp: u32) -> Vec<Material> {
    let Some(tag) = cache.tag(sbsp) else { return Vec::new() };
    let globals = cache.first(Group::new(b"matg")).map(|g| g.root.block(0x464, 0x170));
    tag.root
        .block(0x28, 24)
        .iter()
        .map(|m| {
            let shader = m.tagref(0);
            let index = m.i16(0x10);
            let global_material = globals
                .filter(|_| index >= 0)
                .and_then(|g| g.get(index as usize))
                .map(|g| g.sid(0).to_string())
                .unwrap_or_default();
            Material {
                shader_group: shader.map(|t| t.group().name()).unwrap_or_default(),
                shader_path: shader.map(|t| t.name().to_string()).unwrap_or_default(),
                global_material,
            }
        })
        .collect()
}

/// Read the collision of the `sbsp` tag `sbsp` (its datum): the BSP's own
/// tables, then every instance of instanced geometry placed in world space
/// (world = position + scale * (x F + y L + z U)) and fan-split into
/// standalone two-sided triangles that keep their material and their
/// invisible, climbable and breakable flags, as the Halo 2 stager does.
pub fn read(cache: &mut Cache, sbsp: u32) -> Result<BspCollision, Error> {
    let view = cache
        .resource_of(sbsp, RESOURCE)?
        .ok_or_else(|| Error::Format(format!("the sbsp owns no {RESOURCE} resource")))?;
    let root = view.root().ok_or_else(|| Error::Format("the collision resource has no root".into()))?;
    let tag = cache.tag(sbsp).ok_or_else(|| Error::Format("the sbsp tag has no data in the map".into()))?;
    let mut out = BspCollision { materials: materials(cache, sbsp), ..Default::default() };

    let bsps = root.block(0x00, 0x60);
    let Some(first) = bsps.get(0) else {
        let wide = root.u32(0x0C);
        return Err(Error::Unsupported(format!(
            "the sbsp has no collision BSP in the layout this reads ({wide} in the resource's second block)"
        )));
    };
    if bsps.count > 1 {
        out.notes.push(format!("{} collision BSPs; only the first is read", bsps.count));
    }
    out.collision = read_bsp(first);
    out.bsp_surfaces = out.collision.surfaces.len();
    let b = |k: usize| tag.root.f32(0x40 + k * 4);
    out.world_bounds = ([b(0), b(2), b(4)], [b(1), b(3), b(5)]);

    let defs: Vec<Collision> = root.block(0x18, 0xC4).iter().map(|d| read_bsp(d.at(0x14))).collect();
    let mut missing = 0;
    for inst in tag.root.block(0x1C0, 120).iter() {
        let scale = match inst.f32(0x00) {
            s if s == 0.0 => 1.0,
            s => s,
        };
        let (f, l, u, p) = (inst.vec3(0x04), inst.vec3(0x10), inst.vec3(0x1C), inst.vec3(0x28));
        let index = inst.i16(0x34);
        let Some(def) = (index >= 0).then(|| defs.get(index as usize)).flatten() else {
            missing += 1;
            continue;
        };
        let world =
            |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| p[k] + scale * (v[0] * f[k] + v[1] * l[k] + v[2] * u[k])) };
        for s in 0..def.surfaces.len() {
            let pts: Vec<[f32; 3]> = def.polygon(s).into_iter().map(world).collect();
            let (_, _, flags, _, material) = def.surfaces[s];
            out.instance_surfaces += out.collision.push_standalone(&pts, (flags & 0x0E) | TWO_SIDED, material);
        }
        out.instances += 1;
    }
    if missing > 0 {
        out.notes.push(format!("{missing} instance(s) name a definition the resource does not hold"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_indices_widen_to_the_ce_marks() {
        assert_eq!(child24(0xFF_FFFF), -1);
        assert_eq!(child24(0x80_00F9) as u32, 0x8000_00F9);
        assert_eq!(signed16(0x9353u16 as i16) as u32, 0x8000_1353);
        assert_eq!(index16(u16::MAX), -1);
    }
}

/// A collision model's (`coll`) surfaces as a flat triangle list (9 floats
/// each) in object space: every region's first permutation, each BSP's
/// polygons placed by its node's rest pose (`poses`, the render model's)
/// and fan-split. Region 0x10 (name, permutations +0x04), permutation 0x28
/// (name, BSPs +0x04), BSP 0x64 (i16 node, the eight collision blocks at
/// +0x04); regions at +0x20 of the tag. Checked on Guardian's man cannons
/// (one box each).
pub fn model_triangles(coll: Struct<'_>, poses: &[crate::h3::model::Pose], scale: f32) -> Vec<f32> {
    let mut tris = Vec::new();
    for region in coll.block(0x20, 0x10).iter() {
        let Some(perm) = region.block(0x04, 0x28).get(0) else { continue };
        for bsp in perm.block(0x04, 0x64).iter() {
            let pose = usize::try_from(bsp.i16(0)).ok().and_then(|n| poses.get(n)).copied();
            let c = read_tag_bsp(bsp.at(0x04));
            for s in 0..c.surfaces.len() {
                let pts: Vec<[f32; 3]> = c
                    .polygon(s)
                    .into_iter()
                    .map(|v| match pose {
                        Some((r, t)) => std::array::from_fn(|i| (r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2] + t[i]) * scale),
                        None => v.map(|x| x * scale),
                    })
                    .collect();
                for k in 1..pts.len().saturating_sub(1) {
                    for v in [pts[0], pts[k], pts[k + 1]] {
                        tris.extend_from_slice(&v);
                    }
                }
            }
        }
    }
    tris
}
