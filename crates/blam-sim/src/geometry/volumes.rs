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
}
