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
        let mut fade_start = 0.0f32;
        let mut fade_end = 0.0f32;
        if let Some(doff) = entry.offset {
            model = map
                .tagref(doff)
                .and_then(|(_, md)| map.entry(md).map(|e| e.name.clone()));
            texture = map
                .tagref(doff + 0x50)
                .and_then(|(tg, td)| (tg == TagGroup::new(b"bitm")).then(|| map.entry(td).map(|e| e.name.clone())).flatten());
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

/// Decode one packed 16-byte Reach decorator instance record.
pub fn decode_record(rec: &[u8; 16], g: &DecoratorGroup, asset: String) -> DecoratorPlacement {
    let raw = |k: usize| u16::from_le_bytes([rec[k * 2], rec[k * 2 + 1]]) as f32;
    let pos = std::array::from_fn(|k| g.position_offset[k] + raw(k) * g.position_scale[k]);
    let q: [f32; 4] = std::array::from_fn(|k| rec[8 + k] as f32 / 255.0 * 2.0 - 1.0);
    let len2: f32 = q.iter().map(|v| v * v).sum();
    let rot = if len2 > 1e-12 {
        q.map(|v| v / len2.sqrt())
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
        scale: if len2.is_finite() && len2 > 0.0 { len2 } else { 1.0 },
        tint,
        wind: rec[6],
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
