//! Clean-room static world triangle-mesh collision BVH, raycast, line-of-sight
//! occlusion, and sphere-triangle contact resolution (`CollisionWorld`) for
//! `sim_core::SimulationWorld` (`docs/engine_collision_devices_cinematics.md`,
//! `docs/engine_sim_core.md`).

/// Axis-aligned bounding box in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };

    #[inline]
    pub fn from_triangle(v0: [f32; 3], v1: [f32; 3], v2: [f32; 3]) -> Self {
        Self {
            min: [
                v0[0].min(v1[0]).min(v2[0]),
                v0[1].min(v1[1]).min(v2[1]),
                v0[2].min(v1[2]).min(v2[2]),
            ],
            max: [
                v0[0].max(v1[0]).max(v2[0]),
                v0[1].max(v1[1]).max(v2[1]),
                v0[2].max(v1[2]).max(v2[2]),
            ],
        }
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }

    #[inline]
    pub fn centroid(&self) -> [f32; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    #[inline]
    pub fn longest_axis(&self) -> usize {
        let ex = self.max[0] - self.min[0];
        let ey = self.max[1] - self.min[1];
        let ez = self.max[2] - self.min[2];
        if ex >= ey && ex >= ez {
            0
        } else if ey >= ez {
            1
        } else {
            2
        }
    }

    /// Slab ray-AABB intersection test for `t in [0.0, max_t]`.
    #[inline]
    pub fn intersects_ray(&self, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> bool {
        if !max_t.is_finite()
            || max_t < 0.0
            || !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
            || !self.min.iter().all(|v| v.is_finite())
            || !self.max.iter().all(|v| v.is_finite())
        {
            return false;
        }
        let mut tmin = 0.0f32;
        let mut tmax = max_t;
        for a in 0..3 {
            let d = dir[a];
            if d.abs() < 1e-12 {
                if origin[a] < self.min[a] || origin[a] > self.max[a] {
                    return false;
                }
            } else {
                let inv = 1.0 / d;
                let mut t0 = (self.min[a] - origin[a]) * inv;
                let mut t1 = (self.max[a] - origin[a]) * inv;
                if t0 > t1 {
                    std::mem::swap(&mut t0, &mut t1);
                }
                tmin = tmin.max(t0);
                tmax = tmax.min(t1);
                if tmax < tmin {
                    return false;
                }
            }
        }
        true
    }

    /// True if this AABB overlaps a sphere `(center, radius)`.
    #[inline]
    pub fn intersects_sphere(&self, center: [f32; 3], radius: f32) -> bool {
        if !radius.is_finite()
            || radius < 0.0
            || !center.iter().all(|v| v.is_finite())
            || !self.min.iter().all(|v| v.is_finite())
            || !self.max.iter().all(|v| v.is_finite())
        {
            return false;
        }
        let mut dist_sq = 0.0f64;
        for (a, &v) in center.iter().enumerate() {
            let vf = f64::from(v);
            let lo = f64::from(self.min[a]);
            let hi = f64::from(self.max[a]);
            if vf < lo {
                let d = lo - vf;
                dist_sq += d * d;
            } else if vf > hi {
                let d = vf - hi;
                dist_sq += d * d;
            }
        }
        let r = f64::from(radius);
        dist_sq <= r * r
    }
}

/// Static world collision triangle (e.g. extracted from `sbsp` collision geometry).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollisionTriangle {
    pub v0: [f32; 3],
    pub v1: [f32; 3],
    pub v2: [f32; 3],
    pub material_index: u16,
    pub double_sided: bool,
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl CollisionTriangle {
    /// Returns true if all vertex coordinates are finite and the triangle has non-zero finite area.
    pub fn is_valid(&self) -> bool {
        if !self.v0.iter().all(|v| v.is_finite())
            || !self.v1.iter().all(|v| v.is_finite())
            || !self.v2.iter().all(|v| v.is_finite())
        {
            return false;
        }
        let e1 = [
            f64::from(self.v1[0]) - f64::from(self.v0[0]),
            f64::from(self.v1[1]) - f64::from(self.v0[1]),
            f64::from(self.v1[2]) - f64::from(self.v0[2]),
        ];
        let e2 = [
            f64::from(self.v2[0]) - f64::from(self.v0[0]),
            f64::from(self.v2[1]) - f64::from(self.v0[1]),
            f64::from(self.v2[2]) - f64::from(self.v0[2]),
        ];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let norm_sq = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        norm_sq.is_finite() && norm_sq > 1e-12
    }

    /// Unit surface normal `(v1 - v0) × (v2 - v0)` computed in `f64` to avoid intermediate overflow.
    pub fn normal(&self) -> [f32; 3] {
        let e1 = [
            f64::from(self.v1[0]) - f64::from(self.v0[0]),
            f64::from(self.v1[1]) - f64::from(self.v0[1]),
            f64::from(self.v1[2]) - f64::from(self.v0[2]),
        ];
        let e2 = [
            f64::from(self.v2[0]) - f64::from(self.v0[0]),
            f64::from(self.v2[1]) - f64::from(self.v0[1]),
            f64::from(self.v2[2]) - f64::from(self.v0[2]),
        ];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len.is_finite() && len > 1e-12 {
            let out = [(n[0] / len) as f32, (n[1] / len) as f32, (n[2] / len) as f32];
            if out.iter().all(|v| v.is_finite()) {
                return out;
            }
        }
        [0.0, 0.0, 1.0]
    }

    /// Möller–Trumbore ray-triangle intersection for unit `dir` over `[0.0, max_t]`.
    pub fn intersect_ray(&self, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> Option<(f32, [f32; 3])> {
        let e1 = sub3(self.v1, self.v0);
        let e2 = sub3(self.v2, self.v0);
        let pvec = cross3(dir, e2);
        let det = dot3(e1, pvec);
        if !det.is_finite() {
            return None;
        }
        if self.double_sided {
            if det.abs() < 1e-8 {
                return None;
            }
        } else if det < 1e-8 {
            return None;
        }
        let inv_det = 1.0 / det;
        let tvec = sub3(origin, self.v0);
        let u = dot3(tvec, pvec) * inv_det;
        if !u.is_finite() || !(0.0..=1.0).contains(&u) {
            return None;
        }
        let qvec = cross3(tvec, e1);
        let v = dot3(dir, qvec) * inv_det;
        if !v.is_finite() || v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = dot3(e2, qvec) * inv_det;
        if !t.is_finite() || t < 0.0 || t > max_t {
            return None;
        }
        let mut n = self.normal();
        if self.double_sided && dot3(n, dir) > 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        Some((t, n))
    }

    /// Computes the closest point on this triangle to `p` (Ericson real-time collision algorithm,
    /// evaluated in `f64` with denominator guards so degenerate triangles never return `NaN`).
    pub fn closest_point(&self, p: [f32; 3]) -> [f32; 3] {
        let to64 = |v: [f32; 3]| [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])];
        let sub64 = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot64 = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let a = to64(self.v0);
        let b = to64(self.v1);
        let c = to64(self.v2);
        let pf = to64(p);
        let ab = sub64(b, a);
        let ac = sub64(c, a);
        let ap = sub64(pf, a);
        let d1 = dot64(ab, ap);
        let d2 = dot64(ac, ap);
        if d1 <= 0.0 && d2 <= 0.0 {
            return self.v0;
        }
        let bp = sub64(pf, b);
        let d3 = dot64(ab, bp);
        let d4 = dot64(ac, bp);
        if d3 >= 0.0 && d4 <= d3 {
            return self.v1;
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let denom = d1 - d3;
            if denom.abs() <= 1e-12 {
                return self.v0;
            }
            let v = d1 / denom;
            return [
                (a[0] + v * ab[0]) as f32,
                (a[1] + v * ab[1]) as f32,
                (a[2] + v * ab[2]) as f32,
            ];
        }
        let cp = sub64(pf, c);
        let d5 = dot64(ab, cp);
        let d6 = dot64(ac, cp);
        if d6 >= 0.0 && d5 <= d6 {
            return self.v2;
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let denom = d2 - d6;
            if denom.abs() <= 1e-12 {
                return self.v0;
            }
            let w = d2 / denom;
            return [
                (a[0] + w * ac[0]) as f32,
                (a[1] + w * ac[1]) as f32,
                (a[2] + w * ac[2]) as f32,
            ];
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let denom = (d4 - d3) + (d5 - d6);
            if denom.abs() <= 1e-12 {
                return self.v1;
            }
            let w = (d4 - d3) / denom;
            let bc = sub64(c, b);
            return [
                (b[0] + w * bc[0]) as f32,
                (b[1] + w * bc[1]) as f32,
                (b[2] + w * bc[2]) as f32,
            ];
        }
        let sum = va + vb + vc;
        if !sum.is_finite() || sum.abs() <= 1e-12 {
            return self.v0;
        }
        let denom = 1.0 / sum;
        let v = vb * denom;
        let w = vc * denom;
        [
            (a[0] + ab[0] * v + ac[0] * w) as f32,
            (a[1] + ab[1] * v + ac[1] * w) as f32,
            (a[2] + ab[2] * v + ac[2] * w) as f32,
        ]
    }
}

/// Closest ray-hit result returned by [`CollisionWorld::raycast`] / [`CollisionWorld::segment_cast`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// Distance in world units from `origin` along the normalized ray direction.
    pub distance: f32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub triangle_index: usize,
    pub material_index: u16,
}

#[derive(Debug, Clone)]
enum BvhNodeKind {
    Leaf { start: usize, count: usize },
    Internal { left: usize, right: usize },
}

#[derive(Debug, Clone)]
struct BvhNode {
    bounds: Aabb,
    kind: BvhNodeKind,
}

/// Static world collision BVH supporting fast raycasts, segment LOS occlusion, and
/// sphere-triangle contact depenetration.
#[derive(Debug, Clone, Default)]
pub struct CollisionWorld {
    triangles: Vec<CollisionTriangle>,
    indices: Vec<usize>,
    nodes: Vec<BvhNode>,
}

const BVH_LEAF_MAX: usize = 4;

impl CollisionWorld {
    /// Builds a static collision BVH, filtering out degenerate or non-finite triangles.
    pub fn build(triangles: Vec<CollisionTriangle>) -> Self {
        let valid_tris: Vec<CollisionTriangle> =
            triangles.into_iter().filter(|t| t.is_valid()).collect();
        if valid_tris.is_empty() {
            return Self::default();
        }
        let mut indices: Vec<usize> = (0..valid_tris.len()).collect();
        let mut nodes = Vec::with_capacity(valid_tris.len() * 2);
        Self::build_node(&valid_tris, &mut indices, 0, valid_tris.len(), &mut nodes);
        Self {
            triangles: valid_tris,
            indices,
            nodes,
        }
    }

    /// Convenience helper appending an axis-aligned solid box (12 double-sided triangles).
    pub fn from_aabbs(boxes: &[(Aabb, u16)]) -> Self {
        let mut tris = Vec::with_capacity(boxes.len() * 12);
        for &(b, mat) in boxes {
            let [x0, y0, z0] = b.min;
            let [x1, y1, z1] = b.max;
            let p = [
                [x0, y0, z0],
                [x1, y0, z0],
                [x1, y1, z0],
                [x0, y1, z0],
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z1],
                [x0, y1, z1],
            ];
            let quads = [
                [0, 3, 2, 1], // -Z bottom
                [4, 5, 6, 7], // +Z top
                [0, 1, 5, 4], // -Y
                [2, 3, 7, 6], // +Y
                [0, 4, 7, 3], // -X
                [1, 2, 6, 5], // +X
            ];
            for q in quads {
                tris.push(CollisionTriangle {
                    v0: p[q[0]],
                    v1: p[q[1]],
                    v2: p[q[2]],
                    material_index: mat,
                    double_sided: true,
                });
                tris.push(CollisionTriangle {
                    v0: p[q[0]],
                    v1: p[q[2]],
                    v2: p[q[3]],
                    material_index: mat,
                    double_sided: true,
                });
            }
        }
        Self::build(tris)
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    fn build_node(
        tris: &[CollisionTriangle],
        indices: &mut [usize],
        start: usize,
        count: usize,
        nodes: &mut Vec<BvhNode>,
    ) -> usize {
        let mut bounds = Aabb::EMPTY;
        for &idx in &indices[start..start + count] {
            let t = &tris[idx];
            bounds = bounds.union(Aabb::from_triangle(t.v0, t.v1, t.v2));
        }
        let node_idx = nodes.len();
        if count <= BVH_LEAF_MAX {
            nodes.push(BvhNode {
                bounds,
                kind: BvhNodeKind::Leaf { start, count },
            });
            return node_idx;
        }
        let axis = bounds.longest_axis();
        let slice = &mut indices[start..start + count];
        slice.sort_by(|&a, &b| {
            let ca = Aabb::from_triangle(tris[a].v0, tris[a].v1, tris[a].v2).centroid()[axis];
            let cb = Aabb::from_triangle(tris[b].v0, tris[b].v1, tris[b].v2).centroid()[axis];
            ca.total_cmp(&cb)
        });
        let mid = count / 2;
        nodes.push(BvhNode {
            bounds,
            kind: BvhNodeKind::Leaf { start, count }, // placeholder overwritten below
        });
        let left = Self::build_node(tris, indices, start, mid, nodes);
        let right = Self::build_node(tris, indices, start + mid, count - mid, nodes);
        nodes[node_idx].kind = BvhNodeKind::Internal { left, right };
        node_idx
    }

    /// Casts a ray from `origin` along `direction` (normalized internally) up to `max_distance`.
    pub fn raycast(&self, origin: [f32; 3], direction: [f32; 3], max_distance: f32) -> Option<RayHit> {
        if self.nodes.is_empty()
            || !max_distance.is_finite()
            || max_distance <= 0.0
            || !origin.iter().all(|v| v.is_finite())
            || !direction.iter().all(|v| v.is_finite())
        {
            return None;
        }
        let len_sq = f64::from(direction[0]).powi(2)
            + f64::from(direction[1]).powi(2)
            + f64::from(direction[2]).powi(2);
        if !len_sq.is_finite() || len_sq <= 1e-12 {
            return None;
        }
        let inv_len = len_sq.sqrt().recip();
        let dir = [
            (f64::from(direction[0]) * inv_len) as f32,
            (f64::from(direction[1]) * inv_len) as f32,
            (f64::from(direction[2]) * inv_len) as f32,
        ];

        let mut best_t = max_distance;
        let mut best: Option<RayHit> = None;
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni];
            if !node.bounds.intersects_ray(origin, dir, best_t) {
                continue;
            }
            match node.kind {
                BvhNodeKind::Leaf { start, count } => {
                    for &ti in &self.indices[start..start + count] {
                        let tri = &self.triangles[ti];
                        if let Some((t, normal)) = tri.intersect_ray(origin, dir, best_t) {
                            best_t = t;
                            best = Some(RayHit {
                                distance: t,
                                point: [
                                    origin[0] + dir[0] * t,
                                    origin[1] + dir[1] * t,
                                    origin[2] + dir[2] * t,
                                ],
                                normal,
                                triangle_index: ti,
                                material_index: tri.material_index,
                            });
                        }
                    }
                }
                BvhNodeKind::Internal { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        best
    }

    /// Casts a finite line segment from `start` to `end`, returning the earliest hit if any.
    pub fn segment_cast(&self, start: [f32; 3], end: [f32; 3]) -> Option<RayHit> {
        if !start.iter().all(|v| v.is_finite()) || !end.iter().all(|v| v.is_finite()) {
            return None;
        }
        let dx = f64::from(end[0]) - f64::from(start[0]);
        let dy = f64::from(end[1]) - f64::from(start[1]);
        let dz = f64::from(end[2]) - f64::from(start[2]);
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if !len.is_finite() || len <= 1e-6 {
            return None;
        }
        let dir = [(dx / len) as f32, (dy / len) as f32, (dz / len) as f32];
        let max_dist = (len as f32).min(f32::MAX);
        self.raycast(start, dir, max_dist)
    }

    /// Returns `true` when no static collision triangle blocks the interior of `[start, end]`.
    /// Trims `1e-3` wu from each endpoint when `len > 2e-3` so surface detonations do not self-occlude.
    pub fn has_line_of_sight(&self, start: [f32; 3], end: [f32; 3]) -> bool {
        if !start.iter().all(|v| v.is_finite()) || !end.iter().all(|v| v.is_finite()) {
            return false;
        }
        let dx = f64::from(end[0]) - f64::from(start[0]);
        let dy = f64::from(end[1]) - f64::from(start[1]);
        let dz = f64::from(end[2]) - f64::from(start[2]);
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if !len.is_finite() {
            return false;
        }
        if len <= 2e-3 {
            return true;
        }
        let dir = [(dx / len) as f32, (dy / len) as f32, (dz / len) as f32];
        let eps = 1e-3f64;
        let trimmed_start = [
            (f64::from(start[0]) + (dx / len) * eps) as f32,
            (f64::from(start[1]) + (dy / len) * eps) as f32,
            (f64::from(start[2]) + (dz / len) * eps) as f32,
        ];
        let span = ((len - 2.0 * eps) as f32).min(f32::MAX);
        if !trimmed_start.iter().all(|v| v.is_finite()) || !span.is_finite() {
            return false;
        }
        self.raycast(trimmed_start, dir, span).is_none()
    }

    /// Depenetrates a sphere `(center, radius)` against overlapping BVH triangles.
    ///
    /// Returns `(resolved_center, grounded)` where `grounded` is `true` if any
    /// push-out normal has upward slope `normal[2] >= 0.5`.
    pub fn resolve_sphere_contacts(&self, center: [f32; 3], radius: f32) -> ([f32; 3], bool) {
        if self.nodes.is_empty()
            || !radius.is_finite()
            || radius <= 0.0
            || !center.iter().all(|v| v.is_finite())
        {
            return (center, false);
        }
        let mut pos = center;
        let mut grounded = false;
        let mut stack = Vec::with_capacity(32);

        for _ in 0..3 {
            let mut moved = false;
            stack.clear();
            stack.push(0usize);
            while let Some(ni) = stack.pop() {
                let node = &self.nodes[ni];
                if !node.bounds.intersects_sphere(pos, radius) {
                    continue;
                }
                match node.kind {
                    BvhNodeKind::Leaf { start, count } => {
                        for &ti in &self.indices[start..start + count] {
                            let tri = &self.triangles[ti];
                            let closest = tri.closest_point(pos);
                            let delta = sub3(pos, closest);
                            let dist_sq = dot3(delta, delta);
                            if dist_sq < radius * radius {
                                let tri_n = tri.normal();
                                let dist = dist_sq.sqrt();
                                let (push_dir, depth) = if !tri.double_sided && dot3(delta, tri_n) < 0.0 {
                                    // Sphere center penetrated past a single-sided front face: push out along +normal
                                    (tri_n, radius + dist)
                                } else if dist_sq > 1e-10 {
                                    (
                                        [delta[0] / dist, delta[1] / dist, delta[2] / dist],
                                        radius - dist,
                                    )
                                } else {
                                    (tri_n, radius)
                                };
                                pos[0] += push_dir[0] * depth;
                                pos[1] += push_dir[1] * depth;
                                pos[2] += push_dir[2] * depth;
                                if push_dir[2] >= 0.5 {
                                    grounded = true;
                                }
                                moved = true;
                            }
                        }
                    }
                    BvhNodeKind::Internal { left, right } => {
                        stack.push(right);
                        stack.push(left);
                    }
                }
            }
            if !moved {
                break;
            }
        }
        (pos, grounded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bvh_raycast_los_and_sphere_contact_work_on_floor_and_wall() {
        let floor = Aabb {
            min: [-20.0, -20.0, -1.0],
            max: [20.0, 20.0, 0.0],
        };
        let wall = Aabb {
            min: [4.5, -5.0, 0.0],
            max: [5.5, 5.0, 6.0],
        };
        let world = CollisionWorld::from_aabbs(&[(floor, 1), (wall, 2)]);
        assert_eq!(world.triangle_count(), 24);

        // Ray along +X hits wall at x = 4.5
        let hit = world.raycast([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 20.0).unwrap();
        assert!((hit.distance - 4.5).abs() < 1e-4);
        assert_eq!(hit.material_index, 2);

        // LOS blocked across wall, clear above wall
        assert!(!world.has_line_of_sight([0.0, 0.0, 1.0], [10.0, 0.0, 1.0]));
        assert!(world.has_line_of_sight([0.0, 0.0, 8.0], [10.0, 0.0, 8.0]));

        // Sphere sinking into floor z=0 is pushed back to z = radius and marked grounded
        let (pos, grounded) = world.resolve_sphere_contacts([0.0, 0.0, 0.2], 0.5);
        assert!(grounded);
        assert!((pos[2] - 0.5).abs() < 1e-4);
    }
}
