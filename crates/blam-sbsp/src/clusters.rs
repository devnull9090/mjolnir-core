//! BSP clusters, portals, sound environments, and weather polyhedra (Wave 2 Track A).
//!
//! Models Halo BSP acoustic/weather cluster graphs in Blam world units and
//! exports runtime specs in Unreal centimetres (`1 wu = 304.8 cm`, `Y` negated
//! relative to `origin_wu`) for `MJOLNIRLevelLoader/Scripts/clusters.lua`.

use std::collections::{BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::json;

/// Conversion factor from Blam world units to Unreal centimetres.
pub const CM_PER_WU: f32 = 304.8;

/// A single BSP cluster node with AABB bounds, optional acoustic environment,
/// weather tag, and adjacent portal indices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterNode {
    pub index: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverb_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weather: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub portals: Vec<usize>,
}

impl ClusterNode {
    /// Returns `true` if `point` lies inside or on the cluster's AABB.
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        aabb_contains(self.bounds_min, self.bounds_max, point)
    }

    /// Axis-aligned bounding volume in cubic units (`>= 0.0`).
    pub fn volume(&self) -> f32 {
        let dx = (self.bounds_max[0] - self.bounds_min[0]).max(0.0);
        let dy = (self.bounds_max[1] - self.bounds_min[1]).max(0.0);
        let dz = (self.bounds_max[2] - self.bounds_min[2]).max(0.0);
        dx * dy * dz
    }

    /// Squared Euclidean distance from `point` to the cluster AABB (`0.0` inside).
    pub fn distance_sq_to_point(&self, point: [f32; 3]) -> f32 {
        let mut d2 = 0.0f32;
        for axis in 0..3 {
            let gap = if point[axis] < self.bounds_min[axis] {
                self.bounds_min[axis] - point[axis]
            } else if point[axis] > self.bounds_max[axis] {
                point[axis] - self.bounds_max[axis]
            } else {
                0.0
            };
            d2 += gap * gap;
        }
        d2
    }
}

/// A portal connecting two BSP clusters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterPortal {
    pub cluster_a: usize,
    pub cluster_b: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    #[serde(default)]
    pub flags: u32,
}

impl ClusterPortal {
    /// Returns the other cluster connected by this portal if `cluster_idx` is one endpoint.
    pub fn other(&self, cluster_idx: usize) -> Option<usize> {
        if self.cluster_a == cluster_idx {
            Some(self.cluster_b)
        } else if self.cluster_b == cluster_idx {
            Some(self.cluster_a)
        } else {
            None
        }
    }
}

/// Acoustic reverb and low-pass parameters for a named sound environment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundEnvironment {
    pub name: String,
    pub reverb_preset: String,
    pub wet_gain: f32,
    pub lowpass_cutoff_hz: f32,
    pub decay_time_s: f32,
}

impl SoundEnvironment {
    /// Constructs a [`SoundEnvironment`] with deterministic acoustic parameters
    /// derived from `classify_reverb_preset(name_or_tag)`.
    pub fn from_name(name: impl Into<String>) -> Self {
        let name = name.into();
        let preset = classify_reverb_preset(&name);
        let (wet_gain, lowpass_cutoff_hz, decay_time_s) = preset_defaults(preset);
        Self {
            name,
            reverb_preset: preset.to_string(),
            wet_gain,
            lowpass_cutoff_hz,
            decay_time_s,
        }
    }
}

/// Convex weather-masking volume defined by AABB bounds and half-space planes
/// `[a, b, c, d]` where `n.p + d <= 0` is inside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherPolyhedron {
    pub name: String,
    pub weather_kind: String,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    #[serde(default)]
    pub planes: Vec<[f32; 4]>,
}

impl WeatherPolyhedron {
    /// Returns `true` when `point` lies inside the AABB and on the inside side
    /// (`n.p + d <= 0`) of every convex plane. Empty plane lists return `false`.
    pub fn contains_point(&self, point: [f32; 3]) -> bool {
        if self.planes.is_empty() || !aabb_contains(self.bounds_min, self.bounds_max, point) {
            return false;
        }
        self.planes
            .iter()
            .all(|&[a, b, c, d]| a * point[0] + b * point[1] + c * point[2] + d <= 0.0)
    }
}

/// Complete BSP cluster, portal, sound-environment, and weather-polyhedron graph.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClusterGraph {
    #[serde(default)]
    pub clusters: Vec<ClusterNode>,
    #[serde(default)]
    pub portals: Vec<ClusterPortal>,
    #[serde(default)]
    pub sound_environments: Vec<SoundEnvironment>,
    #[serde(default)]
    pub weather_polyhedra: Vec<WeatherPolyhedron>,
}

impl ClusterGraph {
    /// Synchronizes `ClusterNode::portals` back-links from `self.portals` and
    /// fills missing `reverb_preset` fields from `sound_environment`.
    pub fn normalize_links(&mut self) {
        for cluster in &mut self.clusters {
            if cluster.reverb_preset.is_none() {
                if let Some(ref senv) = cluster.sound_environment {
                    cluster.reverb_preset = Some(classify_reverb_preset(senv).to_string());
                }
            }
        }
        for (portal_idx, portal) in self.portals.iter().enumerate() {
            for end in [portal.cluster_a, portal.cluster_b] {
                if let Some(node) = self.clusters.iter_mut().find(|c| c.index == end) {
                    if !node.portals.contains(&portal_idx) {
                        node.portals.push(portal_idx);
                    }
                }
            }
        }
    }

    /// Looks up a cluster by its `index`.
    pub fn cluster(&self, cluster_idx: usize) -> Option<&ClusterNode> {
        self.clusters
            .get(cluster_idx)
            .filter(|c| c.index == cluster_idx)
            .or_else(|| self.clusters.iter().find(|c| c.index == cluster_idx))
    }

    /// Finds the tightest (smallest-volume) cluster whose AABB contains `point`.
    pub fn find_cluster(&self, point: [f32; 3]) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for c in &self.clusters {
            if !c.contains_point(point) {
                continue;
            }
            let vol = c.volume();
            let replace = match best {
                None => true,
                Some((best_vol, best_idx)) => {
                    vol < best_vol || (vol == best_vol && c.index < best_idx)
                }
            };
            if replace {
                best = Some((vol, c.index));
            }
        }
        best.map(|(_, idx)| idx)
    }

    /// Finds the cluster containing `point`, or the nearest cluster AABB if outside all.
    pub fn find_nearest_cluster(&self, point: [f32; 3]) -> Option<usize> {
        if let Some(exact) = self.find_cluster(point) {
            return Some(exact);
        }
        let mut best: Option<(f32, f32, usize)> = None;
        for c in &self.clusters {
            let d2 = c.distance_sq_to_point(point);
            let vol = c.volume();
            let replace = match best {
                None => true,
                Some((best_d2, best_vol, best_idx)) => {
                    d2 < best_d2
                        || (d2 == best_d2 && (vol < best_vol || (vol == best_vol && c.index < best_idx)))
                }
            };
            if replace {
                best = Some((d2, vol, c.index));
            }
        }
        best.map(|(_, _, idx)| idx)
    }

    /// Returns sorted portal indices touching `cluster_idx`.
    pub fn portals_for_cluster(&self, cluster_idx: usize) -> Vec<usize> {
        let mut out = BTreeSet::new();
        if let Some(node) = self.cluster(cluster_idx) {
            for &p_idx in &node.portals {
                if let Some(portal) = self.portals.get(p_idx) {
                    if portal.other(cluster_idx).is_some() {
                        out.insert(p_idx);
                    }
                }
            }
        }
        for (p_idx, portal) in self.portals.iter().enumerate() {
            if portal.other(cluster_idx).is_some() {
                out.insert(p_idx);
            }
        }
        out.into_iter().collect()
    }

    /// Returns sorted unique neighbor cluster indices connected to `cluster_idx` via portals.
    pub fn connected_clusters(&self, cluster_idx: usize) -> Vec<usize> {
        let mut neighbors = BTreeSet::new();
        for portal in &self.portals {
            if let Some(other) = portal.other(cluster_idx) {
                if other != cluster_idx && self.cluster(other).is_some() {
                    neighbors.insert(other);
                }
            }
        }
        neighbors.into_iter().collect()
    }

    /// Returns `true` if `a` and `b` are the same valid cluster or directly linked by a portal.
    pub fn are_connected(&self, a: usize, b: usize) -> bool {
        if self.cluster(a).is_none() || self.cluster(b).is_none() {
            return false;
        }
        if a == b {
            return true;
        }
        self.portal_between(a, b).is_some()
    }

    /// Returns the index of the first portal directly connecting `a` and `b`, if any.
    pub fn portal_between(&self, a: usize, b: usize) -> Option<usize> {
        if a == b {
            return None;
        }
        self.portals
            .iter()
            .position(|p| (p.cluster_a == a && p.cluster_b == b) || (p.cluster_b == a && p.cluster_a == b))
    }

    /// Breadth-first traversal returning all cluster indices reachable from `start`.
    pub fn reachable_clusters(&self, start: usize) -> Vec<usize> {
        if self.cluster(start).is_none() {
            return Vec::new();
        }
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(start);
        queue.push_back(start);
        while let Some(curr) = queue.pop_front() {
            for next in self.connected_clusters(curr) {
                if visited.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        visited.into_iter().collect()
    }

    /// Resolves the effective [`SoundEnvironment`] for `cluster_idx`, consulting
    /// `self.sound_environments` first and falling back to `classify_reverb_preset`.
    pub fn reverb_for_cluster(&self, cluster_idx: usize) -> Option<SoundEnvironment> {
        let node = self.cluster(cluster_idx)?;
        if let Some(ref senv_name) = node.sound_environment {
            if let Some(found) = self
                .sound_environments
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(senv_name))
            {
                let mut resolved = found.clone();
                if let Some(ref preset) = node.reverb_preset {
                    resolved.reverb_preset = preset.clone();
                }
                return Some(resolved);
            }
            let mut env = SoundEnvironment::from_name(senv_name);
            if let Some(ref preset) = node.reverb_preset {
                env.reverb_preset = preset.clone();
                let (wet, lp, decay) = preset_defaults(preset);
                env.wet_gain = wet;
                env.lowpass_cutoff_hz = lp;
                env.decay_time_s = decay;
            }
            return Some(env);
        }
        if let Some(ref preset) = node.reverb_preset {
            let norm = classify_reverb_preset(preset);
            let (wet, lp, decay) = preset_defaults(norm);
            return Some(SoundEnvironment {
                name: preset.clone(),
                reverb_preset: norm.to_string(),
                wet_gain: wet,
                lowpass_cutoff_hz: lp,
                decay_time_s: decay,
            });
        }
        None
    }

    /// Returns `true` if `point` lies inside any [`WeatherPolyhedron`] mask.
    pub fn is_weather_masked(&self, point: [f32; 3]) -> bool {
        self.weather_mask_at(point).is_some()
    }

    /// Returns the first [`WeatherPolyhedron`] containing `point`, if any.
    pub fn weather_mask_at(&self, point: [f32; 3]) -> Option<&WeatherPolyhedron> {
        self.weather_polyhedra
            .iter()
            .find(|poly| poly.contains_point(point))
    }

    /// Transforms the entire graph from Blam world units into Unreal centimetres
    /// relative to `origin_wu` (`x_ue = (x - ox) * 304.8`,
    /// `y_ue = -(y - oy) * 304.8`, `z_ue = (z - oz) * 304.8`).
    pub fn to_ue_cm(&self, origin_wu: [f32; 3]) -> ClusterGraph {
        let clusters = self
            .clusters
            .iter()
            .map(|c| {
                let (bounds_min, bounds_max) =
                    wu_bounds_to_ue_cm(c.bounds_min, c.bounds_max, origin_wu);
                ClusterNode {
                    index: c.index,
                    bounds_min,
                    bounds_max,
                    sound_environment: c.sound_environment.clone(),
                    reverb_preset: c.reverb_preset.clone().or_else(|| {
                        c.sound_environment
                            .as_deref()
                            .map(|s| classify_reverb_preset(s).to_string())
                    }),
                    weather: c.weather.clone(),
                    portals: c.portals.clone(),
                }
            })
            .collect();

        let portals = self
            .portals
            .iter()
            .map(|p| {
                let (bounds_min, bounds_max) =
                    wu_bounds_to_ue_cm(p.bounds_min, p.bounds_max, origin_wu);
                ClusterPortal {
                    cluster_a: p.cluster_a,
                    cluster_b: p.cluster_b,
                    bounds_min,
                    bounds_max,
                    flags: p.flags,
                }
            })
            .collect();

        let weather_polyhedra = self
            .weather_polyhedra
            .iter()
            .map(|w| {
                let (bounds_min, bounds_max) =
                    wu_bounds_to_ue_cm(w.bounds_min, w.bounds_max, origin_wu);
                let planes = w
                    .planes
                    .iter()
                    .map(|&p| wu_plane_to_ue_cm(p, origin_wu))
                    .collect();
                WeatherPolyhedron {
                    name: w.name.clone(),
                    weather_kind: w.weather_kind.clone(),
                    bounds_min,
                    bounds_max,
                    planes,
                }
            })
            .collect();

        ClusterGraph {
            clusters,
            portals,
            sound_environments: self.sound_environments.clone(),
            weather_polyhedra,
        }
    }

    /// Exports the cluster graph as runtime JSON in Unreal centimetres relative
    /// to `origin_wu`, ready for consumption by `MJOLNIRLevelLoader/Scripts/clusters.lua`.
    pub fn to_runtime_json(&self, origin_wu: [f32; 3]) -> serde_json::Value {
        let ue = self.to_ue_cm(origin_wu);
        json!({
            "units": "ue_cm",
            "cm_per_wu": CM_PER_WU,
            "origin_wu": origin_wu,
            "clusters": ue.clusters,
            "portals": ue.portals,
            "sound_environments": ue.sound_environments,
            "weather_polyhedra": ue.weather_polyhedra,
        })
    }
}

/// Deterministic acoustic reverb preset classifier mapping a tag path or
/// sound environment name to one of `"interior"`, `"cave"`, `"metal"`,
/// `"hallway"`, `"exterior"`, or `"open"`.
pub fn classify_reverb_preset(name_or_tag: &str) -> &'static str {
    let lower = name_or_tag.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();

    const CAVE: &[&str] = &[
        "cave",
        "caves",
        "cavern",
        "caverns",
        "tunnel",
        "tunnels",
        "grotto",
        "underground",
        "mine",
        "mines",
    ];
    const HALLWAY: &[&str] = &[
        "hallway",
        "hallways",
        "hall",
        "halls",
        "corridor",
        "corridors",
        "passage",
        "duct",
        "ducts",
        "shaft",
        "stair",
        "stairs",
        "stairwell",
    ];
    const METAL: &[&str] = &[
        "metal",
        "metallic",
        "steel",
        "hull",
        "hangar",
        "ship",
        "reactor",
        "engine",
        "forerunner",
        "covenant",
        "cov",
        "unsc",
    ];
    const INTERIOR: &[&str] = &[
        "interior",
        "interiors",
        "indoor",
        "indoors",
        "room",
        "rooms",
        "bunker",
        "base",
        "chamber",
        "lobby",
        "office",
        "building",
    ];
    const EXTERIOR: &[&str] = &[
        "exterior",
        "exteriors",
        "outdoor",
        "outdoors",
        "outside",
        "canyon",
        "valley",
        "field",
        "cliff",
        "courtyard",
        "snow",
        "beach",
        "island",
        "forest",
        "desert",
    ];

    if tokens.iter().any(|t| CAVE.contains(t)) {
        "cave"
    } else if tokens.iter().any(|t| HALLWAY.contains(t)) {
        "hallway"
    } else if tokens.iter().any(|t| METAL.contains(t)) {
        "metal"
    } else if tokens.iter().any(|t| INTERIOR.contains(t)) {
        "interior"
    } else if tokens.iter().any(|t| EXTERIOR.contains(t)) {
        "exterior"
    } else {
        "open"
    }
}

/// Default `(wet_gain, lowpass_cutoff_hz, decay_time_s)` for a reverb preset.
pub fn preset_defaults(preset: &str) -> (f32, f32, f32) {
    match preset {
        "cave" => (0.65, 3200.0, 2.6),
        "hallway" => (0.45, 4800.0, 1.4),
        "metal" => (0.50, 6500.0, 1.6),
        "interior" => (0.35, 5200.0, 1.1),
        "exterior" => (0.15, 12000.0, 0.6),
        _ => (0.05, 20000.0, 0.25),
    }
}

/// Transforms a point from Blam world units to Unreal centimetres relative to `origin_wu`.
pub fn wu_point_to_ue_cm(p: [f32; 3], origin_wu: [f32; 3]) -> [f32; 3] {
    [
        (p[0] - origin_wu[0]) * CM_PER_WU,
        -(p[1] - origin_wu[1]) * CM_PER_WU,
        (p[2] - origin_wu[2]) * CM_PER_WU,
    ]
}

/// Transforms an AABB from Blam world units to Unreal centimetres relative to `origin_wu`,
/// swapping `min.y` and `max.y` under Y-reflection so `min <= max` holds.
pub fn wu_bounds_to_ue_cm(
    min: [f32; 3],
    max: [f32; 3],
    origin_wu: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let p_min = wu_point_to_ue_cm(min, origin_wu);
    let p_max = wu_point_to_ue_cm(max, origin_wu);
    (
        [p_min[0].min(p_max[0]), p_min[1].min(p_max[1]), p_min[2].min(p_max[2])],
        [p_min[0].max(p_max[0]), p_min[1].max(p_max[1]), p_min[2].max(p_max[2])],
    )
}

/// Transforms a plane `[a, b, c, d]` (`n.p + d <= 0` in Blam WU) into Unreal
/// centimetres relative to `origin_wu` so `n_ue . p_ue + d_ue = 304.8 * (n . p + d)`
/// and `n.p + d = 0` is preserved identically under Y-reflection.
pub fn wu_plane_to_ue_cm(plane: [f32; 4], origin_wu: [f32; 3]) -> [f32; 4] {
    let [a, b, c, d] = plane;
    let d_at_origin = a * origin_wu[0] + b * origin_wu[1] + c * origin_wu[2] + d;
    [a, -b, c, d_at_origin * CM_PER_WU]
}

fn aabb_contains(min: [f32; 3], max: [f32; 3], p: [f32; 3]) -> bool {
    p[0] >= min[0]
        && p[0] <= max[0]
        && p[1] >= min[1]
        && p[1] <= max[1]
        && p[2] >= min[2]
        && p[2] <= max[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_graph() -> ClusterGraph {
        let mut g = ClusterGraph {
            clusters: vec![
                ClusterNode {
                    index: 0,
                    bounds_min: [-20.0, -20.0, -5.0],
                    bounds_max: [20.0, 20.0, 20.0],
                    sound_environment: Some("sound\\env\\exterior_canyon".into()),
                    reverb_preset: None,
                    weather: Some("snow".into()),
                    portals: vec![],
                },
                ClusterNode {
                    index: 1,
                    bounds_min: [-4.0, -4.0, 0.0],
                    bounds_max: [4.0, 4.0, 4.0],
                    sound_environment: Some("sound\\env\\base_interior".into()),
                    reverb_preset: None,
                    weather: None,
                    portals: vec![],
                },
                ClusterNode {
                    index: 2,
                    bounds_min: [4.0, -2.0, 0.0],
                    bounds_max: [12.0, 2.0, 4.0],
                    sound_environment: Some("sound\\env\\cov_hallway".into()),
                    reverb_preset: None,
                    weather: None,
                    portals: vec![],
                },
                ClusterNode {
                    index: 3,
                    bounds_min: [100.0, 100.0, 0.0],
                    bounds_max: [110.0, 110.0, 10.0],
                    sound_environment: None,
                    reverb_preset: Some("cave".into()),
                    weather: None,
                    portals: vec![],
                },
            ],
            portals: vec![
                ClusterPortal {
                    cluster_a: 0,
                    cluster_b: 1,
                    bounds_min: [-4.0, -1.0, 0.0],
                    bounds_max: [-3.9, 1.0, 3.0],
                    flags: 1,
                },
                ClusterPortal {
                    cluster_a: 1,
                    cluster_b: 2,
                    bounds_min: [3.9, -1.0, 0.0],
                    bounds_max: [4.1, 1.0, 3.0],
                    flags: 2,
                },
            ],
            sound_environments: vec![SoundEnvironment {
                name: "sound\\env\\base_interior".into(),
                reverb_preset: "interior".into(),
                wet_gain: 0.42,
                lowpass_cutoff_hz: 4900.0,
                decay_time_s: 1.25,
            }],
            weather_polyhedra: vec![WeatherPolyhedron {
                name: "base_roof_mask".into(),
                weather_kind: "snow".into(),
                bounds_min: [-4.0, -4.0, 0.0],
                bounds_max: [4.0, 4.0, 4.0],
                // Box [-2, 2] x [-2, 2] x [0, 3] inside cluster 1
                planes: vec![
                    [1.0, 0.0, 0.0, -2.0],
                    [-1.0, 0.0, 0.0, -2.0],
                    [0.0, 1.0, 0.0, -2.0],
                    [0.0, -1.0, 0.0, -2.0],
                    [0.0, 0.0, 1.0, -3.0],
                    [0.0, 0.0, -1.0, 0.0],
                ],
            }],
        };
        g.normalize_links();
        g
    }

    #[test]
    fn reverb_preset_classification_covers_all_presets() {
        assert_eq!(classify_reverb_preset("sound\\snde\\base_interior"), "interior");
        assert_eq!(classify_reverb_preset("ice_cavern_tunnel"), "cave");
        assert_eq!(classify_reverb_preset("unsc_hangar_metal"), "metal");
        assert_eq!(classify_reverb_preset("cov_hallway_01"), "hallway");
        assert_eq!(classify_reverb_preset("bloodgulch_exterior_canyon"), "exterior");
        assert_eq!(classify_reverb_preset("open_sky_default"), "open");
        assert_eq!(classify_reverb_preset("shallow_water"), "open");
        assert_eq!(classify_reverb_preset(""), "open");
    }

    #[test]
    fn point_in_cluster_prefers_tightest_overlapping_bounds() {
        let g = sample_graph();
        // Inside both cluster 0 and nested smaller cluster 1 -> picks cluster 1.
        assert_eq!(g.find_cluster([0.0, 0.0, 1.5]), Some(1));
        // Outside cluster 1, inside cluster 0.
        assert_eq!(g.find_cluster([-10.0, 0.0, 1.5]), Some(0));
        // Inside hallway cluster 2 (x = 8, overlaps cluster 0 too -> cluster 2 is smaller).
        assert_eq!(g.find_cluster([8.0, 0.0, 2.0]), Some(2));
        // Outside all clusters.
        assert_eq!(g.find_cluster([500.0, 500.0, 500.0]), None);
        // Nearest fallback picks closest cluster.
        assert_eq!(g.find_nearest_cluster([105.0, 105.0, 20.0]), Some(3));
    }

    #[test]
    fn portal_connectivity_and_reachability() {
        let g = sample_graph();
        assert_eq!(g.clusters[0].portals, vec![0]);
        assert_eq!(g.clusters[1].portals, vec![0, 1]);
        assert_eq!(g.clusters[2].portals, vec![1]);

        assert_eq!(g.connected_clusters(0), vec![1]);
        assert_eq!(g.connected_clusters(1), vec![0, 2]);
        assert_eq!(g.connected_clusters(3), Vec::<usize>::new());

        assert!(g.are_connected(0, 1));
        assert!(g.are_connected(1, 2));
        assert!(!g.are_connected(0, 2));
        assert_eq!(g.portal_between(1, 2), Some(1));
        assert_eq!(g.portal_between(0, 2), None);
        assert_eq!(g.reachable_clusters(0), vec![0, 1, 2]);
        assert_eq!(g.reachable_clusters(3), vec![3]);
    }

    #[test]
    fn reverb_lookup_uses_explicit_env_or_preset_fallback() {
        let g = sample_graph();
        let c1 = g.reverb_for_cluster(1).expect("cluster 1 reverb");
        assert_eq!(c1.reverb_preset, "interior");
        assert!((c1.wet_gain - 0.42).abs() < 1e-6);

        let c2 = g.reverb_for_cluster(2).expect("cluster 2 reverb");
        assert_eq!(c2.reverb_preset, "hallway");

        let c3 = g.reverb_for_cluster(3).expect("cluster 3 reverb");
        assert_eq!(c3.reverb_preset, "cave");
        assert!(g.reverb_for_cluster(99).is_none());
    }

    #[test]
    fn weather_polyhedron_masking_and_ue_transform_invariance() {
        let g = sample_graph();
        assert!(g.is_weather_masked([0.0, 0.0, 1.5]));
        assert!(g.is_weather_masked([2.0, -2.0, 3.0]));
        assert!(!g.is_weather_masked([2.5, 0.0, 1.5]));
        assert!(!g.is_weather_masked([0.0, 0.0, 3.5]));

        let empty_poly = WeatherPolyhedron {
            name: "empty".into(),
            weather_kind: "rain".into(),
            bounds_min: [-10.0, -10.0, -10.0],
            bounds_max: [10.0, 10.0, 10.0],
            planes: vec![],
        };
        assert!(!empty_poly.contains_point([0.0, 0.0, 0.0]));

        // Check UE cm coordinate & plane transform invariance across non-zero origin.
        let origin_wu = [3.5, -7.25, 1.5];
        let ue = g.to_ue_cm(origin_wu);

        let p_in = [1.0, -1.5, 2.0];
        let p_out = [2.5, -1.5, 2.0];
        let p_in_ue = wu_point_to_ue_cm(p_in, origin_wu);
        let p_out_ue = wu_point_to_ue_cm(p_out, origin_wu);

        assert!(ue.is_weather_masked(p_in_ue));
        assert!(!ue.is_weather_masked(p_out_ue));
        assert_eq!(ue.find_cluster(p_in_ue), Some(1));

        // Verify n_ue . p_ue + d_ue == CM_PER_WU * (n_wu . p_wu + d_wu) for arbitrary tilted plane.
        let tilted = [0.6, -0.8, 0.0, 1.25];
        let tilted_ue = wu_plane_to_ue_cm(tilted, origin_wu);
        let test_wu = [4.2, -3.1, 9.0];
        let test_ue = wu_point_to_ue_cm(test_wu, origin_wu);
        let val_wu = tilted[0] * test_wu[0] + tilted[1] * test_wu[1] + tilted[2] * test_wu[2] + tilted[3];
        let val_ue =
            tilted_ue[0] * test_ue[0] + tilted_ue[1] * test_ue[1] + tilted_ue[2] * test_ue[2] + tilted_ue[3];
        assert!((val_ue - val_wu * CM_PER_WU).abs() < 1e-3);

        // Verify runtime JSON export structure and bounds ordering under Y-reflection.
        let json = g.to_runtime_json(origin_wu);
        assert_eq!(json["units"], "ue_cm");
        let c1_min_y = json["clusters"][1]["bounds_min"][1].as_f64().unwrap();
        let c1_max_y = json["clusters"][1]["bounds_max"][1].as_f64().unwrap();
        assert!(c1_min_y < c1_max_y);
        assert_eq!(json["weather_polyhedra"][0]["planes"].as_array().unwrap().len(), 6);
    }
}
