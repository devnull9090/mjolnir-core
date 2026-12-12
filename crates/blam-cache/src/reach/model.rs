//! Halo: Reach MCC `hlmt`/`mode` region/permutation selectors, damage states,
//! and attached `effe`/`ligh` marker sockets (`G3.5`).
//!
//! Verified on live MCC `20_sword_slayer.map`:
//! - `mode + 0x0C`: `regions` block (stride `0x10`: `name sid @ 0x00`,
//!   `permutations` block @ `+0x04` stride `0x18`: `name sid @ 0x00`,
//!   `mesh_index: i16 @ 0x04`, `mesh_count: i16 @ 0x06`, `instance_mask @ 0x08`).
//! - `mode + 0x3C`: `marker_groups` block (stride `0x10`: `name sid @ 0x00`,
//!   `markers` block @ `+0x04` stride `0x30`: `region: u8 @ 0x00`,
//!   `permutation: u8 @ 0x01`, `node: u8 @ 0x02`, `pos: [f32; 3] @ 0x04`,
//!   `rot: [f32; 4] @ 0x10`, `scale: f32 @ 0x20`).
//! - `hlmt`: `mode @ 0x00`, `coll @ 0x10`, `jmad @ 0x20`, `phmo @ 0x30`,
//!   `variants` block @ `+0x84` (stride `0x50`: `name sid @ 0x00`,
//!   `regions` block @ `+0x14`), `damage_sections` block @ `+0xE0` (stride `0xC0`).
//! - `object + 0x104`: `attachments` block (stride `0x20`: `TagRef @ 0x00`,
//!   `marker sid @ 0x10`, `primary_scale sid @ 0x18`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::reach::cache::{i16_at, u32_at, CacheFile, TagEntry};
use crate::reach::Group;

const STRIDE_REGION: usize = 0x10;
const STRIDE_PERMUTATION: usize = 0x18;
const STRIDE_MARKER_GROUP: usize = 0x10;
const STRIDE_MARKER: usize = 0x30;
const STRIDE_VARIANT: usize = 0x50;
const STRIDE_VARIANT_REGION: usize = 0x18;
const STRIDE_VARIANT_PERM: usize = 0x24;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_DAMAGE_SECTION: usize = 0xC0;
const STRIDE_INSTANT_RESPONSE: usize = 0xB0;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn follow_tag<'a>(map: &'a CacheFile, field_off: usize) -> Option<&'a TagEntry> {
    let (grp, datum) = map.tagref(field_off)?;
    let entry = map.entry(datum)?;
    (entry.group == grp && entry.offset.is_some()).then_some(entry)
}

/// One permutation selector inside a Reach `mode` region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermutationSelector {
    pub name: String,
    pub mesh_index: i16,
    pub mesh_count: i16,
    pub instance_mask: u32,
}

/// One renderable region and its selectable permutations in a Reach `mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionSpec {
    pub name: String,
    pub permutations: Vec<PermutationSelector>,
}

/// One marker transform instance in a Reach `mode` marker group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerInstance {
    pub region: u8,
    pub permutation: u8,
    pub node: u8,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: f32,
}

/// Named marker socket group in a Reach `mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerGroup {
    pub name: String,
    pub markers: Vec<MarkerInstance>,
}

/// Variant region selector extracted from `hlmt` variants.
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

/// Damage section state thresholds extracted from `hlmt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamageStateSpec {
    pub section: String,
    pub vitality_pct: f32,
    pub response_thresholds: Vec<f32>,
}

/// Light tuning parsed from an attached Reach `ligh` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightAttachment {
    pub tag_path: String,
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub outer_cone: f32,
    #[serde(default)]
    pub flags: u32,
    #[serde(default)]
    pub light_type: i16,
    #[serde(default)]
    pub near: f32,
    #[serde(default)]
    pub far: f32,
    #[serde(default)]
    pub inner_cone: f32,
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

/// Complete Reach `hlmt` + `mode` model selector and socket summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSummary {
    pub tag_path: String,
    pub mode_path: Option<String>,
    pub regions: Vec<RegionSpec>,
    pub marker_groups: Vec<MarkerGroup>,
    pub variants: Vec<VariantSpec>,
    pub damage_states: Vec<DamageStateSpec>,
    pub attached_sockets: Vec<AttachedSocket>,
    #[serde(default, skip_serializing)]
    pub node_poses: Vec<([[f32; 3]; 3], [f32; 3])>,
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

/// Read `regions` and `marker_groups` from a Reach `mode` tag.
pub fn inspect_mode(map: &CacheFile, mode_datum: u32) -> (Vec<RegionSpec>, Vec<MarkerGroup>) {
    let Some(mode_off) = map.entry(mode_datum).and_then(|e| e.offset) else {
        return (Vec::new(), Vec::new());
    };

    let (rc, rp) = map.block(mode_off + 0x0C, STRIDE_REGION);
    let mut regions = Vec::with_capacity(rc);
    for i in 0..rc {
        let ro = rp + i * STRIDE_REGION;
        let name = u32_at(&map.data, ro)
            .map(|id| map.string(id).to_string())
            .unwrap_or_default();
        let (pc, pp) = map.block(ro + 0x04, STRIDE_PERMUTATION);
        let mut permutations = Vec::with_capacity(pc);
        for p in 0..pc {
            let po = pp + p * STRIDE_PERMUTATION;
            permutations.push(PermutationSelector {
                name: u32_at(&map.data, po)
                    .map(|id| map.string(id).to_string())
                    .unwrap_or_default(),
                mesh_index: i16_at(&map.data, po + 0x04).unwrap_or(-1),
                mesh_count: i16_at(&map.data, po + 0x06).unwrap_or(0),
                instance_mask: u32_at(&map.data, po + 0x08).unwrap_or(0),
            });
        }
        regions.push(RegionSpec { name, permutations });
    }

    let (mc, mp) = map.block(mode_off + 0x3C, STRIDE_MARKER_GROUP);
    let mut marker_groups = Vec::with_capacity(mc);
    for g in 0..mc {
        let go = mp + g * STRIDE_MARKER_GROUP;
        let name = u32_at(&map.data, go)
            .map(|id| map.string(id).to_string())
            .unwrap_or_default();
        let (ic, ip) = map.block(go + 0x04, STRIDE_MARKER);
        let mut markers = Vec::with_capacity(ic);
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
        marker_groups.push(MarkerGroup { name, markers });
    }

    (regions, marker_groups)
}

fn decode_color_fn(map: &CacheFile, fn_off: usize) -> Option<[f32; 3]> {
    let sz = u32_at(&map.data, fn_off)? as usize;
    let ptr = u32_at(&map.data, fn_off + 0x0C)?;
    let off = map.offset(ptr)?;
    let bytes = map.data.get(off..off.checked_add(sz)?)?;
    if bytes.len() < 8 {
        return None;
    }
    match bytes[0] {
        // Blam constant mapping function stores BGRA8 at +4..+8 (`[6, 5, 4]` -> RGB).
        1 => Some([bytes[6], bytes[5], bytes[4]].map(|b| f32::from(b) / 255.0)),
        3 if bytes.len() >= 12 => Some([
            0.5 * (f32::from(bytes[6]) + f32::from(bytes[10])) / 255.0,
            0.5 * (f32::from(bytes[5]) + f32::from(bytes[9])) / 255.0,
            0.5 * (f32::from(bytes[4]) + f32::from(bytes[8])) / 255.0,
        ]),
        _ => None,
    }
}

fn decode_scalar_fn(map: &CacheFile, fn_off: usize) -> Option<f32> {
    let sz = u32_at(&map.data, fn_off)? as usize;
    let ptr = u32_at(&map.data, fn_off + 0x0C)?;
    let off = map.offset(ptr)?;
    let bytes = map.data.get(off..off.checked_add(sz)?)?;
    if bytes.len() < 8 {
        return None;
    }
    let val = match bytes[0] {
        1 => f32::from_le_bytes(bytes[4..8].try_into().ok()?),
        3 if bytes.len() >= 12 => {
            let a = f32::from_le_bytes(bytes[4..8].try_into().ok()?);
            let b = f32::from_le_bytes(bytes[8..12].try_into().ok()?);
            0.5 * (a + b)
        }
        0 if bytes.len() >= 12 => f32::from_le_bytes(bytes[8..12].try_into().ok()?),
        _ => return None,
    };
    val.is_finite().then_some(val)
}

/// Extract photometric and cone parameters from a Reach `ligh` tag
/// (`flags +0x00`, `type +0x04`, `radius +0x08`, `near +0x14`, `outer_cone +0x1C`,
/// `inner_cone +0x20`, `far +0x24`, `color_fn +0x48`, `intensity_fn +0x6C`).
pub fn inspect_light(map: &CacheFile, ligh: &TagEntry) -> Option<LightAttachment> {
    let lo = ligh.offset?;
    let flags = u32_at(&map.data, lo).unwrap_or(0);
    let light_type = i16_at(&map.data, lo + 0x04).unwrap_or(0);
    let raw_radius = clean_f32(f32_at(&map.data, lo + 0x08).unwrap_or(5.0), 5.0);
    let near = clean_f32(f32_at(&map.data, lo + 0x14).unwrap_or(0.0), 0.0).max(0.0);
    let outer_cone = clean_f32(f32_at(&map.data, lo + 0x1C).unwrap_or(0.0), 0.0).max(0.0);
    let inner_cone = clean_f32(f32_at(&map.data, lo + 0x20).unwrap_or(0.0), 0.0).max(0.0);
    let far = clean_f32(f32_at(&map.data, lo + 0x24).unwrap_or(0.0), 0.0).max(0.0);
    let radius = if raw_radius > 0.0 {
        raw_radius
    } else if far > 0.0 {
        far
    } else {
        5.0
    };
    let color = decode_color_fn(map, lo + 0x48).unwrap_or([1.0, 1.0, 1.0]);
    let intensity = decode_scalar_fn(map, lo + 0x6C).unwrap_or(1.0).max(0.0);
    if intensity <= 0.0 || color.iter().all(|&c| c <= 0.0) {
        return None;
    }
    Some(LightAttachment {
        tag_path: ligh.name.clone(),
        color,
        intensity,
        radius,
        outer_cone,
        flags,
        light_type,
        near,
        far: if far > 0.0 { far } else { radius },
        inner_cone,
    })
}

fn read_node_poses(map: &CacheFile, mode_datum: u32) -> Vec<([[f32; 3]; 3], [f32; 3])> {
    let Some(mode_off) = map.entry(mode_datum).and_then(|e| e.offset) else {
        return Vec::new();
    };
    let (nc, np) = map.block(mode_off + 0x30, 0x60);
    let mut poses: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::with_capacity(nc);
    for i in 0..nc {
        let o = np + i * 0x60;
        let parent = i16_at(&map.data, o + 4).unwrap_or(-1);
        let t = [
            clean_f32(f32_at(&map.data, o + 12).unwrap_or(0.0), 0.0),
            clean_f32(f32_at(&map.data, o + 16).unwrap_or(0.0), 0.0),
            clean_f32(f32_at(&map.data, o + 20).unwrap_or(0.0), 0.0),
        ];
        let q = [
            clean_f32(f32_at(&map.data, o + 24).unwrap_or(0.0), 0.0),
            clean_f32(f32_at(&map.data, o + 28).unwrap_or(0.0), 0.0),
            clean_f32(f32_at(&map.data, o + 32).unwrap_or(0.0), 0.0),
            clean_f32(f32_at(&map.data, o + 36).unwrap_or(1.0), 1.0),
        ];
        let [x, y, z, w] = crate::h2::door::norm(q);
        let (xx, yy, zz) = (x * x, y * y, z * z);
        let (xy, xz, yz) = (x * y, x * z, y * z);
        let (wx, wy, wz) = (w * x, w * y, w * z);
        let r_local = [
            [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)],
            [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)],
            [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)],
        ];
        let (r_world, t_world) = if parent >= 0 && (parent as usize) < poses.len() {
            let (pr, pt) = poses[parent as usize];
            let rt: [f32; 3] = std::array::from_fn(|r| pr[r][0] * t[0] + pr[r][1] * t[1] + pr[r][2] * t[2]);
            let rm: [[f32; 3]; 3] = std::array::from_fn(|r| {
                std::array::from_fn(|c| pr[r][0] * r_local[0][c] + pr[r][1] * r_local[1][c] + pr[r][2] * r_local[2][c])
            });
            (rm, [pt[0] + rt[0], pt[1] + rt[1], pt[2] + rt[2]])
        } else {
            (r_local, t)
        };
        poses.push((r_world, t_world));
    }
    poses
}

/// Transform marker instances through `node_poses` and placement `scale` into
/// `(offset_wu, local_forward_dir)` pairs.
pub(crate) fn resolve_marker_transforms(
    sockets: &[MarkerInstance],
    node_poses: &[([[f32; 3]; 3], [f32; 3])],
    scale: f32,
) -> Vec<([f32; 3], [f32; 3])> {
    if sockets.is_empty() {
        return vec![([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])];
    }
    sockets
        .iter()
        .map(|m| {
            let local_dir = crate::reach::decorator::rotate_vec(m.rot, [1.0, 0.0, 0.0]);
            if m.node != 255 {
                if let Some(&(r, t)) = node_poses.get(usize::from(m.node)) {
                    let pos = [
                        (r[0][0] * m.pos[0] + r[0][1] * m.pos[1] + r[0][2] * m.pos[2] + t[0]) * scale,
                        (r[1][0] * m.pos[0] + r[1][1] * m.pos[1] + r[1][2] * m.pos[2] + t[1]) * scale,
                        (r[2][0] * m.pos[0] + r[2][1] * m.pos[1] + r[2][2] * m.pos[2] + t[2]) * scale,
                    ];
                    let dir = [
                        r[0][0] * local_dir[0] + r[0][1] * local_dir[1] + r[0][2] * local_dir[2],
                        r[1][0] * local_dir[0] + r[1][1] * local_dir[1] + r[1][2] * local_dir[2],
                        r[2][0] * local_dir[0] + r[2][1] * local_dir[1] + r[2][2] * local_dir[2],
                    ];
                    let dl = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                    let dir = if dl > 1e-6 { dir.map(|v| v / dl) } else { [1.0, 0.0, 0.0] };
                    return (pos, dir);
                }
            }
            ([m.pos[0] * scale, m.pos[1] * scale, m.pos[2] * scale], local_dir)
        })
        .collect()
}

/// Inspect a Reach `hlmt` tag (and optional owning `object` datum for attachments).
pub fn inspect_model(
    map: &CacheFile,
    hlmt_datum: u32,
    object_datum: Option<u32>,
) -> Option<ModelSummary> {
    let hlmt_entry = map.entry(hlmt_datum)?;
    let hlmt_off = hlmt_entry.offset?;

    let mode_entry = follow_tag(map, hlmt_off);
    let node_poses = mode_entry
        .map(|m| read_node_poses(map, m.datum))
        .unwrap_or_default();
    let (regions, marker_groups) = mode_entry
        .map(|m| inspect_mode(map, m.datum))
        .unwrap_or_default();

    let (vc, vp) = map.block(hlmt_off + 0x84, STRIDE_VARIANT);
    let mut variants = Vec::with_capacity(vc);
    for v in 0..vc {
        let vo = vp + v * STRIDE_VARIANT;
        let name = u32_at(&map.data, vo)
            .map(|id| map.string(id).to_string())
            .unwrap_or_default();
        let (vrc, vrp) = map.block(vo + 0x14, STRIDE_VARIANT_REGION);
        let mut vregions = Vec::with_capacity(vrc);
        for r in 0..vrc {
            let ro = vrp + r * STRIDE_VARIANT_REGION;
            let region_name = u32_at(&map.data, ro)
                .map(|id| map.string(id).to_string())
                .unwrap_or_default();
            let (vpc, vpp) = map.block(ro + 0x08, STRIDE_VARIANT_PERM);
            let perms = (0..vpc)
                .filter_map(|p| {
                    u32_at(&map.data, vpp + p * STRIDE_VARIANT_PERM)
                        .map(|id| map.string(id).to_string())
                        .filter(|s| !s.is_empty())
                })
                .collect();
            vregions.push(VariantRegion {
                region_name,
                permutations: perms,
            });
        }
        variants.push(VariantSpec {
            name,
            regions: vregions,
        });
    }

    let (sc, sp) = map.block(hlmt_off + 0xE0, STRIDE_DAMAGE_SECTION);
    let mut damage_states = Vec::with_capacity(sc);
    for s in 0..sc {
        let so = sp + s * STRIDE_DAMAGE_SECTION;
        let section = u32_at(&map.data, so)
            .map(|id| map.string(id).to_string())
            .unwrap_or_default();
        let vitality_pct = clean_f32(f32_at(&map.data, so + 0x08).unwrap_or(0.0), 0.0);
        let (rc, rp) = map.block(so + 0x84, STRIDE_INSTANT_RESPONSE);
        let response_thresholds = (0..rc)
            .filter_map(|r| f32_at(&map.data, rp + r * STRIDE_INSTANT_RESPONSE + 0x08))
            .filter(|v| v.is_finite())
            .collect();
        damage_states.push(DamageStateSpec {
            section,
            vitality_pct,
            response_thresholds,
        });
    }

    let mut attached_sockets = Vec::new();
    if let Some(obj_off) = object_datum.and_then(|d| map.entry(d)?.offset) {
        let (ac, ap) = map.block(obj_off + 0x104, STRIDE_ATTACHMENT);
        let ligh_grp = Group::new(b"ligh");
        for a in 0..ac {
            let ao = ap + a * STRIDE_ATTACHMENT;
            let Some(target) = follow_tag(map, ao) else {
                continue;
            };
            let marker = u32_at(&map.data, ao + 0x10)
                .map(|id| map.string(id).to_string())
                .unwrap_or_default();
            let primary_scale = u32_at(&map.data, ao + 0x18)
                .map(|id| map.string(id).to_string())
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
                tag_path: target.name.clone(),
                marker,
                primary_scale,
                sockets,
                light,
            });
        }
    }

    Some(ModelSummary {
        tag_path: hlmt_entry.name.clone(),
        mode_path: mode_entry.map(|m| m.name.clone()),
        regions,
        marker_groups,
        variants,
        damage_states,
        attached_sockets,
        node_poses,
    })
}
