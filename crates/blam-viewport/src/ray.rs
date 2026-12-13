//! Fast exact collision raycasting across both world-shell BSPs (`blam-sbsp`)
//! and instanced collision geometry definitions.

use crate::math::{ray_aabb, ray_triangle, Mat4, Vec3};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HitSource {
    WorldShell,
    InstancedBsp,
    PlacementProxy,
}

#[derive(Debug, Clone, Serialize)]
pub struct RayHit {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub distance: f32,
    pub surface: u32,
    pub material: u16,
    pub flags: u16,
    pub source: HitSource,
}

#[derive(Debug, Clone)]
pub struct CollisionDef {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Low 16 bits: surface flags; high 16 bits: material index.
    pub flags: Vec<u32>,
    pub local_min: Vec3,
    pub local_max: Vec3,
    /// Optional 4x4 grid/leaf-free coarse triangle chunks for large world meshes.
    pub chunks: Vec<TriChunk>,
}

#[derive(Debug, Clone)]
pub struct TriChunk {
    pub min: Vec3,
    pub max: Vec3,
    pub start_tri: usize,
    pub end_tri: usize,
}

impl CollisionDef {
    pub fn from_buffers(positions_flat: &[f32], indices: Vec<u32>, flags: Vec<u32>) -> Self {
        let mut positions = Vec::with_capacity(positions_flat.len() / 3);
        let mut local_min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut local_max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for c in positions_flat.chunks_exact(3) {
            let p = Vec3::new(c[0], c[1], c[2]);
            local_min = local_min.min(p);
            local_max = local_max.max(p);
            positions.push([c[0], c[1], c[2]]);
        }
        if positions.is_empty() {
            local_min = Vec3::ZERO;
            local_max = Vec3::ZERO;
        }
        let tri_count = indices.len() / 3;
        let mut chunks = Vec::new();
        const CHUNK_TRIS: usize = 128;
        for start_tri in (0..tri_count).step_by(CHUNK_TRIS) {
            let end_tri = (start_tri + CHUNK_TRIS).min(tri_count);
            let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
            let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
            for t in start_tri..end_tri {
                for k in 0..3 {
                    let idx = indices[t * 3 + k] as usize;
                    if let Some(&p) = positions.get(idx) {
                        let v = Vec3::from_array(p);
                        min = min.min(v);
                        max = max.max(v);
                    }
                }
            }
            chunks.push(TriChunk { min, max, start_tri, end_tri });
        }
        Self { positions, indices, flags, local_min, local_max, chunks }
    }

    pub fn raycast_local(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_dist: f32,
        include_invisible: bool,
    ) -> Option<(f32, Vec3, usize, u32)> {
        if self.indices.is_empty() {
            return None;
        }
        let inv_dir = Vec3::new(
            if dir.x.abs() > 1e-9 { 1.0 / dir.x } else { 1e9 },
            if dir.y.abs() > 1e-9 { 1.0 / dir.y } else { 1e9 },
            if dir.z.abs() > 1e-9 { 1.0 / dir.z } else { 1e9 },
        );
        ray_aabb(origin, inv_dir, self.local_min, self.local_max, max_dist)?;

        let mut best_t = max_dist;
        let mut best: Option<(Vec3, usize, u32)> = None;

        for chunk in &self.chunks {
            if ray_aabb(origin, inv_dir, chunk.min, chunk.max, best_t).is_none() {
                continue;
            }
            for t in chunk.start_tri..chunk.end_tri {
                let flag_word = self.flags.get(t).copied().unwrap_or(0);
                let surf_flags = (flag_word & 0xffff) as u16;
                if !include_invisible && (surf_flags & 0x02) != 0 {
                    continue;
                }
                let i0 = self.indices[t * 3] as usize;
                let i1 = self.indices[t * 3 + 1] as usize;
                let i2 = self.indices[t * 3 + 2] as usize;
                let (Some(&p0), Some(&p1), Some(&p2)) =
                    (self.positions.get(i0), self.positions.get(i1), self.positions.get(i2))
                else {
                    continue;
                };
                if let Some((hit_t, normal)) = ray_triangle(
                    origin,
                    dir,
                    Vec3::from_array(p0),
                    Vec3::from_array(p1),
                    Vec3::from_array(p2),
                ) {
                    if hit_t < best_t {
                        best_t = hit_t;
                        best = Some((normal, t, flag_word));
                    }
                }
            }
        }

        best.map(|(normal, tri, fw)| (best_t, normal, tri, fw))
    }
}

#[derive(Debug, Clone)]
pub struct CollisionInstance {
    pub def_index: usize,
    pub model: Mat4,
    pub inv_model: Mat4,
    pub world_min: Vec3,
    pub world_max: Vec3,
}

impl CollisionInstance {
    pub fn new(def_index: usize, model: Mat4, def: &CollisionDef) -> Option<Self> {
        let inv_model = model.inverse()?;
        let mut world_min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut world_max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        let lmin = def.local_min;
        let lmax = def.local_max;
        for sx in [lmin.x, lmax.x] {
            for sy in [lmin.y, lmax.y] {
                for sz in [lmin.z, lmax.z] {
                    let wp = model.transform_point(Vec3::new(sx, sy, sz));
                    world_min = world_min.min(wp);
                    world_max = world_max.max(wp);
                }
            }
        }
        Some(Self { def_index, model, inv_model, world_min, world_max })
    }
}

/// Combined collision scene for raycasting, floor snapping, and Walk mode.
#[derive(Debug, Default, Clone)]
pub struct CollisionWorld {
    pub defs: Vec<CollisionDef>,
    pub world_meshes: Vec<CollisionDef>,
    pub instances: Vec<CollisionInstance>,
    /// Optional unpacked CE collision trees for exact `blam_sbsp::raytest::tree` checks.
    pub bsp_trees: Vec<blam_sbsp::ce::Collision>,
}

impl CollisionWorld {
    pub fn clear(&mut self) {
        self.defs.clear();
        self.world_meshes.clear();
        self.instances.clear();
        self.bsp_trees.clear();
    }

    pub fn add_sbsp(
        &mut self,
        defs: Vec<CollisionDef>,
        world_meshes: Vec<CollisionDef>,
        instances: Vec<(usize, Mat4)>,
        bsp_tree: Option<blam_sbsp::ce::Collision>,
    ) {
        let base_def = self.defs.len();
        self.defs.extend(defs);
        for (local_def, model) in instances {
            if let Some(def) = self.defs.get(base_def + local_def) {
                if let Some(inst) = CollisionInstance::new(base_def + local_def, model, def) {
                    self.instances.push(inst);
                }
            }
        }
        self.world_meshes.extend(world_meshes);
        if let Some(tree) = bsp_tree {
            self.bsp_trees.push(tree);
        }
    }

    /// Cast a world-space ray `(origin, dir_unit)` up to `max_dist`.
    pub fn raycast(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_dist: f32,
        include_invisible: bool,
    ) -> Option<RayHit> {
        let dir = dir.normalized();
        let inv_dir = Vec3::new(
            if dir.x.abs() > 1e-9 { 1.0 / dir.x } else { 1e9 },
            if dir.y.abs() > 1e-9 { 1.0 / dir.y } else { 1e9 },
            if dir.z.abs() > 1e-9 { 1.0 / dir.z } else { 1e9 },
        );

        let mut best: Option<RayHit> = None;
        let mut best_dist = max_dist;

        // 1. Exact `blam_sbsp::raytest::tree` against unpacked shell trees when present.
        let seg = dir * max_dist;
        for bsp in &self.bsp_trees {
            if let Some(hit) = blam_sbsp::raytest::tree(bsp, origin.to_array(), seg.to_array()) {
                let d = hit.t * max_dist;
                if d < best_dist {
                    let surf = bsp.surfaces.get(hit.surface);
                    let flags = surf.map_or(0, |s| s.flags as u16);
                    if include_invisible || (flags & 0x02) == 0 {
                        let mat = surf.map_or(0, |s| s.material.max(0) as u16);
                        let normal = surf
                            .and_then(|s| {
                                let idx = (s.plane as u32 & 0x7fff_ffff) as usize;
                                let neg = (s.plane as u32 & 0x8000_0000) != 0;
                                bsp.planes.get(idx).map(|pl| {
                                    let n = Vec3::from_array(pl.n);
                                    if neg { -n } else { n }
                                })
                            })
                            .unwrap_or(Vec3::Z);
                        best_dist = d;
                        let pos = origin + dir * d;
                        best = Some(RayHit {
                            position: pos.to_array(),
                            normal: normal.to_array(),
                            distance: d,
                            surface: hit.surface as u32,
                            material: mat,
                            flags,
                            source: HitSource::WorldShell,
                        });
                    }
                }
            }
        }

        // 2. World shell meshes (chunked triangle fallback if tree omitted invisible/non-tree faces).
        for wm in &self.world_meshes {
            if let Some((d, n, tri, fw)) = wm.raycast_local(origin, dir, best_dist, include_invisible) {
                best_dist = d;
                let pos = origin + dir * d;
                best = Some(RayHit {
                    position: pos.to_array(),
                    normal: n.to_array(),
                    distance: d,
                    surface: tri as u32,
                    material: (fw >> 16) as u16,
                    flags: (fw & 0xffff) as u16,
                    source: HitSource::WorldShell,
                });
            }
        }

        // 3. Instanced BSP defs (11k+ rocks, terrain slabs, structures in campaign maps).
        for inst in &self.instances {
            if ray_aabb(origin, inv_dir, inst.world_min, inst.world_max, best_dist).is_none() {
                continue;
            }
            let local_origin = inst.inv_model.transform_point(origin);
            let local_dir_unnorm = inst.inv_model.transform_vector(dir);
            let dir_scale = local_dir_unnorm.length();
            if dir_scale < 1e-8 {
                continue;
            }
            let local_dir = local_dir_unnorm * (1.0 / dir_scale);
            let local_max = best_dist * dir_scale;
            if let Some((local_t, local_n, tri, fw)) =
                self.defs[inst.def_index].raycast_local(local_origin, local_dir, local_max, include_invisible)
            {
                let world_dist = local_t / dir_scale;
                if world_dist < best_dist {
                    best_dist = world_dist;
                    let hit_pos = origin + dir * world_dist;
                    // Normal transforms by inverse-transpose; since instance transforms are uniform-scale orthogonal,
                    // `model.transform_vector(local_n).normalized()` matches closely.
                    let world_n = inst.model.transform_vector(local_n).normalized();
                    best = Some(RayHit {
                        position: hit_pos.to_array(),
                        normal: world_n.to_array(),
                        distance: world_dist,
                        surface: tri as u32,
                        material: (fw >> 16) as u16,
                        flags: (fw & 0xffff) as u16,
                        source: HitSource::InstancedBsp,
                    });
                }
            }
        }

        best
    }

    /// Snap a world position downward onto the nearest solid surface below (starting slightly above `pos.z`).
    pub fn snap_to_floor(&self, pos: Vec3) -> Option<RayHit> {
        let start = Vec3::new(pos.x, pos.y, pos.z + 0.5);
        self.raycast(start, Vec3::new(0.0, 0.0, -1.0), 250.0, false)
    }
}
