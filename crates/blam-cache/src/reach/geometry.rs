//! MCC Halo: Reach render geometry (`Lbsp`, `sbsp`, `mode`) decoder.
//!
//! Binary-proven from `haloreach.dll` (`FUN_18029433c`, `D3D11_INPUT_ELEMENT_DESC`
//! table at `0x180a334e0`) and verified on live shipped MCC Reach maps:
//! - `render_geometry` starts at `Lbsp + 0x78` (BSP) and `mode + 0x64` (models):
//!   - `+0x04`: `meshes` block, stride `0x5C` (92 B):
//!     - `+0x00`: `parts` block, stride `0x18` (24 B): `material: i16 @ +0x00`,
//!       `first: u32 @ +0x04`, `count: u32 @ +0x08`, `part_type: u8 @ +0x10` (`5` = lightmap-only).
//!     - `+0x18`: `vbs: [i16; 8]`, `+0x28`: `ibs: [i16; 2]`, `+0x2E`: `rigid_node: u8`,
//!       `+0x2F`: `vertex_type: u8`, `+0x32`: `index_type: u8` (`3` = tri-list, else strip).
//!   - `+0x10`: `compression_bounds` block, stride `0x34` (52 B):
//!     `flags: u16 @ +0x00`, `x0,x1,y0,y1,z0,z1 @ +0x04..+0x1C`, `u0,u1,v0,v1 @ +0x1C..+0x2C`.
//!   - `+0x94`: `render_geometry_api_resource_definition` handle `(stamp << 16) | res_idx`.
//! - Resource control root:
//!   - `+0x18`: vertex buffers block (stride `12`, pointer @ `+0` -> def: `count: u32 @ +0`,
//!     `decl: i16 @ +4`, `stride: i16 @ +6`, `tag_data @ +8`).
//!   - `+0x24`: index buffers block (stride `12`, pointer @ `+0` -> def: `prim_type: u32 @ +0`,
//!     `flags: u32 @ +4`, `tag_data @ +8`).
//! - Vertex declarations (`haloreach.dll 0x180a334e0`):
//!   - `decl=1` (`world`, 36 B): `POSITION0@0: f32×4` (world units), `TEXCOORD0@16: f16×2`,
//!     `NORMAL0@20: i16×4 SNORM`, `TANGENT0@28: i16×4 SNORM` (`w` encodes bitangent sign).
//!   - `decl=2` (`rigid`, 36 B): `POSITION0@0: f32×4` normalized `[0,1]` (lerped across bounds),
//!     `TEXCOORD0@16: u16×2 UNORM` (lerped across bounds), `NORMAL0@20`, `TANGENT0@28`.
//!   - `decl=3` (`skinned`, 44 B): same `0..36` as `decl=2` + `BLENDINDICES0@36: u8×4`,
//!     `BLENDWEIGHT0@40: u8×4`.
//!   - `decl=4` (`lightmap_uv`, 4 B): `u16×2` UNORM.
//!   - `decl=5` (`rigid_dual_uv`, 40 B): same `0..36` as `decl=2` + `TEXCOORD5@36: u16×2` UNORM.

use crate::h2::render::GltfJoint;
use crate::h3::lighting::decode_f16;
use crate::reach::cache::{f32_at, i16_at, u16_at, u32_at};
use crate::reach::{Cache, CacheFile, Group, RStruct, ResourceView};
use crate::Error;

/// Part type `5` (`lightmap_only`): invisible light-casting quads never drawn by the engine.
const LIGHTMAP_ONLY: u8 = 5;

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
    pub kind: u8,
}

impl Part {
    pub fn is_drawn(&self) -> bool {
        self.kind != LIGHTMAP_ONLY
    }
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub lightmap_uv: Vec<[f32; 2]>,
    pub parts: Vec<Part>,
    pub indices: Vec<u32>,
    /// `3` = triangle list; anything else is decoded as a triangle strip.
    pub index_type: u8,
    pub vertex_type: u8,
    /// Rigid node index (`255` for none).
    pub node: u8,
    /// Per-vertex `(joints, weights)` for skinned meshes (`decl=3`).
    pub skin: Vec<([u8; 4], [u8; 4])>,
    pub declaration: (i16, usize),
}

impl Mesh {
    pub fn triangles(&self, part: &Part) -> Vec<[u32; 3]> {
        let end = part.first.saturating_add(part.count).min(self.indices.len());
        let start = part.first.min(end);
        let idx = &self.indices[start..end];
        let mut out = Vec::new();
        if self.index_type == 3 {
            for t in idx.chunks_exact(3) {
                out.push([t[0], t[1], t[2]]);
            }
        } else {
            for k in 0..idx.len().saturating_sub(2) {
                let (a, b, c) = (idx[k], idx[k + 1], idx[k + 2]);
                if a == b || b == c || a == c {
                    continue;
                }
                out.push(if k % 2 == 0 { [a, b, c] } else { [a, c, b] });
            }
        }
        let vlen = self.vertices.len();
        out.retain(|t| t.iter().all(|&i| (i as usize) < vlen));
        out
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub position: [[f32; 2]; 3],
    pub uv: [[f32; 2]; 2],
}

#[derive(Debug, Clone)]
pub struct Instance {
    pub scale: f32,
    /// Forward, left, up columns in Halo world space.
    pub axes: [[f32; 3]; 3],
    pub origin: [f32; 3],
    pub def_index: usize,
    pub mesh: usize,
}

pub struct BspGeometry {
    pub meshes: Vec<Mesh>,
    /// Shader datum per BSP render material (`sbsp + 0x144`, stride `0x2C`).
    pub materials: Vec<Option<u32>>,
    /// Each cluster's render mesh index (`sbsp + 0x138`, stride `0x8C`, `u16 @ +0x40`).
    pub clusters: Vec<usize>,
    pub instances: Vec<Instance>,
    pub notes: Vec<String>,
}

pub struct ModelGeometry {
    pub meshes: Vec<Mesh>,
    /// Selected mesh indices from each region's default permutation.
    pub default_meshes: Vec<usize>,
    pub materials: Vec<Option<u32>>,
    pub joints: Vec<GltfJoint>,
    /// Rest pose `(rotation 3x3, translation)` per node in Halo space.
    pub node_poses: Vec<([[f32; 3]; 3], [f32; 3])>,
    pub notes: Vec<String>,
}

fn f32_le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u16_le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn i16_le(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

fn unorm16(b: &[u8], o: usize) -> f32 {
    f32::from(u16_le(b, o)) / 65535.0
}

fn snorm16_dir(b: &[u8], o: usize) -> ([f32; 3], f32) {
    let x = f32::from(i16_le(b, o)) / 32767.0;
    let y = f32::from(i16_le(b, o + 2)) / 32767.0;
    let z = f32::from(i16_le(b, o + 4)) / 32767.0;
    let w = f32::from(i16_le(b, o + 6)) / 32767.0;
    let l = (x * x + y * y + z * z).sqrt();
    let v = if l < 1e-6 { [0.0, 0.0, 1.0] } else { [x / l, y / l, z / l] };
    (v, if w < 0.0 { -1.0 } else { 1.0 })
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn clean_f(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Decode a MCC Reach / Gen 4 vertex buffer (`haloreach.dll 0x180a334e0`,
/// `halo4.dll 0x180d60590`, `groundhog.dll 0x180d62d40`) into unpacked vertices,
/// optional inline lightmap UVs (`decl=5`), and optional skinning weights (`decl=3`).
#[allow(clippy::type_complexity)]
pub(crate) fn decode_vertex_buffer(
    decl: i16,
    stride: usize,
    count: usize,
    data: &[u8],
    bounds: Option<Bounds>,
) -> Result<(Vec<Vertex>, Vec<[f32; 2]>, Vec<([u8; 4], [u8; 4])>), Error> {
    if stride == 0 || count.checked_mul(stride).is_none_or(|n| n > data.len()) {
        return Err(Error::Format(format!(
            "vertex buffer truncated (decl={decl}, stride={stride}, count={count}, len={})",
            data.len()
        )));
    }
    let lerp = |t: f32, r: [f32; 2]| r[0] + t * (r[1] - r[0]);
    let mut verts = Vec::with_capacity(count);
    let mut lm_uv = Vec::new();
    let mut skin = Vec::new();
    if decl == 5 && stride >= 40 {
        lm_uv.reserve(count);
    }
    if decl == 3 && stride >= 44 {
        skin.reserve(count);
    }

    for v in data.chunks_exact(stride).take(count) {
        let (position, uv) = match (decl, stride) {
            (1, s) if s >= 36 => {
                let p = [clean_f(f32_le(v, 0)), clean_f(f32_le(v, 4)), clean_f(f32_le(v, 8))];
                let u = clean_f(decode_f16(u16_le(v, 16)));
                let t = clean_f(decode_f16(u16_le(v, 18)));
                (p, [u, t])
            }
            (2, s) if s >= 36 => {
                let b = bounds.ok_or_else(|| {
                    Error::Format("compressed rigid mesh (decl=2) has no compression bounds".into())
                })?;
                let raw_p = [clean_f(f32_le(v, 0)), clean_f(f32_le(v, 4)), clean_f(f32_le(v, 8))];
                let raw_uv = [unorm16(v, 16), unorm16(v, 18)];
                (
                    std::array::from_fn(|k| clean_f(lerp(raw_p[k], b.position[k]))),
                    [clean_f(lerp(raw_uv[0], b.uv[0])), clean_f(lerp(raw_uv[1], b.uv[1]))],
                )
            }
            (3, s) if s >= 44 => {
                let b = bounds.ok_or_else(|| {
                    Error::Format("compressed skinned mesh (decl=3) has no compression bounds".into())
                })?;
                let raw_p = [clean_f(f32_le(v, 0)), clean_f(f32_le(v, 4)), clean_f(f32_le(v, 8))];
                let raw_uv = [unorm16(v, 16), unorm16(v, 18)];
                skin.push(([v[36], v[37], v[38], v[39]], [v[40], v[41], v[42], v[43]]));
                (
                    std::array::from_fn(|k| clean_f(lerp(raw_p[k], b.position[k]))),
                    [clean_f(lerp(raw_uv[0], b.uv[0])), clean_f(lerp(raw_uv[1], b.uv[1]))],
                )
            }
            (5, s) if s >= 40 => {
                let b = bounds.ok_or_else(|| {
                    Error::Format("compressed dual-UV mesh (decl=5) has no compression bounds".into())
                })?;
                let raw_p = [clean_f(f32_le(v, 0)), clean_f(f32_le(v, 4)), clean_f(f32_le(v, 8))];
                let raw_uv = [unorm16(v, 16), unorm16(v, 18)];
                lm_uv.push([unorm16(v, 36), unorm16(v, 38)]);
                (
                    std::array::from_fn(|k| clean_f(lerp(raw_p[k], b.position[k]))),
                    [clean_f(lerp(raw_uv[0], b.uv[0])), clean_f(lerp(raw_uv[1], b.uv[1]))],
                )
            }
            (24, s) if s >= 32 => {
                let b = bounds.ok_or_else(|| {
                    Error::Format("compressed decorator mesh (decl=24) has no compression bounds".into())
                })?;
                let raw_p = [clean_f(f32_le(v, 0)), clean_f(f32_le(v, 4)), clean_f(f32_le(v, 8))];
                let raw_uv = [clean_f(f32_le(v, 12)), clean_f(f32_le(v, 16))];
                (
                    std::array::from_fn(|k| clean_f(lerp(raw_p[k], b.position[k]))),
                    [clean_f(lerp(raw_uv[0], b.uv[0])), clean_f(lerp(raw_uv[1], b.uv[1]))],
                )
            }
            (d, s) => {
                return Err(Error::Unsupported(format!(
                    "vertex declaration {d} (stride {s}) is not decoded"
                )));
            }
        };
        let (normal, _) = if decl == 24 {
            let nx = clean_f(f32_le(v, 20));
            let ny = clean_f(f32_le(v, 24));
            let nz = clean_f(f32_le(v, 28));
            let l = (nx * nx + ny * ny + nz * nz).sqrt();
            let n = if l < 1e-6 { [0.0, 0.0, 1.0] } else { [nx / l, ny / l, nz / l] };
            (n, 1.0)
        } else {
            snorm16_dir(v, 20)
        };
        let (tangent, handed) = if stride >= 36 {
            snorm16_dir(v, 28)
        } else {
            let axis = if normal[2].abs() < 0.99 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            let t = cross(axis, normal);
            let tl = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
            let unit = if tl > 1e-6 { t.map(|c| c / tl) } else { [1.0, 0.0, 0.0] };
            (unit, 1.0)
        };
        let binormal = cross(normal, tangent).map(|c| c * handed);
        verts.push(Vertex { position, uv, normal, tangent, binormal });
    }
    Ok((verts, lm_uv, skin))
}

fn resource_vb<'a>(root: RStruct<'a>, index: i16) -> Option<(usize, i16, usize, &'a [u8])> {
    let idx = usize::try_from(index).ok()?;
    let cnt = root.u32(0x18) as usize;
    if idx >= cnt {
        return None;
    }
    let arr = root.pointer(0x1C)?;
    let def = arr.at(idx * 12).pointer(0)?;
    let vcnt = def.u32(0) as usize;
    let decl = def.i16(4);
    let stride = usize::try_from(def.i16(6)).ok()?;
    let data = def.data(8);
    (stride > 0 && vcnt.checked_mul(stride)? <= data.len()).then_some((vcnt, decl, stride, data))
}

fn resource_ib(root: RStruct<'_>, index: i16) -> Option<(u8, Vec<u32>)> {
    let idx = usize::try_from(index).ok()?;
    let cnt = root.u32(0x24) as usize;
    if idx >= cnt {
        return None;
    }
    let arr = root.pointer(0x28)?;
    let def = arr.at(idx * 12).pointer(0)?;
    let prim_type = (def.u32(0) & 0xFF) as u8;
    let flags = def.u32(4);
    let data = def.data(8);
    let indices = if (flags & 1) != 0 {
        data.chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    } else {
        data.chunks_exact(2)
            .map(|c| u32::from(u16::from_le_bytes([c[0], c[1]])))
            .collect()
    };
    Some((prim_type, indices))
}

fn read_bounds(map: &CacheFile, rg_off: usize) -> Vec<Bounds> {
    let (bc, bp) = map.block(rg_off.saturating_add(0x10), 0x34);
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

/// Decode all meshes inside a Reach `render_geometry` struct (`Lbsp + 0x78` or `mode + 0x64`).
pub fn read_meshes(
    map: &CacheFile,
    rg_off: usize,
    view: &ResourceView,
    notes: &mut Vec<String>,
) -> Result<Vec<Mesh>, Error> {
    let root = view
        .root()
        .ok_or_else(|| Error::Format("Reach render geometry resource has no root".into()))?;
    let bounds = read_bounds(map, rg_off);
    let (mc, mp) = map.block(rg_off.saturating_add(0x04), 0x5C);
    let mut out = Vec::with_capacity(mc);

    for i in 0..mc {
        let m = mp + i * 0x5C;
        let node = map.data.get(m + 0x2E).copied().unwrap_or(255);
        let vertex_type = map.data.get(m + 0x2F).copied().unwrap_or(0);
        let mut index_type = map.data.get(m + 0x32).copied().unwrap_or(3);

        let (pc, pp) = map.block(m, 0x18);
        let mut parts = Vec::with_capacity(pc);
        for pi in 0..pc {
            let p = pp + pi * 0x18;
            parts.push(Part {
                material: i16_at(&map.data, p).unwrap_or(-1),
                first: u32_at(&map.data, p + 4).unwrap_or(0) as usize,
                count: u32_at(&map.data, p + 8).unwrap_or(0) as usize,
                kind: map.data.get(p + 0x10).copied().unwrap_or(0),
            });
        }

        let vb0 = i16_at(&map.data, m + 0x18).unwrap_or(-1);
        let vb1 = i16_at(&map.data, m + 0x1A).unwrap_or(-1);
        let ib0 = i16_at(&map.data, m + 0x28).unwrap_or(-1);
        let ib1 = i16_at(&map.data, m + 0x2A).unwrap_or(-1);

        let mut mesh = Mesh {
            parts,
            index_type,
            vertex_type,
            node,
            ..Mesh::default()
        };

        if vb0 >= 0 {
            let b_idx = if bounds.len() == 1 { 0 } else { i };
            let b = bounds.get(b_idx).copied();
            match resource_vb(root, vb0) {
                Some((vcnt, decl, stride, data)) => match decode_vertex_buffer(decl, stride, vcnt, data, b) {
                    Ok((verts, lm, skin)) => {
                        mesh.declaration = (decl, stride);
                        mesh.vertices = verts;
                        mesh.lightmap_uv = lm;
                        mesh.skin = skin;
                    }
                    Err(e) => notes.push(format!("Reach mesh {i}: {e}")),
                },
                None => notes.push(format!("Reach mesh {i}: missing VB {vb0}")),
            }
        }
        if mesh.lightmap_uv.is_empty() && vb1 >= 0 {
            if let Some((vcnt, decl, stride, data)) = resource_vb(root, vb1) {
                if decl == 4 && stride >= 4 && vcnt == mesh.vertices.len() {
                    mesh.lightmap_uv = data
                        .chunks_exact(stride)
                        .take(vcnt)
                        .map(|v| [unorm16(v, 0), unorm16(v, 2)])
                        .collect();
                }
            }
        }
        let ib_idx = if ib0 >= 0 { ib0 } else { ib1 };
        if ib_idx >= 0 {
            if let Some((pt, indices)) = resource_ib(root, ib_idx) {
                if pt != 0 {
                    index_type = pt;
                    mesh.index_type = index_type;
                }
                mesh.indices = indices;
            }
        } else {
            expand_unindexed_decorator_strips(&mut mesh);
        }
        out.push(mesh);
    }
    Ok(out)
}

/// Read the active BSP's render geometry (clusters, instances, materials, meshes).
pub fn read_bsp(
    cache: &mut Cache,
    sbsp_datum: u32,
    lbsp_datum: Option<u32>,
) -> Result<BspGeometry, Error> {
    // Pick the `Lbsp` holding the `render_geometry_api_resource_definition`.
    let lbsp_datum = lbsp_datum.or_else(|| {
        cache
            .map
            .tags
            .iter()
            .find(|t| {
                t.group == Group::new(b"Lbsp")
                    && t.offset.is_some()
                    && !cache.map.resources_of(t.datum).is_empty()
            })
            .map(|t| t.datum)
    });
    let lbsp_datum = lbsp_datum
        .ok_or_else(|| Error::Format("Reach map has no lightmap BSP (`Lbsp`) with render geometry".into()))?;
    let lbsp_off = cache
        .map
        .entry(lbsp_datum)
        .and_then(|e| e.offset)
        .ok_or_else(|| Error::Format("Reach `Lbsp` tag is unloaded".into()))?;
    let rg_off = lbsp_off.saturating_add(0x78);

    // Resolve `render_geometry` resource handle at `rg + 0x94` (`Lbsp + 0x10C`),
    // falling back to the `Lbsp`'s first attached zone resource.
    let rg_res = u32_at(&cache.map.data, rg_off + 0x94)
        .filter(|&h| h != u32::MAX && h != 0)
        .map(|h| (h & 0xFFFF) as usize)
        .filter(|&ri| ri < cache.map.resources.len())
        .or_else(|| cache.map.resources_of(lbsp_datum).first().copied())
        .ok_or_else(|| Error::Format("Reach `Lbsp` has no geometry resource".into()))?;

    let rg_view = cache.resource(rg_res)?;
    let mut notes = Vec::new();
    let meshes = read_meshes(&cache.map, rg_off, &rg_view, &mut notes)?;

    let sbsp_off = cache
        .map
        .entry(sbsp_datum)
        .and_then(|e| e.offset)
        .ok_or_else(|| Error::Format("Reach `sbsp` tag is unloaded".into()))?;

    // Render materials (`sbsp + 0x144`, stride `0x2C`, shader TagRef at `+0x00`).
    let (mat_c, mat_p) = cache.map.block(sbsp_off + 0x144, 0x2C);
    let materials: Vec<Option<u32>> = (0..mat_c)
        .map(|i| cache.map.tagref(mat_p + i * 0x2C).map(|(_, d)| d))
        .collect();

    // Clusters (`sbsp + 0x138`, stride `0x8C`, `mesh_index: u16 @ +0x40`).
    let (cl_c, cl_p) = cache.map.block(sbsp_off + 0x138, 0x8C);
    let clusters: Vec<usize> = (0..cl_c)
        .filter_map(|i| u16_at(&cache.map.data, cl_p + i * 0x8C + 0x40).map(usize::from))
        .collect();

    // Instanced geometry placements (`structure_bsp_cache_file_tag_resources` `root + 0x48`, stride `0x9C`).
    let mut instances = Vec::new();
    let cfr_ri = cache
        .map
        .resource_of(sbsp_datum, "structure_bsp_cache_file_tag_resources")
        .or_else(|| cache.map.resources_of(sbsp_datum).get(1).copied());
    if let Some(cfr_ri) = cfr_ri {
        if let Ok(cfr_view) = cache.resource(cfr_ri) {
            if let Some(root) = cfr_view.root() {
                let raw_cnt = root.u32(0x48) as usize;
                if let Some(arr) = root.pointer(0x4C) {
                    let avail = cfr_view.area(arr.area).len().saturating_sub(arr.at);
                    let cnt = raw_cnt.min(avail / 0x9C);
                    instances.reserve(cnt);
                    for i in 0..cnt {
                        let Some(byte_off) = i.checked_mul(0x9C) else { break };
                        let e = arr.at(byte_off);
                        let raw_scale = e.f32(0x00);
                        let scale = if raw_scale.is_finite() && raw_scale != 0.0 {
                            raw_scale
                        } else {
                            1.0
                        };
                        let f = e.vec3(0x04);
                        let l = e.vec3(0x10);
                        let u = e.vec3(0x1C);
                        let origin = e.vec3(0x28);
                        let def_index = usize::from(e.u16(0x34));
                        let mesh = usize::from(e.u16(0x38));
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

/// Read a Reach `mode` render model (`regions @ +0x0C`, `nodes @ +0x30`,
/// `materials @ +0x48`, `render_geometry @ +0x64`).
pub fn read_model(cache: &mut Cache, mode_datum: u32) -> Result<ModelGeometry, Error> {
    let mode_off = cache
        .map
        .entry(mode_datum)
        .filter(|e| e.group == Group::new(b"mode"))
        .and_then(|e| e.offset)
        .ok_or_else(|| Error::Format(format!("Reach mode {mode_datum:#x} not loaded")))?;
    let rg_off = mode_off.saturating_add(0x64);
    let rg_res = u32_at(&cache.map.data, rg_off + 0x94)
        .filter(|&h| h != u32::MAX && h != 0)
        .map(|h| (h & 0xFFFF) as usize)
        .filter(|&ri| ri < cache.map.resources.len())
        .or_else(|| cache.map.resources_of(mode_datum).first().copied())
        .ok_or_else(|| Error::Format(format!("Reach mode {mode_datum:#x} has no geometry resource")))?;

    let view = cache.resource(rg_res)?;
    let mut notes = Vec::new();
    let meshes = read_meshes(&cache.map, rg_off, &view, &mut notes)?;

    // Materials (`mode + 0x48`, stride `0x2C`).
    let (mc, mp) = cache.map.block(mode_off + 0x48, 0x2C);
    let materials: Vec<Option<u32>> = (0..mc)
        .map(|i| cache.map.tagref(mp + i * 0x2C).map(|(_, d)| d))
        .collect();

    // Regions (`mode + 0x0C`, stride `0x10`) -> first permutation (`stride 0x18`:
    // `mesh_index: i16 @ +0x04`, `mesh_count: i16 @ +0x06`).
    let mut default_meshes = Vec::new();
    let (rc, rp) = cache.map.block(mode_off + 0x0C, 0x10);
    for i in 0..rc {
        let (pc, pp) = cache.map.block(rp + i * 0x10 + 4, 0x18);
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
    if default_meshes.is_empty() {
        default_meshes = (0..meshes.len()).collect();
    }

    // Nodes (`mode + 0x30`, stride `0x60`, identical to Halo 3: name @ +0,
    // parent @ +4, default_translation @ +12, default_rotation @ +24).
    let (nc, np) = cache.map.block(mode_off + 0x30, 0x60);
    let mut joints = Vec::with_capacity(nc);
    let mut node_poses: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::with_capacity(nc);
    for i in 0..nc {
        let o = np + i * 0x60;
        let name = cache.map.string(u32_at(&cache.map.data, o).unwrap_or(0)).to_string();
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

    Ok(ModelGeometry {
        meshes,
        default_meshes,
        materials,
        joints,
        node_poses,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_vertex_buffers_world_rigid_skinned_and_dual_uv() {
        let bounds = Bounds {
            position: [[-10.0, 10.0], [0.0, 20.0], [-5.0, 5.0]],
            uv: [[0.0, 2.0], [0.0, 4.0]],
        };

        // 1. decl=1 (world, 36 B): pos f32x4 + uv f16x2 (1.0=0x3C00, 0.5=0x3800) + normal(+Z) + tangent(+X, w=-1)
        let mut v1 = vec![0u8; 36];
        v1[0..4].copy_from_slice(&12.5f32.to_le_bytes());
        v1[4..8].copy_from_slice(&(-3.0f32).to_le_bytes());
        v1[8..12].copy_from_slice(&4.25f32.to_le_bytes());
        v1[16..18].copy_from_slice(&0x3C00u16.to_le_bytes()); // f16 1.0
        v1[18..20].copy_from_slice(&0x3800u16.to_le_bytes()); // f16 0.5
        v1[24..26].copy_from_slice(&32767i16.to_le_bytes()); // normal +Z
        v1[28..30].copy_from_slice(&32767i16.to_le_bytes()); // tangent +X
        v1[34..36].copy_from_slice(&(-32767i16).to_le_bytes()); // handedness -1
        let (verts, lm, skin) = decode_vertex_buffer(1, 36, 1, &v1, None).unwrap();
        assert_eq!(verts.len(), 1);
        assert!(lm.is_empty() && skin.is_empty());
        assert!((verts[0].position[0] - 12.5).abs() < 1e-4);
        assert!((verts[0].uv[0] - 1.0).abs() < 1e-3 && (verts[0].uv[1] - 0.5).abs() < 1e-3);
        // cross(+Z, +X) = +Y, times handedness -1 => -Y
        assert!((verts[0].binormal[1] + 1.0).abs() < 1e-3);

        // 2. decl=2 (rigid, 36 B): pos [0.5, 0.25, 1.0] -> lerped to [0.0, 5.0, 5.0], uv UNORM [0.5, 0.25] -> [1.0, 1.0]
        let mut v2 = vec![0u8; 36];
        v2[0..4].copy_from_slice(&0.5f32.to_le_bytes());
        v2[4..8].copy_from_slice(&0.25f32.to_le_bytes());
        v2[8..12].copy_from_slice(&1.0f32.to_le_bytes());
        v2[16..18].copy_from_slice(&32768u16.to_le_bytes());
        v2[18..20].copy_from_slice(&16384u16.to_le_bytes());
        v2[24..26].copy_from_slice(&32767i16.to_le_bytes());
        v2[28..30].copy_from_slice(&32767i16.to_le_bytes());
        let (verts, _, _) = decode_vertex_buffer(2, 36, 1, &v2, Some(bounds)).unwrap();
        assert!((verts[0].position[0] - 0.0).abs() < 1e-3);
        assert!((verts[0].position[1] - 5.0).abs() < 1e-3);
        assert!((verts[0].position[2] - 5.0).abs() < 1e-3);
        assert!((verts[0].uv[0] - 1.0).abs() < 1e-2 && (verts[0].uv[1] - 1.0).abs() < 1e-2);

        // 3. decl=3 (skinned, 44 B)
        let mut v3 = v2.clone();
        v3.extend_from_slice(&[2, 5, 0, 0, 200, 55, 0, 0]);
        let (verts, _, skin) = decode_vertex_buffer(3, 44, 1, &v3, Some(bounds)).unwrap();
        assert_eq!(verts.len(), 1);
        assert_eq!(skin, vec![([2, 5, 0, 0], [200, 55, 0, 0])]);

        // 4. decl=5 (Gen 4 rigid dual-UV, 40 B)
        let mut v5 = v2.clone();
        v5.extend_from_slice(&32768u16.to_le_bytes());
        v5.extend_from_slice(&65535u16.to_le_bytes());
        let (_, lm, _) = decode_vertex_buffer(5, 40, 1, &v5, Some(bounds)).unwrap();
        assert_eq!(lm.len(), 1);
        assert!((lm[0][0] - 0.5).abs() < 1e-3 && (lm[0][1] - 1.0).abs() < 1e-3);

        // 5. decl=24 (Gen 4 decorator strip, 32 B): pos f32x3 + uv f32x2 + normal f32x3 (no tangent word)
        let mut v24 = vec![0u8; 32];
        v24[0..4].copy_from_slice(&0.5f32.to_le_bytes());
        v24[4..8].copy_from_slice(&0.5f32.to_le_bytes());
        v24[8..12].copy_from_slice(&0.5f32.to_le_bytes());
        v24[12..16].copy_from_slice(&0.5f32.to_le_bytes());
        v24[16..20].copy_from_slice(&0.25f32.to_le_bytes());
        v24[20..24].copy_from_slice(&0.0f32.to_le_bytes());
        v24[24..28].copy_from_slice(&0.0f32.to_le_bytes());
        v24[28..32].copy_from_slice(&1.0f32.to_le_bytes());
        let (verts24, _, _) = decode_vertex_buffer(24, 32, 1, &v24, Some(bounds)).unwrap();
        assert_eq!(verts24.len(), 1);
        assert!((verts24[0].position[0] - 0.0).abs() < 1e-3);
        assert!((verts24[0].position[1] - 10.0).abs() < 1e-3);
        assert!((verts24[0].position[2] - 0.0).abs() < 1e-3);
        assert!((verts24[0].uv[0] - 1.0).abs() < 1e-4);
        assert!((verts24[0].uv[1] - 1.0).abs() < 1e-4);
        assert!((verts24[0].normal[2] - 1.0).abs() < 1e-4);

        // 6. Undersized strides and missing compression bounds must be rejected cleanly.
        assert!(decode_vertex_buffer(3, 36, 1, &v2, Some(bounds)).is_err());
        assert!(decode_vertex_buffer(5, 36, 1, &v2, Some(bounds)).is_err());
        assert!(decode_vertex_buffer(2, 36, 1, &v2, None).is_err());
    }

    #[test]
    fn unindexed_decorator_strip_expands_into_triangle_list() {
        let mk = |p: [f32; 3]| Vertex { position: p, ..Vertex::default() };
        let mut mesh = Mesh {
            vertices: vec![
                mk([0.0, 0.0, 0.0]),
                mk([1.0, 0.0, 0.0]),
                mk([0.0, 1.0, 0.0]),
                mk([1.0, 1.0, 0.0]),
                // Degenerate restart join repeats [1, 1, 0] twice
                mk([1.0, 1.0, 0.0]),
            ],
            parts: vec![Part { material: 0, first: 0, count: 5, kind: 2 }],
            index_type: 5,
            ..Mesh::default()
        };
        expand_unindexed_decorator_strips(&mut mesh);
        assert_eq!(mesh.index_type, 3);
        assert_eq!(mesh.indices, vec![0, 1, 2, 1, 3, 2]);
        assert_eq!(mesh.parts[0].first, 0);
        assert_eq!(mesh.parts[0].count, 6);
        assert_eq!(mesh.triangles(&mesh.parts[0]).len(), 2);
    }
}

pub(crate) fn expand_unindexed_decorator_strips(mesh: &mut Mesh) {
    if !mesh.indices.is_empty() || mesh.vertices.len() < 3 || mesh.parts.is_empty() {
        return;
    }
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
