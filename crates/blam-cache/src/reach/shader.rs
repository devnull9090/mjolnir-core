//! MCC Halo: Reach render method (`rmsh`, `rmtr`, `rmw `, `rmgl`, `rmhg`, `rmfl`,
//! `rmd `, `rmcs`) shader and 4-layer terrain parameter extraction.
//!
//! Verified on live Reach maps (`20_sword_slayer.map`):
//! - `+0x00`: `rmdf` TagRef (16 B)
//! - `+0x20`: selected category option indices (`i16` each)
//! - `+0x38`: postprocess block (`rmt2` TagRef @ `+0x00`, textures @ `+0x10` stride `0x18`,
//!   real constants @ `+0x1C` stride `0x10`)
//! - `rmt2`: `+0x48` constant parameter string IDs, `+0x6C` texture parameter string IDs.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::h2::cache::Group;
use crate::reach::cache::{f32_at, u32_at};
use crate::reach::CacheFile;

/// Shader groups sharing Reach's render-method layout.
pub const RENDER_METHOD_GROUPS: [&[u8; 4]; 8] = [
    b"rmsh", b"rmtr", b"rmw ", b"rmgl", b"rmhg", b"rmfl", b"rmd ", b"rmcs",
];

#[derive(Debug, Clone, Serialize)]
pub struct ReachTextureBinding {
    pub parameter: String,
    pub bitmap_datum: u32,
    pub bitmap_path: String,
    pub xform_index: u8,
    pub xform: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachTerrainLayer {
    pub index: usize,
    pub base_map: Option<String>,
    pub detail_map: Option<String>,
    pub bump_map: Option<String>,
    pub detail_bump_map: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReachShaderInfo {
    pub datum: u32,
    pub group: String,
    pub tag_path: String,
    pub definition: Option<String>,
    pub template: Option<String>,
    pub textures: Vec<ReachTextureBinding>,
    pub constants: BTreeMap<String, [f32; 4]>,
    pub terrain_layers: Vec<ReachTerrainLayer>,
}

pub fn is_render_method(group: Group) -> bool {
    RENDER_METHOD_GROUPS.iter().any(|g| group == Group::new(g))
}

/// Parse a Reach render-method shader (`rmsh`, `rmtr`, `rmw `, `rmgl`, `rmhg`, `rmfl`, `rmd `, `rmcs`).
pub fn read_shader(map: &CacheFile, datum: u32) -> Option<ReachShaderInfo> {
    let entry = map.entry(datum)?;
    if !is_render_method(entry.group) {
        return None;
    }
    let root = entry.offset?;

    let definition = map
        .tagref(root)
        .and_then(|(_, d)| map.entry(d))
        .map(|e| e.name.clone());

    let (post_n, post_at) = map.block(root.saturating_add(0x38), 0x84);
    let mut template = None;
    let mut textures = Vec::new();
    let mut constants = BTreeMap::new();

    if post_n > 0 {
        let rmt2_datum = map.tagref(post_at).map(|(_, d)| d);
        let rmt2_entry = rmt2_datum.and_then(|d| map.entry(d));
        template = rmt2_entry.map(|e| e.name.clone());

        let mut tex_names: Vec<String> = Vec::new();
        let mut const_names: Vec<String> = Vec::new();
        if let Some(rmt2_off) = rmt2_entry.and_then(|e| e.offset) {
            let (cn, cat) = map.block(rmt2_off.saturating_add(0x48), 4);
            for i in 0..cn {
                let sid = u32_at(&map.data, cat + i * 4).unwrap_or(0);
                const_names.push(map.string(sid).to_string());
            }
            let (tn, tat) = map.block(rmt2_off.saturating_add(0x6C), 4);
            for i in 0..tn {
                let sid = u32_at(&map.data, tat + i * 4).unwrap_or(0);
                tex_names.push(map.string(sid).to_string());
            }
        }

        // Read float4 real constants (`post + 0x1C`, stride 16).
        let (rn, rat) = map.block(post_at.saturating_add(0x1C), 16);
        let mut raw_consts = Vec::with_capacity(rn);
        for i in 0..rn {
            let o = rat + i * 16;
            let v = [
                clean_f(f32_at(&map.data, o).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 4).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 8).unwrap_or(0.0)),
                clean_f(f32_at(&map.data, o + 12).unwrap_or(0.0)),
            ];
            raw_consts.push(v);
            let cname = const_names
                .get(i)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("const_{i}"));
            constants.insert(cname, v);
        }

        // Read texture bindings (`post + 0x10`, stride `0x18`: bitm TagRef @ +0x00, xform_index u8 @ +0x15).
        let (bn, bat) = map.block(post_at.saturating_add(0x10), 0x18);
        for i in 0..bn {
            let o = bat + i * 0x18;
            let Some((_, b_datum)) = map.tagref(o) else {
                continue;
            };
            let b_path = map
                .entry(b_datum)
                .map(|e| e.name.clone())
                .unwrap_or_default();
            let xform_index = map.data.get(o + 0x15).copied().unwrap_or(u8::MAX);
            let xform = raw_consts
                .get(usize::from(xform_index))
                .copied()
                .unwrap_or([1.0, 1.0, 0.0, 0.0]);
            let param = tex_names
                .get(i)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("tex_{i}"));
            textures.push(ReachTextureBinding {
                parameter: param,
                bitmap_datum: b_datum,
                bitmap_path: b_path,
                xform_index,
                xform,
            });
        }
    }

    // For `rmtr` terrain shaders, collect the 4 blended layers (including per-layer bump & detail_bump).
    let mut terrain_layers = Vec::new();
    if entry.group == Group::new(b"rmtr") {
        let find_tex = |name: &str| {
            textures
                .iter()
                .find(|t| t.parameter == name && !t.bitmap_path.is_empty())
                .map(|t| t.bitmap_path.clone())
        };
        for layer_idx in 0..4 {
            let base_map = find_tex(&format!("base_map_m_{layer_idx}"));
            let detail_map = find_tex(&format!("detail_map_m_{layer_idx}"));
            let bump_map = find_tex(&format!("bump_map_m_{layer_idx}"));
            let detail_bump_map = find_tex(&format!("detail_bump_m_{layer_idx}"))
                .or_else(|| find_tex(&format!("bump_detail_map_m_{layer_idx}")));
            if base_map.is_some() || detail_map.is_some() || bump_map.is_some() || detail_bump_map.is_some() {
                terrain_layers.push(ReachTerrainLayer {
                    index: layer_idx,
                    base_map,
                    detail_map,
                    bump_map,
                    detail_bump_map,
                });
            }
        }
    }

    Some(ReachShaderInfo {
        datum,
        group: entry.group.name(),
        tag_path: entry.name.clone(),
        definition,
        template,
        textures,
        constants,
        terrain_layers,
    })
}

fn clean_f(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
