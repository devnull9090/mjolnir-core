//! Gen 4 (Halo 4 MCC / Halo 2: Anniversary MP) `dctr` decorator sets and BSP
//! cluster scatter extraction (`G3.3`).
//!
//! Verified on live MCC `z11_valhalla.map` & `ca_ascension.map`:
//! - `sbsp + 0x2AC`: `decorator_sets` block (stride `0x10`, `dctr` TagRef @ `0x00`).
//! - `sbsp + 0x154`: `clusters` block (stride `0x80`), `cluster + 0x44`:
//!   decorator groups block (stride `0x3C`: `count: u16 @ 0x00`, `set: u8 @ 0x02`,
//!   `buffer: u8 @ 0x03`, `offset: u32 @ 0x04`, `pos_offset: vec3 @ 0x08`,
//!   `radius: f32 @ 0x14`, `pos_scale: vec3 @ 0x18`, `centre: vec3 @ 0x24`,
//!   `variant_ends: block @ 0x30` stride 2).
//! - `sbsp + 0x34C`: `render_geometry_api_resource_definition` handle (`u32`).
//! - `dctr` tag: `model` (`mode`) refs at `+0x00`, `+0x10`, `+0x20`, `texture` (`bitm`)
//!   at `+0x50`, `fade_start/end` around `+0x84..+0x98`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h4::cache::{u16_at, u32_at, CacheFile, TagEntry};
use crate::h4::{Area, Cache, Group as TagGroup};
use crate::ir::PcgScatterHint;
use crate::Error;

const STRIDE_CLUSTER: usize = 0x80;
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

fn tag_label(entry: &TagEntry) -> String {
    if entry.name.is_empty() {
        format!("{}_{:#010x}", entry.group.name().trim(), entry.datum)
    } else {
        entry.name.clone()
    }
}

/// One Gen 4 `dctr` set referenced by a structure BSP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecoratorSet {
    pub index: usize,
    pub tag_path: String,
    pub model: Option<String>,
    pub model_datum: Option<u32>,
    pub texture: Option<String>,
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

/// One decoded Gen 4 decorator placement (`asset`, `pos`, `rot`, `scale`, `tint`).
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

/// Read `dctr` sets referenced by Gen 4 `sbsp` (`sbsp + 0x2AC`).
pub fn sets(map: &CacheFile, sbsp_datum: u32) -> Vec<DecoratorSet> {
    let Some(sbsp_off) = map.tag_offset(sbsp_datum) else {
        return Vec::new();
    };
    let Some((sc, sp)) = map.block_checked(sbsp_off + 0x2AC, 0x10) else {
        return Vec::new();
    };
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
        let mut model_datum = None;
        let mut texture = None;
        let mut texture_datum = None;
        let mut fade_start = 0.0f32;
        let mut fade_end = 0.0f32;
        if let Some(doff) = entry.offset {
            for moff in [doff, doff + 0x10, doff + 0x20] {
                if let Some((mg, md)) = map.tagref(moff) {
                    if mg == TagGroup::new(b"mode") {
                        model_datum = Some(md);
                        model = map.entry(md).map(tag_label);
                        break;
                    }
                }
            }
            if model_datum.is_none() {
                if let Some((_, md)) = map.tagref(doff) {
                    if let Some(me) = map.entry(md) {
                        model_datum = Some(md);
                        model = Some(tag_label(me));
                    }
                }
            }
            if let Some((tg, td)) = map.tagref(doff + 0x50) {
                if tg == TagGroup::new(b"bitm") {
                    texture_datum = Some(td);
                    texture = map.entry(td).map(tag_label);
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
            tag_path: tag_label(entry),
            model,
            model_datum,
            texture,
            texture_datum,
            fade_start,
            fade_end,
        });
    }
    out
}

/// Read all cluster decorator groups from Gen 4 `sbsp` (`sbsp + 0x154` -> `cluster + 0x44`).
pub fn groups(map: &CacheFile, sbsp_datum: u32) -> Vec<DecoratorGroup> {
    let Some(sbsp_off) = map.tag_offset(sbsp_datum) else {
        return Vec::new();
    };
    let Some((cc, cp)) = map.block_checked(sbsp_off + 0x154, STRIDE_CLUSTER) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for cluster in 0..cc {
        let co = cp + cluster * STRIDE_CLUSTER;
        let Some((gc, gp)) = map.block_checked(co + 0x44, STRIDE_DECORATOR_GROUP) else {
            continue;
        };
        for g in 0..gc {
            let go = gp + g * STRIDE_DECORATOR_GROUP;
            let count = u16_at(&map.data, go).unwrap_or(0) as usize;
            let set = map.data.get(go + 0x02).copied().unwrap_or(0) as usize;
            let buffer = map.data.get(go + 0x03).copied().unwrap_or(0) as usize;
            let offset = u32_at(&map.data, go + 0x04).unwrap_or(0) as usize;
            let variant_ends = map
                .block_checked(go + 0x30, 2)
                .map(|(vc, vp)| (0..vc).filter_map(|k| u16_at(&map.data, vp + k * 2)).collect())
                .unwrap_or_default();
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

/// Rotate vector `v` by unit quaternion `q = [x, y, z, w]`.
pub fn rotate_vec(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [qx, qy, qz, qw] = q;
    let t = [
        2.0 * (qy * v[2] - qz * v[1]),
        2.0 * (qz * v[0] - qx * v[2]),
        2.0 * (qx * v[1] - qy * v[0]),
    ];
    [
        v[0] + qw * t[0] + qy * t[2] - qz * t[1],
        v[1] + qw * t[1] + qz * t[0] - qx * t[2],
        v[2] + qw * t[2] + qx * t[1] - qy * t[0],
    ]
}

/// Decode one packed 16-byte Gen 4 decorator instance record.
///
/// Bytes `0..4` hold a little-endian packed `X11Y11Z10` position inside the
/// cluster group's `[position_offset, position_offset + position_scale]` box
/// (with `wind` at byte `4`, `variant` at byte `7`, and signed `snorm8`
/// quaternion components `(qz, qw, qx, qy)` scaled by instance scale at `8..12`).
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

/// Decode all decorator placements in Gen 4 `sbsp_datum`.
pub fn placements(
    cache: &mut Cache,
    sbsp_datum: u32,
) -> Result<(Vec<DecoratorSet>, Vec<DecoratorPlacement>), Error> {
    let dec_sets = sets(&cache.map, sbsp_datum);
    let dec_groups = groups(&cache.map, sbsp_datum);
    if dec_groups.iter().all(|g| g.count == 0) {
        return Ok((dec_sets, Vec::new()));
    }
    let Some(sbsp_off) = cache.map.tag_offset(sbsp_datum) else {
        return Ok((dec_sets, Vec::new()));
    };
    let Some(handle) = u32_at(&cache.map.data, sbsp_off + 0x34C) else {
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

    let mut vb_metas: Vec<Option<(usize, usize, usize)>> = Vec::new();
    {
        let meta = cache.resource_meta(res_idx)?;
        let Some(ro) = meta.root_offset() else {
            return Ok((dec_sets, Vec::new()));
        };
        if let Some(arr) = meta.fixup_at(ro + 0x1C).filter(|l| l.area == Area::Control) {
            let max_cnt = meta.control.len().saturating_sub(arr.offset) / 12;
            let cnt = (meta.u32(ro + 0x18).unwrap_or(0) as usize).min(max_cnt);
            vb_metas.reserve(cnt);
            for i in 0..cnt {
                let item = arr
                    .offset
                    .checked_add(i * 12)
                    .and_then(|o| meta.fixup_at(o))
                    .filter(|l| l.area == Area::Control)
                    .and_then(|def| {
                        let vcnt = meta.u32(def.offset)? as usize;
                        let stride = usize::try_from(meta.u16(def.offset + 6)? as i16).ok()?;
                        Some((vcnt, stride, def.offset + 8))
                    });
                vb_metas.push(item);
            }
        }
    }

    let mut vb_cache: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut out = Vec::new();
    for g in &dec_groups {
        if g.count == 0 {
            continue;
        }
        let Some(Some((vcnt, stride, data_ref_off))) = vb_metas.get(g.buffer).copied() else {
            continue;
        };
        if stride != RECORD_STRIDE || g.offset % RECORD_STRIDE != 0 || g.offset / RECORD_STRIDE + g.count > vcnt {
            continue;
        }
        if !vb_cache.contains_key(&g.buffer) {
            if let Ok(Some(bytes)) = cache.read_resource_data(res_idx, data_ref_off) {
                vb_cache.insert(g.buffer, bytes);
            }
        }
        let Some(data) = vb_cache.get(&g.buffer) else {
            continue;
        };
        let Some(end) = g.offset.checked_add(g.count * RECORD_STRIDE) else {
            continue;
        };
        if end > data.len() {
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

/// Group Gen 4 decorator placements into [`PcgScatterHint`] entries for UE5 PCG.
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
        let p = decode_record(&rec, &g, "valhalla_pine_far".into());
        assert!((p.pos[0] - (10.0 + (1024.0 / 2047.0) * 4.0)).abs() < 1e-4, "pos[0]={}", p.pos[0]);
        assert!((p.pos[1] - 28.0).abs() < 1e-4, "pos[1]={}", p.pos[1]);
        assert!((p.pos[2] - (30.0 + (512.0 / 1023.0) * 2.0)).abs() < 1e-4, "pos[2]={}", p.pos[2]);
        assert_eq!(p.wind, 9);
        assert_eq!(p.variant, 2);
        assert!((p.scale - 1.0).abs() < 0.05, "scale={}", p.scale);
        let z = rotate_vec(p.rot, [0.0, 0.0, 1.0]);
        assert!((z[2] - 1.0).abs() < 1e-2);
    }
}
