//! Gen 4 unified material (`mat `), material shader (`mats`), and lightmap
//! atlas (`rmla`) inspector shared by Halo 4 MCC and H2A MP (`groundhog`).
//!
//! Gen 4 replaces Halo 3 / Reach's per-surface `rmsh`/`rmtr`/`rmw ` classes with
//! unified `mat ` tags referencing a `mats` shader at `+0x00` and a postprocess
//! block at `+0x1C` (`+0x00` texture bindings stride `0x18` with `bitm` tagref
//! at `+0x00`, `+0x0C` float4 constants, `+0x18` int/bool constants).

use std::collections::{BTreeSet, HashSet};

use crate::h2::Group;

use super::cache::{f32_at, CacheFile};

/// Per-material cap on texture bindings so crafted blocks cannot explode memory.
const MAX_MATERIAL_TEXTURES: usize = 128;

/// Per-material cap on float4 constants.
const MAX_MATERIAL_FLOAT_CONSTANTS: usize = 256;

/// Aggregate cap on texture + constant entries scanned across `inspect_materials`.
const MAX_TOTAL_MATERIAL_ENTRIES: usize = 200_000;

/// One `bitm` texture binding inside a Gen 4 `mat ` postprocess block.
#[derive(Debug, Clone)]
pub struct MaterialTexture {
    pub bitmap_datum: u32,
    pub bitmap_path: String,
}

/// Parsed summary of a single Gen 4 `mat ` tag.
#[derive(Debug, Clone)]
pub struct MaterialInfo {
    pub datum: u32,
    pub path: String,
    pub material_shader: Option<String>,
    pub textures: Vec<MaterialTexture>,
    pub float_constants: Vec<[f32; 4]>,
    pub int_constant_count: usize,
}

/// Aggregate material inventory across a Gen 4 cache.
#[derive(Debug, Clone, Default)]
pub struct MaterialInventory {
    pub mat_count: usize,
    pub mats_count: usize,
    pub rmla_count: usize,
    pub unique_shaders_referenced: usize,
    pub total_texture_bindings: usize,
}

/// Parse one Gen 4 `mat ` tag by datum.
pub fn parse_material(map: &CacheFile, datum: u32) -> Option<MaterialInfo> {
    let entry = map.entry(datum)?;
    if entry.group != Group::new(b"mat ") {
        return None;
    }
    let root = entry.offset?;
    let material_shader = map
        .tagref(root)
        .filter(|&(g, _)| g == Group::new(b"mats"))
        .map(|(_, d)| map.tag_name(d).to_string())
        .filter(|s| !s.is_empty());

    let mut textures = Vec::new();
    let mut float_constants = Vec::new();
    let mut int_constant_count = 0usize;

    if let Some((post_cnt, post_off)) = map.block_checked(root + 0x1C, 0x24) {
        if post_cnt > 0 {
            if let Some((tex_cnt, tex_off)) = map.block_checked(post_off, 0x18) {
                let capped = tex_cnt.min(MAX_MATERIAL_TEXTURES);
                textures.reserve(capped);
                for i in 0..capped {
                    if let Some((grp, bd)) = map.tagref(tex_off + i * 0x18) {
                        if grp == Group::new(b"bitm") {
                            textures.push(MaterialTexture {
                                bitmap_datum: bd,
                                bitmap_path: map.tag_name(bd).to_string(),
                            });
                        }
                    }
                }
            }
            if let Some((fc_cnt, fc_off)) = map.block_checked(post_off + 0x0C, 0x10) {
                let capped = fc_cnt.min(MAX_MATERIAL_FLOAT_CONSTANTS);
                float_constants.reserve(capped);
                for i in 0..capped {
                    let e = fc_off + i * 0x10;
                    float_constants.push([
                        f32_at(&map.data, e).unwrap_or(0.0),
                        f32_at(&map.data, e + 4).unwrap_or(0.0),
                        f32_at(&map.data, e + 8).unwrap_or(0.0),
                        f32_at(&map.data, e + 12).unwrap_or(0.0),
                    ]);
                }
            }
            if let Some((ic_cnt, _)) = map.block_checked(post_off + 0x18, 4) {
                int_constant_count = ic_cnt;
            }
        }
    }

    Some(MaterialInfo {
        datum,
        path: entry.name.clone(),
        material_shader,
        textures,
        float_constants,
        int_constant_count,
    })
}

/// Summarize all `mat `, `mats`, and `rmla` tags in `map`.
///
/// Deduplicates aliased `mat ` root offsets and enforces an aggregate scan cap
/// so crafted caches with aliased tag blocks cannot cause quadratic CPU/memory churn.
pub fn inspect_materials(map: &CacheFile) -> MaterialInventory {
    let mut inv = MaterialInventory {
        mat_count: map.tags_of(Group::new(b"mat ")).count(),
        mats_count: map.tags_of(Group::new(b"mats")).count(),
        rmla_count: map.tags_of(Group::new(b"rmla")).count(),
        ..Default::default()
    };
    let mut shaders = BTreeSet::new();
    let mut seen_roots = HashSet::new();
    let mut seen_posts = HashSet::new();
    let mut scanned_entries = 0usize;

    for t in map.tags_of(Group::new(b"mat ")) {
        let Some(root) = t.offset else { continue };
        if !seen_roots.insert(root) {
            continue;
        }
        if let Some((grp, d)) = map.tagref(root) {
            if grp == Group::new(b"mats") {
                let s = map.tag_name(d);
                if !s.is_empty() {
                    shaders.insert(s.to_string());
                }
            }
        }
        if let Some((post_cnt, post_off)) = map.block_checked(root + 0x1C, 0x24) {
            if post_cnt > 0 && seen_posts.insert(post_off) {
                if let Some((tex_cnt, tex_off)) = map.block_checked(post_off, 0x18) {
                    let capped = tex_cnt.min(MAX_MATERIAL_TEXTURES);
                    let remaining = MAX_TOTAL_MATERIAL_ENTRIES.saturating_sub(scanned_entries);
                    let take = capped.min(remaining);
                    for i in 0..take {
                        if let Some((grp, _)) = map.tagref(tex_off + i * 0x18) {
                            if grp == Group::new(b"bitm") {
                                inv.total_texture_bindings =
                                    inv.total_texture_bindings.saturating_add(1);
                            }
                        }
                    }
                    scanned_entries = scanned_entries.saturating_add(take);
                    if scanned_entries >= MAX_TOTAL_MATERIAL_ENTRIES {
                        break;
                    }
                }
            }
        }
    }
    inv.unique_shaders_referenced = shaders.len();
    inv
}
