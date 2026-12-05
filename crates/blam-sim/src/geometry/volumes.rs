//! Scenario trigger volumes (`0x2e4600`, `0x14f1f0`), inverted kill-volume
//! bitset (`TLS+0x340`), and soft-ceiling bitset (`TLS+0x430`).

/// Exact byte stride of one `scnr` trigger volume entry (`0x1f * 4 = 0x7c` B).
pub const TRIGGER_VOLUME_TAG_STRIDE: usize = 0x7c;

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
