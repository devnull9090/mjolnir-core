//! Cooked `UStaticMesh` render data: LODs, sections, vertex and index
//! buffers — the visual geometry the Blam tags deliberately do not carry.
//!
//! Layout verified byte-by-byte against this game's cook (UE 5.5; meshes
//! cooked under `Nanite/` folders serialize the same stream): after the
//! unversioned properties and the object guard come strip flags, `bCooked`,
//! BodySetup and NavCollision references and the lighting guid, a socket
//! count, then `FStaticMeshRenderData` as a plain LOD array. A LOD is either
//! inlined (buffers follow directly) or streamed, with a bulk-data header
//! pointing into the package's `.ubulk`. The buffer block does not stop at
//! the main index buffer: reversed, depth-only and wireframe index buffers,
//! a ray-tracing blob and area-weighted triangle samplers follow, gated by
//! the block's strip flags, and every LOD closes with the three
//! `FStaticMeshBuffersSize` words — a multi-LOD mesh misparses without them.
//! Cross-checked against CUE4Parse's `FStaticMeshLODResources`.

use crate::unversioned::{Ctx, Error as PropError, Keep, Walker};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Props(#[from] PropError),
    #[error("mesh data ends early at {0:#x}")]
    Eof(usize),
    #[error("{0}")]
    Format(String),
}

#[derive(Debug, Clone)]
pub struct Section {
    pub material_index: i32,
    pub first_index: u32,
    pub num_triangles: u32,
}

#[derive(Debug, Default, Clone)]
pub struct Lod {
    pub sections: Vec<Section>,
    /// xyz per vertex.
    pub positions: Vec<f32>,
    /// Unpacked tangent-frame normals, xyz per vertex.
    pub normals: Vec<f32>,
    /// Unpacked tangent vectors + handedness sign (`tx, ty, tz, tw` per vertex).
    pub tangents: Vec<f32>,
    /// First UV channel, uv per vertex.
    pub uvs: Vec<f32>,
    /// Remaining UV channels, in native order starting at TEXCOORD_1.
    pub extra_uvs: Vec<Vec<f32>>,
    /// Linear normalized vertex color bytes in RGBA order (native FColor is BGRA).
    pub colors: Vec<u8>,
    /// Global skeleton bone indices (up to 4 influences per vertex; empty on rigid meshes).
    pub bone_indices: Vec<[u16; 4]>,
    /// Normalized 0..255 vertex skinning weights summing near 255.
    pub bone_weights: Vec<[u8; 4]>,
    /// Known source counts distinguish absent attributes from an incomplete decoder.
    /// Nanite geometry and skeletal colors currently leave these unknown.
    pub source_uv_channels: Option<u32>,
    pub source_color_vertices: Option<u32>,
    pub indices: Vec<u32>,
    /// False when the LOD's buffers live in the `.ubulk`.
    pub inlined: bool,
}

#[derive(Debug, Default)]
pub struct StaticMeshData {
    /// Material slot names paired with their import-map object reference
    /// (`FPackageIndex`: negative is an import).
    pub materials: Vec<(String, i32)>,
    pub lods: Vec<Lod>,
    /// The full-detail geometry decoded from the Nanite pages, when the mesh
    /// carries them and they decode. Its sections index `materials` too.
    pub nanite: Option<Lod>,
    pub nanite_report: Option<crate::nanite::Report>,
    /// Why there is no Nanite geometry, when the mesh looked like it had
    /// some.
    pub nanite_note: Option<String>,
    /// Byte span of `FStaticMeshRenderData`'s LOD array within the export —
    /// from the LOD count through the last LOD's `FStaticMeshBuffersSize`.
    /// Rewriting a mesh's geometry replaces exactly this range and leaves the
    /// properties before it and the Nanite/bounds tail after it alone.
    pub lod_span: Option<(usize, usize)>,
}

impl StaticMeshData {
    /// The geometry to show or export: the Nanite mesh when it decoded, else
    /// the first classic LOD with buffers. The flag says which.
    pub fn preferred(&self) -> Option<(&Lod, bool)> {
        preferred_of(self.nanite.as_ref(), &self.lods)
    }

    /// Every LOD worth exporting, Nanite first.
    pub fn export_lods(&self) -> Vec<&Lod> {
        export_lods_of(self.nanite.as_ref(), &self.lods)
    }
}

fn preferred_of<'a>(nanite: Option<&'a Lod>, lods: &'a [Lod]) -> Option<(&'a Lod, bool)> {
    if let Some(n) = nanite {
        return Some((n, true));
    }
    lods.iter()
        .find(|l| !l.positions.is_empty() && !l.indices.is_empty())
        .map(|l| (l, false))
}

fn export_lods_of<'a>(nanite: Option<&'a Lod>, lods: &'a [Lod]) -> Vec<&'a Lod> {
    let mut out: Vec<&Lod> = nanite.into_iter().collect();
    out.extend(
        lods.iter()
            .filter(|l| !l.positions.is_empty() && !l.indices.is_empty()),
    );
    out
}

/// The Nanite resources that trail a mesh's LOD array: parse them at `at`,
/// decode the pages when there are any. Returns the geometry, its report,
/// and the note that says why there is none.
fn decode_nanite_tail(
    data: &[u8],
    at: usize,
    bulk_map: &[(u64, u64)],
    ubulk: Option<&[u8]>,
    trace: bool,
) -> (Option<Lod>, Option<crate::nanite::Report>, Option<String>) {
    match crate::nanite::parse_resources(data, at, bulk_map) {
        Ok((res, _consumed)) => {
            if res.pages.is_empty() {
                return (None, None, None);
            }
            match crate::nanite::decode(&res, ubulk) {
                Ok((lod, report)) => {
                    if trace {
                        eprintln!("nanite: {report:?}");
                    }
                    (Some(lod), Some(report), None)
                }
                Err(e) => (None, None, Some(e.to_string())),
            }
        }
        Err(e) => (None, None, Some(format!("nanite resources: {e}"))),
    }
}

/// The package's bulk-data map as `(offset, size)` into the `.ubulk`, for
/// [`parse_static_mesh_with_bulk_map`]; empty when the package bytes do not
/// parse as a zen package.
pub fn bulk_map_of(package: &[u8]) -> Vec<(u64, u64)> {
    crate::package::ZenPackage::parse(package)
        .map(|p| {
            p.bulk
                .iter()
                .map(|b| (b.serial_offset as u64, b.serial_size as u64))
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a `StaticMesh` export. `ubulk` carries the streamed LOD buffers when
/// the package has one. Without the package's bulk-data map the Nanite pages
/// of a zen package cannot be located; [`parse_static_mesh_with_bulk_map`]
/// takes it.
pub fn parse_static_mesh(
    ctx: &Ctx<'_>,
    data: &[u8],
    ubulk: Option<&[u8]>,
) -> Result<StaticMeshData, Error> {
    parse_static_mesh_with_bulk_map(ctx, data, ubulk, &[])
}

/// [`parse_static_mesh`], with the package's bulk-data map so the Nanite
/// streaming pages resolve.
pub fn parse_static_mesh_with_bulk_map(
    ctx: &Ctx<'_>,
    data: &[u8],
    ubulk: Option<&[u8]>,
    bulk_map: &[(u64, u64)],
) -> Result<StaticMeshData, Error> {
    let mut w = Walker::new(ctx, data);
    let props = w.read_object("StaticMesh", Keep::Names(&["StaticMaterials"]))?;

    let mut out = StaticMeshData::default();
    if let Some(crate::unversioned::Value::Array(list)) = props.get("StaticMaterials") {
        for entry in list {
            if let crate::unversioned::Value::Struct(fields) = entry {
                let slot = fields
                    .get("MaterialSlotName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let object = fields
                    .get("MaterialInterface")
                    .and_then(|v| v.as_object())
                    .unwrap_or(0);
                out.materials.push((slot, object));
            }
        }
    }

    // UStaticMesh native tail.
    let _strip = w.u16()?;
    let cooked = w.u32()?;
    if cooked == 0 {
        return Err(Error::Format("mesh is not cooked".into()));
    }
    let _body_setup = w.u32()?;
    let _nav_collision = w.u32()?;
    w.skip(16)?; // lighting guid
    let sockets = w.u32()?;
    if sockets > 64 {
        return Err(Error::Format(format!("{sockets} sockets is implausible")));
    }
    // Sockets are object references, four bytes each.
    w.skip(sockets as usize * 4)?;

    // FStaticMeshRenderData: LOD array.
    let lod_array_start = w.pos;
    let lod_count = w.u32()?;
    if lod_count > 16 {
        return Err(Error::Format(format!("{lod_count} LODs is implausible")));
    }
    let trace = std::env::var_os("UE_ASSET_TRACE").is_some();
    for lod_index in 0..lod_count {
        let mut lod = Lod::default();
        let _strip = w.u16()?;
        let section_count = w.u32()?;
        // A converted CE map has a section per (shader, lightmap page):
        // Ice Fields has 277.
        if section_count > 4096 {
            return Err(Error::Format(format!(
                "{section_count} sections is implausible"
            )));
        }
        for _ in 0..section_count {
            let material_index = w.u32()? as i32;
            let first_index = w.u32()?;
            let num_triangles = w.u32()?;
            let _min_vertex = w.u32()?;
            let _max_vertex = w.u32()?;
            let _enable_collision = w.u32()?;
            let _cast_shadow = w.u32()?;
            let _force_opaque = w.u32()?;
            let _visible_in_ray_tracing = w.u32()?;
            let _affect_distance_field_lighting = w.u32()?;
            lod.sections.push(Section {
                material_index,
                first_index,
                num_triangles,
            });
        }
        let _max_deviation = w.f32()?;
        let lod_cooked_out = w.u32()?;
        let inlined = w.u32()?;
        if trace {
            eprintln!(
                "lod {lod_index}: {} section(s), cooked-out {lod_cooked_out}, inlined {inlined}, at {:#x}",
                lod.sections.len(),
                w.pos
            );
        }
        if lod_cooked_out != 0 {
            out.lods.push(lod);
            continue;
        }
        if inlined != 0 {
            lod.inlined = true;
            // One as-yet-unnamed u32 (always 0 in this cook) precedes the
            // buffer block.
            let extra = w.u32()?;
            if extra != 0 {
                return Err(Error::Format(format!(
                    "pre-buffer word is {extra}, expected 0"
                )));
            }
            read_buffers(&mut w, &mut lod, trace)?;
        } else {
            // FByteBulkData header, payload in the .ubulk.
            let flags = w.u32()?;
            let size64 = flags & 0x2000 != 0; // BULKDATA_Size64Bit
            let (count, size_on_disk) = if size64 {
                (w.u64()? as usize, w.u64()? as usize)
            } else {
                (w.u32()? as usize, w.u32()? as usize)
            };
            let offset = w.u64()? as usize;
            if trace {
                eprintln!(
                    "  bulk: flags {flags:#x} count {count} size {size_on_disk} offset {offset:#x}"
                );
            }
            let _ = count;
            // Availability metadata after the bulk header: depth-only
            // triangle count, packed flags, then per-buffer metadata the
            // engine needs before streaming (fixed 72 bytes in this layout:
            // 4 index-buffer entries, position, color, and five vertex-buffer
            // words, each two u32s wide).
            let _depth_only_triangles = w.u32()?;
            let _packed = w.u32()?;
            w.skip(4 * 4 + 2 * 4 + 2 * 4 + 5 * 2 * 4)?;

            if let Some(bulk) = ubulk {
                let slice = bulk
                    .get(offset..offset + size_on_disk)
                    .ok_or(Error::Eof(offset))?;
                let mut bw = Walker::new(ctx, slice);
                read_buffers(&mut bw, &mut lod, trace)?;
            }
        }
        // FStaticMeshBuffersSize: serialized size, depth-only size, reversed
        // size — trails both the inlined and the streamed form.
        let (_serialized, _depth_only, _reversed) = (w.u32()?, w.u32()?, w.u32()?);
        out.lods.push(lod);
    }

    out.lod_span = Some((lod_array_start, w.pos));

    // After the LOD array: the count of inlined LODs, then the Nanite
    // resources. A mesh with none serializes an empty set; a mesh whose
    // pages will not decode keeps its classic LODs and says why.
    if trace {
        let at = w.pos;
        let tail: Vec<String> = data
            .get(at..(at + 64).min(data.len()))
            .unwrap_or(&[])
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        eprintln!(
            "after LODs at {at:#x} of {:#x}: {}",
            data.len(),
            tail.join(" ")
        );
    }
    if let Ok(_num_inlined) = w.u8() {
        let (lod, report, note) = decode_nanite_tail(data, w.pos, bulk_map, ubulk, trace);
        out.nanite = lod;
        out.nanite_report = report;
        out.nanite_note = note;
    }
    Ok(out)
}

/// `FStaticMeshLODResources::SerializeBuffers` — the whole block, whether it
/// sits inline in the export or fills a streamed LOD's `.ubulk` payload.
fn read_buffers(w: &mut Walker<'_>, lod: &mut Lod, trace: bool) -> Result<(), Error> {
    // The buffer block opens with its own strip flags: global byte first,
    // class byte second. The class flags gate the optional blocks at the end.
    let strip = w.u16()?;
    // FPositionVertexBuffer: stride, count, then bulk-serialized data.
    let stride = w.u32()?;
    let vertices = w.u32()?;
    let (elem, num) = (w.u32()?, w.u32()?);
    if trace {
        eprintln!(
            "  positions: stride {stride} x{vertices}, bulk {elem}x{num} at {:#x}",
            w.pos
        );
    }
    if stride != 12 || elem != 12 || num != vertices {
        return Err(Error::Format(format!(
            "unexpected position buffer: stride {stride}, {vertices} vertices, bulk {elem}x{num}"
        )));
    }
    let raw = w.bytes(vertices as usize * 12)?;
    lod.positions = raw
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();

    // FStaticMeshVertexBuffer: strip flags, texcoord count, vertex count,
    // precision flags, tangents, texcoords.
    let _strip = w.u16()?;
    let num_texcoords = w.u32()?;
    let verts2 = w.u32()?;
    let full_precision_uvs = w.u32()? != 0;
    let high_precision_tangents = w.u32()? != 0;
    if trace {
        eprintln!(
            "  vertex buffer: {num_texcoords} uv ch, {verts2} verts, fullUV {full_precision_uvs}, hqTangent {high_precision_tangents} at {:#x}",
            w.pos
        );
    }
    if num_texcoords > 8 || verts2 != vertices {
        return Err(Error::Format(format!(
            "unexpected vertex buffer: {num_texcoords} texcoords, {verts2} vs {vertices} vertices"
        )));
    }
    // Tangents: packed 4+4 bytes (or 8+8 high-precision) per vertex.
    let (t_elem, t_num) = (w.u32()?, w.u32()?);
    let tangent_size = if high_precision_tangents { 16 } else { 8 };
    if t_elem as usize * t_num as usize != tangent_size * vertices as usize {
        return Err(Error::Format(format!(
            "unexpected tangents: {t_elem}x{t_num} for {vertices} vertices"
        )));
    }
    let tangents = w.bytes(t_elem as usize * t_num as usize)?;
    let (normals, tangents_xyzw) = unpack_tangents(tangents, vertices as usize, high_precision_tangents);
    lod.normals = normals;
    lod.tangents = tangents_xyzw;
    // Texcoords: half2 or float2 per channel per vertex.
    let (u_elem, u_num) = (w.u32()?, w.u32()?);
    let uv_size = if full_precision_uvs { 8 } else { 4 };
    if u_elem as usize * u_num as usize != uv_size * num_texcoords as usize * vertices as usize {
        return Err(Error::Format(format!(
            "unexpected texcoords: {u_elem}x{u_num} for {vertices} vertices x{num_texcoords}"
        )));
    }
    let uv_raw = w.bytes(u_elem as usize * u_num as usize)?;
    read_uv_channels(lod, uv_raw, vertices, num_texcoords, full_precision_uvs)?;

    // FColorVertexBuffer: strip flags, stride, count, data when non-empty.
    let _strip = w.u16()?;
    let color_stride = w.u32()?;
    let color_count = w.u32()?;
    lod.source_color_vertices = Some(color_count);
    lod.colors.clear();
    if color_count > 0 {
        let (c_elem, c_num) = (w.u32()?, w.u32()?);
        if color_stride != 4
            || color_count != vertices
            || u64::from(c_elem) * u64::from(c_num) != u64::from(color_count) * 4
        {
            return Err(Error::Format(format!(
                "unexpected vertex colors: stride {color_stride}, {color_count} vs {vertices} vertices, bulk {c_elem}x{c_num}"
            )));
        }
        lod.colors = rgba_from_bgra(w.bytes(color_count as usize * 4)?);
    }

    // FRawStaticIndexBuffer: wide flag, bulk-serialized bytes, and one
    // trailing bool (bShouldExpandTo32Bit).
    let b32 = w.u32()? != 0;
    let (i_elem, i_num) = (w.u32()?, w.u32()?);
    let index_bytes = w.bytes(i_elem as usize * i_num as usize)?;
    if trace {
        eprintln!("  indices: 32-bit {b32}, {i_elem}x{i_num} at {:#x}", w.pos);
    }
    lod.indices = if b32 {
        index_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    } else {
        index_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]) as u32)
            .collect()
    };
    let expand = w.u32()?;
    if expand > 1 {
        return Err(Error::Format(format!("index-buffer tail bool is {expand}")));
    }

    // The optional index buffers, gated by the strip flags. Editor data
    // (wireframe) carries global bit 1; the class byte strips the reversed
    // buffers (0x4) and the ray-tracing geometry (0x8).
    let editor_stripped = strip & 0x01 != 0;
    let reversed_stripped = strip & 0x0400 != 0;
    let raytracing_stripped = strip & 0x0800 != 0;
    if !reversed_stripped {
        skip_raw_index_buffer(w, "reversed", trace)?;
    }
    skip_raw_index_buffer(w, "depth-only", trace)?;
    if !reversed_stripped {
        skip_raw_index_buffer(w, "reversed depth-only", trace)?;
    }
    if !editor_stripped {
        skip_raw_index_buffer(w, "wireframe", trace)?;
    }
    if !raytracing_stripped {
        // Ray-tracing geometry, a bulk-serialized byte array.
        let (elem, num) = (w.u32()?, w.u32()?);
        if elem != 1 {
            return Err(Error::Format(format!(
                "unexpected ray-tracing blob: bulk {elem}x{num}"
            )));
        }
        w.skip(num as usize)?;
        if trace && num > 0 {
            eprintln!("  ray-tracing blob: {num} bytes, at {:#x}", w.pos);
        }
    }

    // One area-weighted triangle sampler per section, then one for the whole
    // mesh: probability floats, alias table, total weight.
    for _ in 0..=lod.sections.len() {
        let prob = w.u32()? as usize;
        if prob > 4_000_000 {
            return Err(Error::Format(format!(
                "{prob} sampler probabilities is implausible"
            )));
        }
        w.skip(prob * 4)?;
        let alias = w.u32()? as usize;
        if alias != prob {
            return Err(Error::Format(format!(
                "sampler has {prob} probs but {alias} aliases"
            )));
        }
        w.skip(alias * 4)?;
        let _total_weight = w.f32()?;
    }
    Ok(())
}

/// One `FRawStaticIndexBuffer` whose contents the viewer does not need:
/// wide flag, bulk bytes, trailing bool.
fn skip_raw_index_buffer(w: &mut Walker<'_>, which: &str, trace: bool) -> Result<(), Error> {
    let b32 = w.u32()?;
    let (elem, num) = (w.u32()?, w.u32()?);
    if b32 > 1 || elem != 1 {
        return Err(Error::Format(format!(
            "unexpected {which} index buffer: b32 {b32}, bulk {elem}x{num}"
        )));
    }
    w.skip(num as usize)?;
    let expand = w.u32()?;
    if expand > 1 {
        return Err(Error::Format(format!(
            "{which} index-buffer tail bool is {expand}"
        )));
    }
    if trace && num > 0 {
        eprintln!("  {which} indices: {num} bytes, at {:#x}", w.pos);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// SkeletalMesh

#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    /// Parent bone index, or -1 at the root.
    pub parent: i32,
    /// Rest pose relative to the parent.
    pub translation: [f32; 3],
    /// i j k w.
    pub rotation: [f32; 4],
}

#[derive(Debug, Default)]
pub struct SkeletalMeshData {
    pub materials: Vec<(String, i32)>,
    pub bones: Vec<Bone>,
    pub lods: Vec<Lod>,
    /// The full-detail geometry decoded from the Nanite pages, when the mesh
    /// carries them and they decode. Weapons and most Covenant vehicles ship
    /// this way, with a placeholder triangle in their classic LOD.
    pub nanite: Option<Lod>,
    pub nanite_report: Option<crate::nanite::Report>,
    /// Why there is no Nanite geometry, when the mesh looked like it had
    /// some.
    pub nanite_note: Option<String>,
    /// Byte span of `FStaticMeshRenderData`'s LOD array within the export —
    /// from the LOD count through the last LOD's `FStaticMeshBuffersSize`.
    /// Rewriting a mesh's geometry replaces exactly this range and leaves the
    /// properties before it and the Nanite/bounds tail after it alone.
    pub lod_span: Option<(usize, usize)>,
}

impl SkeletalMeshData {
    /// The geometry to show or export: the Nanite mesh when it decoded, else
    /// the first classic LOD with buffers. The flag says which.
    pub fn preferred(&self) -> Option<(&Lod, bool)> {
        preferred_of(self.nanite.as_ref(), &self.lods)
    }

    /// Every LOD worth exporting, Nanite first.
    pub fn export_lods(&self) -> Vec<&Lod> {
        export_lods_of(self.nanite.as_ref(), &self.lods)
    }
}

/// Parse a `SkeletalMesh` export. Skeletal vertices are stored in component
/// space, so a rest-pose preview needs no skinning. Without the package's
/// bulk-data map the Nanite pages of a zen package cannot be located;
/// [`parse_skeletal_mesh_with_bulk_map`] takes it.
pub fn parse_skeletal_mesh(
    ctx: &Ctx<'_>,
    data: &[u8],
    ubulk: Option<&[u8]>,
) -> Result<SkeletalMeshData, Error> {
    parse_skeletal_mesh_with_bulk_map(ctx, data, ubulk, &[])
}

/// [`parse_skeletal_mesh`], with the package's bulk-data map so the Nanite
/// streaming pages resolve.
pub fn parse_skeletal_mesh_with_bulk_map(
    ctx: &Ctx<'_>,
    data: &[u8],
    ubulk: Option<&[u8]>,
    bulk_map: &[(u64, u64)],
) -> Result<SkeletalMeshData, Error> {
    let trace = std::env::var_os("UE_ASSET_TRACE").is_some();
    let mut w = Walker::new(ctx, data);
    w.read_object("SkeletalMesh", Keep::None)?;

    let mut out = SkeletalMeshData::default();
    let _strip = w.u16()?;
    w.skip(56)?; // FBoxSphereBounds, doubles

    // Materials: interface ref, slot name, UV channel info, and one trailing
    // word whose meaning is still unnamed (entry stride 40, verified against
    // the reference skeleton landing where it must).
    let material_count = w.u32()?;
    if material_count > 256 {
        return Err(Error::Format(format!(
            "{material_count} materials is implausible"
        )));
    }
    for _ in 0..material_count {
        let object = w.u32()? as i32;
        let slot = w.fname()?;
        w.skip(24 + 4)?;
        out.materials.push((slot, object));
    }

    // FReferenceSkeleton: bone info, rest pose, name-to-index map.
    let bone_count = w.u32()? as usize;
    if bone_count > 4096 {
        return Err(Error::Format(format!("{bone_count} bones is implausible")));
    }
    for _ in 0..bone_count {
        let name = w.fname()?;
        let parent = w.u32()? as i32;
        out.bones.push(Bone {
            name,
            parent,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        });
    }
    let pose_count = w.u32()? as usize;
    if pose_count != bone_count {
        return Err(Error::Format(format!(
            "rest pose has {pose_count} transforms for {bone_count} bones"
        )));
    }
    for i in 0..pose_count {
        let mut quat = [0.0f32; 4];
        for q in &mut quat {
            *q = f64::from_bits(w.u64()?) as f32;
        }
        let mut t = [0.0f32; 3];
        for v in &mut t {
            *v = f64::from_bits(w.u64()?) as f32;
        }
        w.skip(24)?; // scale
        out.bones[i].rotation = quat;
        out.bones[i].translation = t;
    }
    let map_count = w.u32()? as usize;
    if map_count != bone_count {
        return Err(Error::Format(format!(
            "name map has {map_count} entries for {bone_count} bones"
        )));
    }
    w.skip(map_count * 12)?;
    if trace {
        eprintln!(
            "skeletal: {} materials, {} bones; render data at {:#x}",
            out.materials.len(),
            bone_count,
            w.pos
        );
    }

    // FSkeletalMeshRenderData: one leading word (always 1 so far), then the
    // LOD array.
    let leading = w.u32()?;
    if leading > 16 {
        return Err(Error::Format(format!("render-data lead word is {leading}")));
    }
    let lod_count = w.u32()?;
    if trace {
        eprintln!("  lead {leading}, {lod_count} LOD(s)");
    }
    if lod_count > 16 {
        return Err(Error::Format(format!("{lod_count} LODs is implausible")));
    }
    for lod_index in 0..lod_count {
        let mut lod = Lod::default();
        let _strip = w.u16()?;
        let cooked_out = w.u32()?;
        let inlined = w.u32()?;
        if trace {
            eprintln!(
                "  lod {lod_index}: cooked-out {cooked_out}, inlined {inlined}, at {:#x}",
                w.pos
            );
        }
        if cooked_out > 1 || inlined > 1 {
            return Err(Error::Format(format!(
                "lod {lod_index} flags {cooked_out}/{inlined} are not booleans"
            )));
        }
        if cooked_out != 0 {
            out.lods.push(lod);
            continue;
        }
        read_skeletal_lod(&mut w, &mut lod, inlined != 0, ubulk, ctx, trace)?;
        out.lods.push(lod);
    }

    // The Nanite resources follow the LOD array directly: this cook writes
    // no inlined-LOD counts before them, unlike the static-mesh render data.
    if trace {
        let at = w.pos;
        let tail: Vec<String> = data
            .get(at..(at + 64).min(data.len()))
            .unwrap_or(&[])
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        eprintln!(
            "after skeletal LODs at {at:#x} of {:#x}: {}",
            data.len(),
            tail.join(" ")
        );
    }
    let (nanite, report, note) = decode_nanite_tail(data, w.pos, bulk_map, ubulk, trace);
    out.nanite = nanite;
    out.nanite_report = report;
    out.nanite_note = note;
    Ok(out)
}

/// One `FSkeletalMeshLODRenderData`, past its cooked flags.
fn read_skeletal_lod(
    w: &mut Walker<'_>,
    lod: &mut Lod,
    inlined: bool,
    ubulk: Option<&[u8]>,
    ctx: &Ctx<'_>,
    trace: bool,
) -> Result<(), Error> {
    // RequiredBones, then the render sections.
    let required = w.u32()? as usize;
    if required > 4096 {
        return Err(Error::Format(format!(
            "{required} required bones is implausible"
        )));
    }
    w.skip(required * 2)?;

    let section_count = w.u32()?;
    if section_count > 256 {
        return Err(Error::Format(format!(
            "{section_count} sections is implausible"
        )));
    }
    let mut section_meta = Vec::with_capacity(section_count as usize);
    for _ in 0..section_count {
        section_meta.push(read_skeletal_section(w, lod, trace)?);
    }

    // A second bone-index array follows the sections (the LOD keeps both
    // ActiveBoneIndices and RequiredBones), then the total streamed-block
    // size — which is what lets the reader skip the skin-weight, colour and
    // profile tails it does not need: the next LOD starts exactly
    // `buffers_size` bytes after this word.
    let second = w.u32()? as usize;
    if second > 4096 {
        return Err(Error::Format(format!(
            "{second} post-section bones is implausible"
        )));
    }
    w.skip(second * 2)?;
    let buffers_size = w.u32()? as usize;

    if inlined {
        lod.inlined = true;
        let start = w.pos;
        read_skeletal_buffers(w, lod, &section_meta, trace)?;
        w.pos = start + buffers_size;
    } else {
        // Streamed: bulk header into the ubulk, then availability metadata.
        let flags = w.u32()?;
        let size64 = flags & 0x2000 != 0;
        let (_count, size_on_disk) = if size64 {
            (w.u64()? as usize, w.u64()? as usize)
        } else {
            (w.u32()? as usize, w.u32()? as usize)
        };
        let offset = w.u64()? as usize;
        if trace {
            eprintln!("    bulk: flags {flags:#x} size {size_on_disk} offset {offset:#x}");
        }
        if let Some(bulk) = ubulk {
            let slice = bulk
                .get(offset..offset + size_on_disk)
                .ok_or(Error::Eof(offset))?;
            let mut bw = Walker::new(ctx, slice);
            read_skeletal_buffers(&mut bw, lod, &section_meta, trace)?;
        }
    }
    Ok(())
}

struct SkeletalSectionMeta {
    base_vertex_index: u32,
    num_vertices: u32,
    bone_map: Vec<u16>,
}

/// One `FSkelMeshRenderSection`, empirically decoded for this cook.
fn read_skeletal_section(
    w: &mut Walker<'_>,
    lod: &mut Lod,
    trace: bool,
) -> Result<SkeletalSectionMeta, Error> {
    if trace {
        let peek = w.peek(192);
        eprint!("    section head at {:#x}:", w.pos);
        for (n, b) in peek.iter().enumerate() {
            if n % 16 == 0 {
                eprint!("\n      ");
            }
            eprint!("{b:02x} ");
        }
        eprintln!();
    }
    // The second strip byte's low bit drops the duplicated-vertex buffer: this
    // game keeps it, a stock cook without the skin cache does not.
    let strip = w.u16()?;
    let material_index = w.u16()? as i16 as i32;
    let base_index = w.u32()?;
    let num_triangles = w.u32()?;
    let _recompute_tangent = w.u32()?;
    let _recompute_tangent_channel = w.u8()?;
    let _cast_shadow = w.u32()?;
    let _visible_in_ray_tracing = w.u32()?;
    let base_vertex_index = w.u32()?;
    // Cloth mapping data, one array per cloth LOD bias.
    let cloth_lods = w.u32()? as usize;
    if cloth_lods > 8 {
        return Err(Error::Format(format!(
            "{cloth_lods} cloth LODs is implausible"
        )));
    }
    for _ in 0..cloth_lods {
        let n = w.u32()? as usize;
        w.skip(n * 96)?; // FMeshToMeshVertData
    }
    let bone_map_len = w.u32()? as usize;
    if bone_map_len > 4096 {
        return Err(Error::Format(format!(
            "{bone_map_len} bone-map entries is implausible"
        )));
    }
    let mut bone_map = Vec::with_capacity(bone_map_len);
    for _ in 0..bone_map_len {
        bone_map.push(w.u16()?);
    }
    let num_vertices = w.u32()?;
    let _max_bone_influences = w.u32()?;
    let _cloth_asset_index = w.u16()?;
    w.skip(20)?; // FClothingSectionData: guid + asset lod index
    if strip >> 8 & 1 == 0 {
        read_duplicated_vertices(w)?;
    }
    let _disabled = w.u32()?;
    if trace {
        eprintln!(
            "    section: mat {material_index}, first {base_index}, tris {num_triangles}, base_v {base_vertex_index}, verts {num_vertices}, bones {}, at {:#x}",
            bone_map.len(),
            w.pos
        );
    }
    lod.sections.push(Section {
        material_index,
        first_index: base_index,
        num_triangles,
    });
    Ok(SkeletalSectionMeta {
        base_vertex_index,
        num_vertices,
        bone_map,
    })
}

/// FDuplicatedVerticesBuffer: duplicated-vertex indices, then per-vertex
/// (index, length) pairs — plain arrays in this cook.
fn read_duplicated_vertices(w: &mut Walker<'_>) -> Result<(), Error> {
    let dup = w.u32()? as usize;
    if dup > 4_000_000 {
        return Err(Error::Format(format!(
            "{dup} duplicated vertices is implausible"
        )));
    }
    w.skip(dup * 4)?;
    let pairs = w.u32()? as usize;
    if pairs > 4_000_000 {
        return Err(Error::Format(format!(
            "{pairs} dup-index pairs is implausible"
        )));
    }
    w.skip(pairs * 8)?;
    Ok(())
}

/// `FSkeletalMeshLODRenderData::SerializeStreamedData`.
fn read_skeletal_buffers(
    w: &mut Walker<'_>,
    lod: &mut Lod,
    sections: &[SkeletalSectionMeta],
    trace: bool,
) -> Result<(), Error> {
    let _strip = w.u16()?;

    // FMultiSizeIndexContainer: index width byte, then bulk-serialized
    // indices.
    let index_size = w.u8()? as u32;
    let (i_elem, i_num) = (w.u32()?, w.u32()?);
    if trace {
        eprintln!(
            "    indices: width {index_size}, bulk {i_elem}x{i_num} at {:#x}",
            w.pos
        );
    }
    if index_size != 2 && index_size != 4 {
        return Err(Error::Format(format!("index width {index_size}")));
    }
    let index_bytes = w.bytes(i_elem as usize * i_num as usize)?;
    lod.indices = if index_size == 4 {
        index_bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    } else {
        index_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]) as u32)
            .collect()
    };

    read_buffers_positions_tangents(w, lod, trace)?;
    // Parse FSkinWeightVertexBuffer defensively; if layout differs on a rare mesh, keep rest-pose.
    let _ = read_skeletal_skin_weights(w, lod, sections, trace);
    Ok(())
}

/// Parse `FSkinWeightVertexBuffer` (`FSkinWeightDataVertexBuffer` + optional lookup)
/// and map each vertex's top 4 section-local bone influences to global skeleton bones.
fn read_skeletal_skin_weights(
    w: &mut Walker<'_>,
    lod: &mut Lod,
    sections: &[SkeletalSectionMeta],
    trace: bool,
) -> Result<(), Error> {
    let verts = lod.positions.len() / 3;
    if verts == 0 || sections.is_empty() {
        return Ok(());
    }
    if trace {
        let peek = w.peek(96);
        eprint!("    skin_weights_head at {:#x}:", w.pos);
        for (i, b) in peek.iter().enumerate() {
            if i % 16 == 0 {
                eprint!("\n      ");
            }
            eprint!("{b:02x} ");
        }
        eprintln!();
    }
    // UE 5 FSkinWeightDataVertexBuffer::SerializeMetaData:
    //   FStripDataFlags (u16)
    //   bVariableBonesPerVertex / flags (u32)
    //   MaxBoneInfluences (u32)
    //   NumBoneWeights (u32)
    //   NumVertices (u32)
    //   bUse16BitBoneIndex (u32)
    //   bUse16BitBoneWeight (u32)
    //   BulkSerialize(elem_size, elem_count, bytes)
    let _strip = w.u16()?;
    let flags_word = w.u32()?;
    let variable_bones = (flags_word & 1) != 0;
    let max_influences = w.u32()? as usize;
    let _num_bone_weights = w.u32()? as usize;
    let num_verts = w.u32()? as usize;
    let use_16bit_idx = w.u32()? != 0;
    let use_16bit_weight = w.u32()? != 0;

    if trace {
        eprintln!(
            "    skin weights: flags={flags_word:#x} var={variable_bones} max_inf={max_influences} num_verts={num_verts} (lod_verts={verts}) 16idx={use_16bit_idx} 16w={use_16bit_weight} at {:#x}",
            w.pos
        );
    }

    if num_verts != verts || max_influences == 0 || max_influences > 16 {
        return Err(Error::Format("unrecognized skin weight header".into()));
    }

    let (elem_size, elem_count) = (w.u32()? as usize, w.u32()? as usize);
    let data_bytes = w.bytes(elem_size.saturating_mul(elem_count))?;

    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    if variable_bones {
        // FSkinWeightLookupVertexBuffer
        let _lkp_strip = w.u16()?;
        let _lkp_var = w.u32()?;
        let lkp_verts = w.u32()? as usize;
        let (l_elem, l_num) = (w.u32()? as usize, w.u32()? as usize);
        let lkp_bytes = w.bytes(l_elem.saturating_mul(l_num))?;
        if lkp_verts == verts && lkp_bytes.len() >= verts * 4 {
            offsets.reserve(verts);
            counts.reserve(verts);
            for v in 0..verts {
                let raw = u32::from_le_bytes(lkp_bytes[v * 4..v * 4 + 4].try_into().unwrap());
                offsets.push((raw >> 8) as usize);
                counts.push((raw & 0xFF) as usize);
            }
        }
    }

    let idx_bytes = if use_16bit_idx { 2 } else { 1 };
    let w_bytes = if use_16bit_weight { 2 } else { 1 };
    let stride_per_inf = idx_bytes + w_bytes;

    // Build lookup from vertex index -> section bone_map.
    let global_bone = |v: usize, local: u16| -> u16 {
        for s in sections {
            let start = s.base_vertex_index as usize;
            let end = start + s.num_vertices as usize;
            if v >= start && v < end {
                return s.bone_map.get(local as usize).copied().unwrap_or(0);
            }
        }
        sections
            .first()
            .and_then(|s| s.bone_map.get(local as usize).copied())
            .unwrap_or(0)
    };

    let mut out_joints = vec![[0u16; 4]; verts];
    let mut out_weights = vec![[0u8; 4]; verts];

    if variable_bones && offsets.len() == verts {
        for v in 0..verts {
            let byte_off = offsets[v];
            let inf_cnt = counts[v].min(max_influences);
            let mut pairs: Vec<(u16, u16)> = Vec::with_capacity(inf_cnt);
            for k in 0..inf_cnt {
                let idx_pos = byte_off + k * idx_bytes;
                let w_pos = byte_off + inf_cnt * idx_bytes + k * w_bytes;
                if w_pos + w_bytes > data_bytes.len() {
                    break;
                }
                let lb = if use_16bit_idx {
                    u16::from_le_bytes([data_bytes[idx_pos], data_bytes[idx_pos + 1]])
                } else {
                    data_bytes[idx_pos] as u16
                };
                let wt = if use_16bit_weight {
                    u16::from_le_bytes([data_bytes[w_pos], data_bytes[w_pos + 1]])
                } else {
                    (data_bytes[w_pos] as u16) * 257
                };
                if wt > 0 {
                    pairs.push((global_bone(v, lb), wt));
                }
            }
            pack_top4_weights(&mut pairs, &mut out_joints[v], &mut out_weights[v]);
        }
    } else {
        let fixed_inf = max_influences;
        let v_stride = fixed_inf * stride_per_inf;
        for v in 0..verts {
            let base = v * v_stride;
            if base + v_stride > data_bytes.len() {
                break;
            }
            let mut pairs: Vec<(u16, u16)> = Vec::with_capacity(fixed_inf);
            for k in 0..fixed_inf {
                let idx_pos = base + k * idx_bytes;
                let w_pos = base + fixed_inf * idx_bytes + k * w_bytes;
                let lb = if use_16bit_idx {
                    u16::from_le_bytes([data_bytes[idx_pos], data_bytes[idx_pos + 1]])
                } else {
                    data_bytes[idx_pos] as u16
                };
                let wt = if use_16bit_weight {
                    u16::from_le_bytes([data_bytes[w_pos], data_bytes[w_pos + 1]])
                } else {
                    (data_bytes[w_pos] as u16) * 257
                };
                if wt > 0 {
                    pairs.push((global_bone(v, lb), wt));
                }
            }
            pack_top4_weights(&mut pairs, &mut out_joints[v], &mut out_weights[v]);
        }
    }

    lod.bone_indices = out_joints;
    lod.bone_weights = out_weights;
    Ok(())
}

fn pack_top4_weights(pairs: &mut Vec<(u16, u16)>, joints: &mut [u16; 4], weights: &mut [u8; 4]) {
    if pairs.is_empty() {
        weights[0] = 255;
        return;
    }
    pairs.sort_by(|a, b| b.1.cmp(&a.1));
    pairs.truncate(4);
    let sum: u32 = pairs.iter().map(|p| p.1 as u32).sum();
    if sum == 0 {
        weights[0] = 255;
        return;
    }
    let mut rem: u32 = 255;
    for (i, &(bone, w)) in pairs.iter().enumerate() {
        joints[i] = bone;
        if i + 1 == pairs.len() {
            weights[i] = rem.min(255) as u8;
        } else {
            let q = ((w as u32 * 255 + sum / 2) / sum).min(rem);
            weights[i] = q as u8;
            rem -= q;
        }
    }
}

fn unpack_tangents(tangents: &[u8], vertices: usize, high_precision: bool) -> (Vec<f32>, Vec<f32>) {
    let mut normals = Vec::with_capacity(vertices * 3);
    let mut tangents_xyzw = Vec::with_capacity(vertices * 4);
    for v in 0..vertices {
        if high_precision {
            let ta = v * 16;
            let tx = i16::from_le_bytes([tangents[ta], tangents[ta + 1]]) as f32 / 32767.0;
            let ty = i16::from_le_bytes([tangents[ta + 2], tangents[ta + 3]]) as f32 / 32767.0;
            let tz = i16::from_le_bytes([tangents[ta + 4], tangents[ta + 5]]) as f32 / 32767.0;
            let na = ta + 8;
            let nx = i16::from_le_bytes([tangents[na], tangents[na + 1]]) as f32 / 32767.0;
            let ny = i16::from_le_bytes([tangents[na + 2], tangents[na + 3]]) as f32 / 32767.0;
            let nz = i16::from_le_bytes([tangents[na + 4], tangents[na + 5]]) as f32 / 32767.0;
            let nw = i16::from_le_bytes([tangents[na + 6], tangents[na + 7]]);
            normals.extend_from_slice(&[nx, ny, nz]);
            tangents_xyzw.extend_from_slice(&[tx, ty, tz, if nw < 0 { -1.0 } else { 1.0 }]);
        } else {
            let ta = v * 8;
            let tx = tangents[ta] as i8 as f32 / 127.0;
            let ty = tangents[ta + 1] as i8 as f32 / 127.0;
            let tz = tangents[ta + 2] as i8 as f32 / 127.0;
            let na = ta + 4;
            let nx = tangents[na] as i8 as f32 / 127.0;
            let ny = tangents[na + 1] as i8 as f32 / 127.0;
            let nz = tangents[na + 2] as i8 as f32 / 127.0;
            let nw = tangents[na + 3] as i8;
            normals.extend_from_slice(&[nx, ny, nz]);
            tangents_xyzw.extend_from_slice(&[tx, ty, tz, if nw < 0 { -1.0 } else { 1.0 }]);
        }
    }
    (normals, tangents_xyzw)
}

/// The position + tangent/uv buffers shared with the static path, minus the
/// colour/index tail (the skeletal layout continues differently after them).
fn read_buffers_positions_tangents(
    w: &mut Walker<'_>,
    lod: &mut Lod,
    trace: bool,
) -> Result<(), Error> {
    let stride = w.u32()?;
    let vertices = w.u32()?;
    let (elem, num) = (w.u32()?, w.u32()?);
    if trace {
        eprintln!(
            "    positions: stride {stride} x{vertices}, bulk {elem}x{num} at {:#x}",
            w.pos
        );
    }
    if stride != 12 || elem != 12 || num != vertices {
        return Err(Error::Format(format!(
            "unexpected position buffer: stride {stride}, {vertices} vertices, bulk {elem}x{num}"
        )));
    }
    let raw = w.bytes(vertices as usize * 12)?;
    lod.positions = raw
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();

    let _strip = w.u16()?;
    let num_texcoords = w.u32()?;
    let verts2 = w.u32()?;
    let full_precision_uvs = w.u32()? != 0;
    let high_precision_tangents = w.u32()? != 0;
    if num_texcoords > 8 || verts2 != vertices {
        return Err(Error::Format(format!(
            "unexpected vertex buffer: {num_texcoords} texcoords, {verts2} vs {vertices} vertices"
        )));
    }
    let (t_elem, t_num) = (w.u32()?, w.u32()?);
    let tangent_size = if high_precision_tangents { 16 } else { 8 };
    if t_elem as usize * t_num as usize != tangent_size * vertices as usize {
        return Err(Error::Format(format!(
            "unexpected tangents: {t_elem}x{t_num} for {vertices} vertices"
        )));
    }
    let tangents = w.bytes(t_elem as usize * t_num as usize)?;
    let (normals, tangents_xyzw) = unpack_tangents(tangents, vertices as usize, high_precision_tangents);
    lod.normals = normals;
    lod.tangents = tangents_xyzw;
    let (u_elem, u_num) = (w.u32()?, w.u32()?);
    let uv_size = if full_precision_uvs { 8 } else { 4 };
    if u_elem as usize * u_num as usize != uv_size * num_texcoords as usize * vertices as usize {
        return Err(Error::Format(format!(
            "unexpected texcoords: {u_elem}x{u_num} for {vertices} vertices x{num_texcoords}"
        )));
    }
    let uv_raw = w.bytes(u_elem as usize * u_num as usize)?;
    read_uv_channels(lod, uv_raw, vertices, num_texcoords, full_precision_uvs)?;
    Ok(())
}

fn read_uv_channels(
    lod: &mut Lod,
    raw: &[u8],
    vertices: u32,
    channels: u32,
    full: bool,
) -> Result<(), Error> {
    let size = if full { 8 } else { 4 };
    if channels > 8 || raw.len() != vertices as usize * channels as usize * size {
        return Err(Error::Format(
            "UV buffer length/channel count mismatch".into(),
        ));
    }
    let mut decoded = vec![Vec::with_capacity(vertices as usize * 2); channels as usize];
    for v in 0..vertices as usize {
        for (channel, values) in decoded.iter_mut().enumerate() {
            let at = (v * channels as usize + channel) * size;
            let pair = if full {
                [
                    f32::from_le_bytes(raw[at..at + 4].try_into().unwrap()),
                    f32::from_le_bytes(raw[at + 4..at + 8].try_into().unwrap()),
                ]
            } else {
                [
                    half(u16::from_le_bytes([raw[at], raw[at + 1]])),
                    half(u16::from_le_bytes([raw[at + 2], raw[at + 3]])),
                ]
            };
            values.extend_from_slice(&pair);
        }
    }
    let mut decoded = decoded.into_iter();
    lod.uvs = decoded.next().unwrap_or_default();
    lod.extra_uvs = decoded.collect();
    lod.source_uv_channels = Some(channels);
    Ok(())
}

fn rgba_from_bgra(raw: &[u8]) -> Vec<u8> {
    raw.chunks_exact(4)
        .flat_map(|c| [c[2], c[1], c[0], c[3]])
        .collect()
}

/// IEEE half to f32.
fn half(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let frac = (bits & 0x3FF) as u32;
    let f = match (exp, frac) {
        (0, 0) => sign << 31,
        (0, _) => {
            // Subnormal: normalize.
            let mut e = 127 - 15 + 1;
            let mut f = frac;
            while f & 0x400 == 0 {
                f <<= 1;
                e -= 1;
            }
            (sign << 31) | ((e as u32) << 23) | ((f & 0x3FF) << 13)
        }
        (0x1F, 0) => (sign << 31) | 0x7F80_0000,
        (0x1F, _) => (sign << 31) | 0x7FC0_0000,
        _ => (sign << 31) | ((exp + 127 - 15) << 23) | (frac << 13),
    };
    f32::from_bits(f)
}

#[cfg(test)]
mod attribute_tests {
    use super::*;

    #[test]
    fn native_interleaved_float_uvs_keep_every_channel() {
        let values = [
            0.0f32, 0.5, -7.0, 12.0, 900.0, -300.0, 1.0, 2.0, 13.0, 14.0, 1024.0, 2048.0,
        ];
        let raw: Vec<u8> = values.into_iter().flat_map(f32::to_le_bytes).collect();
        let mut lod = Lod::default();
        read_uv_channels(&mut lod, &raw, 2, 3, true).unwrap();
        assert_eq!(lod.uvs, [0.0, 0.5, 1.0, 2.0]);
        assert_eq!(
            lod.extra_uvs,
            [
                vec![-7.0, 12.0, 13.0, 14.0],
                vec![900.0, -300.0, 1024.0, 2048.0]
            ]
        );
        assert_eq!(lod.source_uv_channels, Some(3));
        assert!(read_uv_channels(&mut lod, &raw[..raw.len() - 1], 2, 3, true).is_err());
    }

    #[test]
    fn half_uvs_and_absent_uvs_are_distinct_and_valid() {
        let values = [0u16, 0x3800, 0x3c00, 0x4000, 0x4200, 0x4400, 0x4500, 0x4600];
        let raw: Vec<u8> = values.into_iter().flat_map(u16::to_le_bytes).collect();
        let mut lod = Lod::default();
        read_uv_channels(&mut lod, &raw, 2, 2, false).unwrap();
        assert_eq!(lod.uvs, [0.0, 0.5, 3.0, 4.0]);
        assert_eq!(lod.extra_uvs, [vec![1.0, 2.0, 5.0, 6.0]]);
        read_uv_channels(&mut lod, &[], 2, 0, false).unwrap();
        assert!(lod.uvs.is_empty() && lod.extra_uvs.is_empty());
        assert_eq!(lod.source_uv_channels, Some(0));
    }

    #[test]
    fn native_bgra_masks_preserve_alpha_and_do_not_apply_gamma() {
        assert_eq!(
            rgba_from_bgra(&[1, 2, 3, 4, 50, 100, 150, 200]),
            [3, 2, 1, 4, 150, 100, 50, 200]
        );
    }
}
