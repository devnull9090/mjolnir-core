//! Render geometry: meshes and their vertex and index buffers, and the
//! structure BSP's clusters, instances and materials.
//!
//! Measured on guardian.map (MCC, Dec 2023 build).
//!
//! A render geometry struct sits in a tag (the lightmap BSP tag `Lbsp` at
//! +0x130 for a level's geometry; the `sbsp` tag's own at +0x2F0 points at
//! the same mesh block). From its start:
//!
//! | offset | field |
//! |---|---|
//! | +0x04 | meshes, 0x4C each |
//! | +0x10 | compression bounds, 0x2C each |
//! | +0x7C | datum of the buffer resource |
//!
//! Mesh: parts block at +0x00 (16 bytes each), eight i16 vertex buffer
//! indices at +0x18, two i16 index buffer indices at +0x28, u8 flags at
//! +0x2C, u8 vertex type at +0x2E (0 world, 1 rigid), u8 index buffer type
//! at +0x30 (3 on every guardian mesh, where every part's index count is a
//! multiple of three: a triangle list). Part: i16 material, i16, u16 first
//! index, u16 index count, i16 first subpart, i16 subpart count, u8 type,
//! u8, u16 vertex count. Type 5 is lightmap only: light-casting quads the
//! lightmapper sees and the game never draws (`z_invis_lightquad`).
//!
//! Compression bounds: u16 flags, u16, then x, y, z, u, v each as (low,
//! high) floats. A rigid mesh's bounds are the element with the mesh's own
//! index (guardian: 212 rigid meshes first, 212 bounds).
//!
//! The buffer resource (type `render_geometry_api_resource_definition`)
//! has four blocks of 12-byte elements in its root; the third lists the
//! vertex buffers and the fourth the index buffers. Each element's first
//! field points at a definition in the control data:
//!
//! - vertex buffer, 0x1C: u32 vertex count, i16 declaration, i16 stride,
//!   data reference to the vertices in the primary page;
//! - index buffer, 0x18: u32 type, data reference to u16 indices.
//!
//! Vertex declarations seen in a level:
//!
//! | declaration | stride | contents |
//! |---|---|---|
//! | 1 world | 44 | position f32 x3, uv f32 x2, then normal, tangent, binormal |
//! | 2 rigid | 36 | position u16 x4 and uv u16 x2 (0..65535 across the bounds), then normal, tangent, binormal |
//! | 4 | 4 | lightmap uv, u16 x2 over 0..1 |
//! | 6 | 20 | per-vertex lighting (not decoded) |
//!
//! Normal, tangent and binormal are each four i16 (x, y, z, 0) over
//! -32767..32767; decoded so they come out unit length.
//!
//! The `sbsp` tag: materials at +0xD0 (0x24 each, shader reference first),
//! clusters at +0xC4 (0x118 each, u16 mesh index at +0xD8), instances at
//! +0x1C0 (0x78 each: f32 scale, forward, left, up, position, i16 mesh
//! index at +0x34, string id name at +0x54).

use crate::h3::{Cache, RStruct, ResourceView, Struct, Tag};
use crate::Error;

#[derive(Debug, Clone, Copy, Default)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub binormal: [f32; 3],
}

#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub material: i16,
    pub first: usize,
    pub count: usize,
    /// The part type (+0x0C); 5 is lightmap only.
    pub kind: u8,
}

/// The part type the game never draws: geometry only the lightmapper sees.
const LIGHTMAP_ONLY: u8 = 5;

impl Part {
    /// Whether the game draws this part.
    pub fn is_drawn(&self) -> bool {
        self.kind != LIGHTMAP_ONLY
    }
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    /// One lightmap coordinate per vertex, when the mesh has its own.
    pub lightmap_uv: Vec<[f32; 2]>,
    pub parts: Vec<Part>,
    pub indices: Vec<u16>,
    /// The index buffer's type field (3 = triangle list).
    pub index_type: u8,
    pub vertex_type: u8,
    /// A rigid mesh's node (mesh +0x2D; 255 for none): its vertices are in
    /// that node's space.
    pub node: u8,
    /// A skinned mesh's (declaration 3) per-vertex node indices and weights
    /// (bytes 36..40 and 40..44 of the vertex), empty for other layouts.
    pub skin: Vec<([u8; 4], [u8; 4])>,
    /// The declaration and stride its vertex buffer has.
    pub declaration: (i16, usize),
}

impl Mesh {
    /// A part's triangles as vertex index triples.
    pub fn triangles(&self, part: &Part) -> Vec<[u32; 3]> {
        let end = (part.first + part.count).min(self.indices.len());
        let idx = &self.indices[part.first.min(end)..end];
        let mut out = Vec::new();
        if self.index_type == 3 {
            for t in idx.chunks_exact(3) {
                out.push([t[0] as u32, t[1] as u32, t[2] as u32]);
            }
        } else {
            // Any other type is read as a strip: every other triangle
            // flips, and a repeated index is a join.
            for k in 0..idx.len().saturating_sub(2) {
                let (a, b, c) = (idx[k], idx[k + 1], idx[k + 2]);
                if a == b || b == c || a == c {
                    continue;
                }
                out.push(if k % 2 == 0 { [a as u32, b as u32, c as u32] } else { [a as u32, c as u32, b as u32] });
            }
        }
        out.retain(|t| t.iter().all(|&i| (i as usize) < self.vertices.len()));
        out
    }
}

/// Position and texture coordinate ranges a rigid mesh is stored across.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub position: [[f32; 2]; 3],
    pub uv: [[f32; 2]; 2],
}

struct VertexBuffer<'a> {
    count: usize,
    declaration: i16,
    stride: usize,
    data: &'a [u8],
}

fn vertex_buffer<'a>(root: RStruct<'a>, index: i16) -> Option<VertexBuffer<'a>> {
    let def = root.block(0x18, 12).get(usize::try_from(index).ok()?)?.pointer(0)?;
    let (count, stride) = (def.u32(0) as usize, def.i16(6).max(0) as usize);
    let data = def.data(8);
    (stride > 0 && count.checked_mul(stride)? <= data.len()).then_some(VertexBuffer { count, declaration: def.i16(4), stride, data })
}

fn index_buffer(root: RStruct<'_>, index: i16) -> Option<Vec<u16>> {
    let def = root.block(0x24, 12).get(usize::try_from(index).ok()?)?.pointer(0)?;
    Some(def.data(4).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

fn f32_le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn unorm(b: &[u8], o: usize) -> f32 {
    u16::from_le_bytes([b[o], b[o + 1]]) as f32 / 65535.0
}
/// Three i16 over -32767..32767, renormalised.
fn direction(b: &[u8], o: usize) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|k| i16::from_le_bytes([b[o + k * 2], b[o + k * 2 + 1]]) as f32 / 32767.0);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 { [0.0, 0.0, 1.0] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

fn vertices(vb: &VertexBuffer<'_>, bounds: Option<Bounds>) -> Result<Vec<Vertex>, Error> {
    let lerp = |t: f32, r: [f32; 2]| r[0] + t * (r[1] - r[0]);
    let mut out = Vec::with_capacity(vb.count);
    for v in vb.data.chunks_exact(vb.stride).take(vb.count) {
        let (position, uv, frame) = match (vb.declaration, vb.stride) {
            (1, s) if s >= 44 => ([f32_le(v, 0), f32_le(v, 4), f32_le(v, 8)], [f32_le(v, 12), f32_le(v, 16)], 20),
            (2 | 3, s) if s >= 36 => {
                let b = bounds.ok_or_else(|| Error::Format("a rigid mesh has no compression bounds".into()))?;
                (
                    std::array::from_fn(|k| lerp(unorm(v, k * 2), b.position[k])),
                    [lerp(unorm(v, 8), b.uv[0]), lerp(unorm(v, 10), b.uv[1])],
                    12,
                )
            }
            (d, s) => return Err(Error::Unsupported(format!("vertex declaration {d} (stride {s}) is not decoded"))),
        };
        out.push(Vertex {
            position,
            uv,
            normal: direction(v, frame),
            tangent: direction(v, frame + 8),
            binormal: direction(v, frame + 16),
        });
    }
    Ok(out)
}

/// Every mesh of a render geometry struct, from its buffer resource. A mesh
/// whose vertex layout is not decoded comes back empty, with a note.
pub fn meshes(geometry: Struct<'_>, view: &ResourceView, notes: &mut Vec<String>) -> Result<Vec<Mesh>, Error> {
    let root = view.root().ok_or_else(|| Error::Format("the geometry resource has no root".into()))?;
    let bounds = geometry.block(0x10, 0x2C);
    let mut out = Vec::new();
    for (i, m) in geometry.block(0x04, 0x4C).iter().enumerate() {
        let mut mesh = Mesh { vertex_type: m.u8(0x2E), index_type: m.u8(0x30), node: m.u8(0x2D), ..Mesh::default() };
        mesh.parts = m
            .block(0, 16)
            .iter()
            .map(|p| Part { material: p.i16(0), first: p.u16(4) as usize, count: p.u16(6) as usize, kind: p.u8(0x0C) })
            .collect();
        // A level keeps a bounds element per rigid mesh; a render model
        // one for all its meshes.
        let own = if bounds.count == 1 { 0 } else { i };
        let b = bounds.get(own).map(|c| {
            let r = |k: usize| [c.f32(4 + k * 8), c.f32(8 + k * 8)];
            Bounds { position: [r(0), r(1), r(2)], uv: [r(3), r(4)] }
        });
        match vertex_buffer(root, m.i16(0x18)) {
            Some(vb) => match vertices(&vb, b) {
                Ok(v) if vb.declaration == 3 && vb.stride >= 44 => {
                    mesh.declaration = (vb.declaration, vb.stride);
                    mesh.skin = vb
                        .data
                        .chunks_exact(vb.stride)
                        .take(vb.count)
                        .map(|x| ([x[36], x[37], x[38], x[39]], [x[40], x[41], x[42], x[43]]))
                        .collect();
                    mesh.vertices = v;
                }
                Ok(v) => {
                    mesh.declaration = (vb.declaration, vb.stride);
                    mesh.vertices = v;
                }
                Err(e) => notes.push(format!("mesh {i}: {e}")),
            },
            None => notes.push(format!("mesh {i}: no vertex buffer {}", m.i16(0x18))),
        }
        if let Some(lm) = vertex_buffer(root, m.i16(0x1A)).filter(|b| b.declaration == 4 && b.stride >= 4 && b.count == mesh.vertices.len()) {
            mesh.lightmap_uv = lm.data.chunks_exact(lm.stride).take(lm.count).map(|v| [unorm(v, 0), unorm(v, 2)]).collect();
        }
        mesh.indices = index_buffer(root, m.i16(0x28)).unwrap_or_default();
        out.push(mesh);
    }
    Ok(out)
}

/// An instanced geometry placement.
#[derive(Debug, Clone)]
pub struct Instance {
    pub name: String,
    pub scale: f32,
    /// Forward, left, up.
    pub axes: [[f32; 3]; 3],
    pub origin: [f32; 3],
    pub mesh: usize,
}

/// A structure BSP's drawable geometry.
pub struct Bsp {
    pub meshes: Vec<Mesh>,
    /// The shader tag of each material (a datum), by material index.
    pub materials: Vec<Option<u32>>,
    /// Each cluster's mesh.
    pub clusters: Vec<usize>,
    pub instances: Vec<Instance>,
    pub notes: Vec<String>,
}

/// Read a structure BSP's geometry. `lightmap` is the BSP's `Lbsp` tag,
/// which holds the geometry's buffers; without one the `sbsp`'s own render
/// geometry is tried.
pub fn bsp(cache: &mut Cache, sbsp: u32, lightmap: Option<u32>) -> Result<Bsp, Error> {
    const KIND: &str = "render_geometry_api_resource_definition";
    let mut view = None;
    let mut holder = None;
    if let Some(l) = lightmap {
        view = cache.resource_of(l, KIND)?;
        holder = Some((l, 0x130));
    }
    if view.is_none() {
        view = cache.resource_of(sbsp, KIND)?;
        holder = Some((sbsp, 0x2F0));
    }
    let view = view.ok_or_else(|| Error::Format("the structure BSP has no geometry resource".into()))?;
    let (holder, at) = holder.unwrap();
    let tag = |d: u32| -> Result<Tag<'_>, Error> { cache.tag(d).ok_or_else(|| Error::Format(format!("tag {d:08x} has no data"))) };
    let mut notes = Vec::new();
    let meshes = meshes(tag(holder)?.root.at(at), &view, &mut notes)?;
    let root = tag(sbsp)?.root;
    let materials = root.block(0xD0, 0x24).iter().map(|m| m.tagref(0).map(|t| t.datum())).collect();
    let clusters = root.block(0xC4, 0x118).iter().map(|c| c.u16(0xD8) as usize).collect();
    let instances = root
        .block(0x1C0, 0x78)
        .iter()
        .filter_map(|i| {
            Some(Instance {
                name: i.sid(0x54).to_string(),
                scale: if i.f32(0) == 0.0 { 1.0 } else { i.f32(0) },
                axes: [i.vec3(0x04), i.vec3(0x10), i.vec3(0x1C)],
                origin: i.vec3(0x28),
                mesh: usize::try_from(i.i16(0x34)).ok()?,
            })
        })
        .collect();
    Ok(Bsp { meshes, materials, clusters, instances, notes })
}
