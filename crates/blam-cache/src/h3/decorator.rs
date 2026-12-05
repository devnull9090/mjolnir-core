//! Halo 3 decorators: the ferns, vines and grass a structure BSP scatters,
//! each placement an instance of one variant of a decorator set's model.
//!
//! Measured on the MCC maps (2026-12-03): guardian first, then sandbox,
//! zanzibar, bunkerworld and the other installed maps through
//! `examples/h3_decorators`. The instance decode below is also what the
//! map's own decorator vertex shader (`rasterizer\shaders\decorator_default`,
//! a `vtsh` tag, disassembled with `fxc /dumpbin`) does with the record.
//!
//! The `sbsp` tag:
//!
//! | offset | field |
//! |---|---|
//! | +0xC4 | clusters, 0x118 each; decorator groups at cluster +0xE8 (0x3C each) |
//! | +0x1CC | decorator sets: tag references (0x10) to `dctr` tags |
//! | +0x1D8 | instance render geometry: an empty mesh block, its buffer resource handle at +0x254 (+0x7C of the struct; low 16 bits = resource index) |
//!
//! (The cluster's block after the groups, at +0x10C, is the cluster's
//! cubemap list.) A decorator group, 0x3C:
//!
//! | offset | field |
//! |---|---|
//! | +0x00 | u16 instance count |
//! | +0x02 | u8 set (index into the sets block) |
//! | +0x03 | u8 vertex buffer of the instance resource |
//! | +0x04 | u32 byte offset of the group's first record in that buffer |
//! | +0x08 | position offset (xyz), then the bounding radius |
//! | +0x18 | position scale (xyz), per raw unit |
//! | +0x24 | bounding centre |
//! | +0x30 | block of u16: for each variant but the last, how many of the group's records have that variant or a lower one (records are sorted by variant); empty for a one-variant set |
//!
//! The instance resource (`render_geometry_api_resource_definition`) lists
//! its vertex buffers in its root's third block as the level geometry does
//! ([`super::geometry`]); every one is declaration 20, stride 16. A
//! record:
//!
//! | bytes | field |
//! |---|---|
//! | 0..6 | u16 x, y, z: world = offset + raw x scale (no division by 65535) |
//! | 6 | wind amount (the shader takes it /256) |
//! | 7 | variant (subpart of the set's model) |
//! | 8..12 | rotation and scale: four unsigned bytes, each `b / 255 x 2 - 1`, a quaternion (x, y, z, w) that is not unit length |
//! | 12..16 | light: red, green, blue, exponent |
//!
//! The shader rotates the model vertex by the stored quaternion as
//! `q p q*` without normalising it, so `|q|^2` is the instance's uniform
//! scale: [`Placement`] carries the unit rotation and that scale apart.
//! The light is `rgb / 255 x 2^(exponent / 4 - 31.75)` ([`Placement::light`]).
//! The shader cannot tell red from blue; the order is from the lightmap:
//! the log red/blue ratio of each placement's light against the lightmap's
//! (irradiance facing up, at the nearest level vertex) correlates +0.35 on
//! guardian, +0.65 on zanzibar and +0.91 to +0.94 on bunkerworld, sandbox
//! and riverworld read as red first, and as much negatively read the other
//! way.
//!
//! Measured on every installed map with decorators (18 of 27; the other
//! nine have none and give empty lists): every placement lies inside its group's
//! bounding sphere, every variant is one its set's model has, and every
//! group's running variant counts match its records. On guardian, sandbox,
//! zanzibar and bunkerworld the median distance from a placement to the
//! nearest collision surface is 0 to 0.02 wu (at least 94% of every set
//! within 0.05 wu). The model's +z, turned by the rotation, lies along the
//! nearest surface's normal (median |cos| 0.96 to 1.00) for every set that
//! grows from a surface: grass, ferns and rocks on floors, creepers and
//! wall dressing on walls. Hanging vines keep +z on world up and hang down
//! from it (their models run to z = -1.67). Read with x and z swapped, the
//! same medians fall to about 0.7. With the scale applied, every group's
//! instances fit inside its radius (furthest extent / radius at most
//! 0.996). Without it, they overrun (up to 5.8 times). Scales run from 0.06
//! (sandbox's small rocks) to 1.0 (zanzibar's tall grass and kelp).
//!
//! Some records in a buffer belong to no group: an empty group still steps
//! over one, and a few groups stop short of the next one's start (guardian
//! 20 of 6553, zanzibar 48, bunkerworld 885 of rocks). They are not read.
//!
//! A decorator set (`dctr`), 0x80:
//!
//! | offset | field |
//! |---|---|
//! | +0x00 | render model (`mode`) reference |
//! | +0x1C | u32: equal to the model's variant count on every set measured |
//! | +0x20 | texture (`bitm`) reference |
//! | +0x30 | u8 flags (bit 0 set on every foliage card, clear on rocks, pebbles and wall studs: taken as two-sided), +0x31 u8 render type (0, 1, 3 and 5 seen; not decoded) |
//! | +0x34, +0x44, +0x54 | three float4 shader constants |
//! | +0x64 | fade start, +0x68 fade end (world units), +0x6C early cull fraction |
//!
//! The model's mesh for decorators is the one its "first instanced mesh"
//! (model +0x1C) names: vertex type 15, index buffer type 5 (strip) and no
//! index buffer. Its subparts (mesh +0x0C, 8 bytes: u16 first vertex, u16
//! vertex count, i16 part, u16) are the variants: variant `t` is vertices
//! first..first+count of its first vertex buffer, one unindexed triangle
//! strip whose joins repeat vertices. That buffer is declaration 24, stride
//! 20: u16 x, y, z, w over the model's compression bounds, u16 u, v over
//! the bounds' texture range, i16 normal x, y, z, pad over -32767..32767.
//! Read as a strip, even triangles (k, k+1, k+2) and odd ones flipped wind
//! counter-clockwise about their vertex normals: every triangle of every
//! model on the four maps above does.

use crate::h3::{Cache, RStruct, Struct};
use crate::Error;

const KIND: &str = "render_geometry_api_resource_definition";

/// One decorator instance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Index into the BSP's decorator sets ([`sets`]).
    pub set: usize,
    /// The variant: a subpart of the set's model ([`Set::variants`]).
    pub variant: u8,
    /// World units.
    pub position: [f32; 3],
    /// Unit quaternion (x, y, z, w) taking the model into the world:
    /// `world = position + scale * rotate(rotation, model)`.
    pub rotation: [f32; 4],
    /// Uniform scale (the stored quaternion's squared length).
    pub scale: f32,
    /// Baked light as stored: red, green, blue, exponent.
    pub colour: [u8; 4],
    /// 0..255, how far the instance sways in the wind.
    pub wind: u8,
    /// The cluster and the group (within that cluster) it came from.
    pub cluster: usize,
    pub group: usize,
}

impl Placement {
    /// The baked light as the shader expands it (linear, unbounded).
    pub fn light(&self) -> [f32; 3] {
        let k = (self.colour[3] as f32 / 4.0 - 31.75).exp2();
        [0, 1, 2].map(|i| self.colour[i] as f32 / 255.0 * k)
    }
}

/// A decorator group as stored (see the module table).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub cluster: usize,
    pub set: usize,
    pub count: usize,
    pub buffer: usize,
    pub offset: usize,
    pub position_offset: [f32; 3],
    pub position_scale: [f32; 3],
    pub centre: [f32; 3],
    pub radius: f32,
    /// Running instance counts by variant (all but the last variant).
    pub variant_ends: Vec<u16>,
}

/// One variant of a set's model, ready to export: a triangle list over its
/// own vertices (model space, world units).
#[derive(Debug, Clone, Default)]
pub struct Variant {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub normals: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// A decorator set and its model's variants.
#[derive(Debug, Clone, Default)]
pub struct Set {
    pub tag: String,
    pub model: Option<String>,
    pub texture: Option<String>,
    /// The `dctr`'s u32 at +0x1C (the variant count, as measured).
    pub variant_count: u32,
    pub flags: u8,
    pub render_type: u8,
    /// The three float4 constants at +0x34, +0x44, +0x54.
    pub constants: [[f32; 4]; 3],
    pub fade_start: f32,
    pub fade_end: f32,
    pub early_cull: f32,
    pub variants: Vec<Variant>,
    pub notes: Vec<String>,
}

impl Set {
    pub fn two_sided(&self) -> bool {
        self.flags & 1 != 0
    }
}

fn sbsp_root(cache: &Cache, sbsp: u32) -> Result<Struct<'_>, Error> {
    cache.tag(sbsp).map(|t| t.root).ok_or_else(|| Error::Format(format!("tag {sbsp:08x} has no data")))
}

/// Every decorator group of a structure BSP, cluster by cluster.
pub fn groups(cache: &Cache, sbsp: u32) -> Result<Vec<Group>, Error> {
    let root = sbsp_root(cache, sbsp)?;
    let mut out = Vec::new();
    for (cluster, c) in root.block(0xC4, 0x118).iter().enumerate() {
        for g in c.block(0xE8, 0x3C).iter() {
            out.push(Group {
                cluster,
                set: g.u8(0x02) as usize,
                count: g.u16(0x00) as usize,
                buffer: g.u8(0x03) as usize,
                offset: g.u32(0x04) as usize,
                position_offset: g.vec3(0x08),
                radius: g.f32(0x14),
                position_scale: g.vec3(0x18),
                centre: g.vec3(0x24),
                variant_ends: g.block(0x30, 2).iter().map(|e| e.u16(0)).collect(),
            });
        }
    }
    Ok(out)
}

/// The vertex buffers of a geometry resource: (count, declaration, stride,
/// bytes).
fn vertex_buffers<'a>(root: RStruct<'a>) -> Vec<(usize, i16, usize, &'a [u8])> {
    (0..root.block(0x18, 12).count)
        .map(|i| match root.block(0x18, 12).get(i).and_then(|e| e.pointer(0)) {
            Some(def) => (def.u32(0) as usize, def.i16(4), def.i16(6).max(0) as usize, def.data(8)),
            None => (0, -1, 0, &[][..]),
        })
        .collect()
}

/// Decode one 16-byte instance record of `group` (number `index` in the
/// group's cluster).
pub fn decode(rec: &[u8; 16], g: &Group, index: usize) -> Placement {
    let raw = |k: usize| u16::from_le_bytes([rec[k * 2], rec[k * 2 + 1]]) as f32;
    let position = std::array::from_fn(|k| g.position_offset[k] + raw(k) * g.position_scale[k]);
    let q: [f32; 4] = std::array::from_fn(|k| rec[8 + k] as f32 / 255.0 * 2.0 - 1.0);
    let len2: f32 = q.iter().map(|v| v * v).sum();
    let rotation = if len2 > 1e-12 { q.map(|v| v / len2.sqrt()) } else { [0.0, 0.0, 0.0, 1.0] };
    Placement {
        set: g.set,
        variant: rec[7],
        position,
        rotation,
        scale: len2,
        colour: [rec[12], rec[13], rec[14], rec[15]],
        wind: rec[6],
        cluster: g.cluster,
        group: index,
    }
}

/// Every decorator placement of structure BSP `sbsp` (its datum). A BSP
/// without decorators gives an empty list.
pub fn placements(cache: &mut Cache, sbsp: u32) -> Result<Vec<Placement>, Error> {
    let groups = groups(cache, sbsp)?;
    if groups.iter().all(|g| g.count == 0) {
        return Ok(Vec::new());
    }
    let handle = sbsp_root(cache, sbsp)?.u32(0x1D8 + 0x7C);
    let index = (handle & 0xFFFF) as usize;
    let owned = cache.map.resources.get(index).is_some_and(|r| {
        r.owner == Some(sbsp) && r.kind.and_then(|k| cache.map.resource_types.get(k)).is_some_and(|n| n == KIND)
    });
    if !owned {
        return Err(Error::Format(format!("the decorator buffer handle {handle:08x} names no geometry resource of this BSP")));
    }
    let view = cache.resource(index)?;
    let root = view.root().ok_or_else(|| Error::Format("the decorator resource has no root".into()))?;
    let buffers = vertex_buffers(root);
    let mut out = Vec::with_capacity(groups.iter().map(|g| g.count).sum());
    let mut cluster = usize::MAX;
    let mut in_cluster = 0;
    for g in &groups {
        if g.cluster != cluster {
            cluster = g.cluster;
            in_cluster = 0;
        }
        let Some(&(count, _, stride, data)) = buffers.get(g.buffer) else {
            return Err(Error::Format(format!("a decorator group names buffer {} of {}", g.buffer, buffers.len())));
        };
        if stride != 16 || g.offset % 16 != 0 || g.offset / 16 + g.count > count || g.offset + g.count * 16 > data.len() {
            return Err(Error::Format(format!(
                "a decorator group's records ({} from byte {}) do not fit buffer {} ({count} of stride {stride})",
                g.count, g.offset, g.buffer
            )));
        }
        for rec in data[g.offset..g.offset + g.count * 16].chunks_exact(16) {
            out.push(decode(rec.try_into().unwrap(), g, in_cluster));
        }
        in_cluster += 1;
    }
    Ok(out)
}

/// Turn an unindexed strip into a triangle list, dropping the joins
/// (triangles with two equal corners) and flipping every other triangle.
fn strip_triangles(positions: &[[f32; 3]]) -> Vec<[u32; 3]> {
    let mut out = Vec::new();
    for k in 0..positions.len().saturating_sub(2) {
        let (a, b, c) = (positions[k], positions[k + 1], positions[k + 2]);
        if a == b || b == c || a == c {
            continue;
        }
        let k32 = k as u32;
        out.push(if k % 2 == 0 { [k32, k32 + 1, k32 + 2] } else { [k32, k32 + 2, k32 + 1] });
    }
    out
}

/// Read a decorator model's variants from its render model (`mode`).
fn variants(cache: &mut Cache, mode: u32, notes: &mut Vec<String>) -> Result<Vec<Variant>, Error> {
    let view = cache.resource_of(mode, KIND)?.ok_or_else(|| Error::Format("the decorator model has no geometry resource".into()))?;
    let root = view.root().ok_or_else(|| Error::Format("the decorator model's resource has no root".into()))?;
    let tag = cache.tag(mode).ok_or_else(|| Error::Format(format!("tag {mode:08x} has no data")))?;
    let geometry = tag.root.at(0x64);
    let meshes = geometry.block(0x04, 0x4C);
    let first = tag.root.u32(0x1C) as usize;
    let mesh = meshes
        .get(first)
        .ok_or_else(|| Error::Format(format!("the model's first instanced mesh {first} is not among its {}", meshes.count)))?;
    if mesh.u8(0x2E) != 15 || mesh.u8(0x30) != 5 {
        notes.push(format!("mesh {first}: vertex type {} index type {}, not the decorator 15 / 5", mesh.u8(0x2E), mesh.u8(0x30)));
    }
    let bounds = geometry.block(0x10, 0x2C);
    let b = bounds.get(if bounds.count == 1 { 0 } else { first }).ok_or_else(|| Error::Format("the model has no compression bounds".into()))?;
    let range = |k: usize| [b.f32(4 + k * 8), b.f32(8 + k * 8)];
    let (px, py, pz, tu, tv) = (range(0), range(1), range(2), range(3), range(4));
    let buffers = vertex_buffers(root);
    let vb = usize::try_from(mesh.i16(0x18)).ok().and_then(|i| buffers.get(i).copied());
    let Some((count, declaration, stride, data)) = vb else {
        return Err(Error::Format(format!("mesh {first} has no vertex buffer")));
    };
    if declaration != 24 || stride != 20 || count * stride > data.len() {
        return Err(Error::Unsupported(format!("decorator vertex declaration {declaration} (stride {stride}) is not decoded")));
    }
    let lerp = |t: u16, r: [f32; 2]| r[0] + t as f32 / 65535.0 * (r[1] - r[0]);
    let u16_at = |v: &[u8], o: usize| u16::from_le_bytes([v[o], v[o + 1]]);
    let i16_at = |v: &[u8], o: usize| i16::from_le_bytes([v[o], v[o + 1]]) as f32 / 32767.0;
    let mut out = Vec::new();
    for (i, s) in mesh.block(0x0C, 8).iter().enumerate() {
        let (start, n) = (s.u16(0) as usize, s.u16(2) as usize);
        if start + n > count {
            notes.push(format!("variant {i}: vertices {start}..{} run past the buffer's {count}", start + n));
            out.push(Variant::default());
            continue;
        }
        let mut v = Variant::default();
        for x in data[start * stride..(start + n) * stride].chunks_exact(stride) {
            v.positions.push([lerp(u16_at(x, 0), px), lerp(u16_at(x, 2), py), lerp(u16_at(x, 4), pz)]);
            v.uvs.push([lerp(u16_at(x, 8), tu), lerp(u16_at(x, 10), tv)]);
            let nn = [i16_at(x, 12), i16_at(x, 14), i16_at(x, 16)];
            let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
            v.normals.push(if l < 1e-6 { [0.0, 0.0, 1.0] } else { nn.map(|c| c / l) });
        }
        v.triangles = strip_triangles(&v.positions);
        out.push(v);
    }
    Ok(out)
}

/// The decorator sets of structure BSP `sbsp`, each with its model's
/// variants. A set whose model does not read keeps its fields, no
/// variants and a note.
pub fn sets(cache: &mut Cache, sbsp: u32) -> Result<Vec<Set>, Error> {
    let refs: Vec<Option<u32>> = sbsp_root(cache, sbsp)?.block(0x1CC, 0x10).iter().map(|r| r.tagref(0).map(|t| t.datum())).collect();
    let mut out = Vec::new();
    for r in refs {
        let Some(t) = r.and_then(|d| cache.tag(d)) else {
            out.push(Set { notes: vec!["the set's reference is empty or its tag has no data".into()], ..Set::default() });
            continue;
        };
        let s = t.root;
        let model = s.tagref(0x00);
        let mut set = Set {
            tag: t.name().to_string(),
            model: model.map(|m| m.name().to_string()),
            texture: s.tagref(0x20).map(|m| m.name().to_string()),
            variant_count: s.u32(0x1C),
            flags: s.u8(0x30),
            render_type: s.u8(0x31),
            constants: [0x34, 0x44, 0x54].map(|o| [s.f32(o), s.f32(o + 4), s.f32(o + 8), s.f32(o + 12)]),
            fade_start: s.f32(0x64),
            fade_end: s.f32(0x68),
            early_cull: s.f32(0x6C),
            ..Set::default()
        };
        let model = model.map(|m| m.datum());
        if let Some(m) = model {
            let mut notes = Vec::new();
            match variants(cache, m, &mut notes) {
                Ok(v) => set.variants = v,
                Err(e) => notes.push(e.to_string()),
            }
            set.notes = notes;
        } else {
            set.notes.push("the set names no render model".into());
        }
        out.push(set);
    }
    Ok(out)
}

/// Rotate `v` by the unit quaternion `q` (x, y, z, w).
pub fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    // t = 2 (q.xyz x v); v' = v + w t + q.xyz x t
    let t = [2.0 * (y * v[2] - z * v[1]), 2.0 * (z * v[0] - x * v[2]), 2.0 * (x * v[1] - y * v[0])];
    [
        v[0] + w * t[0] + (y * t[2] - z * t[1]),
        v[1] + w * t[1] + (z * t[0] - x * t[2]),
        v[2] + w * t[2] + (x * t[1] - y * t[0]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_drop_joins_and_alternate_winding() {
        let p = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        // 0,1,2 is a join; 1,2,3 is odd so flipped; 2,3,4 even.
        assert_eq!(strip_triangles(&p), vec![[1, 3, 2], [2, 3, 4]]);
    }

    #[test]
    fn a_record_decodes_as_the_shader_does() {
        let g = Group {
            cluster: 0,
            set: 2,
            count: 1,
            buffer: 0,
            offset: 0,
            position_offset: [1.0, 2.0, 3.0],
            position_scale: [0.5, 0.25, 0.125],
            centre: [0.0; 3],
            radius: 0.0,
            variant_ends: vec![],
        };
        // Quaternion bytes for (0, 0, 0, 0.6): scale 0.36, no turn.
        let w = ((0.6f32 + 1.0) / 2.0 * 255.0).round() as u8;
        let rec = [2, 0, 4, 0, 8, 0, 9, 3, 128, 128, 128, w, 10, 20, 30, 128];
        let p = decode(&rec, &g, 0);
        assert_eq!(p.position, [2.0, 3.0, 4.0]);
        assert_eq!((p.variant, p.wind, p.set), (3, 9, 2));
        assert_eq!(p.colour, [10, 20, 30, 128]);
        assert!((p.scale - 0.36).abs() < 0.02);
        assert!((p.rotation[3] - 1.0).abs() < 0.01);
        let r = rotate([0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2], [1.0, 0.0, 0.0]);
        assert!((r[0]).abs() < 1e-6 && (r[1] - 1.0).abs() < 1e-6);
    }
}
