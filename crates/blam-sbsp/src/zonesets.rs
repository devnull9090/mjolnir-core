//! Multi-BSP & zone-set streaming (Wave 3 Track A, G1.2).
//!
//! Models Halo structure BSP slots, zone-set bitmasks, and seam trigger volumes
//! in Blam world units, and exports runtime streaming specs in Unreal
//! centimetres (`1 wu = 304.8 cm`, `Y` negated relative to `origin_wu`) for
//! `MJOLNIRLevelLoader/Scripts/zonesets.lua`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::json;

pub use crate::clusters::{wu_bounds_to_ue_cm, wu_point_to_ue_cm, CM_PER_WU};

/// Maximum number of BSP slots addressable by a 64-bit `bsp_mask`.
pub const MAX_BSP_MASK_BITS: usize = 64;

/// A single structure BSP slot participating in zone-set streaming.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BspSlot {
    pub index: usize,
    pub tag_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_min: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds_max: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_mesh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision_bin: Option<String>,
}

/// A named zone set declaring which structure BSPs and designer zones are active.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneSetEntry {
    pub index: usize,
    pub name: String,
    #[serde(default)]
    pub bsp_mask: u64,
    #[serde(default)]
    pub bsp_indices: Vec<usize>,
    #[serde(default)]
    pub design_mask: u64,
}

/// A directed seam trigger volume connecting two zone sets with a hysteresis margin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BspSeamVolume {
    pub index: usize,
    pub name: String,
    pub from_zone: usize,
    pub to_zone: usize,
    pub bsp_a: usize,
    pub bsp_b: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    #[serde(default)]
    pub hysteresis_wu: f32,
}

/// Evaluated zone-set transition with the deterministic BSP load/unload diff.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneTransition {
    pub from_zone: usize,
    pub to_zone: usize,
    pub seam_name: String,
    pub load_bsps: Vec<usize>,
    pub unload_bsps: Vec<usize>,
}

/// Complete multi-BSP zone-set streaming graph for a scenario.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneSetGraph {
    #[serde(default)]
    pub bsps: Vec<BspSlot>,
    #[serde(default)]
    pub zone_sets: Vec<ZoneSetEntry>,
    #[serde(default)]
    pub seams: Vec<BspSeamVolume>,
    #[serde(default)]
    pub initial_zone_set: usize,
}

/// Encodes a slice of BSP indices (`0..64`) into a deterministic `u64` bitmask.
/// Indices `>= 64` are ignored so bit-shifts never overflow.
pub fn bsp_mask_from_indices(indices: &[usize]) -> u64 {
    let mut mask = 0u64;
    for &idx in indices {
        if idx < MAX_BSP_MASK_BITS {
            mask |= 1u64 << idx;
        }
    }
    mask
}

/// Decodes a `u64` BSP bitmask into sorted ascending BSP indices.
pub fn indices_from_bsp_mask(mask: u64) -> Vec<usize> {
    let mut out = Vec::new();
    for idx in 0..MAX_BSP_MASK_BITS {
        if (mask & (1u64 << idx)) != 0 {
            out.push(idx);
        }
    }
    out
}

impl ZoneSetGraph {
    /// Looks up a BSP slot by its `index`.
    pub fn bsp(&self, bsp_idx: usize) -> Option<&BspSlot> {
        self.bsps
            .get(bsp_idx)
            .filter(|b| b.index == bsp_idx)
            .or_else(|| self.bsps.iter().find(|b| b.index == bsp_idx))
    }

    /// Looks up a zone set by its `index`.
    pub fn zone_set(&self, zone_idx: usize) -> Option<&ZoneSetEntry> {
        self.zone_sets
            .get(zone_idx)
            .filter(|z| z.index == zone_idx)
            .or_else(|| self.zone_sets.iter().find(|z| z.index == zone_idx))
    }

    /// Synchronizes missing `bsp_mask` / `bsp_indices` across all zone sets
    /// deterministically (sorted, deduplicated indices).
    pub fn normalize_masks(&mut self) {
        for entry in &mut self.zone_sets {
            if entry.bsp_mask == 0 && !entry.bsp_indices.is_empty() {
                entry.bsp_mask = bsp_mask_from_indices(&entry.bsp_indices);
                let set: BTreeSet<usize> = entry.bsp_indices.iter().copied().collect();
                entry.bsp_indices = set.into_iter().collect();
            } else if entry.bsp_indices.is_empty() && entry.bsp_mask != 0 {
                entry.bsp_indices = indices_from_bsp_mask(entry.bsp_mask);
            } else if !entry.bsp_indices.is_empty() {
                let set: BTreeSet<usize> = entry
                    .bsp_indices
                    .iter()
                    .copied()
                    .chain(indices_from_bsp_mask(entry.bsp_mask))
                    .collect();
                entry.bsp_indices = set.iter().copied().collect();
                entry.bsp_mask = bsp_mask_from_indices(&entry.bsp_indices);
            }
        }
    }

    /// Validates the zone-set graph: rejects non-finite coordinates, inverted AABB
    /// bounds, negative/non-finite hysteresis, out-of-range BSP or zone indices,
    /// duplicate indices, and empty zone sets.
    pub fn validate(&self) -> Result<(), String> {
        let mut seen_bsps = BTreeSet::new();
        for bsp in &self.bsps {
            if !seen_bsps.insert(bsp.index) {
                return Err(format!("duplicate BSP index {}", bsp.index));
            }
            if bsp.index >= MAX_BSP_MASK_BITS {
                return Err(format!(
                    "BSP index {} exceeds 64-bit mask capacity",
                    bsp.index
                ));
            }
            match (bsp.bounds_min, bsp.bounds_max) {
                (Some(min), Some(max)) => {
                    validate_aabb(min, max, &format!("bsp {}", bsp.index))?;
                }
                (None, None) => {}
                _ => {
                    return Err(format!(
                        "bsp {} must specify both bounds_min and bounds_max or neither",
                        bsp.index
                    ));
                }
            }
        }

        if self.zone_sets.is_empty() {
            return Err("zone_sets must not be empty".to_string());
        }

        let mut seen_zones = BTreeSet::new();
        for z in &self.zone_sets {
            if !seen_zones.insert(z.index) {
                return Err(format!("duplicate zone set index {}", z.index));
            }
            for &idx in &z.bsp_indices {
                if idx >= MAX_BSP_MASK_BITS {
                    return Err(format!(
                        "zone {} references BSP index {idx} beyond {MAX_BSP_MASK_BITS}",
                        z.index
                    ));
                }
                if self.bsp(idx).is_none() {
                    return Err(format!(
                        "zone {} ({}) references out-of-range BSP {idx}",
                        z.index, z.name
                    ));
                }
            }
            let mask_indices = indices_from_bsp_mask(z.bsp_mask);
            for &idx in &mask_indices {
                if self.bsp(idx).is_none() {
                    return Err(format!(
                        "zone {} ({}) bsp_mask bit {idx} references out-of-range BSP",
                        z.index, z.name
                    ));
                }
            }
            if z.bsp_mask != 0
                && !z.bsp_indices.is_empty()
                && bsp_mask_from_indices(&z.bsp_indices) != z.bsp_mask
            {
                return Err(format!(
                    "zone {} ({}) has mismatched bsp_mask ({:#x}) and bsp_indices ({:?})",
                    z.index, z.name, z.bsp_mask, z.bsp_indices
                ));
            }
            let active = self.active_bsps_for_zone(z.index);
            if active.is_empty() {
                return Err(format!(
                    "zone {} ({}) has empty BSP set",
                    z.index, z.name
                ));
            }
        }

        if self.zone_set(self.initial_zone_set).is_none() {
            return Err(format!(
                "initial_zone_set {} is out of range",
                self.initial_zone_set
            ));
        }

        let mut seen_seams = BTreeSet::new();
        for seam in &self.seams {
            if !seen_seams.insert(seam.index) {
                return Err(format!("duplicate seam index {}", seam.index));
            }
            validate_aabb(
                seam.bounds_min,
                seam.bounds_max,
                &format!("seam {} ({})", seam.index, seam.name),
            )?;
            if !seam.hysteresis_wu.is_finite() || seam.hysteresis_wu < 0.0 {
                return Err(format!(
                    "seam {} ({}) has invalid hysteresis_wu {}",
                    seam.index, seam.name, seam.hysteresis_wu
                ));
            }
            if self.zone_set(seam.from_zone).is_none() {
                return Err(format!(
                    "seam {} ({}) from_zone {} is out of range",
                    seam.index, seam.name, seam.from_zone
                ));
            }
            if self.zone_set(seam.to_zone).is_none() {
                return Err(format!(
                    "seam {} ({}) to_zone {} is out of range",
                    seam.index, seam.name, seam.to_zone
                ));
            }
            if self.bsp(seam.bsp_a).is_none() {
                return Err(format!(
                    "seam {} ({}) bsp_a {} is out of range",
                    seam.index, seam.name, seam.bsp_a
                ));
            }
            if self.bsp(seam.bsp_b).is_none() {
                return Err(format!(
                    "seam {} ({}) bsp_b {} is out of range",
                    seam.index, seam.name, seam.bsp_b
                ));
            }
        }

        Ok(())
    }

    /// Returns the sorted, deduplicated active BSP indices for `zone_idx`.
    pub fn active_bsps_for_zone(&self, zone_idx: usize) -> Vec<usize> {
        let Some(entry) = self.zone_set(zone_idx) else {
            return Vec::new();
        };
        let mut set: BTreeSet<usize> = entry.bsp_indices.iter().copied().collect();
        set.extend(indices_from_bsp_mask(entry.bsp_mask));
        set.into_iter().collect()
    }

    /// Evaluates whether a player at `point_wu` in `current_zone` triggers a
    /// zone transition across a seam volume.
    ///
    /// Hysteresis protection: if `point_wu` lies within the expanded hysteresis
    /// margin `[bounds_min - hysteresis_wu, bounds_max + hysteresis_wu]` of any
    /// seam whose `to_zone == current_zone`, transitioning back to that seam's
    /// `from_zone` is suppressed so standing near a seam does not oscillate.
    pub fn evaluate_transition(
        &self,
        current_zone: usize,
        point_wu: [f32; 3],
    ) -> Option<ZoneTransition> {
        if !point_wu.iter().all(|v| v.is_finite()) || self.zone_set(current_zone).is_none() {
            return None;
        }

        // Zones held off by hysteresis while the player remains near a seam they
        // already crossed into `current_zone`.
        let mut suppressed_targets = BTreeSet::new();
        for seam in &self.seams {
            if seam.to_zone == current_zone {
                let h = if seam.hysteresis_wu.is_finite() {
                    seam.hysteresis_wu.max(0.0)
                } else {
                    0.0
                };
                if aabb_contains_margin(seam.bounds_min, seam.bounds_max, point_wu, h) {
                    suppressed_targets.insert(seam.from_zone);
                }
            }
        }

        for seam in &self.seams {
            if seam.from_zone != current_zone || seam.to_zone == current_zone {
                continue;
            }
            if suppressed_targets.contains(&seam.to_zone) {
                continue;
            }
            if self.zone_set(seam.to_zone).is_none() {
                continue;
            }
            if aabb_contains_margin(seam.bounds_min, seam.bounds_max, point_wu, 0.0) {
                let (load_bsps, unload_bsps) = self.diff_bsps(current_zone, seam.to_zone);
                return Some(ZoneTransition {
                    from_zone: current_zone,
                    to_zone: seam.to_zone,
                    seam_name: seam.name.clone(),
                    load_bsps,
                    unload_bsps,
                });
            }
        }

        None
    }

    /// Returns `(load_bsps, unload_bsps)` when moving from `from_zone` to `to_zone`.
    pub fn diff_bsps(&self, from_zone: usize, to_zone: usize) -> (Vec<usize>, Vec<usize>) {
        let from_set: BTreeSet<usize> = self.active_bsps_for_zone(from_zone).into_iter().collect();
        let to_set: BTreeSet<usize> = self.active_bsps_for_zone(to_zone).into_iter().collect();
        let load = to_set.difference(&from_set).copied().collect();
        let unload = from_set.difference(&to_set).copied().collect();
        (load, unload)
    }

    /// Exports the zone-set streaming graph as runtime JSON in Unreal centimetres
    /// relative to `origin_wu`, ready for `MJOLNIRLevelLoader/Scripts/zonesets.lua`.
    pub fn to_runtime_spec(&self, origin_wu: [f32; 3]) -> serde_json::Value {
        let mut normalized = self.clone();
        normalized.normalize_masks();

        let bsps: Vec<serde_json::Value> = normalized
            .bsps
            .iter()
            .map(|b| {
                let (bounds_min, bounds_max) = match (b.bounds_min, b.bounds_max) {
                    (Some(min), Some(max)) => {
                        let (umin, umax) = wu_bounds_to_ue_cm(min, max, origin_wu);
                        (Some(umin), Some(umax))
                    }
                    _ => (None, None),
                };
                json!({
                    "index": b.index,
                    "tag_path": b.tag_path,
                    "bounds_min": bounds_min,
                    "bounds_max": bounds_max,
                    "world_mesh": b.world_mesh,
                    "collision_bin": b.collision_bin,
                })
            })
            .collect();

        let seams: Vec<serde_json::Value> = normalized
            .seams
            .iter()
            .map(|s| {
                let (bounds_min, bounds_max) =
                    wu_bounds_to_ue_cm(s.bounds_min, s.bounds_max, origin_wu);
                json!({
                    "index": s.index,
                    "name": s.name,
                    "from_zone": s.from_zone,
                    "to_zone": s.to_zone,
                    "bsp_a": s.bsp_a,
                    "bsp_b": s.bsp_b,
                    "bounds_min": bounds_min,
                    "bounds_max": bounds_max,
                    "hysteresis_cm": s.hysteresis_wu * CM_PER_WU,
                    "hysteresis_wu": s.hysteresis_wu,
                })
            })
            .collect();

        json!({
            "units": "ue_cm",
            "cm_per_wu": CM_PER_WU,
            "origin_wu": origin_wu,
            "initial_zone_set": normalized.initial_zone_set,
            "active_bsps": normalized.active_bsps_for_zone(normalized.initial_zone_set),
            "bsps": bsps,
            "zone_sets": normalized.zone_sets,
            "seams": seams,
        })
    }
}

fn validate_aabb(min: [f32; 3], max: [f32; 3], label: &str) -> Result<(), String> {
    for axis in 0..3 {
        if !min[axis].is_finite() || !max[axis].is_finite() {
            return Err(format!("{label}: non-finite bounds on axis {axis}"));
        }
        if min[axis] > max[axis] {
            return Err(format!(
                "{label}: bounds_min[{axis}] ({}) > bounds_max[{axis}] ({})",
                min[axis], max[axis]
            ));
        }
    }
    Ok(())
}

fn aabb_contains_margin(min: [f32; 3], max: [f32; 3], p: [f32; 3], margin: f32) -> bool {
    if !(min.iter().all(|v| v.is_finite())
        && max.iter().all(|v| v.is_finite())
        && p.iter().all(|v| v.is_finite())
        && margin.is_finite())
    {
        return false;
    }
    let m = margin.max(0.0);
    p[0] >= min[0] - m
        && p[0] <= max[0] + m
        && p[1] >= min[1] - m
        && p[1] <= max[1] + m
        && p[2] >= min[2] - m
        && p[2] <= max[2] + m
}
