//! Scene data, mesh/texture pools, procedural primitives, and overlay builders.

use crate::math::{hsl_to_rgb, hue_of, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SCENE_ID: AtomicU64 = AtomicU64::new(1);

/// Pick ID namespace (32-bit unsigned encoded in `R32Uint` render target).
/// 0 = empty background / world.
pub const PICK_NONE: u32 = 0;
pub const PICK_WORLD_MIN: u32 = 1;
pub const PICK_GIZMO_X: u32 = 0xFFFF_FFF1;
pub const PICK_GIZMO_Y: u32 = 0xFFFF_FFF2;
pub const PICK_GIZMO_Z: u32 = 0xFFFF_FFF3;
pub const PICK_PLACEMENT_TAG: u32 = 0x1000_0000;
pub const PICK_SPAWN_TAG: u32 = 0x2000_0000;
pub const PICK_LIVE_TAG: u32 = 0x3000_0000;
pub const PICK_MODEL_NODE_TAG: u32 = 0x4000_0000;
pub const PICK_TRIGGER_TAG: u32 = 0x5000_0000;

pub fn encode_placement_pick(category: u16, element: u16) -> u32 {
    PICK_PLACEMENT_TAG | ((category as u32) << 16) | (element as u32)
}

pub fn encode_spawn_pick(squad: u16, point: u16) -> u32 {
    PICK_SPAWN_TAG | ((squad as u32) << 16) | (point as u32)
}

pub fn encode_live_pick(index: u32) -> u32 {
    PICK_LIVE_TAG | (index & 0x0FFF_FFFF)
}

pub fn encode_trigger_pick(index: u32) -> u32 {
    PICK_TRIGGER_TAG | (index & 0x0FFF_FFFF)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PickTarget {
    None,
    World,
    GizmoAxis { axis: crate::gizmo::GizmoAxis },
    Placement { category: usize, element: usize },
    Spawn { squad: usize, point: usize },
    LiveEntity { index: usize },
    TriggerVolume { index: usize },
}

pub fn decode_pick_id(id: u32) -> PickTarget {
    if id == PICK_NONE {
        return PickTarget::None;
    }
    if id == PICK_GIZMO_X {
        return PickTarget::GizmoAxis { axis: crate::gizmo::GizmoAxis::X };
    }
    if id == PICK_GIZMO_Y {
        return PickTarget::GizmoAxis { axis: crate::gizmo::GizmoAxis::Y };
    }
    if id == PICK_GIZMO_Z {
        return PickTarget::GizmoAxis { axis: crate::gizmo::GizmoAxis::Z };
    }
    let tag = id & 0xF000_0000;
    match tag {
        PICK_PLACEMENT_TAG => PickTarget::Placement {
            category: ((id >> 16) & 0x0FFF) as usize,
            element: (id & 0xFFFF) as usize,
        },
        PICK_SPAWN_TAG => PickTarget::Spawn {
            squad: ((id >> 16) & 0x0FFF) as usize,
            point: (id & 0xFFFF) as usize,
        },
        PICK_LIVE_TAG => PickTarget::LiveEntity {
            index: (id & 0x0FFF_FFFF) as usize,
        },
        PICK_TRIGGER_TAG => PickTarget::TriggerVolume {
            index: (id & 0x0FFF_FFFF) as usize,
        },
        _ => PickTarget::World,
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u16; 4],
    pub weights: [u8; 4],
    pub _pad: u32,
}

impl MeshVertex {
    pub fn simple(pos: [f32; 3], normal: [f32; 3], uv: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            pos,
            normal,
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv,
            color,
            joints: [0; 4],
            weights: [0; 4],
            _pad: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshInstance {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub pick_id: u32,
    pub flags: u32,
    pub _pad: [u32; 2],
}

pub const INST_FLAG_TEXTURED: u32 = 1 << 0;
pub const INST_FLAG_FLAT: u32 = 1 << 1;
pub const INST_FLAG_UNLIT: u32 = 1 << 2;
pub const INST_FLAG_WIRE_FORCE: u32 = 1 << 3;
pub const INST_FLAG_SKINNED: u32 = 1 << 4;
pub const INST_FLAG_ALPHA_MASK: u32 = 1 << 5;

impl MeshInstance {
    pub fn new(model: Mat4, color: [f32; 4], pick_id: u32, flags: u32) -> Self {
        Self { model: model.cols, color, pick_id, flags, _pad: [0; 2] }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
    pub pick_id: u32,
    pub _pad: [u32; 3],
}

impl LineVertex {
    pub fn new(pos: [f32; 3], color: [f32; 4], pick_id: u32) -> Self {
        Self { pos, color, pick_id, _pad: [0; 3] }
    }
}

#[derive(Debug, Clone)]
pub struct PbrMaterial {
    pub base_color: [f32; 4],
    pub emissive: [f32; 4],
    pub roughness: f32,
    pub metallic: f32,
    pub ao_strength: f32,
    pub alpha_cutoff: f32,
    pub albedo_tex: Option<u32>,
    pub normal_tex: Option<u32>,
    pub orm_tex: Option<u32>,
    pub emissive_tex: Option<u32>,
    pub opacity_tex: Option<u32>,
    pub two_sided: bool,
}

impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            emissive: [0.0, 0.0, 0.0, 0.0],
            roughness: 0.72,
            metallic: 0.0,
            ao_strength: 1.0,
            alpha_cutoff: 0.35,
            albedo_tex: None,
            normal_tex: None,
            orm_tex: None,
            emissive_tex: None,
            opacity_tex: None,
            two_sided: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeshSubmesh {
    pub first_index: u32,
    pub index_count: u32,
    pub texture: Option<u32>,
    pub material: Option<u32>,
    pub tint: [f32; 4],
    pub flags: u32,
}

impl MeshSubmesh {
    pub fn simple(
        first_index: u32,
        index_count: u32,
        texture: Option<u32>,
        tint: [f32; 4],
        flags: u32,
    ) -> Self {
        Self {
            first_index,
            index_count,
            texture,
            material: None,
            tint,
            flags,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeshData {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<MeshSubmesh>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl MeshData {
    pub fn compute_bounds(vertices: &[MeshVertex]) -> (Vec3, Vec3) {
        let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for v in vertices {
            let p = Vec3::from_array(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        if vertices.is_empty() {
            (Vec3::ZERO, Vec3::ZERO)
        } else {
            (min, max)
        }
    }

    pub fn from_positions_indices(
        positions: &[f32],
        indices: Vec<u32>,
        tint: [f32; 4],
        flags: u32,
    ) -> Self {
        let mut vertices = Vec::with_capacity(positions.len() / 3);
        for c in positions.chunks_exact(3) {
            vertices.push(MeshVertex::simple(
                [c[0], c[1], c[2]],
                [0.0, 0.0, 1.0],
                [0.0, 0.0],
                [1.0, 1.0, 1.0, 1.0],
            ));
        }
        let (bounds_min, bounds_max) = Self::compute_bounds(&vertices);
        let index_count = indices.len() as u32;
        Self {
            vertices,
            indices,
            submeshes: vec![MeshSubmesh::simple(0, index_count, None, tint, flags)],
            bounds_min,
            bounds_max,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextureData {
    pub width: u32,
    pub height: u32,
    /// RGBA8 pixels (`srgb == true` uses `Rgba8UnormSrgb`, `false` uses linear `Rgba8Unorm`).
    pub rgba: Vec<u8>,
    pub srgb: bool,
}

impl TextureData {
    pub fn srgb(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self { width, height, rgba, srgb: true }
    }

    pub fn linear(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self { width, height, rgba, srgb: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtmosphereSettings {
    /// Direction pointing TOWARD the sun in Blam world coordinates.
    pub sun_dir: [f32; 3],
    pub sun_color: [f32; 3],
    pub sun_intensity: f32,
    pub sky_zenith: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub ground_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_density: f32,
    pub exposure: f32,
    pub bloom_intensity: f32,
    pub bloom_threshold: f32,
    pub shadows_enabled: bool,
    pub bloom_enabled: bool,
    pub sky_enabled: bool,
    pub fog_enabled: bool,
}

impl Default for AtmosphereSettings {
    fn default() -> Self {
        Self {
            sun_dir: [-0.48, -0.32, 0.82],
            sun_color: [1.0, 0.94, 0.84],
            sun_intensity: 4.6,
            sky_zenith: [0.12, 0.24, 0.52],
            sky_horizon: [0.38, 0.52, 0.68],
            ground_color: [0.08, 0.075, 0.06],
            fog_color: [0.34, 0.44, 0.56],
            fog_density: 0.0010,
            exposure: 1.0,
            bloom_intensity: 0.38,
            bloom_threshold: 1.55,
            shadows_enabled: true,
            bloom_enabled: true,
            sky_enabled: true,
            fog_enabled: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DrawCall {
    pub mesh_id: u32,
    pub instances: Vec<MeshInstance>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
    Visuals,
    Collision,
    Hybrid,
    Wireframe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerVisibility {
    pub unreal_visuals: bool,
    pub collision_bsp: bool,
    pub invisible_surfaces: bool,
    pub placements: bool,
    pub spawn_points: bool,
    pub player_starts: bool,
    pub trigger_volumes: bool,
    pub navmesh: bool,
    pub live_entities: bool,
    pub skeleton: bool,
    pub markers: bool,
    pub hidden_categories: Vec<String>,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            unreal_visuals: true,
            collision_bsp: true,
            invisible_surfaces: false,
            placements: true,
            spawn_points: true,
            player_starts: true,
            trigger_volumes: false,
            navmesh: false,
            live_entities: true,
            skeleton: true,
            markers: false,
            hidden_categories: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlacementItem {
    pub category: usize,
    pub category_name: String,
    pub element: usize,
    pub mesh_id: u32,
    pub transform: Mat4,
    pub tint: [f32; 4],
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

#[derive(Debug, Clone)]
pub struct SpawnItem {
    pub squad: usize,
    pub point: usize,
    pub squad_name: String,
    pub position: [f32; 3],
    pub yaw: f32,
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct NavmeshOverlay {
    pub overlay_mesh: Option<u32>,
    pub lines: Vec<LineVertex>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveEntityDesc {
    pub index: usize,
    pub kind: String,
    pub label: String,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub velocity: [f32; 3],
    pub scale: f32,
    pub health: Option<f32>,
    pub shield: Option<f32>,
    pub is_player: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RayVisual {
    pub origin: [f32; 3],
    pub end: [f32; 3],
    pub hit: Option<crate::ray::RayHit>,
}

/// Complete scene held on the CPU side and synced to GPU buffers.
pub struct Scene {
    pub scene_id: u64,
    pub meshes: Vec<MeshData>,
    pub textures: Vec<TextureData>,
    pub materials: Vec<PbrMaterial>,
    pub skin_bones: Vec<[[f32; 4]; 4]>,
    /// Generation counter bumped whenever static scene/mesh/texture/material/skin buffers change.
    pub mesh_generation: u64,
    pub texture_generation: u64,
    pub material_generation: u64,
    pub skin_generation: u64,

    // Built-in procedural primitives (mesh IDs).
    pub prim_box: u32,
    pub prim_cone: u32,
    pub prim_capsule: u32,
    pub prim_sphere: u32,
    pub prim_cylinder: u32,
    pub prim_ring: u32,

    /// Unreal World Partition cells: `cell_id -> draws`.
    pub unreal_cells: HashMap<String, Vec<DrawCall>>,
    /// Collision BSP visible material meshes.
    pub collision_draws: Vec<DrawCall>,
    /// Invisible collision surfaces (translucent red overlay).
    pub invisible_collision_draws: Vec<DrawCall>,
    /// Scenario placements.
    pub placements: Vec<PlacementItem>,
    /// Squad spawn points.
    pub spawns: Vec<SpawnItem>,
    /// Player starts `(pos, yaw)`.
    pub player_starts: Vec<([f32; 3], f32)>,
    /// Trigger volumes (pickable, movable, rotatable, resizable).
    pub trigger_boxes: Vec<TriggerVolumeItem>,
    /// AI pathfinding overlay.
    pub navmesh: Option<NavmeshOverlay>,
    /// Live simulation entities.
    pub live_entities: Vec<LiveEntityDesc>,
    /// Model viewer collision/render/skeleton draws.
    pub model_render_draws: Vec<DrawCall>,
    pub model_collision_draws: Vec<DrawCall>,
    pub skeleton_lines: Vec<LineVertex>,
    pub marker_lines: Vec<LineVertex>,
    /// Raytest debug visuals.
    pub rays: Vec<RayVisual>,

    /// Currently selected target (draws gold wireframe box).
    pub selected: PickTarget,
    pub render_mode: RenderMode,
    pub textured: bool,
    pub layers: LayerVisibility,
    pub atmosphere: AtmosphereSettings,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

impl Scene {
    pub fn new() -> Self {
        let mut s = Self {
            scene_id: NEXT_SCENE_ID.fetch_add(1, Ordering::Relaxed),
            meshes: Vec::new(),
            textures: Vec::new(),
            materials: Vec::new(),
            skin_bones: vec![Mat4::IDENTITY.cols],
            mesh_generation: 1,
            texture_generation: 1,
            material_generation: 1,
            skin_generation: 1,
            prim_box: 0,
            prim_cone: 0,
            prim_capsule: 0,
            prim_sphere: 0,
            prim_cylinder: 0,
            prim_ring: 0,
            unreal_cells: HashMap::new(),
            collision_draws: Vec::new(),
            invisible_collision_draws: Vec::new(),
            placements: Vec::new(),
            spawns: Vec::new(),
            player_starts: Vec::new(),
            trigger_boxes: Vec::new(),
            navmesh: None,
            live_entities: Vec::new(),
            model_render_draws: Vec::new(),
            model_collision_draws: Vec::new(),
            skeleton_lines: Vec::new(),
            marker_lines: Vec::new(),
            rays: Vec::new(),
            selected: PickTarget::None,
            render_mode: RenderMode::Hybrid,
            textured: true,
            layers: LayerVisibility::default(),
            atmosphere: AtmosphereSettings::default(),
            bounds_min: Vec3::new(-10.0, -10.0, -5.0),
            bounds_max: Vec3::new(10.0, 10.0, 5.0),
        };
        s.init_primitives();
        s
    }

    fn init_primitives(&mut self) {
        self.prim_box = self.add_mesh(unit_box_mesh());
        self.prim_cone = self.add_mesh(cone_mesh(0.14, 0.42, 10));
        self.prim_capsule = self.add_mesh(capsule_mesh(0.16, 0.42, 10));
        self.prim_sphere = self.add_mesh(sphere_mesh(0.14, 10, 6));
        self.prim_cylinder = self.add_mesh(cylinder_mesh(0.032, 1.0, 10));
        self.prim_ring = self.add_mesh(torus_mesh(0.85, 0.028, 32, 8));
    }

    pub fn add_mesh(&mut self, mesh: MeshData) -> u32 {
        let id = self.meshes.len() as u32;
        self.meshes.push(mesh);
        self.mesh_generation += 1;
        id
    }

    pub fn add_texture(&mut self, tex: TextureData) -> u32 {
        let id = self.textures.len() as u32;
        self.textures.push(tex);
        self.texture_generation += 1;
        id
    }

    pub fn add_material(&mut self, mat: PbrMaterial) -> u32 {
        let id = self.materials.len() as u32;
        self.materials.push(mat);
        self.material_generation += 1;
        id
    }

    pub fn set_skin_bones(&mut self, bones: Vec<[[f32; 4]; 4]>) {
        self.skin_bones = if bones.is_empty() {
            vec![Mat4::IDENTITY.cols]
        } else {
            bones
        };
        self.skin_generation += 1;
    }

    pub fn recompute_bounds(&mut self) {
        let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut any = false;

        let mut expand_draws = |draws: &[DrawCall]| {
            for d in draws {
                if let Some(m) = self.meshes.get(d.mesh_id as usize) {
                    for inst in &d.instances {
                        let mat = Mat4::from_cols_array_2d(inst.model);
                        for sx in [m.bounds_min.x, m.bounds_max.x] {
                            for sy in [m.bounds_min.y, m.bounds_max.y] {
                                for sz in [m.bounds_min.z, m.bounds_max.z] {
                                    let p = mat.transform_point(Vec3::new(sx, sy, sz));
                                    min = min.min(p);
                                    max = max.max(p);
                                    any = true;
                                }
                            }
                        }
                    }
                }
            }
        };

        expand_draws(&self.collision_draws);
        for draws in self.unreal_cells.values() {
            expand_draws(draws);
        }
        expand_draws(&self.model_render_draws);
        expand_draws(&self.model_collision_draws);

        if !any {
            for p in &self.placements {
                min = min.min(p.transform.translation() - Vec3::ONE);
                max = max.max(p.transform.translation() + Vec3::ONE);
                any = true;
            }
            for v in &self.skeleton_lines {
                let p = Vec3::from_array(v.pos);
                min = min.min(p);
                max = max.max(p);
                any = true;
            }
        }
        if any {
            self.bounds_min = min;
            self.bounds_max = max;
        }
    }

    pub fn spawn_color(squad_name: &str) -> [f32; 4] {
        let rgb = hsl_to_rgb(hue_of(squad_name), 0.65, 0.55);
        [rgb[0], rgb[1], rgb[2], 1.0]
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

pub fn unit_box_mesh() -> MeshData {
    // 24 verts (4 per face for crisp normals) around [-0.5, 0.5]^3
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.5, 0.5, 0.5], [-0.5, 0.5, 0.5]]),
        ([0.0, 0.0, -1.0], [[-0.5, 0.5, -0.5], [0.5, 0.5, -0.5], [0.5, -0.5, -0.5], [-0.5, -0.5, -0.5]]),
        ([1.0, 0.0, 0.0], [[0.5, -0.5, -0.5], [0.5, 0.5, -0.5], [0.5, 0.5, 0.5], [0.5, -0.5, 0.5]]),
        ([-1.0, 0.0, 0.0], [[-0.5, 0.5, -0.5], [-0.5, -0.5, -0.5], [-0.5, -0.5, 0.5], [-0.5, 0.5, 0.5]]),
        ([0.0, 1.0, 0.0], [[0.5, 0.5, -0.5], [-0.5, 0.5, -0.5], [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5]]),
        ([0.0, -1.0, 0.0], [[-0.5, -0.5, -0.5], [0.5, -0.5, -0.5], [0.5, -0.5, 0.5], [-0.5, -0.5, 0.5]]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (n, corners) in faces {
        let base = vertices.len() as u32;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (c, uv) in corners.into_iter().zip(uvs) {
            vertices.push(MeshVertex::simple(c, n, uv, [1.0; 4]));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let index_count = indices.len() as u32;
    MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0, 1.0, 1.0, 1.0], 0)],
        bounds_min: Vec3::new(-0.5, -0.5, -0.5),
        bounds_max: Vec3::new(0.5, 0.5, 0.5),
    }
}

/// Cone along +Z from z=0 to z=height (tip at +Z).
pub fn cone_mesh(radius: f32, height: f32, segs: usize) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let tip = [0.0, 0.0, height];
    let base_center = [0.0, 0.0, 0.0];
    let tip_idx = 0u32;
    vertices.push(MeshVertex::simple(tip, [0.0, 0.0, 1.0], [0.5, 1.0], [1.0; 4]));
    let center_idx = 1u32;
    vertices.push(MeshVertex::simple(base_center, [0.0, 0.0, -1.0], [0.5, 0.0], [1.0; 4]));
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        vertices.push(MeshVertex::simple(
            [c * radius, s * radius, 0.0],
            [c, s, 0.35],
            [i as f32 / segs as f32, 0.0],
            [1.0; 4],
        ));
    }
    for i in 0..segs {
        let i0 = 2 + i as u32;
        let i1 = 2 + ((i + 1) % segs) as u32;
        indices.extend_from_slice(&[tip_idx, i0, i1, center_idx, i1, i0]);
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    let index_count = indices.len() as u32;
    MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], INST_FLAG_FLAT)],
        bounds_min,
        bounds_max,
    }
}

/// Cylinder along +Z from z=0 to z=height.
pub fn cylinder_mesh(radius: f32, height: f32, segs: usize) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        vertices.push(MeshVertex::simple([c * radius, s * radius, 0.0], [c, s, 0.0], [0.0, 0.0], [1.0; 4]));
        vertices.push(MeshVertex::simple([c * radius, s * radius, height], [c, s, 0.0], [1.0, 1.0], [1.0; 4]));
    }
    for i in 0..segs {
        let b0 = (i * 2) as u32;
        let t0 = b0 + 1;
        let b1 = (((i + 1) % segs) * 2) as u32;
        let t1 = b1 + 1;
        indices.extend_from_slice(&[b0, b1, t1, b0, t1, t0]);
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    let index_count = indices.len() as u32;
    MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], 0)],
        bounds_min,
        bounds_max,
    }
}

pub fn capsule_mesh(radius: f32, body_height: f32, segs: usize) -> MeshData {
    // Simple beveled capsule/prism along +Z centered at z=0.35.
    let mut m = cylinder_mesh(radius, body_height, segs);
    for v in &mut m.vertices {
        v.pos[2] += 0.08;
    }
    let (min, max) = MeshData::compute_bounds(&m.vertices);
    m.bounds_min = min;
    m.bounds_max = max;
    m
}

pub fn sphere_mesh(radius: f32, slices: usize, stacks: usize) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for st in 0..=stacks {
        let phi = (st as f32 / stacks as f32) * std::f32::consts::PI;
        let (sp, cp) = phi.sin_cos();
        for sl in 0..=slices {
            let theta = (sl as f32 / slices as f32) * std::f32::consts::TAU;
            let (stheta, ctheta) = theta.sin_cos();
            let n = [sp * ctheta, sp * stheta, cp];
            vertices.push(MeshVertex::simple(
                [n[0] * radius, n[1] * radius, n[2] * radius],
                n,
                [sl as f32 / slices as f32, st as f32 / stacks as f32],
                [1.0; 4],
            ));
        }
    }
    let stride = (slices + 1) as u32;
    for st in 0..stacks as u32 {
        for sl in 0..slices as u32 {
            let a = st * stride + sl;
            let b = a + stride;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    let index_count = indices.len() as u32;
    MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], 0)],
        bounds_min,
        bounds_max,
    }
}

/// Torus in XY plane around Z axis (for rotation gizmo ring).
pub fn torus_mesh(major: f32, minor: f32, major_segs: usize, minor_segs: usize) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for i in 0..major_segs {
        let u = (i as f32 / major_segs as f32) * std::f32::consts::TAU;
        let (su, cu) = u.sin_cos();
        for j in 0..minor_segs {
            let v = (j as f32 / minor_segs as f32) * std::f32::consts::TAU;
            let (sv, cv) = v.sin_cos();
            let r = major + minor * cv;
            let pos = [r * cu, r * su, minor * sv];
            let n = [cv * cu, cv * su, sv];
            vertices.push(MeshVertex::simple(pos, n, [0.0, 0.0], [1.0; 4]));
        }
    }
    for i in 0..major_segs {
        let i_next = (i + 1) % major_segs;
        for j in 0..minor_segs {
            let j_next = (j + 1) % minor_segs;
            let a = (i * minor_segs + j) as u32;
            let b = (i_next * minor_segs + j) as u32;
            let c = (i_next * minor_segs + j_next) as u32;
            let d = (i * minor_segs + j_next) as u32;
            indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    let (bounds_min, bounds_max) = MeshData::compute_bounds(&vertices);
    let index_count = indices.len() as u32;
    MeshData {
        vertices,
        indices,
        submeshes: vec![MeshSubmesh::simple(0, index_count, None, [1.0; 4], INST_FLAG_UNLIT)],
        bounds_min,
        bounds_max,
    }
}

/// Compute orthogonalized triangle-UV tangents for meshes lacking cooked tangent frames.
pub fn compute_tangents(vertices: &mut [MeshVertex], indices: &[u32]) {
    let mut tan1 = vec![Vec3::ZERO; vertices.len()];
    let mut tan2 = vec![Vec3::ZERO; vertices.len()];
    for tri in indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= vertices.len() || i1 >= vertices.len() || i2 >= vertices.len() {
            continue;
        }
        let p0 = Vec3::from_array(vertices[i0].pos);
        let p1 = Vec3::from_array(vertices[i1].pos);
        let p2 = Vec3::from_array(vertices[i2].pos);
        let uv0 = vertices[i0].uv;
        let uv1 = vertices[i1].uv;
        let uv2 = vertices[i2].uv;
        let e1 = p1 - p0;
        let e2 = p2 - p0;
        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let denom = du1 * dv2 - du2 * dv1;
        if denom.abs() < 1e-8 {
            continue;
        }
        let r = 1.0 / denom;
        let sdir = (e1 * dv2 - e2 * dv1) * r;
        let tdir = (e2 * du1 - e1 * du2) * r;
        tan1[i0] = tan1[i0] + sdir;
        tan1[i1] = tan1[i1] + sdir;
        tan1[i2] = tan1[i2] + sdir;
        tan2[i0] = tan2[i0] + tdir;
        tan2[i1] = tan2[i1] + tdir;
        tan2[i2] = tan2[i2] + tdir;
    }
    for (v, (t1, t2)) in vertices.iter_mut().zip(tan1.into_iter().zip(tan2)) {
        let n = Vec3::from_array(v.normal).normalized();
        let ortho = t1 - n * n.dot(t1);
        let tangent = if ortho.length_sq() > 1e-8 {
            ortho.normalized()
        } else {
            let ref_axis = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
            ref_axis.cross(n).normalized()
        };
        let sign = if n.cross(t1).dot(t2) < 0.0 { -1.0 } else { 1.0 };
        v.tangent = [tangent.x, tangent.y, tangent.z, sign];
    }
}

/// Helper to append a wireframe box of 12 line segments (24 vertices).
pub fn push_wire_box(out: &mut Vec<LineVertex>, min: Vec3, max: Vec3, xform: Option<Mat4>, color: [f32; 4], pick_id: u32) {
    let corners = [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(max.x, max.y, max.z),
        Vec3::new(min.x, max.y, max.z),
    ]
    .map(|p| xform.map_or(p, |m| m.transform_point(p)).to_array());

    const EDGES: [(usize, usize); 12] = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    for (a, b) in EDGES {
        out.push(LineVertex::new(corners[a], color, pick_id));
        out.push(LineVertex::new(corners[b], color, pick_id));
    }
}

/// Build an axis-aligned 3D rotation matrix turning +Z onto `axis_dir`.
pub fn z_aligned_matrix(pos: Vec3, dir: Vec3, scale: f32) -> Mat4 {
    let d = dir.normalized();
    let ref_v = if d.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let x = ref_v.cross(d).normalized();
    let y = d.cross(x).normalized();
    Mat4::from_basis(x, y, d, scale, pos)
}

/// Orientation matrix from Halo forward & up vectors (used by live objects).
pub fn basis_from_forward_up(pos: Vec3, forward: Vec3, up: Vec3, scale: f32) -> Mat4 {
    let f = forward.normalized();
    let u = up.normalized();
    let l = u.cross(f).normalized();
    let u_ortho = f.cross(l).normalized();
    Mat4::from_basis(f, l, u_ortho, scale, pos)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerVolumeItem {
    pub index: usize,
    pub name: String,
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub extents: [f32; 3],
}

impl TriggerVolumeItem {
    /// Model transform mapping a centered unit box `[-0.5, 0.5]^3` onto this trigger volume.
    pub fn matrix(&self) -> Mat4 {
        let fwd = Vec3::from_array(self.forward).normalized();
        let up = Vec3::from_array(self.up).normalized();
        let left = up.cross(fwd).normalized();
        let up_ortho = fwd.cross(left).normalized();
        let ex = self.extents[0].max(0.05);
        let ey = self.extents[1].max(0.05);
        let ez = self.extents[2].max(0.05);
        let center_local = Vec3::new(ex * 0.5, ey * 0.5, ez * 0.5);
        let basis = Mat4::from_basis(fwd, left, up_ortho, 1.0, Vec3::from_array(self.position));
        let world_center = basis.transform_point(center_local);
        Mat4::from_basis(fwd * ex, left * ey, up_ortho * ez, 1.0, world_center)
    }

    pub fn world_center(&self) -> Vec3 {
        self.matrix().translation()
    }
}

/// Build placement transform from Halo position, `[yaw, pitch, roll]` radians, and scale.
pub fn placement_matrix(pos: [f32; 3], rot: [f32; 3], scale: f32) -> Mat4 {
    let s = if scale > 0.0 { scale } else { 1.0 };
    Mat4::from_scale_rotation_translation(
        Vec3::new(s, s, s),
        Quat::from_halo_euler(rot),
        Vec3::from_array(pos),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_volume_pick_roundtrips() {
        let id = encode_trigger_pick(42);
        assert_eq!(decode_pick_id(id), PickTarget::TriggerVolume { index: 42 });
    }
}
