//! Gen 4 (Halo 4 MCC / Halo 2: Anniversary MP) `hlmt`/`mode` region/permutation
//! selectors, damage states, and attached `effe`/`ligh` marker sockets (`G3.5`).
//!
//! Verified on live MCC `z11_valhalla.map` & `ca_ascension.map`:
//! - `mode + 0x0C`: `regions` block (stride `0x10`: `name sid @ 0x00`,
//!   `permutations` block @ `+0x04` stride `0x18`: `name sid @ 0x00`,
//!   `mesh_index: i16 @ 0x04`, `mesh_count: i16 @ 0x06`, `instance_mask @ 0x08`).
//! - `mode + 0x3C`: `marker_groups` block (stride `0x10`: `name sid @ 0x00`,
//!   `markers` block @ `+0x04` stride `0x30`: `region: u8 @ 0x00`,
//!   `permutation: u8 @ 0x01`, `node: u8 @ 0x02`, `pos: [f32; 3] @ 0x04`,
//!   `rot: [f32; 4] @ 0x10`, `scale: f32 @ 0x20`).
//! - `hlmt`: `mode @ 0x00`, `coll @ 0x10`, `jmad @ 0x20`, `phmo @ 0x30`,
//!   `variants` block @ `+0xC4` (stride `0x50`: `name sid @ 0x00`,
//!   `regions` block @ `+0x24`), `damage_sections` block @ `+0x114` (stride `0xB4`).
//! - `object + 0x118`: `attachments` block (stride `0x20`: `TagRef @ 0x00`,
//!   `marker sid @ 0x10`, `primary_scale sid @ 0x18`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h4::cache::{i16_at, u32_at, CacheFile, TagEntry};
use crate::h4::Group;

const STRIDE_REGION: usize = 0x10;
const STRIDE_PERMUTATION: usize = 0x18;
const STRIDE_MARKER_GROUP: usize = 0x10;
const STRIDE_MARKER: usize = 0x30;
const STRIDE_VARIANT: usize = 0x50;
const STRIDE_VARIANT_REGION: usize = 0x18;
const STRIDE_VARIANT_PERM: usize = 0x24;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_DAMAGE_SECTION: usize = 0xB4;
const STRIDE_INSTANT_RESPONSE: usize = 0xB4;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn tag_label(entry: &TagEntry) -> String {
    if entry.name.is_empty() {
        format!("{}_{:#010x}", entry.group.name().trim(), entry.datum)
    } else {
        entry.name.clone()
    }
}

fn follow_tag<'a>(map: &'a CacheFile, field_off: usize) -> Option<&'a TagEntry> {
    let (grp, datum) = map.tagref(field_off)?;
    let entry = map.entry(datum)?;
    (entry.group == grp && entry.offset.is_some()).then_some(entry)
}

/// One permutation selector inside a Gen 4 `mode` region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermutationSelector {
    pub name: String,
    pub mesh_index: i16,
    pub mesh_count: i16,
    pub instance_mask: u32,
}

/// One renderable region and its selectable permutations in a Gen 4 `mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionSpec {
    pub name: String,
    pub permutations: Vec<PermutationSelector>,
}

/// One marker transform instance in a Gen 4 `mode` marker group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerInstance {
    pub region: u8,
    pub permutation: u8,
    pub node: u8,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: f32,
}

/// Named marker socket group in a Gen 4 `mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerGroup {
    pub name: String,
    pub markers: Vec<MarkerInstance>,
}

/// Variant region selector extracted from Gen 4 `hlmt` variants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantRegion {
    pub region_name: String,
    pub permutations: Vec<String>,
}

/// Named `hlmt` variant (`default`, damaged presets, etc.).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantSpec {
    pub name: String,
    pub regions: Vec<VariantRegion>,
}

/// Damage section state thresholds extracted from Gen 4 `hlmt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageStateSpec {
    pub section: String,
    pub vitality_pct: f32,
    pub response_thresholds: Vec<f32>,
}

/// Light tuning parsed from an attached Gen 4 `ligh` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightAttachment {
    pub tag_path: String,
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub outer_cone: f32,
}

/// One `effe`/`ligh`/`lsnd`/`lens` attachment resolved onto `mode` marker sockets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttachedSocket {
    pub group: String,
    pub tag_path: String,
    pub marker: String,
    pub primary_scale: String,
    pub sockets: Vec<MarkerInstance>,
    pub light: Option<LightAttachment>,
}

/// Complete Gen 4 `hlmt` + `mode` model selector and socket summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSummary {
    pub tag_path: String,
    pub mode_path: Option<String>,
    pub regions: Vec<RegionSpec>,
    pub marker_groups: Vec<MarkerGroup>,
    pub variants: Vec<VariantSpec>,
    pub damage_states: Vec<DamageStateSpec>,
    pub attached_sockets: Vec<AttachedSocket>,
}

impl ModelSummary {
    /// Emit a manifest-friendly JSON summary of regions, damage states, and marker sockets.
    pub fn to_json(&self) -> Value {
        json!({
            "tag_path": self.tag_path,
            "mode_path": self.mode_path,
            "regions": self.regions,
            "marker_groups": self.marker_groups,
            "variants": self.variants,
            "damage_states": self.damage_states,
            "attached_sockets": self.attached_sockets,
        })
    }
}

/// Read `regions` and `marker_groups` from a Gen 4 `mode` tag.
pub fn inspect_mode(map: &CacheFile, mode_datum: u32) -> (Vec<RegionSpec>, Vec<MarkerGroup>) {
    let Some(mode_off) = map.tag_offset(mode_datum) else {
        return (Vec::new(), Vec::new());
    };

    let mut regions = Vec::new();
    if let Some((rc, rp)) = map.block_checked(mode_off + 0x0C, STRIDE_REGION) {
        regions.reserve(rc);
        for i in 0..rc {
            let ro = rp + i * STRIDE_REGION;
            let name = u32_at(&map.data, ro)
                .and_then(|id| map.string_id(id))
                .unwrap_or_default();
            let mut permutations = Vec::new();
            if let Some((pc, pp)) = map.block_checked(ro + 0x04, STRIDE_PERMUTATION) {
                permutations.reserve(pc);
                for p in 0..pc {
                    let po = pp + p * STRIDE_PERMUTATION;
                    permutations.push(PermutationSelector {
                        name: u32_at(&map.data, po)
                            .and_then(|id| map.string_id(id))
                            .unwrap_or_default(),
                        mesh_index: i16_at(&map.data, po + 0x04).unwrap_or(-1),
                        mesh_count: i16_at(&map.data, po + 0x06).unwrap_or(0),
                        instance_mask: u32_at(&map.data, po + 0x08).unwrap_or(0),
                    });
                }
            }
            regions.push(RegionSpec { name, permutations });
        }
    }

    let mut marker_groups = Vec::new();
    if let Some((mc, mp)) = map.block_checked(mode_off + 0x3C, STRIDE_MARKER_GROUP) {
        marker_groups.reserve(mc);
        for g in 0..mc {
            let go = mp + g * STRIDE_MARKER_GROUP;
            let name = u32_at(&map.data, go)
                .and_then(|id| map.string_id(id))
                .unwrap_or_default();
            let mut markers = Vec::new();
            if let Some((ic, ip)) = map.block_checked(go + 0x04, STRIDE_MARKER) {
                markers.reserve(ic);
                for m in 0..ic {
                    let mo = ip + m * STRIDE_MARKER;
                    let region = map.data.get(mo).copied().unwrap_or(0);
                    let permutation = map.data.get(mo + 1).copied().unwrap_or(0);
                    let node = map.data.get(mo + 2).copied().unwrap_or(0);
                    let pos = [
                        clean_f32(f32_at(&map.data, mo + 0x04).unwrap_or(0.0), 0.0),
                        clean_f32(f32_at(&map.data, mo + 0x08).unwrap_or(0.0), 0.0),
                        clean_f32(f32_at(&map.data, mo + 0x0C).unwrap_or(0.0), 0.0),
                    ];
                    let mut rot = [
                        clean_f32(f32_at(&map.data, mo + 0x10).unwrap_or(0.0), 0.0),
                        clean_f32(f32_at(&map.data, mo + 0x14).unwrap_or(0.0), 0.0),
                        clean_f32(f32_at(&map.data, mo + 0x18).unwrap_or(0.0), 0.0),
                        clean_f32(f32_at(&map.data, mo + 0x1C).unwrap_or(1.0), 1.0),
                    ];
                    let len = (rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2] + rot[3] * rot[3]).sqrt();
                    if len > 1e-6 {
                        rot = rot.map(|v| v / len);
                    } else {
                        rot = [0.0, 0.0, 0.0, 1.0];
                    }
                    let raw_scale = f32_at(&map.data, mo + 0x20).unwrap_or(1.0);
                    let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
                        raw_scale
                    } else {
                        1.0
                    };
                    markers.push(MarkerInstance {
                        region,
                        permutation,
                        node,
                        pos,
                        rot,
                        scale,
                    });
                }
            }
            marker_groups.push(MarkerGroup { name, markers });
        }
    }

    (regions, marker_groups)
}

/// Extract basic photometric parameters from a Gen 4 `ligh` tag.
pub fn inspect_light(map: &CacheFile, ligh: &TagEntry) -> Option<LightAttachment> {
    let lo = ligh.offset?;
    Some(LightAttachment {
        tag_path: tag_label(ligh),
        color: [
            clean_f32(f32_at(&map.data, lo + 0x08).unwrap_or(1.0), 1.0),
            clean_f32(f32_at(&map.data, lo + 0x0C).unwrap_or(1.0), 1.0),
            clean_f32(f32_at(&map.data, lo + 0x10).unwrap_or(1.0), 1.0),
        ],
        intensity: clean_f32(f32_at(&map.data, lo + 0x18).unwrap_or(1.0), 1.0),
        outer_cone: clean_f32(f32_at(&map.data, lo + 0x1C).unwrap_or(0.0), 0.0),
        radius: clean_f32(f32_at(&map.data, lo + 0x24).unwrap_or(5.0), 5.0),
    })
}

/// Inspect a Gen 4 `hlmt` tag (and optional owning `object` datum for attachments).
pub fn inspect_model(
    map: &CacheFile,
    hlmt_datum: u32,
    object_datum: Option<u32>,
) -> Option<ModelSummary> {
    let hlmt_entry = map.entry(hlmt_datum)?;
    let hlmt_off = hlmt_entry.offset?;

    let mode_entry = follow_tag(map, hlmt_off);
    let (regions, marker_groups) = mode_entry
        .map(|m| inspect_mode(map, m.datum))
        .unwrap_or_default();

    let mut variants = Vec::new();
    if let Some((vc, vp)) = map.block_checked(hlmt_off + 0xC4, STRIDE_VARIANT) {
        variants.reserve(vc);
        for v in 0..vc {
            let vo = vp + v * STRIDE_VARIANT;
            let name = u32_at(&map.data, vo)
                .and_then(|id| map.string_id(id))
                .unwrap_or_default();
            let mut vregions = Vec::new();
            if let Some((vrc, vrp)) = map.block_checked(vo + 0x24, STRIDE_VARIANT_REGION) {
                vregions.reserve(vrc);
                for r in 0..vrc {
                    let ro = vrp + r * STRIDE_VARIANT_REGION;
                    let region_name = u32_at(&map.data, ro)
                        .and_then(|id| map.string_id(id))
                        .unwrap_or_default();
                    let perms = map
                        .block_checked(ro + 0x08, STRIDE_VARIANT_PERM)
                        .map(|(vpc, vpp)| {
                            (0..vpc)
                                .filter_map(|p| {
                                    u32_at(&map.data, vpp + p * STRIDE_VARIANT_PERM)
                                        .and_then(|id| map.string_id(id))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    vregions.push(VariantRegion {
                        region_name,
                        permutations: perms,
                    });
                }
            }
            variants.push(VariantSpec {
                name,
                regions: vregions,
            });
        }
    }

    let mut damage_states = Vec::new();
    if let Some((sc, sp)) = map.block_checked(hlmt_off + 0x114, STRIDE_DAMAGE_SECTION) {
        damage_states.reserve(sc);
        for s in 0..sc {
            let so = sp + s * STRIDE_DAMAGE_SECTION;
            let section = u32_at(&map.data, so)
                .and_then(|id| map.string_id(id))
                .unwrap_or_default();
            let vitality_pct = clean_f32(f32_at(&map.data, so + 0x08).unwrap_or(0.0), 0.0);
            let response_thresholds = map
                .block_checked(so + 0x84, STRIDE_INSTANT_RESPONSE)
                .map(|(rc, rp)| {
                    (0..rc)
                        .filter_map(|r| f32_at(&map.data, rp + r * STRIDE_INSTANT_RESPONSE + 0x0C))
                        .filter(|v| v.is_finite())
                        .collect()
                })
                .unwrap_or_default();
            damage_states.push(DamageStateSpec {
                section,
                vitality_pct,
                response_thresholds,
            });
        }
    }

    let mut attached_sockets = Vec::new();
    if let Some(obj_off) = object_datum.and_then(|d| map.tag_offset(d)) {
        if let Some((ac, ap)) = map.block_checked(obj_off + 0x118, STRIDE_ATTACHMENT) {
            let ligh_grp = Group::new(b"ligh");
            for a in 0..ac {
                let ao = ap + a * STRIDE_ATTACHMENT;
                let Some(target) = follow_tag(map, ao) else {
                    continue;
                };
                let marker = u32_at(&map.data, ao + 0x10)
                    .and_then(|id| map.string_id(id))
                    .unwrap_or_default();
                let primary_scale = u32_at(&map.data, ao + 0x18)
                    .and_then(|id| map.string_id(id))
                    .unwrap_or_default();
                let sockets = marker_groups
                    .iter()
                    .find(|g| g.name == marker)
                    .map(|g| g.markers.clone())
                    .unwrap_or_default();
                let light = if target.group == ligh_grp {
                    inspect_light(map, target)
                } else {
                    None
                };
                attached_sockets.push(AttachedSocket {
                    group: target.group.name().to_string(),
                    tag_path: tag_label(target),
                    marker,
                    primary_scale,
                    sockets,
                    light,
                });
            }
        }
    }

    Some(ModelSummary {
        tag_path: tag_label(hlmt_entry),
        mode_path: mode_entry.map(tag_label),
        regions,
        marker_groups,
        variants,
        damage_states,
        attached_sockets,
    })
}
