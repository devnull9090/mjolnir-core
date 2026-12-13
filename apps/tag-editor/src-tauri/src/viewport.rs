//! Rust `wgpu` 3D Sapien viewport manager and scene/asset loaders.

use crate::catalog::Catalog;
use crate::geometry;
use crate::{
    decode_texture, load_model_geometry, patched_bytes, pending_for, resolve_mesh_material,
    resolve_object_render_refs, tag_by_ref, usmap, with_catalog, AppState, RenderMeshRef,
};
use blam_viewport::{
    compute_tangents, hsl_to_rgb, hue_of, placement_matrix, CameraMode,
    CollisionDef, DrawCall, GizmoAxis, GizmoMode, GpuContext, LineVertex, Mat4, MeshData,
    MeshInstance, MeshSubmesh, MeshVertex, NavmeshOverlay, PbrMaterial, PickTarget,
    PlacementItem, Quat, RayHit, RayVisual, RenderMode, Scene, SpawnItem, TextureData,
    TriggerVolumeItem, Vec3, Viewport, INST_FLAG_ALPHA_MASK, INST_FLAG_FLAT, INST_FLAG_SKINNED,
    INST_FLAG_TEXTURED, PICK_NONE, PICK_WORLD_MIN,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::State;

#[derive(Clone)]
pub struct SkelBoneBind {
    pub ue_name: String,
    pub parent: i32,
    pub jmad_node: Option<usize>,
    pub ue_rest_world: Mat4,
}

pub struct ViewportSession {
    pub vp: Viewport,
    pub scenario_index: Option<usize>,
    pub model_index: Option<usize>,
    pub mission: Option<String>,
    /// Cache of `(catalog texture index, srgb)` -> viewport TextureId.
    pub tex_cache: HashMap<(usize, bool), u32>,
    /// Cache of UE mesh package/key -> viewport MeshId.
    pub ue_mesh_cache: HashMap<String, Option<u32>>,
    /// Active animation state when viewing a model/jmad tag.
    pub anim: Option<crate::jmad::LoadedAnimation>,
    /// Original rest-pose collision meshes & skeleton nodes for animation re-posing.
    pub model_geo: Option<geometry::ModelGeometry>,
    /// Uploaded GPU mesh IDs for `model_geo.meshes`: `(mesh_id, node_index, rgba)`.
    pub model_collision_parts: Vec<(u32, i32, [f32; 4])>,
    /// Base render mesh transforms (to re-pose root when animating if needed).
    pub model_render_meshes: Vec<(u32, Mat4)>,
    /// UE skeletal bone-to-jmad mapping for GPU skinning deformation.
    pub skel_bones: Vec<SkelBoneBind>,
    pub skel_node_rest: Vec<Mat4>,
    pub skel_render_xform: Mat4,
    pub skel_render_xform_inv: Mat4,
    /// Cached World Partition cell centers `(cell_id, package, center_blam)` for spatial streaming.
    pub cell_centers: Vec<(String, String, Vec3)>,
    pub cell_centers_mission: Option<String>,
}

impl ViewportSession {
    pub fn new(ctx: Arc<GpuContext>) -> Self {
        Self {
            vp: Viewport::new(ctx),
            scenario_index: None,
            model_index: None,
            mission: None,
            tex_cache: HashMap::new(),
            ue_mesh_cache: HashMap::new(),
            anim: None,
            model_geo: None,
            model_collision_parts: Vec::new(),
            model_render_meshes: Vec::new(),
            skel_bones: Vec::new(),
            skel_node_rest: Vec::new(),
            skel_render_xform: Mat4::IDENTITY,
            skel_render_xform_inv: Mat4::IDENTITY,
            cell_centers: Vec::new(),
            cell_centers_mission: None,
        }
    }
}

#[derive(Default)]
pub struct ViewportManager {
    gpu: OnceLock<Result<Arc<GpuContext>, String>>,
    pub sessions: Mutex<HashMap<String, ViewportSession>>,
}

impl ViewportManager {
    pub fn gpu(&self) -> Result<Arc<GpuContext>, String> {
        self.gpu
            .get_or_init(GpuContext::new)
            .as_ref()
            .map(Arc::clone)
            .map_err(Clone::clone)
    }

    pub fn with_session<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut ViewportSession) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut guard = self.sessions.lock().map_err(|e| e.to_string())?;
        let session = guard
            .get_mut(id)
            .ok_or_else(|| format!("viewport {id:?} is not open"))?;
        f(session)
    }

    pub fn get_or_create_session(&self, id: &str) -> Result<(), String> {
        let ctx = self.gpu()?;
        let mut guard = self.sessions.lock().map_err(|e| e.to_string())?;
        guard
            .entry(id.to_string())
            .or_insert_with(|| ViewportSession::new(ctx));
        Ok(())
    }

    pub fn replace_session<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut ViewportSession) -> Result<T, String>,
    ) -> Result<T, String> {
        let ctx = self.gpu()?;
        let mut session = ViewportSession::new(ctx);
        let res = f(&mut session)?;
        let mut guard = self.sessions.lock().map_err(|e| e.to_string())?;
        guard.insert(id.to_string(), session);
        Ok(res)
    }
}

// ---------------------------------------------------------------------------
// Shared geometry/texture upload helpers

pub fn upload_catalog_texture(
    vp: &mut Viewport,
    tex_cache: &mut HashMap<(usize, bool), u32>,
    c: &Catalog,
    tex_index: usize,
    srgb: bool,
) -> Option<u32> {
    if let Some(&id) = tex_cache.get(&(tex_index, srgb)) {
        return Some(id);
    }
    let (_tex, img) = decode_texture(c, tex_index, 1024).ok()?;
    let id = vp.scene.add_texture(TextureData {
        width: img.width,
        height: img.height,
        rgba: img.rgba,
        srgb,
    });
    tex_cache.insert((tex_index, srgb), id);
    Some(id)
}

/// Convert a cooked Unreal `Lod` + material slots into a Blam-space `MeshData`
/// (`cm -> wu`, Y-mirrored, full PBR material maps, tangents, and skeletal weights).
pub fn build_ue_mesh_data(
    vp: &mut Viewport,
    tex_cache: &mut HashMap<(usize, bool), u32>,
    c: &Catalog,
    usmap: &ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    package: &ue_asset::zen::Package,
    lod: &ue_asset::mesh::Lod,
    materials: &[(String, i32)],
) -> Option<MeshData> {
    if lod.positions.is_empty() || lod.indices.len() <= 3 {
        return None;
    }

    let resolved_mats: Vec<crate::MeshMaterial> = materials
        .iter()
        .map(|(slot, obj)| resolve_mesh_material(c, usmap, scripts, package, slot, *obj))
        .collect();

    let vert_count = lod.positions.len() / 3;
    let has_cooked_tangents = lod.tangents.len() >= vert_count * 4;
    let has_skin = !lod.bone_weights.is_empty() && !lod.bone_indices.is_empty();

    let get_pos = |vi: usize| -> [f32; 3] {
        if vi < vert_count {
            [
                lod.positions[vi * 3] / blam_viewport::CM_PER_WU,
                -lod.positions[vi * 3 + 1] / blam_viewport::CM_PER_WU,
                lod.positions[vi * 3 + 2] / blam_viewport::CM_PER_WU,
            ]
        } else {
            [0.0; 3]
        }
    };
    let get_nrm = |vi: usize| -> [f32; 3] {
        if vi * 3 + 2 < lod.normals.len() {
            [
                lod.normals[vi * 3],
                -lod.normals[vi * 3 + 1],
                lod.normals[vi * 3 + 2],
            ]
        } else {
            [0.0, 0.0, 1.0]
        }
    };
    let get_tan = |vi: usize| -> [f32; 4] {
        if vi * 4 + 3 < lod.tangents.len() {
            // Y-mirror flips handedness w.
            [
                lod.tangents[vi * 4],
                -lod.tangents[vi * 4 + 1],
                lod.tangents[vi * 4 + 2],
                -lod.tangents[vi * 4 + 3],
            ]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        }
    };
    let get_uv = |vi: usize| -> [f32; 2] {
        if vi * 2 + 1 < lod.uvs.len() {
            [lod.uvs[vi * 2], lod.uvs[vi * 2 + 1]]
        } else {
            [0.0, 0.0]
        }
    };

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut submeshes = Vec::new();

    let sections: Vec<(i32, u32, u32)> = if lod.sections.is_empty() {
        vec![(0, 0, (lod.indices.len() / 3) as u32)]
    } else {
        lod.sections
            .iter()
            .map(|s| (s.material_index, s.first_index, s.num_triangles))
            .collect()
    };

    for (mat_idx, first_idx, num_tris) in sections {
        let start_out = indices.len() as u32;
        let idx_start = first_idx as usize;
        let idx_end = (idx_start + num_tris as usize * 3).min(lod.indices.len());
        if idx_end <= idx_start {
            continue;
        }

        let mat = resolved_mats
            .get(mat_idx.max(0) as usize)
            .or_else(|| resolved_mats.first());
        if mat.is_some_and(|m| m.is_decal && m.texture.is_none()) {
            continue;
        }

        let albedo_tex = mat
            .and_then(|m| m.texture)
            .and_then(|ti| upload_catalog_texture(vp, tex_cache, c, ti, true));
        let normal_tex = mat
            .and_then(|m| m.normal_texture)
            .and_then(|ti| upload_catalog_texture(vp, tex_cache, c, ti, false));
        let orm_tex = mat
            .and_then(|m| m.orm_texture)
            .and_then(|ti| upload_catalog_texture(vp, tex_cache, c, ti, false));
        let emissive_tex = mat
            .and_then(|m| m.emissive_texture)
            .and_then(|ti| upload_catalog_texture(vp, tex_cache, c, ti, true));
        let opacity_tex = mat
            .and_then(|m| m.opacity_texture)
            .and_then(|ti| upload_catalog_texture(vp, tex_cache, c, ti, false));

        let alpha = if mat.is_some_and(|m| m.translucent) {
            mat.and_then(|m| m.tint)
                .map(|t| t[3] as f32)
                .unwrap_or(0.36)
                .clamp(0.15, 0.85)
        } else {
            1.0
        };
        let tint = if albedo_tex.is_some() {
            [1.0, 1.0, 1.0, alpha]
        } else if let Some(t) = mat.and_then(|m| m.tint) {
            [t[0] as f32, t[1] as f32, t[2] as f32, alpha]
        } else {
            let hue = ((mat_idx.max(0) as f32) * 0.31) % 1.0;
            let rgb = hsl_to_rgb(hue, 0.14, 0.56);
            [rgb[0], rgb[1], rgb[2], alpha]
        };

        let emissive = match (mat.and_then(|m| m.emissive_color), emissive_tex.is_some()) {
            (Some(ec), _) => [ec[0] as f32, ec[1] as f32, ec[2] as f32, 0.0],
            (None, true) => [4.2, 4.2, 4.2, 0.0],
            (None, false) => [0.0, 0.0, 0.0, 0.0],
        };
        let roughness = if orm_tex.is_some() {
            mat.and_then(|m| m.roughness).unwrap_or(1.0).clamp(0.05, 1.5)
        } else {
            mat.and_then(|m| m.roughness).unwrap_or(0.68).clamp(0.05, 0.99)
        };
        let metallic = if orm_tex.is_some() {
            mat.and_then(|m| m.metallic).unwrap_or(1.0).clamp(0.0, 1.0)
        } else {
            mat.and_then(|m| m.metallic).unwrap_or(0.0).clamp(0.0, 1.0)
        };
        let alpha_masked = mat.is_some_and(|m| m.alpha_masked || m.opacity_texture.is_some());
        let alpha_cutoff = if alpha_masked {
            mat.and_then(|m| m.alpha_cutoff).unwrap_or(0.35).clamp(0.05, 0.95)
        } else {
            0.0
        };
        let two_sided = mat.is_some_and(|m| m.two_sided);

        let mat_id = vp.scene.add_material(PbrMaterial {
            base_color: tint,
            emissive,
            roughness,
            metallic,
            ao_strength: 1.0,
            alpha_cutoff,
            albedo_tex,
            normal_tex,
            orm_tex,
            emissive_tex,
            opacity_tex,
            two_sided,
        });

        let mut remap: HashMap<u32, u32> = HashMap::new();
        for &src in &lod.indices[idx_start..idx_end] {
            let dst = *remap.entry(src).or_insert_with(|| {
                let vi = src as usize;
                let id = vertices.len() as u32;
                let joints = lod.bone_indices.get(vi).copied().unwrap_or([0; 4]);
                let weights = lod.bone_weights.get(vi).copied().unwrap_or([0; 4]);
                vertices.push(MeshVertex {
                    pos: get_pos(vi),
                    normal: get_nrm(vi),
                    tangent: get_tan(vi),
                    uv: get_uv(vi),
                    color: [1.0; 4],
                    joints,
                    weights,
                    _pad: 0,
                });
                id
            });
            indices.push(dst);
        }

        let count = indices.len() as u32 - start_out;
        if count > 0 {
            let mut flags = INST_FLAG_TEXTURED;
            if has_skin {
                flags |= INST_FLAG_SKINNED;
            }
            if alpha_cutoff > 0.0 {
                flags |= INST_FLAG_ALPHA_MASK;
            }
            submeshes.push(MeshSubmesh {
                first_index: start_out,
                index_count: count,
                texture: albedo_tex,
                material: Some(mat_id),
                tint: [1.0, 1.0, 1.0, 1.0],
                flags,
            });
        }
    }

    if indices.is_empty() {
        return None;
    }
    if !has_cooked_tangents {
        compute_tangents(&mut vertices, &indices);
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    Some(MeshData {
        vertices,
        indices,
        submeshes,
        bounds_min,
        bounds_max,
    })
}

fn load_cooked_mesh_by_name(
    vp: &mut Viewport,
    tex_cache: &mut HashMap<(usize, bool), u32>,
    ue_mesh_cache: &mut HashMap<String, Option<u32>>,
    c: &Catalog,
    usmap: &ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    package_name: &str,
    skeletal: bool,
    export_override: Option<usize>,
    prefer_nanite: bool,
) -> Option<u32> {
    let cache_key = match export_override {
        Some(e) => format!("{package_name}#e{e}"),
        None => package_name.to_string(),
    };
    if let Some(cached) = ue_mesh_cache.get(&cache_key) {
        return *cached;
    }

    let built = (|| {
        let data = c.read_package(package_name)?;
        let ubulk = c.read_package_bulk(package_name);
        let package = ue_asset::zen::Package::parse(&data).ok()?;
        let export = match export_override {
            Some(e) => e,
            None => {
                let wanted = if skeletal { "SkeletalMesh" } else { "StaticMesh" };
                package
                    .exports
                    .iter()
                    .position(|e| scripts.leaf(e.class) == Some(wanted))?
            }
        };
        let bytes = package.export_data(&data, export).ok()?;
        let ctx = ue_asset::unversioned::Ctx {
            usmap,
            names: &package.names,
        };
        let bulk_map = ue_asset::mesh::bulk_map_of(&data);
        let sm = if skeletal {
            let sk = ue_asset::mesh::parse_skeletal_mesh_with_bulk_map(
                &ctx,
                bytes,
                ubulk.as_deref(),
                &bulk_map,
            )
            .ok()?;
            ue_asset::mesh::StaticMeshData {
                materials: sk.materials,
                lods: sk.lods,
                nanite: sk.nanite,
                nanite_report: sk.nanite_report,
                nanite_note: sk.nanite_note,
                lod_span: sk.lod_span,
            }
        } else {
            ue_asset::mesh::parse_static_mesh_with_bulk_map(
                &ctx,
                bytes,
                ubulk.as_deref(),
                &bulk_map,
            )
            .ok()?
        };

        let lod = if prefer_nanite {
            sm.preferred().map(|(l, _)| l)
        } else {
            sm.lods
                .iter()
                .find(|l| l.indices.len() > 3)
                .or(sm.nanite.as_ref())
        }?;

        let mesh_data = build_ue_mesh_data(vp, tex_cache, c, usmap, scripts, &package, lod, &sm.materials)?;
        Some(vp.scene.add_mesh(mesh_data))
    })();

    ue_mesh_cache.insert(cache_key, built);
    built
}

fn load_catalog_mesh_index_with_bones(
    vp: &mut Viewport,
    tex_cache: &mut HashMap<(usize, bool), u32>,
    ue_mesh_cache: &mut HashMap<String, Option<u32>>,
    c: &Catalog,
    usmap: &ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    mesh_index: usize,
    prefer_nanite: bool,
) -> Option<(u32, Vec<ue_asset::mesh::Bone>)> {
    let entry = c.meshes.get(mesh_index)?;
    let key = format!("catmesh:{mesh_index}:n{prefer_nanite}");
    let data = c.read_mesh_uasset(mesh_index).ok()?;
    let ubulk = c.read_mesh_ubulk(mesh_index).ok()?;
    let package = ue_asset::zen::Package::parse(&data).ok()?;
    let wanted = if entry.skeletal { "SkeletalMesh" } else { "StaticMesh" };
    let export = package
        .exports
        .iter()
        .position(|e| scripts.leaf(e.class) == Some(wanted))?;
    let bytes = package.export_data(&data, export).ok()?;
    let ctx = ue_asset::unversioned::Ctx {
        usmap,
        names: &package.names,
    };
    let bulk_map = ue_asset::mesh::bulk_map_of(&data);
    let mut bones = Vec::new();
    let sm = if entry.skeletal {
        let sk = ue_asset::mesh::parse_skeletal_mesh_with_bulk_map(
            &ctx,
            bytes,
            ubulk.as_deref(),
            &bulk_map,
        )
        .ok()?;
        bones = sk.bones;
        ue_asset::mesh::StaticMeshData {
            materials: sk.materials,
            lods: sk.lods,
            nanite: sk.nanite,
            nanite_report: sk.nanite_report,
            nanite_note: sk.nanite_note,
            lod_span: sk.lod_span,
        }
    } else {
        ue_asset::mesh::parse_static_mesh_with_bulk_map(
            &ctx,
            bytes,
            ubulk.as_deref(),
            &bulk_map,
        )
        .ok()?
    };

    if let Some(Some(cached)) = ue_mesh_cache.get(&key) {
        return Some((*cached, bones));
    }
    let lod = if prefer_nanite {
        sm.preferred().map(|(l, _)| l)
    } else {
        // When skinning/classic LOD is requested, pick a real detailed classic LOD (>= 36 indices)
        // rather than a 1–4 triangle Nanite placeholder stub.
        sm.lods
            .iter()
            .find(|l| !l.bone_weights.is_empty() && l.indices.len() >= 36)
            .or_else(|| sm.lods.iter().find(|l| l.indices.len() >= 36))
            .or(sm.nanite.as_ref())
            .or_else(|| sm.lods.iter().find(|l| l.indices.len() > 3))
    }?;
    let md = build_ue_mesh_data(vp, tex_cache, c, usmap, scripts, &package, lod, &sm.materials)?;
    let mid = vp.scene.add_mesh(md);
    ue_mesh_cache.insert(key, Some(mid));
    Some((mid, bones))
}

fn load_catalog_mesh_index(
    vp: &mut Viewport,
    tex_cache: &mut HashMap<(usize, bool), u32>,
    ue_mesh_cache: &mut HashMap<String, Option<u32>>,
    c: &Catalog,
    usmap: &ue_asset::Usmap,
    scripts: &ue_asset::zen::ScriptObjects,
    mesh_index: usize,
    prefer_nanite: bool,
) -> Option<u32> {
    let key = format!("catmesh:{mesh_index}:n{prefer_nanite}");
    if let Some(cached) = ue_mesh_cache.get(&key) {
        return *cached;
    }
    let built = load_catalog_mesh_index_with_bones(
        vp,
        tex_cache,
        ue_mesh_cache,
        c,
        usmap,
        scripts,
        mesh_index,
        prefer_nanite,
    )
    .map(|(mid, _)| mid);
    if built.is_none() {
        ue_mesh_cache.insert(key, None);
    }
    built
}

// ---------------------------------------------------------------------------
// SBSP builder (splits visible materials vs invisible collision surfaces)

fn build_sbsp_mesh_pair(wm: &geometry::WorldMesh) -> (Option<MeshData>, Option<MeshData>) {
    let vert_count = wm.positions.len() / 3;
    let tri_count = wm.indices.len() / 3;
    if vert_count == 0 || tri_count == 0 {
        return (None, None);
    }

    let mut buckets: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
    let mut invis_indices: Vec<u32> = Vec::new();

    for t in 0..tri_count {
        let fw = wm.flags.get(t).copied().unwrap_or(0);
        let sflags = (fw & 0xffff) as u16;
        let i0 = wm.indices[t * 3];
        let i1 = wm.indices[t * 3 + 1];
        let i2 = wm.indices[t * 3 + 2];
        if (sflags & 0x02) != 0 {
            invis_indices.extend_from_slice(&[i0, i1, i2]);
        } else {
            let mat = (fw >> 16) as u16;
            buckets.entry(mat).or_default().extend_from_slice(&[i0, i1, i2]);
        }
    }

    let get_pos = |vi: u32| -> [f32; 3] {
        let i = vi as usize;
        if i < vert_count {
            [wm.positions[i * 3], wm.positions[i * 3 + 1], wm.positions[i * 3 + 2]]
        } else {
            [0.0; 3]
        }
    };

    let visible = if buckets.is_empty() {
        None
    } else {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (mat, tri_idxs) in buckets {
            let hue = ((mat as f32) * 0.618034) % 1.0;
            let light = 0.44 + (((mat as f32) * 0.37) % 0.22);
            let rgb = hsl_to_rgb(hue, 0.16, light);
            let color = [rgb[0], rgb[1], rgb[2], 1.0];
            let mut remap: HashMap<u32, u32> = HashMap::new();
            for src in tri_idxs {
                let dst = *remap.entry(src).or_insert_with(|| {
                    let id = vertices.len() as u32;
                    vertices.push(MeshVertex::simple(
                        get_pos(src),
                        [0.0, 0.0, 1.0],
                        [0.0, 0.0],
                        color,
                    ));
                    id
                });
                indices.push(dst);
            }
        }
        let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
        let index_count = indices.len() as u32;
        Some(MeshData {
            vertices,
            indices,
            submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], INST_FLAG_FLAT)],
            bounds_min,
            bounds_max,
        })
    };

    let invisible = if invis_indices.is_empty() {
        None
    } else {
        Some(MeshData::from_positions_indices(
            &wm.positions,
            invis_indices,
            [1.0, 1.0, 1.0, 1.0],
            INST_FLAG_FLAT,
        ))
    };

    (visible, invisible)
}

pub fn add_sbsp_to_viewport(vp: &mut Viewport, sbsp_bytes: &[u8]) -> Result<(), String> {
    let parsed = geometry::parse_sbsp_world(sbsp_bytes)?;
    let bsp_tree = blam_sbsp::pathfinding::shell_collision(sbsp_bytes).ok();

    let mut def_vis_ids: Vec<Option<u32>> = Vec::with_capacity(parsed.defs.len());
    let mut def_invis_ids: Vec<Option<u32>> = Vec::with_capacity(parsed.defs.len());
    let mut col_defs: Vec<CollisionDef> = Vec::with_capacity(parsed.defs.len());

    for def in &parsed.defs {
        col_defs.push(CollisionDef::from_buffers(
            &def.positions,
            def.indices.clone(),
            def.flags.clone(),
        ));
        let (vis, invis) = build_sbsp_mesh_pair(def);
        def_vis_ids.push(vis.map(|m| vp.scene.add_mesh(m)));
        def_invis_ids.push(invis.map(|m| vp.scene.add_mesh(m)));
    }

    let mut col_world_meshes = Vec::new();
    if let Some(world) = &parsed.world {
        col_world_meshes.push(CollisionDef::from_buffers(
            &world.positions,
            world.indices.clone(),
            world.flags.clone(),
        ));
        let (vis, invis) = build_sbsp_mesh_pair(world);
        if let Some(m) = vis {
            let mid = vp.scene.add_mesh(m);
            vp.scene.collision_draws.push(DrawCall {
                mesh_id: mid,
                instances: vec![MeshInstance::new(
                    Mat4::IDENTITY,
                    [1.0; 4],
                    PICK_WORLD_MIN,
                    INST_FLAG_FLAT,
                )],
            });
        }
        if let Some(m) = invis {
            let mid = vp.scene.add_mesh(m);
            vp.scene.invisible_collision_draws.push(DrawCall {
                mesh_id: mid,
                instances: vec![MeshInstance::new(
                    Mat4::IDENTITY,
                    [0.85, 0.36, 0.25, 0.26],
                    PICK_NONE,
                    INST_FLAG_FLAT,
                )],
            });
        }
    }

    let mut by_def_vis: HashMap<u32, Vec<MeshInstance>> = HashMap::new();
    let mut by_def_invis: HashMap<u32, Vec<MeshInstance>> = HashMap::new();
    let mut col_instances: Vec<(usize, Mat4)> = Vec::new();

    for inst in &parsed.instances {
        let s = if inst.scale > 0.0 { inst.scale } else { 1.0 };
        let mat = Mat4::from_basis(
            Vec3::from_array(inst.forward),
            Vec3::from_array(inst.left),
            Vec3::from_array(inst.up),
            s,
            Vec3::from_array(inst.position),
        );
        let d = inst.def as usize;
        col_instances.push((d, mat));
        if let Some(Some(mid)) = def_vis_ids.get(d) {
            by_def_vis.entry(*mid).or_default().push(MeshInstance::new(
                mat,
                [1.0; 4],
                PICK_WORLD_MIN,
                INST_FLAG_FLAT,
            ));
        }
        if let Some(Some(mid)) = def_invis_ids.get(d) {
            by_def_invis.entry(*mid).or_default().push(MeshInstance::new(
                mat,
                [0.85, 0.36, 0.25, 0.26],
                PICK_NONE,
                INST_FLAG_FLAT,
            ));
        }
    }

    for (mesh_id, instances) in by_def_vis {
        vp.scene.collision_draws.push(DrawCall { mesh_id, instances });
    }
    for (mesh_id, instances) in by_def_invis {
        vp.scene
            .invisible_collision_draws
            .push(DrawCall { mesh_id, instances });
    }

    vp.collision
        .add_sbsp(col_defs, col_world_meshes, col_instances, bsp_tree);
    Ok(())
}

// ---------------------------------------------------------------------------
// Object / Model mesh assembly (used by both Scenario placements and ModelViewer)

fn render_refs_transform(r: &RenderMeshRef) -> Mat4 {
    let loc = Vec3::new(
        (r.location[0] as f32) / blam_viewport::CM_PER_WU,
        -(r.location[1] as f32) / blam_viewport::CM_PER_WU,
        (r.location[2] as f32) / blam_viewport::CM_PER_WU,
    );
    let q = if let Some(q) = r.quat {
        // Mirror Y across quaternion: (x, -y, z, w) -> conjugate-like reflection for right-handed flip.
        Quat::from_xyzw([-q[0] as f32, q[1] as f32, -q[2] as f32, q[3] as f32])
    } else {
        // FRotator [pitch, yaw, roll] deg -> UE rotation, mirrored in Y.
        let p = (r.rotation[0] as f32).to_radians();
        let y = -(r.rotation[1] as f32).to_radians();
        let roll = -(r.rotation[2] as f32).to_radians();
        Quat::from_axis_angle(Vec3::Z, y)
            .mul(Quat::from_axis_angle(Vec3::Y, p))
            .mul(Quat::from_axis_angle(Vec3::X, roll))
    };
    let s = Vec3::new(r.scale[0] as f32, r.scale[1] as f32, r.scale[2] as f32);
    Mat4::from_scale_rotation_translation(s, q, loc)
}

fn category_color(block: &str) -> [f32; 4] {
    let hue = match block {
        "vehicles" => 0.32,
        "bipeds" => 0.02,
        "weapons" => 0.12,
        "equipment" => 0.55,
        "machines" => 0.68,
        "controls" => 0.78,
        "crates" => 0.08,
        "scenery" => 0.45,
        "effect scenery" => 0.88,
        _ => hue_of(block),
    };
    let rgb = hsl_to_rgb(hue, 0.55, 0.60);
    [rgb[0], rgb[1], rgb[2], 1.0]
}

fn build_collision_proxy_mesh(geo: &geometry::ModelGeometry, color: [f32; 4]) -> Option<MeshData> {
    if geo.meshes.is_empty() {
        return None;
    }
    let worlds = rest_node_worlds(&geo.nodes);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for m in &geo.meshes {
        let world = if m.node >= 0 && (m.node as usize) < worlds.len() {
            worlds[m.node as usize]
        } else {
            Mat4::IDENTITY
        };
        let mut remap: HashMap<u32, u32> = HashMap::new();
        for t in 0..(m.indices.len() / 3) {
            if (m.flags.get(t).copied().unwrap_or(0) & 0x02) != 0 {
                continue;
            }
            for k in 0..3 {
                let src = m.indices[t * 3 + k];
                let dst = *remap.entry(src).or_insert_with(|| {
                    let si = src as usize;
                    let p = if si * 3 + 2 < m.positions.len() {
                        world.transform_point(Vec3::new(
                            m.positions[si * 3],
                            m.positions[si * 3 + 1],
                            m.positions[si * 3 + 2],
                        ))
                    } else {
                        Vec3::ZERO
                    };
                    let id = vertices.len() as u32;
                    vertices.push(MeshVertex::simple(
                        p.to_array(),
                        [0.0, 0.0, 1.0],
                        [0.0, 0.0],
                        color,
                    ));
                    id
                });
                indices.push(dst);
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    let index_count = indices.len() as u32;
    Some(MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], INST_FLAG_FLAT)],
        bounds_min,
        bounds_max,
    })
}

pub fn rest_node_worlds(nodes: &[geometry::SkeletonNode]) -> Vec<Mat4> {
    let mut worlds: Vec<Mat4> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_xyzw(n.rotation),
            Vec3::from_array(n.translation),
        );
        let w = if n.parent >= 0 && (n.parent as usize) < i {
            worlds[n.parent as usize].mul(local)
        } else {
            local
        };
        worlds.push(w);
    }
    worlds
}

// ---------------------------------------------------------------------------
// High-level Scene Loaders (callable directly by E2E tests & Tauri commands)

#[derive(Serialize)]
pub struct ScenarioOpenReport {
    pub bsps: usize,
    pub placements: usize,
    pub spawns: usize,
    pub triggers: usize,
    pub player_starts: usize,
    pub mission: String,
}

pub fn open_scenario_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    scenario_index: usize,
    scenario_bytes: &[u8],
) -> Result<ScenarioOpenReport, String> {
    let entry = c.entry(scenario_index).ok_or("tag index out of range")?;
    if entry.group != "scenario" {
        return Err(format!("{} is not a scenario", entry.short));
    }
    let mission = entry
        .short
        .rsplit('/')
        .next()
        .unwrap_or(&entry.short)
        .to_string();

    session.vp.scene = Scene::new();
    session.vp.collision.clear();
    session.tex_cache.clear();
    session.ue_mesh_cache.clear();
    session.scenario_index = Some(scenario_index);
    session.model_index = None;
    session.mission = Some(mission.clone());
    session.anim = None;
    session.model_geo = None;
    session.model_collision_parts.clear();
    session.model_render_meshes.clear();
    session.skel_bones.clear();
    session.skel_node_rest.clear();
    session.skel_render_xform = Mat4::IDENTITY;
    session.skel_render_xform_inv = Mat4::IDENTITY;
    session.cell_centers.clear();
    session.cell_centers_mission = None;

    let layout = geometry::scenario_layout(scenario_bytes)?;

    let mut bsp_count = 0;
    for bsp_path in &layout.bsps {
        if let Some(bi) = tag_by_ref(c, "scenario_structure_bsp", bsp_path) {
            if let Ok(bytes) = c.read_tag(bi) {
                add_sbsp_to_viewport(&mut session.vp, &bytes)?;
                bsp_count += 1;
            }
        }
    }

    let usmap = usmap().ok();
    let scripts = c.script_objects();

    // Generically extract LevelAtmosphere from the mission's persistent level when available.
    if let (Some(usmap), Some(scripts)) = (usmap, scripts) {
        if let Some(persistent_pkg) = c.level_cells(&mission).first() {
            if let Some(bytes) = c.read_package(persistent_pkg) {
                let load_pkg = |name: &str| c.read_package(name);
                let reader = ue_asset::level::CellReader::new(usmap, scripts, &load_pkg);
                if let Ok(la) = reader.read_atmosphere(&bytes) {
                    let atmo = &mut session.vp.scene.atmosphere;
                    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    if let Some(d) = la.sun_dir {
                        if d[2] > 0.12 {
                            atmo.sun_dir = Vec3::new(d[0], -d[1], d[2]).normalized().to_array();
                        }
                    }
                    if let Some(sc) = la.sun_color {
                        if luma(sc) > 0.08 {
                            atmo.sun_color = sc;
                        }
                    }
                    if let Some(si) = la.sun_intensity {
                        let s = if si > 15.0 { si / 10.0 } else { si };
                        atmo.sun_intensity = s.clamp(2.2, 6.5);
                    }
                    if let Some(sky) = la.sky_color {
                        if luma(sky) > 0.08 {
                            atmo.sky_zenith = [sky[0] * 0.45, sky[1] * 0.65, sky[2]].map(|v| v.clamp(0.02, 1.0));
                            atmo.sky_horizon = [
                                (sky[0] * 0.75 + 0.18).clamp(0.05, 1.0),
                                (sky[1] * 0.85 + 0.14).clamp(0.05, 1.0),
                                (sky[2] * 0.92 + 0.10).clamp(0.05, 1.0),
                            ];
                        }
                    }
                    if let Some(fc) = la.fog_color {
                        if luma(fc) > 0.04 {
                            atmo.fog_color = fc;
                        }
                    }
                    if let Some(fd) = la.fog_density {
                        atmo.fog_density = fd.clamp(0.0, 0.05);
                    }
                }
            }
        }
    }

    // Load palette visual/collision meshes once per palette entry.
    for (ci, cat) in layout.categories.iter().enumerate() {
        let cat_color = category_color(&cat.block);
        let mut palette_mesh: Vec<(u32, [f32; 4])> = Vec::with_capacity(cat.palette.len());
        for path in &cat.palette {
            let mut chosen: Option<(u32, [f32; 4])> = None;
            if let Some(oi) = tag_by_ref(c, cat.group, path) {
                // Prefer Unreal render mesh when available (static or single skeletal piece).
                if let (Some(usmap), Some(scripts)) = (usmap, scripts) {
                    let refs = crate::render_mesh_refs(c, oi);
                    for r in &refs {
                        if let Some(mid) = load_catalog_mesh_index(
                            &mut session.vp,
                            &mut session.tex_cache,
                            &mut session.ue_mesh_cache,
                            c,
                            usmap,
                            scripts,
                            r.mesh,
                            false,
                        ) {
                            chosen = Some((mid, [1.0, 1.0, 1.0, 1.0]));
                            break;
                        }
                    }
                }
                if chosen.is_none() {
                    if let Ok(obj_bytes) = c.read_tag(oi) {
                        if let Some(hlmt) = geometry::object_model_ref(&obj_bytes) {
                            if let Some(hi) = tag_by_ref(c, "model", &hlmt) {
                                if let Ok(geo) =
                                    load_model_geometry(c, hi, |idx| c.read_tag(idx))
                                {
                                    if let Some(pm) = build_collision_proxy_mesh(&geo, cat_color) {
                                        let mid = session.vp.scene.add_mesh(pm);
                                        chosen = Some((mid, [1.0, 1.0, 1.0, 1.0]));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            palette_mesh.push(chosen.unwrap_or((session.vp.scene.prim_box, cat_color)));
        }

        for p in &cat.placements {
            let (mesh_id, tint) = usize::try_from(p.palette)
                .ok()
                .and_then(|pi| palette_mesh.get(pi).copied())
                .unwrap_or((session.vp.scene.prim_box, cat_color));
            let (bounds_min, bounds_max) = session
                .vp
                .scene
                .meshes
                .get(mesh_id as usize)
                .map(|m| (m.bounds_min, m.bounds_max))
                .unwrap_or((Vec3::new(-0.3, -0.3, -0.3), Vec3::new(0.3, 0.3, 0.3)));

            session.vp.scene.placements.push(PlacementItem {
                category: ci,
                category_name: cat.block.clone(),
                element: p.element,
                mesh_id,
                transform: placement_matrix(p.position, p.rotation, p.scale),
                tint,
                bounds_min,
                bounds_max,
            });
        }
    }

    for sq in &layout.squads {
        let color = Scene::spawn_color(&sq.name);
        for sp in &sq.spawn_points {
            session.vp.scene.spawns.push(SpawnItem {
                squad: sq.element,
                point: sp.element,
                squad_name: sq.name.clone(),
                position: sp.position,
                yaw: sp.facing[0],
                color,
            });
        }
    }

    for ps in &layout.player_starts {
        session
            .vp
            .scene
            .player_starts
            .push((ps.position, ps.facing[0]));
    }

    for (i, tv) in layout.trigger_volumes.iter().enumerate() {
        session.vp.scene.trigger_boxes.push(TriggerVolumeItem {
            index: i,
            name: tv.name.clone(),
            position: tv.position,
            forward: tv.forward,
            up: tv.up,
            extents: tv.extents,
        });
    }

    session.vp.frame_scene();

    Ok(ScenarioOpenReport {
        bsps: bsp_count,
        placements: session.vp.scene.placements.len(),
        spawns: session.vp.scene.spawns.len(),
        triggers: session.vp.scene.trigger_boxes.len(),
        player_starts: session.vp.scene.player_starts.len(),
        mission,
    })
}

#[derive(Serialize)]
pub struct WorldCellInfo {
    pub id: String,
    pub package: String,
    pub loaded: bool,
}

#[derive(Serialize)]
pub struct CellsLoadReport {
    pub loaded_cells: usize,
    pub placements_added: usize,
    pub missing_meshes: usize,
}

pub fn load_world_cells_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    cell_packages: &[String],
) -> Result<CellsLoadReport, String> {
    let usmap = usmap()?;
    let scripts = c.script_objects().ok_or("no script-object table")?;
    let load_package = |name: &str| c.read_package(name);
    let reader = ue_asset::level::CellReader::new(usmap, scripts, &load_package);

    let mut placements_added = 0usize;
    let mut missing_meshes = 0usize;
    let mut loaded_cells = 0usize;

    for pkg_name in cell_packages {
        let id = pkg_name.rsplit('/').next().unwrap_or(pkg_name).to_string();
        if session.vp.scene.unreal_cells.contains_key(&id) {
            continue;
        }
        let Some(data) = c.read_package(pkg_name) else {
            continue;
        };
        let Ok(cell) = reader.read(&data) else {
            continue;
        };

        let mut by_mesh: HashMap<u32, Vec<MeshInstance>> = HashMap::new();
        for p in &cell.placements {
            let mesh_id = match &p.mesh {
                ue_asset::level::MeshRef::Package(m_pkg) => load_cooked_mesh_by_name(
                    &mut session.vp,
                    &mut session.tex_cache,
                    &mut session.ue_mesh_cache,
                    c,
                    usmap,
                    scripts,
                    m_pkg,
                    false,
                    None,
                    false,
                ),
                ue_asset::level::MeshRef::Embedded(exp) => load_cooked_mesh_by_name(
                    &mut session.vp,
                    &mut session.tex_cache,
                    &mut session.ue_mesh_cache,
                    c,
                    usmap,
                    scripts,
                    pkg_name,
                    false,
                    Some(*exp),
                    false,
                ),
            };
            let Some(mid) = mesh_id else {
                missing_meshes += 1;
                continue;
            };
            let mat = Mat4::from_unreal_row_matrix(&p.world);
            by_mesh.entry(mid).or_default().push(MeshInstance::new(
                mat,
                [1.0, 1.0, 1.0, 1.0],
                PICK_WORLD_MIN,
                0,
            ));
            placements_added += 1;
        }

        let draws: Vec<DrawCall> = by_mesh
            .into_iter()
            .map(|(mesh_id, instances)| DrawCall { mesh_id, instances })
            .collect();
        session.vp.scene.unreal_cells.insert(id, draws);
        loaded_cells += 1;
    }

    Ok(CellsLoadReport {
        loaded_cells,
        placements_added,
        missing_meshes,
    })
}

#[derive(Serialize)]
pub struct NavmeshStats {
    pub sectors: usize,
    pub floors: usize,
    pub steps: usize,
    pub links: usize,
    pub doors: usize,
    pub seams: usize,
    pub components: usize,
    pub source: &'static str,
}

fn le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn le_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn le_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

struct NavSectorRec {
    flags: u16,
    first_link: i32,
}

struct NavLinkRec {
    v1: i32,
    v2: i32,
    flags: u16,
    forward: i32,
    reverse: i32,
    left: i32,
    right: i32,
}

fn push_navmesh_records(
    sectors: &[NavSectorRec],
    links: &[NavLinkRec],
    verts: &[[f32; 3]],
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    lines: &mut Vec<LineVertex>,
    floors: &mut usize,
    steps: &mut usize,
    doors: &mut usize,
    seams: &mut usize,
) {
    for (s, sec) in sectors.iter().enumerate() {
        let first = sec.first_link;
        if first < 0 || (first as usize) >= links.len() {
            continue;
        }
        let mut ring = Vec::new();
        let mut link = first;
        for _ in 0..links.len().min(4096) {
            let Some(l) = links.get(link as usize) else {
                break;
            };
            let next = if l.left == s as i32 {
                if let Some(&v) = verts.get(l.v1 as usize) {
                    ring.push(v);
                }
                l.forward
            } else if l.right == s as i32 {
                if let Some(&v) = verts.get(l.v2 as usize) {
                    ring.push(v);
                }
                l.reverse
            } else {
                break;
            };
            if next == first || next < 0 {
                break;
            }
            link = next;
        }
        if ring.len() < 3 {
            continue;
        }
        let is_step = (sec.flags & 0x1000) != 0;
        let is_floor = (sec.flags & 0x10) != 0 || (sec.flags & 0x01) != 0;
        let color = if is_step {
            *steps += 1;
            [0.95, 0.65, 0.18, 1.0]
        } else if is_floor {
            *floors += 1;
            [0.14, 0.80, 0.94, 1.0]
        } else {
            [0.85, 0.30, 0.25, 1.0]
        };

        let base = vertices.len() as u32;
        for p in &ring {
            vertices.push(MeshVertex::simple(
                [p[0], p[1], p[2] + 0.025],
                [0.0, 0.0, 1.0],
                [0.0, 0.0],
                color,
            ));
        }
        for k in 1..ring.len() - 1 {
            indices.push(base);
            indices.push(base + k as u32);
            indices.push(base + k as u32 + 1);
        }
    }

    for l in links {
        let (Some(&a), Some(&b)) = (verts.get(l.v1 as usize), verts.get(l.v2 as usize)) else {
            continue;
        };
        let pa = [a[0], a[1], a[2] + 0.035];
        let pb = [b[0], b[1], b[2] + 0.035];
        let is_seam = (l.flags & blam_sbsp::pathfinding::LINK_INTERSECTION) != 0;
        let is_door = l.left >= 0 && l.right >= 0;
        let col = if is_seam {
            *seams += 1;
            [0.95, 0.25, 0.92, 0.95]
        } else if is_door {
            *doors += 1;
            [0.24, 0.95, 0.45, 0.88]
        } else {
            [0.25, 0.88, 0.98, 0.72]
        };
        lines.push(LineVertex::new(pa, col, PICK_NONE));
        lines.push(LineVertex::new(pb, col, PICK_NONE));
    }
}

pub fn build_navmesh_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    scenario_index: usize,
) -> Result<NavmeshStats, String> {
    let scnr_bytes = c.read_tag(scenario_index)?;

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut lines = Vec::new();
    let mut sectors_total = 0usize;
    let mut links_total = 0usize;
    let mut floors = 0usize;
    let mut steps = 0usize;
    let mut doors = 0usize;
    let mut seams = 0usize;
    let mut components = 0usize;

    // 1. Prefer shipped `ai pathfinding data` directly from the scenario tag (instant & exact).
    if let Ok(tag) = blam_tag::TagFile::parse(&scnr_bytes, None) {
        if let Ok(layout) = tag.layout() {
            if let Ok(root) = tag.read_data(&layout) {
                if let Ok(all) = blam_tag::blockedit::find_block(
                    &layout,
                    &scnr_bytes,
                    &root,
                    "ai pathfinding data",
                ) {
                    for bi in 0..all.block.count as usize {
                        let pf_prefix = format!("ai pathfinding data[{bi}]");
                        let (Ok(sec_hit), Ok(lnk_hit), Ok(vtx_hit)) = (
                            blam_tag::blockedit::find_block(
                                &layout,
                                &scnr_bytes,
                                &root,
                                &format!("{pf_prefix}.sectors"),
                            ),
                            blam_tag::blockedit::find_block(
                                &layout,
                                &scnr_bytes,
                                &root,
                                &format!("{pf_prefix}.links"),
                            ),
                            blam_tag::blockedit::find_block(
                                &layout,
                                &scnr_bytes,
                                &root,
                                &format!("{pf_prefix}.vertices"),
                            ),
                        ) else {
                            continue;
                        };
                        let ns = sec_hit.block.count as usize;
                        let nl = lnk_hit.block.count as usize;
                        let nv = vtx_hit.block.count as usize;
                        if ns == 0 || nl == 0 || nv == 0 {
                            continue;
                        }
                        let mut verts = Vec::with_capacity(nv);
                        for i in 0..nv {
                            if let Some(e) = vtx_hit.block.element(i) {
                                if e.len() >= 12 {
                                    verts.push([le_f32(e, 0), le_f32(e, 4), le_f32(e, 8)]);
                                }
                            }
                        }
                        let u16_opt = |v: u16| if v == 0xFFFF { -1 } else { v as i32 };
                        let mut links = Vec::with_capacity(nl);
                        for i in 0..nl {
                            if let Some(e) = lnk_hit.block.element(i) {
                                if e.len() >= 16 {
                                    links.push(NavLinkRec {
                                        v1: u16_opt(le_u16(e, 0)),
                                        v2: u16_opt(le_u16(e, 2)),
                                        flags: le_u16(e, 4),
                                        forward: u16_opt(le_u16(e, 8)),
                                        reverse: u16_opt(le_u16(e, 10)),
                                        left: u16_opt(le_u16(e, 12)),
                                        right: u16_opt(le_u16(e, 14)),
                                    });
                                }
                            }
                        }
                        let mut sectors = Vec::with_capacity(ns);
                        for i in 0..ns {
                            if let Some(e) = sec_hit.block.element(i) {
                                if e.len() >= 8 {
                                    sectors.push(NavSectorRec {
                                        flags: le_u16(e, 0),
                                        first_link: le_i32(e, 4),
                                    });
                                }
                            }
                        }
                        sectors_total += sectors.len();
                        links_total += links.len();
                        components += 1;
                        push_navmesh_records(
                            &sectors,
                            &links,
                            &verts,
                            &mut vertices,
                            &mut indices,
                            &mut lines,
                            &mut floors,
                            &mut steps,
                            &mut doors,
                            &mut seams,
                        );
                    }
                }
            }
        }
    }

    let mut source = "shipped_scenario";
    // 2. Fallback for custom/unbaked scenarios: fast BSP shell synthesis.
    if sectors_total == 0 {
        source = "synthesized_shell";
        let layout = geometry::scenario_layout(&scnr_bytes)?;
        for bsp_path in &layout.bsps {
            let Some(bi) = tag_by_ref(c, "scenario_structure_bsp", bsp_path) else {
                continue;
            };
            let Ok(sbsp) = c.read_tag(bi) else {
                continue;
            };
            let Ok(shell) = blam_sbsp::pathfinding::shell_collision(&sbsp) else {
                continue;
            };
            if shell.surfaces.is_empty() {
                continue;
            }
            let Ok(pf) = blam_sbsp::pathfinding::Pathfinding::build_oversize(&shell) else {
                continue;
            };
            if pf.sectors.is_empty() {
                continue;
            }
            sectors_total += pf.sectors.len();
            links_total += pf.links.len();
            let mut comp_set = std::collections::HashSet::new();
            for &comp in &pf.component {
                comp_set.insert(comp);
            }
            components += comp_set.len();

            let sectors: Vec<NavSectorRec> = pf
                .sectors
                .iter()
                .map(|s| NavSectorRec {
                    flags: s.flags,
                    first_link: s.first_link,
                })
                .collect();
            let links: Vec<NavLinkRec> = pf
                .links
                .iter()
                .map(|l| NavLinkRec {
                    v1: l.v1,
                    v2: l.v2,
                    flags: l.flags,
                    forward: l.forward,
                    reverse: l.reverse,
                    left: l.left,
                    right: l.right,
                })
                .collect();
            push_navmesh_records(
                &sectors,
                &links,
                &pf.vertices,
                &mut vertices,
                &mut indices,
                &mut lines,
                &mut floors,
                &mut steps,
                &mut doors,
                &mut seams,
            );
        }
    }

    if sectors_total == 0 {
        return Err("no walkable collision geometry found to build navmesh".into());
    }

    let overlay_mesh = if !indices.is_empty() {
        let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
        let index_count = indices.len() as u32;
        Some(session.vp.scene.add_mesh(MeshData {
            vertices,
            indices,
            submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], INST_FLAG_FLAT)],
            bounds_min,
            bounds_max,
        }))
    } else {
        None
    };

    session.vp.scene.navmesh = Some(NavmeshOverlay { overlay_mesh, lines });
    session.vp.scene.layers.navmesh = true;

    Ok(NavmeshStats {
        sectors: sectors_total,
        floors,
        steps,
        links: links_total,
        doors,
        seams,
        components,
        source,
    })
}

pub fn upload_model_collision_parts(session: &mut ViewportSession) {
    session.model_collision_parts.clear();
    let Some(geo) = session.model_geo.as_ref() else {
        return;
    };
    for m in &geo.meshes {
        let mut vis_idx = Vec::new();
        for t in 0..(m.indices.len() / 3) {
            if (m.flags.get(t).copied().unwrap_or(0) & 0x02) == 0 {
                vis_idx.extend_from_slice(&[
                    m.indices[t * 3],
                    m.indices[t * 3 + 1],
                    m.indices[t * 3 + 2],
                ]);
            }
        }
        if vis_idx.is_empty() {
            continue;
        }
        let hue = hue_of(&m.region);
        let rgb = hsl_to_rgb(hue, 0.45, 0.58);
        let md = MeshData::from_positions_indices(
            &m.positions,
            vis_idx,
            [1.0; 4],
            INST_FLAG_FLAT,
        );
        let mid = session.vp.scene.add_mesh(md);
        session
            .model_collision_parts
            .push((mid, m.node, [rgb[0], rgb[1], rgb[2], 1.0]));
    }
}

pub fn rebuild_model_pose(session: &mut ViewportSession, node_worlds: &[Mat4]) {
    session.vp.scene.skeleton_lines.clear();
    session.vp.scene.marker_lines.clear();

    if session.model_collision_parts.is_empty() && session.model_geo.is_some() {
        upload_model_collision_parts(session);
    }

    // Update GPU skeletal skinning bone matrices whenever UE bones are bound.
    if !session.skel_bones.is_empty() && !node_worlds.is_empty() {
        let skin_mats: Vec<[[f32; 4]; 4]> = session
            .skel_bones
            .iter()
            .map(|b| {
                if let Some(ni) = b.jmad_node {
                    if let (Some(&n_rest), Some(&n_anim)) =
                        (session.skel_node_rest.get(ni), node_worlds.get(ni))
                    {
                        let rest_inv = n_rest.inverse().unwrap_or(Mat4::IDENTITY);
                        let delta = n_anim.mul(rest_inv);
                        return session
                            .skel_render_xform_inv
                            .mul(delta)
                            .mul(session.skel_render_xform)
                            .cols;
                    }
                }
                Mat4::IDENTITY.cols
            })
            .collect();
        session.vp.scene.set_skin_bones(skin_mats);
    }

    let Some(geo) = session.model_geo.as_ref() else {
        session.vp.scene.model_collision_draws.clear();
        return;
    };

    if session.vp.scene.model_collision_draws.len() != session.model_collision_parts.len() {
        session.vp.scene.model_collision_draws.clear();
        for &(mid, node_idx, rgba) in &session.model_collision_parts {
            let world = if node_idx >= 0 && (node_idx as usize) < node_worlds.len() {
                node_worlds[node_idx as usize]
            } else {
                Mat4::IDENTITY
            };
            session.vp.scene.model_collision_draws.push(DrawCall {
                mesh_id: mid,
                instances: vec![MeshInstance::new(
                    world,
                    rgba,
                    PICK_WORLD_MIN,
                    INST_FLAG_FLAT,
                )],
            });
        }
    } else {
        for (dc, &(_mid, node_idx, _rgba)) in session
            .vp
            .scene
            .model_collision_draws
            .iter_mut()
            .zip(session.model_collision_parts.iter())
        {
            let world = if node_idx >= 0 && (node_idx as usize) < node_worlds.len() {
                node_worlds[node_idx as usize]
            } else {
                Mat4::IDENTITY
            };
            if let Some(inst) = dc.instances.first_mut() {
                inst.model = world.cols;
            }
        }
    }

    // Skeleton bone lines.
    for (i, n) in geo.nodes.iter().enumerate() {
        if n.parent >= 0 && (n.parent as usize) < node_worlds.len() && i < node_worlds.len() {
            let p0 = node_worlds[n.parent as usize].translation();
            let p1 = node_worlds[i].translation();
            session.vp.scene.skeleton_lines.push(LineVertex::new(
                p0.to_array(),
                [0.98, 0.82, 0.25, 1.0],
                PICK_NONE,
            ));
            session.vp.scene.skeleton_lines.push(LineVertex::new(
                p1.to_array(),
                [0.25, 0.92, 0.98, 1.0],
                PICK_NONE,
            ));
        }
    }

    // Markers.
    for g in &geo.marker_groups {
        let rgb = hsl_to_rgb(hue_of(&g.name), 0.85, 0.6);
        let col = [rgb[0], rgb[1], rgb[2], 1.0];
        for m in &g.markers {
            let parent = if m.node >= 0 && (m.node as usize) < node_worlds.len() {
                node_worlds[m.node as usize]
            } else {
                Mat4::IDENTITY
            };
            let local = Mat4::from_scale_rotation_translation(
                Vec3::ONE,
                Quat::from_xyzw(m.rotation),
                Vec3::from_array(m.translation),
            );
            let wm = parent.mul(local);
            let o = wm.translation();
            let tip = o + wm.transform_vector(Vec3::X) * 0.08;
            session
                .vp
                .scene
                .marker_lines
                .push(LineVertex::new(o.to_array(), col, PICK_NONE));
            session
                .vp
                .scene
                .marker_lines
                .push(LineVertex::new(tip.to_array(), col, PICK_NONE));
        }
    }
}

fn normalize_bone_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
        .trim_start_matches("bip01")
        .trim_start_matches("frame")
        .trim_start_matches("bone")
        .to_string()
}

fn ue_bone_rest_worlds(ue_bones: &[ue_asset::mesh::Bone]) -> Vec<Mat4> {
    let mut out: Vec<Mat4> = Vec::with_capacity(ue_bones.len());
    for (i, b) in ue_bones.iter().enumerate() {
        let t = Vec3::new(
            b.translation[0] / blam_viewport::CM_PER_WU,
            -b.translation[1] / blam_viewport::CM_PER_WU,
            b.translation[2] / blam_viewport::CM_PER_WU,
        );
        let q = Quat::from_xyzw([
            -b.rotation[0],
            b.rotation[1],
            -b.rotation[2],
            b.rotation[3],
        ]);
        let local = Mat4::from_scale_rotation_translation(Vec3::ONE, q, t);
        let w = if b.parent >= 0 && (b.parent as usize) < i {
            out[b.parent as usize].mul(local)
        } else {
            local
        };
        out.push(w);
    }
    out
}

fn build_skel_bone_binds(
    ue_bones: &[ue_asset::mesh::Bone],
    jmad_nodes: &[geometry::SkeletonNode],
) -> Vec<SkelBoneBind> {
    let ue_worlds = ue_bone_rest_worlds(ue_bones);
    let node_norm: Vec<(usize, String)> = jmad_nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (i, normalize_bone_name(&n.name)))
        .collect();

    let mut binds: Vec<SkelBoneBind> = ue_bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let bn = normalize_bone_name(&b.name);
            let direct = node_norm
                .iter()
                .find(|(_, nn)| !nn.is_empty() && *nn == bn)
                .map(|(idx, _)| *idx);
            SkelBoneBind {
                ue_name: b.name.clone(),
                parent: b.parent,
                jmad_node: direct,
                ue_rest_world: ue_worlds[i],
            }
        })
        .collect();

    // Inherit nearest matched ancestor so twist/cloth/accessory bones deform with their limb.
    for i in 0..binds.len() {
        if binds[i].jmad_node.is_none() {
            let mut p = binds[i].parent;
            let mut steps = 0;
            while p >= 0 && (p as usize) < i && steps < 32 {
                if let Some(m) = binds[p as usize].jmad_node {
                    binds[i].jmad_node = Some(m);
                    break;
                }
                p = binds[p as usize].parent;
                steps += 1;
            }
            if binds[i].jmad_node.is_none() && !jmad_nodes.is_empty() {
                binds[i].jmad_node = Some(0);
            }
        }
    }
    binds
}

pub fn open_model_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    tag_index: usize,
    read_tag: impl Fn(usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    open_model_with_nanite(session, c, tag_index, false, read_tag)
}

pub fn open_model_with_nanite(
    session: &mut ViewportSession,
    c: &Catalog,
    tag_index: usize,
    prefer_nanite: bool,
    read_tag: impl Fn(usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    session.vp.scene = Scene::new();
    session.vp.scene.atmosphere.sky_enabled = false;
    session.vp.scene.atmosphere.fog_enabled = false;
    session.vp.collision.clear();
    session.tex_cache.clear();
    session.ue_mesh_cache.clear();
    session.scenario_index = None;
    session.model_index = Some(tag_index);
    session.mission = None;
    session.anim = None;
    session.model_collision_parts.clear();
    session.model_render_meshes.clear();
    session.skel_bones.clear();
    session.skel_node_rest.clear();
    session.skel_render_xform = Mat4::IDENTITY;
    session.skel_render_xform_inv = Mat4::IDENTITY;

    let geo = load_model_geometry(c, tag_index, &read_tag)?;
    let worlds = rest_node_worlds(&geo.nodes);
    session.model_geo = Some(geo);
    upload_model_collision_parts(session);

    let refs = resolve_object_render_refs(c, tag_index);
    if !refs.is_empty() {
        if let (Ok(usmap), Some(scripts)) = (usmap(), c.script_objects()) {
            let non_fallback: Vec<&RenderMeshRef> = refs.iter().filter(|r| !r.fallback).collect();
            let raw_chosen: Vec<&RenderMeshRef> = if !non_fallback.is_empty() {
                non_fallback
            } else {
                refs.iter().collect()
            };
            // When Nanite static breakdown pieces (`/Static/`) are present alongside their parent
            // skeletal mesh in hero view (`prefer_nanite`), skip drawing the redundant overlapping `SK_*` hull.
            let chosen: Vec<&RenderMeshRef> = if prefer_nanite {
                raw_chosen
                    .iter()
                    .copied()
                    .filter(|r| {
                        if !r.skeletal {
                            return true;
                        }
                        let sk_dir = c.meshes[r.mesh]
                            .short
                            .rsplit_once('/')
                            .map(|(d, _)| d)
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let static_prefix = format!("{sk_dir}/static/");
                        let has_static_breakdown = raw_chosen.iter().any(|o| {
                            !o.skeletal && c.meshes[o.mesh].short.to_ascii_lowercase().starts_with(&static_prefix)
                        });
                        !has_static_breakdown
                    })
                    .collect()
            } else {
                raw_chosen
            };
            for r in chosen {
                if let Some((mid, ue_bones)) = load_catalog_mesh_index_with_bones(
                    &mut session.vp,
                    &mut session.tex_cache,
                    &mut session.ue_mesh_cache,
                    c,
                    usmap,
                    scripts,
                    r.mesh,
                    prefer_nanite,
                ) {
                    let xform = render_refs_transform(r);
                    if !ue_bones.is_empty() && session.skel_bones.is_empty() {
                        if let Some(g) = session.model_geo.as_ref() {
                            session.skel_bones = build_skel_bone_binds(&ue_bones, &g.nodes);
                            session.skel_node_rest = worlds.clone();
                            session.skel_render_xform = xform;
                            session.skel_render_xform_inv = xform.inverse().unwrap_or(Mat4::IDENTITY);
                        }
                    }
                    let has_skin = !ue_bones.is_empty();
                    let inst_flags = if has_skin {
                        blam_viewport::INST_FLAG_TEXTURED | INST_FLAG_SKINNED
                    } else {
                        blam_viewport::INST_FLAG_TEXTURED
                    };
                    session.vp.scene.model_render_draws.push(DrawCall {
                        mesh_id: mid,
                        instances: vec![MeshInstance::new(xform, [1.0; 4], PICK_WORLD_MIN, inst_flags)],
                    });
                    session.model_render_meshes.push((mid, xform));
                }
            }
        }
    }

    rebuild_model_pose(session, &worlds);
    if !session.vp.scene.model_render_draws.is_empty() {
        session.vp.scene.layers.collision_bsp = false;
    }
    session.vp.frame_scene();
    Ok(())
}

pub fn open_mesh_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    mesh_index: usize,
) -> Result<(), String> {
    open_mesh_with_nanite(session, c, mesh_index, true)
}

pub fn open_mesh_with_nanite(
    session: &mut ViewportSession,
    c: &Catalog,
    mesh_index: usize,
    prefer_nanite: bool,
) -> Result<(), String> {
    session.vp.scene = Scene::new();
    session.vp.scene.atmosphere.sky_enabled = false;
    session.vp.scene.atmosphere.fog_enabled = false;
    session.vp.collision.clear();
    session.tex_cache.clear();
    session.ue_mesh_cache.clear();
    session.scenario_index = None;
    session.model_index = None;
    session.mission = None;
    session.anim = None;
    session.model_geo = None;
    session.model_collision_parts.clear();
    session.model_render_meshes.clear();
    session.skel_bones.clear();
    session.skel_node_rest.clear();
    session.skel_render_xform = Mat4::IDENTITY;
    session.skel_render_xform_inv = Mat4::IDENTITY;

    let usmap = usmap()?;
    let scripts = c.script_objects().ok_or("no script-object table")?;
    let mid = load_catalog_mesh_index(
        &mut session.vp,
        &mut session.tex_cache,
        &mut session.ue_mesh_cache,
        c,
        usmap,
        scripts,
        mesh_index,
        prefer_nanite,
    )
    .ok_or("failed to decode mesh")?;

    session.vp.scene.model_render_draws.push(DrawCall {
        mesh_id: mid,
        instances: vec![MeshInstance::new(
            Mat4::IDENTITY,
            [1.0; 4],
            PICK_WORLD_MIN,
            blam_viewport::INST_FLAG_TEXTURED,
        )],
    });
    session.vp.frame_scene();
    Ok(())
}

#[derive(Serialize)]
pub struct StreamCellsReport {
    pub loaded_cells: usize,
    pub placements_added: usize,
    pub total_loaded_cells: usize,
    pub total_mission_cells: usize,
}

/// Spatially index the active mission's World Partition cells (once per mission)
/// and load up to `max_cells` closest unloaded cells within `radius_wu` of the camera.
pub fn stream_cells_around_camera_into_session(
    session: &mut ViewportSession,
    c: &Catalog,
    radius_wu: f32,
    max_cells: usize,
) -> Result<StreamCellsReport, String> {
    let mission = session
        .mission
        .clone()
        .ok_or_else(|| "no active scenario open for streaming".to_string())?;
    let all_cells = c.level_cells(&mission);
    let total_mission_cells = all_cells.len();

    if session.cell_centers_mission.as_deref() != Some(&mission) {
        let usmap = usmap()?;
        let scripts = c.script_objects().ok_or("no script-object table")?;
        let load_pkg = |name: &str| c.read_package(name);
        let reader = ue_asset::level::CellReader::new(usmap, scripts, &load_pkg);
        let mut centers = Vec::new();
        for pkg in &all_cells {
            if !pkg.to_lowercase().contains("_generated_") {
                continue;
            }
            let Some(bytes) = c.read_package(pkg) else { continue };
            let Ok(cell) = reader.read(&bytes) else { continue };
            if cell.placements.is_empty() {
                continue;
            }
            let mut sum = [0.0f64; 3];
            for p in &cell.placements {
                sum[0] += p.world[3][0];
                sum[1] += -p.world[3][1];
                sum[2] += p.world[3][2];
            }
            let n = cell.placements.len() as f64;
            let center = Vec3::new(
                (sum[0] / n / blam_viewport::math::CM_PER_WU_F64) as f32,
                (sum[1] / n / blam_viewport::math::CM_PER_WU_F64) as f32,
                (sum[2] / n / blam_viewport::math::CM_PER_WU_F64) as f32,
            );
            let cid = pkg.rsplit('/').next().unwrap_or(pkg).to_string();
            centers.push((cid, pkg.clone(), center));
        }
        session.cell_centers = centers;
        session.cell_centers_mission = Some(mission);
    }

    let cam_pos = session.vp.camera.position;
    let max_r = radius_wu.max(10.0);
    let mut candidates: Vec<(f32, String)> = session
        .cell_centers
        .iter()
        .filter(|(cid, _, _)| !session.vp.scene.unreal_cells.contains_key(cid))
        .filter_map(|(_, pkg, ctr)| {
            let d = (*ctr - cam_pos).length();
            if d <= max_r {
                Some((d, pkg.clone()))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

    let chosen: Vec<String> = candidates
        .into_iter()
        .take(max_cells.clamp(1, 64))
        .map(|(_, p)| p)
        .collect();

    let rep = if chosen.is_empty() {
        CellsLoadReport { loaded_cells: 0, placements_added: 0, missing_meshes: 0 }
    } else {
        load_world_cells_into_session(session, c, &chosen)?
    };

    Ok(StreamCellsReport {
        loaded_cells: rep.loaded_cells,
        placements_added: rep.placements_added,
        total_loaded_cells: session.vp.scene.unreal_cells.len(),
        total_mission_cells,
    })
}

// ---------------------------------------------------------------------------
// Tauri Commands

#[tauri::command]
pub fn viewport_open_scenario(
    id: String,
    index: usize,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<ScenarioOpenReport, String> {
    viewports.get_or_create_session(&id)?;
    let entry_key = with_catalog(&state, |c| {
        let e = c.entry(index).ok_or("tag index out of range")?;
        Ok((e.group.clone(), e.short.clone()))
    })?;
    let pending = pending_for(&state, &entry_key)?;
    with_catalog(&state, |c| {
        let bytes = patched_bytes(c, index, &pending)?;
        viewports.with_session(&id, |s| open_scenario_into_session(s, c, index, &bytes))
    })
}

#[tauri::command]
pub fn viewport_list_cells(
    id: String,
    index: usize,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<Vec<WorldCellInfo>, String> {
    let loaded: std::collections::HashSet<String> = viewports
        .with_session(&id, |s| Ok(s.vp.scene.unreal_cells.keys().cloned().collect()))
        .unwrap_or_default();
    with_catalog(&state, |c| {
        let entry = c.entry(index).ok_or("tag index out of range")?;
        let mission = entry.short.rsplit('/').next().unwrap_or(&entry.short);
        let cells = c.level_cells(mission);
        Ok(cells
            .into_iter()
            .map(|pkg| {
                let cid = pkg.rsplit('/').next().unwrap_or(&pkg).to_string();
                let is_loaded = loaded.contains(&cid);
                WorldCellInfo { id: cid, package: pkg, loaded: is_loaded }
            })
            .collect())
    })
}

#[tauri::command]
pub fn viewport_load_cells(
    id: String,
    packages: Vec<String>,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<CellsLoadReport, String> {
    with_catalog(&state, |c| {
        viewports.with_session(&id, |s| load_world_cells_into_session(s, c, &packages))
    })
}

#[tauri::command]
pub fn viewport_unload_cell(
    id: String,
    cell_id: String,
    viewports: State<'_, ViewportManager>,
) -> Result<(), String> {
    viewports.with_session(&id, |s| {
        s.vp.scene.unreal_cells.remove(&cell_id);
        Ok(())
    })
}

#[tauri::command]
pub fn viewport_load_navmesh(
    id: String,
    scenario_index: usize,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<NavmeshStats, String> {
    with_catalog(&state, |c| {
        viewports.with_session(&id, |s| build_navmesh_into_session(s, c, scenario_index))
    })
}

#[tauri::command]
pub fn viewport_stream_around_camera(
    id: String,
    radius_wu: Option<f32>,
    max_cells: Option<usize>,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<StreamCellsReport, String> {
    with_catalog(&state, |c| {
        viewports.with_session(&id, |s| {
            stream_cells_around_camera_into_session(
                s,
                c,
                radius_wu.unwrap_or(140.0),
                max_cells.unwrap_or(20),
            )
        })
    })
}

#[tauri::command]
pub fn viewport_open_model(
    id: String,
    index: usize,
    nanite: Option<bool>,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    viewports.get_or_create_session(&id)?;
    let snapshot: BTreeMap<(String, String), Vec<crate::PendingEdit>> = {
        let work = state.work.lock().map_err(|e| e.to_string())?;
        work.edits.clone()
    };
    with_catalog(&state, |c| {
        viewports.with_session(&id, |s| {
            open_model_with_nanite(s, c, index, nanite.unwrap_or(false), |idx| {
                let e = c.entry(idx).ok_or("tag index out of range")?;
                let pending = snapshot
                    .get(&(e.group.clone(), e.short.clone()))
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                patched_bytes(c, idx, pending)
            })
        })
    })
}

#[tauri::command]
pub fn viewport_open_mesh(
    id: String,
    mesh_index: usize,
    nanite: Option<bool>,
    viewports: State<'_, ViewportManager>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    viewports.get_or_create_session(&id)?;
    with_catalog(&state, |c| {
        viewports.with_session(&id, |s| open_mesh_with_nanite(s, c, mesh_index, nanite.unwrap_or(true)))
    })
}

#[tauri::command]
pub fn viewport_render(
    id: String,
    width: u32,
    height: u32,
    viewports: State<'_, ViewportManager>,
) -> Result<tauri::ipc::Response, String> {
    let (w, h, rgba) = viewports.with_session(&id, |s| s.vp.render_rgba(width, height))?;
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&rgba);
    Ok(tauri::ipc::Response::new(out))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CameraCommand {
    Orbit { dx: f32, dy: f32 },
    Pan { dx: f32, dy: f32 },
    Zoom { delta: f32 },
    Fly { forward: f32, right: f32, up: f32, boost: bool, dt: f32 },
    SetMode { mode: CameraMode },
    Focus { x: f32, y: f32, z: f32 },
    FocusScreen { px: f32, py: f32, width: u32, height: u32 },
    LookFrom { eye: [f32; 3], dir: [f32; 3] },
    FrameScene,
}

#[derive(Serialize)]
pub struct CameraView {
    pub mode: CameraMode,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub speed: f32,
}

#[tauri::command]
pub fn viewport_camera_input(
    id: String,
    cmd: CameraCommand,
    viewports: State<'_, ViewportManager>,
) -> Result<CameraView, String> {
    viewports.with_session(&id, |s| {
        match cmd {
            CameraCommand::Orbit { dx, dy } => s.vp.camera.rotate_delta(dx, dy),
            CameraCommand::Pan { dx, dy } => s.vp.camera.pan_delta(dx, dy),
            CameraCommand::Zoom { delta } => s.vp.camera.zoom_delta(delta),
            CameraCommand::Fly { forward, right, up, boost, dt } => {
                let col = &s.vp.collision;
                s.vp.camera.step_move([forward, right, up], boost, dt, Some(col));
            }
            CameraCommand::SetMode { mode } => {
                let col = &s.vp.collision;
                s.vp.camera.set_mode(mode, Some(col));
            }
            CameraCommand::Focus { x, y, z } => s.vp.camera.focus_point(Vec3::new(x, y, z)),
            CameraCommand::FocusScreen { px, py, width, height } => {
                let (o, d) = s.vp.camera.screen_ray(px, py, width as f32, height as f32);
                if let Some(hit) = s.vp.collision.raycast(o, d, 2000.0, false) {
                    s.vp.camera.focus_point(Vec3::from_array(hit.position));
                }
            }
            CameraCommand::LookFrom { eye, dir } => {
                s.vp.camera.look_from(Vec3::from_array(eye), Vec3::from_array(dir));
            }
            CameraCommand::FrameScene => s.vp.frame_scene(),
        }
        Ok(CameraView {
            mode: s.vp.camera.mode,
            position: s.vp.camera.position.to_array(),
            forward: s.vp.camera.forward().to_array(),
            speed: s.vp.camera.speed,
        })
    })
}

#[tauri::command]
pub fn viewport_pick(
    id: String,
    px: u32,
    py: u32,
    width: u32,
    height: u32,
    viewports: State<'_, ViewportManager>,
) -> Result<PickTarget, String> {
    viewports.with_session(&id, |s| {
        let hit = s.vp.pick_at(px, py, width, height)?;
        match &hit {
            PickTarget::Placement { category, element } => {
                s.vp.scene.selected = hit.clone();
                if let Some(p) = s
                    .vp
                    .scene
                    .placements
                    .iter()
                    .find(|x| x.category == *category && x.element == *element)
                {
                    sync_gizmo_from_placement(&mut s.vp.gizmo, p);
                    s.vp.gizmo.visible = true;
                    s.vp.gizmo.yaw_only = false;
                }
            }
            PickTarget::Spawn { squad, point } => {
                s.vp.scene.selected = hit.clone();
                if let Some(sp) = s
                    .vp
                    .scene
                    .spawns
                    .iter()
                    .find(|x| x.squad == *squad && x.point == *point)
                {
                    s.vp.gizmo.visible = true;
                    s.vp.gizmo.yaw_only = true;
                    s.vp.gizmo.position = Vec3::from_array(sp.position);
                    s.vp.gizmo.rotation = Quat::from_axis_angle(Vec3::Z, sp.yaw);
                }
            }
            PickTarget::TriggerVolume { index } => {
                s.vp.scene.selected = hit.clone();
                if let Some(tb) = s.vp.scene.trigger_boxes.iter().find(|t| t.index == *index) {
                    s.vp.gizmo.visible = true;
                    s.vp.gizmo.yaw_only = false;
                    s.vp.gizmo.position = tb.world_center();
                    let fwd = Vec3::from_array(tb.forward).normalized();
                    let up = Vec3::from_array(tb.up).normalized();
                    let left = up.cross(fwd).normalized();
                    let up_ortho = fwd.cross(left).normalized();
                    s.vp.gizmo.rotation = Quat::from_basis(fwd, left, up_ortho);
                    s.vp.gizmo.extents = Vec3::from_array(tb.extents);
                }
            }
            PickTarget::LiveEntity { .. } => {
                s.vp.scene.selected = hit.clone();
                s.vp.gizmo.visible = false;
            }
            PickTarget::GizmoAxis { .. } => {}
            PickTarget::World | PickTarget::None => {
                s.vp.scene.selected = PickTarget::None;
                s.vp.gizmo.visible = false;
            }
        }
        Ok(hit)
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum GizmoCommand {
    SetMode { mode: GizmoMode },
    Hover { axis: Option<GizmoAxis> },
    Begin { axis: GizmoAxis, px: f32, py: f32, width: u32, height: u32 },
    Update { px: f32, py: f32, width: u32, height: u32 },
    End,
    SetSelectedTransform {
        position: [f32; 3],
        rotation: Option<[f32; 3]>,
        scale: Option<f32>,
        extents: Option<[f32; 3]>,
    },
}

#[derive(Serialize)]
pub struct GizmoTransformResult {
    pub target: PickTarget,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub extents: Option<[f32; 3]>,
    pub forward: Option<[f32; 3]>,
    pub up: Option<[f32; 3]>,
}

fn rotate_vec(q: Quat, v: Vec3) -> Vec3 {
    let m = Mat4::from_scale_rotation_translation(Vec3::ONE, q, Vec3::ZERO);
    Vec3::new(
        m.cols[0][0] * v.x + m.cols[1][0] * v.y + m.cols[2][0] * v.z,
        m.cols[0][1] * v.x + m.cols[1][1] * v.y + m.cols[2][1] * v.z,
        m.cols[0][2] * v.x + m.cols[1][2] * v.y + m.cols[2][2] * v.z,
    )
    .normalized()
}

fn build_gizmo_result(s: &ViewportSession, pos: Vec3, rot: Quat) -> GizmoTransformResult {
    if let PickTarget::TriggerVolume { index } = s.vp.scene.selected {
        if let Some(tb) = s.vp.scene.trigger_boxes.iter().find(|t| t.index == index) {
            return GizmoTransformResult {
                target: s.vp.scene.selected.clone(),
                position: tb.position,
                rotation: rot.to_halo_euler(),
                extents: Some(tb.extents),
                forward: Some(tb.forward),
                up: Some(tb.up),
            };
        }
    }
    GizmoTransformResult {
        target: s.vp.scene.selected.clone(),
        position: pos.to_array(),
        rotation: rot.to_halo_euler(),
        extents: None,
        forward: None,
        up: None,
    }
}

fn apply_selected_transform(
    s: &mut ViewportSession,
    pos: Vec3,
    rot: Quat,
    scale_override: Option<f32>,
    extents_override: Option<[f32; 3]>,
) {
    match s.vp.scene.selected.clone() {
        PickTarget::Placement { category, element } => {
            if let Some(p) = s
                .vp
                .scene
                .placements
                .iter_mut()
                .find(|x| x.category == category && x.element == element)
            {
                let sc = scale_override.unwrap_or_else(|| {
                    Vec3::new(p.transform.cols[0][0], p.transform.cols[0][1], p.transform.cols[0][2]).length().max(0.01)
                });
                p.transform = Mat4::from_scale_rotation_translation(Vec3::new(sc, sc, sc), rot, pos);
            }
        }
        PickTarget::Spawn { squad, point } => {
            if let Some(sp) = s
                .vp
                .scene
                .spawns
                .iter_mut()
                .find(|x| x.squad == squad && x.point == point)
            {
                sp.position = pos.to_array();
                sp.yaw = rot.to_halo_euler()[0];
            }
        }
        PickTarget::TriggerVolume { index } => {
            if let Some(tb) = s.vp.scene.trigger_boxes.iter_mut().find(|t| t.index == index) {
                let fwd = rotate_vec(rot, Vec3::X);
                let up = rotate_vec(rot, Vec3::Z);
                let left = up.cross(fwd).normalized();
                let ex = extents_override
                    .unwrap_or(s.vp.gizmo.extents.to_array())
                    .map(|v| v.max(0.1));
                tb.forward = fwd.to_array();
                tb.up = up.to_array();
                tb.extents = ex;
                let corner = pos - (fwd * (ex[0] * 0.5) + left * (ex[1] * 0.5) + up * (ex[2] * 0.5));
                tb.position = corner.to_array();
            }
        }
        _ => {}
    }
}

fn sync_gizmo_from_placement(gizmo: &mut blam_viewport::GizmoState, p: &PlacementItem) {
    gizmo.position = p.transform.translation();
    let col0 = Vec3::new(p.transform.cols[0][0], p.transform.cols[0][1], p.transform.cols[0][2]).normalized();
    let col1 = Vec3::new(p.transform.cols[1][0], p.transform.cols[1][1], p.transform.cols[1][2]).normalized();
    let col2 = Vec3::new(p.transform.cols[2][0], p.transform.cols[2][1], p.transform.cols[2][2]).normalized();
    gizmo.rotation = Quat::from_basis(col0, col1, col2);
}

#[tauri::command]
pub fn viewport_gizmo(
    id: String,
    cmd: GizmoCommand,
    viewports: State<'_, ViewportManager>,
) -> Result<Option<GizmoTransformResult>, String> {
    viewports.with_session(&id, |s| {
        match cmd {
            GizmoCommand::SetMode { mode } => {
                s.vp.gizmo.mode = mode;
                Ok(None)
            }
            GizmoCommand::Hover { axis } => {
                s.vp.gizmo.hovered = axis;
                Ok(None)
            }
            GizmoCommand::Begin { axis, px, py, width, height } => {
                if let PickTarget::Placement { category, element } = s.vp.scene.selected {
                    if let Some(p) = s.vp.scene.placements.iter().find(|x| x.category == category && x.element == element) {
                        sync_gizmo_from_placement(&mut s.vp.gizmo, p);
                    }
                }
                s.vp.gizmo.begin_drag(axis, &s.vp.camera, px, py, width as f32, height as f32);
                Ok(None)
            }
            GizmoCommand::Update { px, py, width, height } => {
                if let Some((pos, rot)) = s.vp.gizmo.update_drag(&s.vp.camera, px, py, width as f32, height as f32) {
                    apply_selected_transform(s, pos, rot, None, None);
                    return Ok(Some(build_gizmo_result(s, pos, rot)));
                }
                Ok(None)
            }
            GizmoCommand::End => {
                if let Some((pos, rot)) = s.vp.gizmo.end_drag() {
                    return Ok(Some(build_gizmo_result(s, pos, rot)));
                }
                Ok(None)
            }
            GizmoCommand::SetSelectedTransform { position, rotation, scale, extents } => {
                let pos = Vec3::from_array(position);
                let rot = rotation
                    .map(Quat::from_halo_euler)
                    .unwrap_or(s.vp.gizmo.rotation);
                s.vp.gizmo.position = pos;
                s.vp.gizmo.rotation = rot;
                if let Some(ex) = extents {
                    s.vp.gizmo.extents = Vec3::from_array(ex.map(|v| v.max(0.1)));
                }
                apply_selected_transform(s, pos, rot, scale, extents);
                Ok(Some(build_gizmo_result(s, pos, rot)))
            }
        }
    })
}

#[derive(Deserialize, Default)]
pub struct AtmospherePatch {
    pub sun_dir: Option<[f32; 3]>,
    pub sun_color: Option<[f32; 3]>,
    pub sun_intensity: Option<f32>,
    pub sky_zenith: Option<[f32; 3]>,
    pub sky_horizon: Option<[f32; 3]>,
    pub ground_color: Option<[f32; 3]>,
    pub fog_color: Option<[f32; 3]>,
    pub fog_density: Option<f32>,
    pub exposure: Option<f32>,
    pub bloom_intensity: Option<f32>,
    pub shadows_enabled: Option<bool>,
    pub bloom_enabled: Option<bool>,
    pub sky_enabled: Option<bool>,
    pub fog_enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
pub struct ViewportOptionsPatch {
    pub render_mode: Option<RenderMode>,
    pub textured: Option<bool>,
    pub layers: Option<blam_viewport::LayerVisibility>,
    #[serde(default)]
    pub atmosphere: Option<AtmospherePatch>,
}

#[tauri::command]
pub fn viewport_set_options(
    id: String,
    patch: ViewportOptionsPatch,
    viewports: State<'_, ViewportManager>,
) -> Result<(), String> {
    viewports.with_session(&id, |s| {
        if let Some(m) = patch.render_mode {
            s.vp.scene.render_mode = m;
        }
        if let Some(t) = patch.textured {
            s.vp.scene.textured = t;
        }
        if let Some(l) = patch.layers {
            s.vp.scene.layers = l;
        }
        if let Some(a) = patch.atmosphere {
            let dst = &mut s.vp.scene.atmosphere;
            if let Some(v) = a.sun_dir { dst.sun_dir = v; }
            if let Some(v) = a.sun_color { dst.sun_color = v; }
            if let Some(v) = a.sun_intensity { dst.sun_intensity = v; }
            if let Some(v) = a.sky_zenith { dst.sky_zenith = v; }
            if let Some(v) = a.sky_horizon { dst.sky_horizon = v; }
            if let Some(v) = a.ground_color { dst.ground_color = v; }
            if let Some(v) = a.fog_color { dst.fog_color = v; }
            if let Some(v) = a.fog_density { dst.fog_density = v; }
            if let Some(v) = a.exposure { dst.exposure = v; }
            if let Some(v) = a.bloom_intensity { dst.bloom_intensity = v; }
            if let Some(v) = a.shadows_enabled { dst.shadows_enabled = v; }
            if let Some(v) = a.bloom_enabled { dst.bloom_enabled = v; }
            if let Some(v) = a.sky_enabled { dst.sky_enabled = v; }
            if let Some(v) = a.fog_enabled { dst.fog_enabled = v; }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn viewport_raycast_screen(
    id: String,
    px: f32,
    py: f32,
    width: u32,
    height: u32,
    include_invisible: bool,
    viewports: State<'_, ViewportManager>,
) -> Result<Option<RayHit>, String> {
    viewports.with_session(&id, |s| {
        let (o, d) = s.vp.camera.screen_ray(px, py, width as f32, height as f32);
        let hit = s.vp.collision.raycast(o, d, 2000.0, include_invisible);
        let end = hit
            .as_ref()
            .map(|h| h.position)
            .unwrap_or_else(|| (o + d * 80.0).to_array());
        s.vp.scene.rays.clear();
        s.vp.scene.rays.push(RayVisual {
            origin: o.to_array(),
            end,
            hit: hit.clone(),
        });
        Ok(hit)
    })
}

#[tauri::command]
pub fn viewport_raycast_segment(
    id: String,
    origin: [f32; 3],
    target: [f32; 3],
    include_invisible: bool,
    viewports: State<'_, ViewportManager>,
) -> Result<Option<RayHit>, String> {
    viewports.with_session(&id, |s| {
        let o = Vec3::from_array(origin);
        let t = Vec3::from_array(target);
        let diff = t - o;
        let len = diff.length();
        if len < 1e-6 {
            return Ok(None);
        }
        let d = diff * (1.0 / len);
        let hit = s.vp.collision.raycast(o, d, len, include_invisible);
        s.vp.scene.rays.clear();
        s.vp.scene.rays.push(RayVisual {
            origin,
            end: hit.as_ref().map_or(target, |h| h.position),
            hit: hit.clone(),
        });
        Ok(hit)
    })
}

#[tauri::command]
pub fn viewport_snap_selected_to_floor(
    id: String,
    viewports: State<'_, ViewportManager>,
) -> Result<Option<GizmoTransformResult>, String> {
    viewports.with_session(&id, |s| {
        if matches!(s.vp.scene.selected, PickTarget::None | PickTarget::World | PickTarget::LiveEntity { .. }) {
            return Ok(None);
        }
        let cur = s.vp.gizmo.position;
        let Some(hit) = s.vp.collision.snap_to_floor(cur) else {
            return Ok(None);
        };
        let pos = Vec3::from_array(hit.position);
        s.vp.gizmo.position = pos;
        let rot = s.vp.gizmo.rotation;
        apply_selected_transform(s, pos, rot, None, None);
        Ok(Some(build_gizmo_result(s, pos, rot)))
    })
}

#[tauri::command]
pub fn viewport_screenshot(
    id: String,
    dest: String,
    width: u32,
    height: u32,
    viewports: State<'_, ViewportManager>,
) -> Result<(), String> {
    viewports.with_session(&id, |s| {
        s.vp.render_png(std::path::Path::new(&dest), width.clamp(128, 3840), height.clamp(128, 2160))
    })
}

#[tauri::command]
pub fn viewport_close(id: String, viewports: State<'_, ViewportManager>) -> Result<(), String> {
    let mut guard = viewports.sessions.lock().map_err(|e| e.to_string())?;
    guard.remove(&id);
    Ok(())
}
