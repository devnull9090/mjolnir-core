//! Halo: Reach MCC `dctr` decorator sets and BSP cluster scatter extraction (`G3.3`).
//!
//! Verified on live MCC `20_sword_slayer.map`:
//! - `sbsp + 0x274`: `decorator_sets` block (stride `0x10`, `dctr` TagRef @ `0x00`).
//! - `sbsp + 0x138`: `clusters` block (stride `0x8C`), `cluster + 0xDC`:
//!   decorator groups block (stride `0x3C`: `count: u16 @ 0x00`, `set: u8 @ 0x02`,
//!   `buffer: u8 @ 0x03`, `offset: u32 @ 0x04`, `pos_offset: vec3 @ 0x08`,
//!   `radius: f32 @ 0x14`, `pos_scale: vec3 @ 0x18`, `centre: vec3 @ 0x24`,
//!   `variant_ends: block @ 0x30` stride 2).
//! - `sbsp + 0x314`: `render_geometry_api_resource_definition` handle (`u32`).
//! - `dctr` tag: `model` (`mode`) refs at `+0x00`, `+0x10`, `+0x20`, `texture` (`bitm`)
//!   at `+0x50`, `fade_start/end` around `+0x84..+0x98`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ir::PcgScatterHint;
use crate::reach::cache::{u16_at, u32_at, CacheFile};
use crate::reach::{Cache, Group as TagGroup};
use crate::Error;

const STRIDE_CLUSTER: usize = 0x8C;
const STRIDE_DECORATOR_GROUP: usize = 0x3C;
const RECORD_STRIDE: usize = 16;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn vec3_at(data: &[u8], off: usize) -> [f32; 3] {
    [
        f32_at(data, off).unwrap_or(0.0),
        f32_at(data, off + 4).unwrap_or(0.0),
        f32_at(data, off + 8).unwrap_or(0.0),
    ]
}

/// One Reach `dctr` set referenced by a structure BSP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecoratorSet {
    pub index: usize,
    pub tag_path: String,
    pub model: Option<String>,
    pub texture: Option<String>,
    #[serde(default, skip_serializing)]
    pub model_datum: Option<u32>,
    #[serde(default, skip_serializing)]
    pub texture_datum: Option<u32>,
    pub fade_start: f32,
    pub fade_end: f32,
}

/// One cluster decorator group describing packed instance records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecoratorGroup {
    pub cluster: usize,
    pub set: usize,
    pub count: usize,
    pub buffer: usize,
    pub offset: usize,
    pub position_offset: [f32; 3],
    pub radius: f32,
    pub position_scale: [f32; 3],
    pub centre: [f32; 3],
    pub variant_ends: Vec<u16>,
}

/// One decoded Reach decorator placement (`asset`, `pos`, `rot`, `scale`, `tint`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecoratorPlacement {
    pub asset: String,
    pub set: usize,
    pub variant: u8,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: f32,
    pub tint: [f32; 4],
    pub wind: u8,
    pub cluster: usize,
}

impl DecoratorPlacement {
    /// Emit foliage / `PcgScatterHint`-compatible placement JSON.
    pub fn to_json(&self) -> Value {
        json!({
            "asset": self.asset,
            "set": self.set,
            "variant": self.variant,
            "pos": self.pos,
            "rot": self.rot,
            "scale": self.scale,
            "tint": self.tint,
            "wind": self.wind,
            "cluster": self.cluster,
        })
    }
}

/// Read `dctr` sets referenced by `sbsp` (`sbsp + 0x274`).
pub fn sets(map: &CacheFile, sbsp_datum: u32) -> Vec<DecoratorSet> {
    let Some(sbsp_off) = map.entry(sbsp_datum).and_then(|e| e.offset) else {
        return Vec::new();
    };
    let (sc, sp) = map.block(sbsp_off + 0x274, 0x10);
    let mut out = Vec::with_capacity(sc);
    for i in 0..sc {
        let Some((grp, datum)) = map.tagref(sp + i * 0x10) else {
            continue;
        };
        if grp != TagGroup::new(b"dctr") {
            continue;
        }
        let Some(entry) = map.entry(datum) else {
            continue;
        };
        let mut model = None;
        let mut texture = None;
        let mut model_datum = None;
        let mut texture_datum = None;
        let mut fade_start = 0.0f32;
        let mut fade_end = 0.0f32;
        if let Some(doff) = entry.offset {
            for moff in [doff, doff + 0x10, doff + 0x20] {
                if let Some((mg, md)) = map.tagref(moff) {
                    if mg == TagGroup::new(b"mode") {
                        model_datum = Some(md);
                        model = map.entry(md).map(|e| e.name.clone());
                        break;
                    }
                }
            }
            if model_datum.is_none() {
                if let Some((_, md)) = map.tagref(doff) {
                    model_datum = Some(md);
                    model = map.entry(md).map(|e| e.name.clone());
                }
            }
            if let Some((tg, td)) = map.tagref(doff + 0x50) {
                if tg == TagGroup::new(b"bitm") {
                    texture_datum = Some(td);
                    texture = map.entry(td).map(|e| e.name.clone());
                }
            }
            let fs = f32_at(&map.data, doff + 0x84).unwrap_or(0.0);
            let fe = f32_at(&map.data, doff + 0x88).unwrap_or(0.0);
            if fs.is_finite() && fs >= 0.0 {
                fade_start = fs;
            }
            if fe.is_finite() && fe >= 0.0 {
                fade_end = fe;
            }
        }
        out.push(DecoratorSet {
            index: i,
            tag_path: entry.name.clone(),
            model,
            texture,
            model_datum,
            texture_datum,
            fade_start,
            fade_end,
        });
    }
    out
}

/// Read all cluster decorator groups from `sbsp` (`sbsp + 0x138` -> `cluster + 0xDC`).
pub fn groups(map: &CacheFile, sbsp_datum: u32) -> Vec<DecoratorGroup> {
    let Some(sbsp_off) = map.entry(sbsp_datum).and_then(|e| e.offset) else {
        return Vec::new();
    };
    let (cc, cp) = map.block(sbsp_off + 0x138, STRIDE_CLUSTER);
    let mut out = Vec::new();
    for cluster in 0..cc {
        let co = cp + cluster * STRIDE_CLUSTER;
        let (gc, gp) = map.block(co + 0xDC, STRIDE_DECORATOR_GROUP);
        for g in 0..gc {
            let go = gp + g * STRIDE_DECORATOR_GROUP;
            let count = u16_at(&map.data, go).unwrap_or(0) as usize;
            let set = map.data.get(go + 0x02).copied().unwrap_or(0) as usize;
            let buffer = map.data.get(go + 0x03).copied().unwrap_or(0) as usize;
            let offset = u32_at(&map.data, go + 0x04).unwrap_or(0) as usize;
            let (vc, vp) = map.block(go + 0x30, 2);
            let variant_ends = (0..vc)
                .filter_map(|k| u16_at(&map.data, vp + k * 2))
                .collect();
            out.push(DecoratorGroup {
                cluster,
                set,
                count,
                buffer,
                offset,
                position_offset: vec3_at(&map.data, go + 0x08),
                radius: f32_at(&map.data, go + 0x14).unwrap_or(0.0),
                position_scale: vec3_at(&map.data, go + 0x18),
                centre: vec3_at(&map.data, go + 0x24),
                variant_ends,
            });
        }
    }
    out
}

/// Decode one packed 16-byte Reach decorator instance record (`X11Y11Z10` position,
/// `wind` @ `4`, `variant` @ `7`, signed `snorm8` quaternion `(qz, qw, qx, qy)` @ `8..12`).
pub fn decode_record(rec: &[u8; 16], g: &DecoratorGroup, asset: String) -> DecoratorPlacement {
    let packed = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
    let raw = [
        (packed & 0x7FF) as f32 / 2047.0,
        ((packed >> 11) & 0x7FF) as f32 / 2047.0,
        ((packed >> 22) & 0x3FF) as f32 / 1023.0,
    ];
    let pos = std::array::from_fn(|k| g.position_offset[k] + raw[k] * g.position_scale[k]);
    let snorm = |idx: usize| (rec[idx] as i8) as f32 / 127.0;
    let q = [snorm(10), snorm(11), snorm(8), snorm(9)];
    let len2: f32 = q.iter().map(|v| v * v).sum();
    let len = len2.sqrt();
    let rot = if len2 > 1e-12 {
        q.map(|v| v / len)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let tint = [
        rec[12] as f32 / 255.0,
        rec[13] as f32 / 255.0,
        rec[14] as f32 / 255.0,
        rec[15] as f32 / 255.0,
    ];
    DecoratorPlacement {
        asset,
        set: g.set,
        variant: rec[7],
        pos,
        rot,
        scale: if len.is_finite() && len > 0.05 { len.clamp(0.15, 1.5) } else { 1.0 },
        tint,
        wind: rec[4],
        cluster: g.cluster,
    }
}

/// Decode all decorator placements in `sbsp_datum`.
pub fn placements(cache: &mut Cache, sbsp_datum: u32) -> Result<(Vec<DecoratorSet>, Vec<DecoratorPlacement>), Error> {
    let dec_sets = sets(&cache.map, sbsp_datum);
    let dec_groups = groups(&cache.map, sbsp_datum);
    if dec_groups.iter().all(|g| g.count == 0) {
        return Ok((dec_sets, Vec::new()));
    }
    let Some(sbsp_off) = cache.map.entry(sbsp_datum).and_then(|e| e.offset) else {
        return Ok((dec_sets, Vec::new()));
    };
    let Some(handle) = u32_at(&cache.map.data, sbsp_off + 0x314) else {
        return Ok((dec_sets, Vec::new()));
    };
    let res_idx = (handle & 0xFFFF) as usize;
    let owned = cache
        .map
        .resources
        .get(res_idx)
        .is_some_and(|r| r.owner == Some(sbsp_datum));
    if !owned {
        return Ok((dec_sets, Vec::new()));
    }

    let view = cache.resource(res_idx)?;
    let Some(root) = view.root() else {
        return Ok((dec_sets, Vec::new()));
    };
    let cnt = root.u32(0x18) as usize;
    let Some(arr) = root.pointer(0x1C) else {
        return Ok((dec_sets, Vec::new()));
    };

    let mut buffers: Vec<(usize, usize, &[u8])> = Vec::with_capacity(cnt);
    for i in 0..cnt {
        if let Some(def) = arr.at(i * 12).pointer(0) {
            let vcnt = def.u32(0) as usize;
            let stride = usize::try_from(def.i16(6)).unwrap_or(0);
            let data = def.data(8);
            buffers.push((vcnt, stride, data));
        } else {
            buffers.push((0, 0, &[]));
        }
    }

    let mut out = Vec::new();
    for g in &dec_groups {
        if g.count == 0 {
            continue;
        }
        let Some(&(vcnt, stride, data)) = buffers.get(g.buffer) else {
            continue;
        };
        if stride != RECORD_STRIDE || g.offset % RECORD_STRIDE != 0 {
            continue;
        }
        let Some(end) = g.offset.checked_add(g.count * RECORD_STRIDE) else {
            continue;
        };
        if g.offset / RECORD_STRIDE + g.count > vcnt || end > data.len() {
            continue;
        }
        let asset = dec_sets
            .iter()
            .find(|s| s.index == g.set)
            .map(|s| s.tag_path.clone())
            .unwrap_or_else(|| format!("dctr_set_{}", g.set));
        for rec in data[g.offset..end].chunks_exact(RECORD_STRIDE) {
            out.push(decode_record(rec.try_into().unwrap(), g, asset.clone()));
        }
    }

    Ok((dec_sets, out))
}

/// Group Reach decorator placements into [`PcgScatterHint`] entries for UE5 PCG.
pub fn to_pcg_scatter_hints(items: &[DecoratorPlacement]) -> Vec<PcgScatterHint> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in items {
        *counts.entry(p.asset.clone()).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(source_asset, instance_count)| PcgScatterHint {
            source_asset,
            tag_class: "dctr".into(),
            instance_count,
            target_surface: "bsp_terrain".into(),
            provenance_locked: true,
        })
        .collect()
}

/// Rotate vector `v` by quaternion `q = [x, y, z, w]`.
pub(crate) fn rotate_vec(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [qx, qy, qz, qw] = q;
    let tx = 2.0 * (qy * v[2] - qz * v[1]);
    let ty = 2.0 * (qz * v[0] - qx * v[2]);
    let tz = 2.0 * (qx * v[1] - qy * v[0]);
    [
        v[0] + qw * tx + (qy * tz - qz * ty),
        v[1] + qw * ty + (qz * tx - qx * tz),
        v[2] + qw * tz + (qx * ty - qy * tx),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_record_unpacks_x11y11z10_position_and_rotates() {
        let g = DecoratorGroup {
            cluster: 0,
            set: 0,
            count: 1,
            buffer: 0,
            offset: 0,
            position_offset: [10.0, 20.0, 30.0],
            radius: 5.0,
            position_scale: [4.0, 8.0, 2.0],
            centre: [12.0, 24.0, 31.0],
            variant_ends: vec![1],
        };
        let mut rec = [0u8; 16];
        let packed: u32 = 1024 | (2047 << 11) | (512 << 22);
        rec[0..4].copy_from_slice(&packed.to_le_bytes());
        rec[4] = 9;
        rec[7] = 2;
        rec[8..12].copy_from_slice(&[0u8, 127u8, 0u8, 0u8]); // snorm8 (qz=0, qw=+1.0, qx=0, qy=0)
        rec[12..16].copy_from_slice(&[255, 200, 100, 255]);
        let p = decode_record(&rec, &g, "cedar_sprig".into());
        assert!((p.pos[0] - (10.0 + (1024.0 / 2047.0) * 4.0)).abs() < 1e-4);
        assert!((p.pos[1] - 28.0).abs() < 1e-4);
        assert!((p.pos[2] - (30.0 + (512.0 / 1023.0) * 2.0)).abs() < 1e-4);
        assert_eq!(p.wind, 9);
        assert_eq!(p.variant, 2);
        assert!((p.scale - 1.0).abs() < 0.05);
        let z = rotate_vec(p.rot, [0.0, 0.0, 1.0]);
        assert!((z[2] - 1.0).abs() < 1e-2);
    }

    #[test]
    fn optional_live_reach_decorators_stay_within_group_bounds() {
        let p = std::path::Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\haloreach\maps\cex_beaver_creek.map");
        if !p.exists() {
            return;
        }
        let mut cache = Cache::open(p, None).expect("open bvr");
        let sbsp_d = cache.map.first(TagGroup::new(b"sbsp")).unwrap().datum;
        let grps = groups(&cache.map, sbsp_d);
        let (_, decs) = placements(&mut cache, sbsp_d).expect("placements");
        assert!(!decs.is_empty());
        for d in &decs {
            let matches_any = grps.iter().any(|g| {
                if g.cluster != d.cluster || g.set != d.set {
                    return false;
                }
                let lo = |k: usize| g.position_offset[k].min(g.position_offset[k] + g.position_scale[k]);
                let hi = |k: usize| g.position_offset[k].max(g.position_offset[k] + g.position_scale[k]);
                (0..3).all(|k| d.pos[k] >= lo(k) - 1e-3 && d.pos[k] <= hi(k) + 1e-3)
            });
            assert!(matches_any, "decorator {d:?} outside every matching cluster/set group bounds");
            assert!(d.scale >= 0.15 && d.scale <= 1.5, "scale={}", d.scale);
        }
    }
}
