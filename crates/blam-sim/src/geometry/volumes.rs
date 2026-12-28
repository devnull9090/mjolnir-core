//! Scenario trigger volumes (`0x2e4600`, `0x14f1f0`), inverted kill-volume
//! bitset (`TLS+0x340`), and soft-ceiling bitset (`TLS+0x430`).

/// Exact byte stride of one `scnr` trigger volume entry (`0x1f * 4 = 0x7c` B).
pub const TRIGGER_VOLUME_TAG_STRIDE: usize = 0x7c;
/// Exact byte stride of one pre-triangulated convex sector prism (`scnr` trigger volume `+0x50/+0x54`, `0x2e4820`).
pub const TRIGGER_VOLUME_PRISM_STRIDE: usize = 0x70;

/// Positive scale guard (`0x8f259c` = `0x38d1b717` = `0.0001f`).
pub const TRIGGER_VOLUME_SCALE_EPS_POS: f32 = f32::from_bits(0x38d1_b717);
/// Negative scale guard (`0x8f3018` = `0xb8d1b717` = `-0.0001f`).
pub const TRIGGER_VOLUME_SCALE_EPS_NEG: f32 = f32::from_bits(0xb8d1_b717);

/// TLS offset of the inverted disabled-kill-volumes bitset (`0x1b24db`).
pub const KILL_VOLUME_TLS_OFFSET: usize = 0x340;
/// Distributed world-state dirty mask written by `kill_volume_enable/disable`.
pub const KILL_VOLUME_DIRTY_MASK: u64 = 0x003f_f800;

/// TLS offset of the enabled-soft-ceilings bitset (`0x1b4718`).
pub const SOFT_CEILING_TLS_OFFSET: usize = 0x430;
/// Distributed world-state dirty mask written by `soft_ceiling_enable`.
pub const SOFT_CEILING_DIRTY_MASK: u64 = 0x0000_001e_0000_0000;

/// Exact 3D AABB containment test matching `dll+0x14f1f0`:
/// `bounds = [min_x, max_x, min_y, max_y, min_z, max_z]`.
#[inline]
pub fn aabb_contains_point(point: [f32; 3], bounds: [f32; 6]) -> bool {
    point[0] >= bounds[0]
        && point[0] <= bounds[1]
        && point[1] >= bounds[2]
        && point[1] <= bounds[3]
        && point[2] >= bounds[4]
        && point[2] <= bounds[5]
}

/// Exact `0x50`-byte (80 B) 5-plane half-space payload (`+0x00..+0x50`) inside each
/// `0x70`-byte (`TRIGGER_VOLUME_PRISM_STRIDE`) `trigger_volume_triangle` element
/// (`tv + 0x50/+0x54`) tested by CU4's SIMD half-space loop (`0x2e4820..0x2e48e6`).
///
/// Each plane is `[nx, ny, nz, d]`; a local-space point `p` lies inside the prism
/// iff `nx*px + ny*py + nz*pz - d <= 0.0` for all 5 planes (3 vertical triangle
/// edge planes + top + bottom). The trailing 32 bytes (`+0x50..+0x70`) of each
/// `0x70`-byte tag element are not read by `0x2e4820`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TriggerVolumePrism {
    pub planes: [[f32; 4]; 5],
}

impl TriggerVolumePrism {
    /// Parses one `0x70`-byte CU4 `trigger_volume_triangle` element (`+0x00..+0x50` = 5 planes).
    pub fn from_raw_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < TRIGGER_VOLUME_PRISM_STRIDE {
            return None;
        }
        let mut planes = [[0.0f32; 4]; 5];
        for (pi, plane) in planes.iter_mut().enumerate() {
            for (ci, comp) in plane.iter_mut().enumerate() {
                let off = pi * 16 + ci * 4;
                let v = f32::from_le_bytes([
                    bytes[off],
                    bytes[off + 1],
                    bytes[off + 2],
                    bytes[off + 3],
                ]);
                if !v.is_finite() {
                    return None;
                }
                *comp = v;
            }
        }
        Some(Self { planes })
    }

    /// Constructs a 5-plane convex triangular prism by extruding 2D triangle `(a, b, c)`
    /// across `[z_min, z_max]`, normalizing CW/CCW winding automatically.
    pub fn from_extruded_2d_triangle(
        a: [f32; 2],
        b: [f32; 2],
        c: [f32; 2],
        z_min: f32,
        z_max: f32,
    ) -> Option<Self> {
        if !a.iter().all(|v| v.is_finite())
            || !b.iter().all(|v| v.is_finite())
            || !c.iter().all(|v| v.is_finite())
            || !z_min.is_finite()
            || !z_max.is_finite()
            || z_min > z_max
        {
            return None;
        }
        let cross = (f64::from(b[0]) - f64::from(a[0])) * (f64::from(c[1]) - f64::from(a[1]))
            - (f64::from(b[1]) - f64::from(a[1])) * (f64::from(c[0]) - f64::from(a[0]));
        if !cross.is_finite() || cross.abs() <= 1e-12 {
            return None;
        }
        // Ensure CCW order (p0, p1, p2) so outward normal of edge p_i -> p_j is (dy, -dx)
        let verts = if cross > 0.0 { [a, b, c] } else { [a, c, b] };
        let mut planes = [[0.0f32; 4]; 5];
        for i in 0..3 {
            let p0 = verts[i];
            let p1 = verts[(i + 1) % 3];
            let dx = f64::from(p1[0]) - f64::from(p0[0]);
            let dy = f64::from(p1[1]) - f64::from(p0[1]);
            let len = (dx * dx + dy * dy).sqrt();
            if !len.is_finite() || len <= 1e-12 {
                return None;
            }
            let nx = dy / len;
            let ny = -dx / len;
            let d = nx * f64::from(p0[0]) + ny * f64::from(p0[1]);
            if !d.is_finite() {
                return None;
            }
            let pl = [nx as f32, ny as f32, 0.0, d as f32];
            if !pl.iter().all(|v| v.is_finite()) {
                return None;
            }
            planes[i] = pl;
        }
        planes[3] = [0.0, 0.0, 1.0, z_max];
        planes[4] = [0.0, 0.0, -1.0, -z_min];
        Some(Self { planes })
    }

    /// Evaluates CU4's exact 5-plane half-space test (`0x2e4846..0x2e48d5`) in `f64`.
    pub fn contains_point(&self, local: [f32; 3]) -> bool {
        if !local.iter().all(|v| v.is_finite()) {
            return false;
        }
        let px = f64::from(local[0]);
        let py = f64::from(local[1]);
        let pz = f64::from(local[2]);
        for p in &self.planes {
            if !p.iter().all(|v| v.is_finite()) {
                return false;
            }
            let dist = f64::from(p[0]) * px + f64::from(p[1]) * py + f64::from(p[2]) * pz
                - f64::from(p[3]);
            if !dist.is_finite() || dist > 0.0 {
                return false;
            }
        }
        true
    }
}

/// Geometry variant of a scenario trigger volume (`vol + 0x0c`).
#[derive(Debug, Clone, PartialEq)]
pub enum TriggerVolumeShape {
    /// `volume_type == 0` (`0x2e497b`): local coords in `(0, extents]`.
    Box { extents: [f32; 3] },
    /// `volume_type == 1` (`0x2e4669`): local AABB (`0x14f1f0`) + 2D XY polygon.
    Sector {
        bounds: [f32; 6],
        polygon_xy: Vec<[f32; 2]>,
    },
    /// `volume_type == 1` (`0x2e477a..0x2e48e6`): local AABB (`0x14f1f0`) + exact CU4
    /// pre-triangulated 5-plane convex prisms (`tv + 0x50/+0x54`, stride `0x70` B).
    SectorPrisms {
        bounds: [f32; 6],
        prisms: Vec<TriggerVolumePrism>,
    },
}

/// Scenario trigger volume mirroring `scnr+0x27c` (`stride 0x7c`).
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerVolume {
    pub name: String,
    pub scale: f32,
    /// Orthonormal 3x3 row basis (`forward`, `left`, `up`) from `0x2e41c0`.
    pub basis: [[f32; 3]; 3],
    pub origin: [f32; 3],
    pub shape: TriggerVolumeShape,
    /// Optional linked kill-volume index (`vol + 0x78`).
    pub kill_volume_index: Option<u16>,
}

impl TriggerVolume {
    /// Creates an axis-aligned box trigger volume rooted at `origin` with `extents`.
    pub fn axis_aligned_box(name: impl Into<String>, origin: [f32; 3], extents: [f32; 3]) -> Self {
        Self {
            name: name.into(),
            scale: 1.0,
            basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            origin,
            shape: TriggerVolumeShape::Box { extents },
            kill_volume_index: None,
        }
    }

    /// Evaluates `scenario_trigger_volume_test_point` (`0x2e4600`) in clean-room Rust.
    pub fn contains_point(&self, world_pt: [f32; 3]) -> bool {
        if !world_pt.iter().all(|v| v.is_finite())
            || !self.origin.iter().all(|v| v.is_finite())
            || !self.scale.is_finite()
            || !self.basis.iter().all(|row| row.iter().all(|v| v.is_finite()))
        {
            return false;
        }
        let mut dx = world_pt[0] - self.origin[0];
        let mut dy = world_pt[1] - self.origin[1];
        let mut dz = world_pt[2] - self.origin[2];

        if self.scale != 1.0 {
            let s = if self.scale >= 0.0 {
                self.scale.max(TRIGGER_VOLUME_SCALE_EPS_POS)
            } else {
                self.scale.min(TRIGGER_VOLUME_SCALE_EPS_NEG)
            };
            dx /= s;
            dy /= s;
            dz /= s;
        }

        let lx = dx * self.basis[0][0] + dy * self.basis[0][1] + dz * self.basis[0][2];
        let ly = dx * self.basis[1][0] + dy * self.basis[1][1] + dz * self.basis[1][2];
        let lz = dx * self.basis[2][0] + dy * self.basis[2][1] + dz * self.basis[2][2];
        if !lx.is_finite() || !ly.is_finite() || !lz.is_finite() {
            return false;
        }

        match &self.shape {
            TriggerVolumeShape::Box { extents } => {
                lx > 0.0
                    && lx <= extents[0]
                    && ly > 0.0
                    && ly <= extents[1]
                    && lz > 0.0
                    && lz <= extents[2]
            }
            TriggerVolumeShape::Sector { bounds, polygon_xy } => {
                if !aabb_contains_point([lx, ly, lz], *bounds) {
                    return false;
                }
                if polygon_xy.len() < 3 {
                    return true;
                }
                point_in_polygon_2d(lx, ly, polygon_xy)
            }
            TriggerVolumeShape::SectorPrisms { bounds, prisms } => {
                if !aabb_contains_point([lx, ly, lz], *bounds) || prisms.is_empty() {
                    return false;
                }
                prisms.iter().any(|prism| prism.contains_point([lx, ly, lz]))
            }
        }
    }
}

fn point_in_polygon_2d(x: f32, y: f32, poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        let crosses = (yi > y) != (yj > y);
        if crosses {
            let x_intersect = (xj - xi) * (y - yi) / (yj - yi) + xi;
            if x < x_intersect {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Inverted kill-volume bitset (`TLS+0x340`, `0` = enabled, `1` = disabled).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KillVolumeBitset {
    /// Raw disabled bit words (`1` means disabled, matching `0x1b2440` `and ~mask`).
    pub disabled_words: [u32; 8],
}

impl KillVolumeBitset {
    pub const MAX_VOLUMES: usize = 256;

    /// Enables kill volume `index` by clearing its disabled bit (`0x1b2440`).
    pub fn enable(&mut self, index: usize) -> bool {
        if index >= Self::MAX_VOLUMES {
            return false;
        }
        self.disabled_words[index >> 5] &= !(1u32 << (index & 31));
        true
    }

    /// Disables kill volume `index` by setting its disabled bit (`0x1b2540`).
    pub fn disable(&mut self, index: usize) -> bool {
        if index >= Self::MAX_VOLUMES {
            return false;
        }
        self.disabled_words[index >> 5] |= 1u32 << (index & 31);
        true
    }

    /// Returns `true` when kill volume `index` is active (disabled bit is `0`).
    pub fn is_enabled(&self, index: usize) -> bool {
        if index >= Self::MAX_VOLUMES {
            return false;
        }
        (self.disabled_words[index >> 5] & (1u32 << (index & 31))) == 0
    }
}

/// Soft-ceiling enable bitset (`TLS+0x430`, `1` = enabled, `0` = disabled).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoftCeilingBitset {
    pub enabled_words: [u32; 8],
}

impl SoftCeilingBitset {
    pub const MAX_CEILINGS: usize = 256;

    /// Toggles soft ceiling `index` (`0x1b4670`).
    pub fn set_enabled(&mut self, index: usize, enabled: bool) -> bool {
        if index >= Self::MAX_CEILINGS {
            return false;
        }
        let bit = 1u32 << (index & 31);
        if enabled {
            self.enabled_words[index >> 5] |= bit;
        } else {
            self.enabled_words[index >> 5] &= !bit;
        }
        true
    }

    pub fn is_enabled(&self, index: usize) -> bool {
        if index >= Self::MAX_CEILINGS {
            return false;
        }
        (self.enabled_words[index >> 5] & (1u32 << (index & 31))) != 0
    }
}

/// Classification of a staged `sddt` soft-ceiling barrier (`reach`/`h4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftCeilingKind {
    SoftCeiling,
    SlipSurface,
    SoftKill,
}

/// Half-space barrier extracted from `sddt` soft-ceiling triangles (`[nx, ny, nz, d]`).
///
/// Each plane uses Blam `real_plane3d` convention `nx*x + ny*y + nz*z - d = 0`,
/// where `<= 0` lies on the barrier/blocked side.
#[derive(Debug, Clone, PartialEq)]
pub struct SoftCeilingBarrier {
    pub name: String,
    pub index: usize,
    pub kind: SoftCeilingKind,
    pub planes: Vec<[f32; 4]>,
}

impl SoftCeilingBarrier {
    /// Returns `true` when `point` lies on the blocked (`<= 0`) side of all
    /// finite barrier planes (returns `false` when `planes` is empty).
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        if self.planes.is_empty() || !point.iter().all(|v| v.is_finite()) {
            return false;
        }
        let px = f64::from(point[0]);
        let py = f64::from(point[1]);
        let pz = f64::from(point[2]);
        for pl in &self.planes {
            if !pl.iter().all(|v| v.is_finite()) {
                return false;
            }
            let dist =
                f64::from(pl[0]) * px + f64::from(pl[1]) * py + f64::from(pl[2]) * pz - f64::from(pl[3]);
            if !dist.is_finite() || dist > 0.0 {
                return false;
            }
        }
        true
    }

    /// Returns `(signed_distance, unit_normal)` for the shallowest violated plane
    /// when `contains_point(point)` holds, used to push objects out of barriers.
    pub fn shallowest_penetration(&self, point: [f32; 3]) -> Option<(f32, [f32; 3])> {
        if !self.contains_point(point) {
            return None;
        }
        let px = f64::from(point[0]);
        let py = f64::from(point[1]);
        let pz = f64::from(point[2]);
        let mut best: Option<(f64, [f32; 3])> = None;
        for pl in &self.planes {
            let n_sq = f64::from(pl[0]) * f64::from(pl[0])
                + f64::from(pl[1]) * f64::from(pl[1])
                + f64::from(pl[2]) * f64::from(pl[2]);
            let len = n_sq.sqrt();
            if !len.is_finite() || len <= 1e-8 {
                continue;
            }
            let dist = (f64::from(pl[0]) * px + f64::from(pl[1]) * py + f64::from(pl[2]) * pz
                - f64::from(pl[3]))
                / len;
            if dist.is_finite() && best.is_none_or(|(bd, _)| dist > bd) {
                best = Some((
                    dist,
                    [
                        (f64::from(pl[0]) / len) as f32,
                        (f64::from(pl[1]) / len) as f32,
                        (f64::from(pl[2]) / len) as f32,
                    ],
                ));
            }
        }
        best.map(|(d, n)| (d as f32, n))
    }
}

/// World-space shape of a pushing physics phantom (`lifts` in H2/H3/Reach/Gen4).
#[derive(Debug, Clone, PartialEq)]
pub enum PhantomLiftShape {
    /// Capsule/pill between world-space endpoints `a` and `b` with `radius`.
    Pill {
        a: [f32; 3],
        b: [f32; 3],
        radius: f32,
    },
    /// Convex half-space planes `[nx, ny, nz, d]` in world space (`n·p + d <= 0` inside).
    Planes { planes: Vec<[f32; 4]> },
}

/// World-space pushing phantom lift zone (`center` / `axis` / `direction` forces +
/// optional gravity negation).
#[derive(Debug, Clone, PartialEq)]
pub struct PhantomLiftZone {
    pub name: String,
    pub shape: PhantomLiftShape,
    /// Broadphase bounding sphere `[cx, cy, cz, radius]` in world space.
    pub bounds: [f32; 4],
    /// Push origin in world space.
    pub origin: [f32; 3],
    /// Unit push forward direction in world space.
    pub forward: [f32; 3],
    /// `[acceleration_wu_s2, max_speed_wu_s]` towards `origin`.
    pub center: [f32; 2],
    /// `[acceleration_wu_s2, max_speed_wu_s]` towards axis `(origin, forward)`.
    pub axis: [f32; 2],
    /// `[acceleration_wu_s2, max_speed_wu_s]` along `forward`.
    pub direction: [f32; 2],
    /// Cancels gravity while an object is inside this lift phantom.
    pub negates_gravity: bool,
}

impl PhantomLiftZone {
    /// Returns `true` when `point` is inside the lift phantom's world-space volume.
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        if !point.iter().all(|v| v.is_finite()) {
            return false;
        }
        if self.bounds.iter().all(|v| v.is_finite()) && self.bounds[3] > 0.0 {
            let dx = f64::from(point[0]) - f64::from(self.bounds[0]);
            let dy = f64::from(point[1]) - f64::from(self.bounds[1]);
            let dz = f64::from(point[2]) - f64::from(self.bounds[2]);
            let r = f64::from(self.bounds[3]);
            if dx * dx + dy * dy + dz * dz > r * r {
                return false;
            }
        }
        match &self.shape {
            PhantomLiftShape::Pill { a, b, radius } => {
                if !radius.is_finite()
                    || *radius <= 0.0
                    || !a.iter().all(|v| v.is_finite())
                    || !b.iter().all(|v| v.is_finite())
                {
                    return false;
                }
                let ab = [
                    f64::from(b[0]) - f64::from(a[0]),
                    f64::from(b[1]) - f64::from(a[1]),
                    f64::from(b[2]) - f64::from(a[2]),
                ];
                let ap = [
                    f64::from(point[0]) - f64::from(a[0]),
                    f64::from(point[1]) - f64::from(a[1]),
                    f64::from(point[2]) - f64::from(a[2]),
                ];
                let ab_sq = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                let t = if ab_sq > 1e-12 {
                    ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / ab_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = f64::from(a[0]) + ab[0] * t - f64::from(point[0]);
                let cy = f64::from(a[1]) + ab[1] * t - f64::from(point[1]);
                let cz = f64::from(a[2]) + ab[2] * t - f64::from(point[2]);
                let r = f64::from(*radius);
                cx * cx + cy * cy + cz * cz <= r * r
            }
            PhantomLiftShape::Planes { planes } => {
                if planes.is_empty() {
                    return false;
                }
                let px = f64::from(point[0]);
                let py = f64::from(point[1]);
                let pz = f64::from(point[2]);
                for pl in planes {
                    if !pl.iter().all(|v| v.is_finite()) {
                        return false;
                    }
                    let d = f64::from(pl[0]) * px
                        + f64::from(pl[1]) * py
                        + f64::from(pl[2]) * pz
                        + f64::from(pl[3]);
                    if !d.is_finite() || d > 1e-4 {
                        return false;
                    }
                }
                true
            }
        }
    }

    /// Applies one 60 Hz tick of `direction`, `axis`, and `center` lift forces to `vel`.
    pub fn apply_forces(&self, pos: [f32; 3], vel: [f32; 3], dt: f32) -> [f32; 3] {
        self.apply_lift_pairs(pos, vel, dt, false)
    }

    /// Halo 2 reverses negative pushes and ignores a pair with either field
    /// zero. Other profiles keep the existing unlimited zero-speed setting.
    pub(crate) fn apply_lift_pairs(
        &self,
        pos: [f32; 3],
        mut vel: [f32; 3],
        dt: f32,
        halo2: bool,
    ) -> [f32; 3] {
        if !dt.is_finite() || dt <= 0.0 || !pos.iter().all(|v| v.is_finite()) {
            return vel;
        }
        let active = |[accel, speed]: [f32; 2]| {
            if halo2 {
                accel.is_finite() && accel != 0.0 && speed.is_finite() && speed > 0.0
            } else {
                accel.is_finite() && accel > 0.0
            }
        };
        let apply_along = |vel: &mut [f32; 3], dir: [f32; 3], accel: f32, max_vel: f32| {
            let len_sq = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
            if !len_sq.is_finite() || len_sq <= 1e-12 {
                return;
            }
            let inv = accel.signum() / len_sq.sqrt();
            let u = [dir[0] * inv, dir[1] * inv, dir[2] * inv];
            let current = vel[0] * u[0] + vel[1] * u[1] + vel[2] * u[2];
            let mut dv = accel.abs() * dt;
            if max_vel.is_finite() && max_vel > 0.0 {
                if current >= max_vel {
                    return;
                }
                dv = dv.min(max_vel - current);
            }
            vel[0] += u[0] * dv;
            vel[1] += u[1] * dv;
            vel[2] += u[2] * dv;
        };

        // 1. Directional push along marker forward
        if active(self.direction) {
            apply_along(&mut vel, self.forward, self.direction[0], self.direction[1]);
        }

        // 2. Radial pull towards marker axis (origin + t * forward)
        if active(self.axis) {
            let rel = [
                pos[0] - self.origin[0],
                pos[1] - self.origin[1],
                pos[2] - self.origin[2],
            ];
            let fwd_len_sq = self.forward[0] * self.forward[0]
                + self.forward[1] * self.forward[1]
                + self.forward[2] * self.forward[2];
            if fwd_len_sq > 1e-12 {
                let inv = 1.0 / fwd_len_sq.sqrt();
                let f = [
                    self.forward[0] * inv,
                    self.forward[1] * inv,
                    self.forward[2] * inv,
                ];
                let proj = rel[0] * f[0] + rel[1] * f[1] + rel[2] * f[2];
                let to_axis = [
                    -(rel[0] - f[0] * proj),
                    -(rel[1] - f[1] * proj),
                    -(rel[2] - f[2] * proj),
                ];
                apply_along(&mut vel, to_axis, self.axis[0], self.axis[1]);
            }
        }

        // 3. Point pull towards marker origin
        if active(self.center) {
            let to_origin = [
                self.origin[0] - pos[0],
                self.origin[1] - pos[1],
                self.origin[2] - pos[2],
            ];
            apply_along(&mut vel, to_origin, self.center[0], self.center[1]);
        }

        vel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_volume_box_and_sector_match_0x2e4600() {
        assert_eq!(std::mem::size_of::<TriggerVolumePrism>(), 0x50);
        let mut bx = TriggerVolume::axis_aligned_box("bridge", [10.0, 0.0, 0.0], [5.0, 4.0, 3.0]);
        assert!(bx.contains_point([12.0, 2.0, 1.5]));
        assert!(!bx.contains_point([10.0, 2.0, 1.5])); // strict > 0.0
        assert!(bx.contains_point([15.0, 4.0, 3.0])); // inclusive <= extents
        // Scale guard prevents division by zero when scale == 0.0
        bx.scale = 0.0;
        assert!(!bx.contains_point([10.0, 0.0, 0.0]));

        let sector = TriggerVolume {
            name: "hill".into(),
            scale: 1.0,
            basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            origin: [0.0; 3],
            shape: TriggerVolumeShape::Sector {
                bounds: [0.0, 10.0, 0.0, 10.0, -2.0, 4.0],
                polygon_xy: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]],
            },
            kill_volume_index: None,
        };
        assert!(sector.contains_point([5.0, 4.0, 0.0]));
        assert!(!sector.contains_point([1.0, 9.0, 0.0])); // inside AABB, outside triangle
        assert!(!sector.contains_point([5.0, 4.0, 5.0])); // outside Z AABB
    }

    #[test]
    fn kill_volume_inverted_and_soft_ceiling_bitsets() {
        let mut kv = KillVolumeBitset::default();
        assert!(kv.is_enabled(3));
        assert!(kv.disable(3));
        assert!(!kv.is_enabled(3));
        assert_eq!(kv.disabled_words[0], 1 << 3);
        assert!(kv.enable(3));
        assert!(kv.is_enabled(3));

        let mut sc = SoftCeilingBitset::default();
        assert!(!sc.is_enabled(7));
        assert!(sc.set_enabled(7, true));
        assert!(sc.is_enabled(7));
        assert!(sc.set_enabled(7, false));
        assert!(!sc.is_enabled(7));
    }

    #[test]
    fn soft_ceiling_barrier_and_phantom_lift_zone_geometry() {
        // Plane z <= 10.0 blocked when n = (0, 0, -1), d = -10.0 -> -z - (-10) <= 0 => z >= 10
        let ceiling = SoftCeilingBarrier {
            name: "upper_cap".into(),
            index: 0,
            kind: SoftCeilingKind::SoftCeiling,
            planes: vec![[0.0, 0.0, -1.0, -10.0]],
        };
        assert!(!ceiling.contains_point([0.0, 0.0, 5.0]));
        assert!(ceiling.contains_point([0.0, 0.0, 12.0]));
        let (dist, n) = ceiling.shallowest_penetration([0.0, 0.0, 12.0]).unwrap();
        assert!((dist - (-2.0)).abs() < 1e-5);
        assert!((n[2] - (-1.0)).abs() < 1e-5);

        let lift = PhantomLiftZone {
            name: "man_cannon".into(),
            shape: PhantomLiftShape::Pill {
                a: [0.0, 0.0, 0.0],
                b: [0.0, 0.0, 4.0],
                radius: 2.0,
            },
            bounds: [0.0, 0.0, 2.0, 4.5],
            origin: [0.0, 0.0, 0.0],
            forward: [0.0, 0.0, 1.0],
            center: [0.0, 0.0],
            axis: [5.0, 3.0],
            direction: [20.0, 12.0],
            negates_gravity: true,
        };
        assert!(lift.contains_point([1.0, 0.0, 2.0]));
        assert!(!lift.contains_point([3.5, 0.0, 2.0]));
        let v = lift.apply_forces([1.0, 0.0, 2.0], [0.0, 0.0, 0.0], 1.0 / 60.0);
        assert!(v[2] > 0.25);
        assert!(v[0] < 0.0); // pulled radially toward axis x=0
    }
}
