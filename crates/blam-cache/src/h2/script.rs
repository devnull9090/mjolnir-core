//! Halo 2 MCC scenario `.hsc` script extraction.
//!
//! Verified on live MCC Halo 2 maps (`zanzibar.map`, `turf.map`, `lockout.map`):
//! - `scnr + 0x048`: `object_names` (stride `0x24`, `char[32]` name).
//! - `scnr + 0x1a8`: `script_syntax_data` (`tag_data`: `u32 size`, `u32 addr`;
//!   or `scnr + 0x238`: `hs_syntax_datums` block stride `0x14`).
//! - `scnr + 0x1b0`: `script_string_data` (`tag_data`: `u32 size`, `u32 addr`).
//! - `scnr + 0x1b8`: `scripts` (stride `0x28`: `char[32] name`, `u16 type @ +0x20`,
//!   `i16 return_type @ +0x22`, `u32 root_expr @ +0x24`).
//! - `scnr + 0x1c0`: `globals` (stride `0x28`: `char[32] name`, `u16 type @ +0x20`,
//!   `u32 init_expr @ +0x24`).
//! - `scnr + 0x1d0`: `source_files` (stride `0x44`: `char[32] name`, `tag_data source @ +0x20`).

pub use crate::h1::script::{
    ExtractedGlobal, ExtractedScriptDump, ExtractedScriptEntry, ExtractedSourceFile,
};

use crate::h1::script::{
    build_script_dump, cstr_lossy, RawGlobal, RawScript, RawSyntaxNode,
};
use crate::h2::cache::CacheFile;
use crate::h2::Cache;

/// Halo 2 HS value type names (`0..=55`).
pub const H2_VALUE_TYPES: [&str; 56] = [
    "unparsed",
    "special_form",
    "function_name",
    "passthrough",
    "void",
    "boolean",
    "real",
    "short",
    "long",
    "string",
    "script",
    "string_id",
    "unit_seat_mapping",
    "trigger_volume",
    "cutscene_flag",
    "cutscene_camera_point",
    "cutscene_title",
    "cutscene_recording",
    "device_group",
    "ai",
    "ai_command_list",
    "ai_command_script",
    "ai_behavior",
    "ai_orders",
    "starting_profile",
    "conversation",
    "structure_bsp",
    "navpoint",
    "point_reference",
    "style",
    "hud_message",
    "object_list",
    "sound",
    "effect",
    "damage",
    "looping_sound",
    "animation_graph",
    "damage_effect",
    "object_definition",
    "bitmap",
    "shader",
    "render_model",
    "structure_definition",
    "lightmap_definition",
    "game_difficulty",
    "team",
    "actor_type",
    "hud_corner",
    "model_state",
    "network_event",
    "object",
    "unit",
    "vehicle",
    "weapon",
    "device",
    "scenery",
];

pub fn h2_type_name(ty: u16) -> &'static str {
    H2_VALUE_TYPES.get(ty as usize).copied().unwrap_or("void")
}

pub(crate) fn slice_at(file: &CacheFile, at: usize, len: usize) -> Option<&[u8]> {
    let end = at.checked_add(len)?;
    file.data.get(at..end)
}

pub(crate) fn u16_checked(file: &CacheFile, at: usize) -> Option<u16> {
    let s = slice_at(file, at, 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn i16_checked(file: &CacheFile, at: usize) -> Option<i16> {
    u16_checked(file, at).map(|v| v as i16)
}

pub(crate) fn u32_checked(file: &CacheFile, at: usize) -> Option<u32> {
    let s = slice_at(file, at, 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn f32_checked(file: &CacheFile, at: usize) -> Option<f32> {
    u32_checked(file, at).map(f32::from_bits)
}

pub(crate) fn block_checked(
    file: &CacheFile,
    field_at: usize,
    stride: usize,
) -> Option<(usize, usize)> {
    if stride == 0 {
        return None;
    }
    let count = u32_checked(file, field_at)? as usize;
    if count == 0 {
        return Some((0, 0));
    }
    let addr = u32_checked(file, field_at + 4)?;
    let off = file.offset(addr)?;
    let bytes = count.checked_mul(stride)?;
    let end = off.checked_add(bytes)?;
    (end <= file.data.len()).then_some((count, off))
}

fn data_checked<'a>(file: &'a CacheFile, field_at: usize) -> &'a [u8] {
    let Some(size) = u32_checked(file, field_at).map(|v| v as usize) else {
        return &[];
    };
    if size == 0 {
        return &[];
    }
    let Some(addr) = u32_checked(file, field_at + 4) else {
        return &[];
    };
    let Some(off) = file.offset(addr) else {
        return &[];
    };
    slice_at(file, off, size).unwrap_or(&[])
}

/// Extract Halo 2 scenario scripts, globals, syntax nodes, source files, and object names.
pub fn extract(cache: &Cache) -> Option<ExtractedScriptDump> {
    let scnr = cache.scenario().ok()?;
    let file = scnr.file;
    let base = scnr.root.at;

    let object_names = match block_checked(file, base + 0x048, 0x24) {
        Some((n, off)) => (0..n)
            .filter_map(|i| slice_at(file, off + i * 0x24, 32).map(cstr_lossy))
            .collect(),
        None => Vec::new(),
    };

    let strings = data_checked(file, base + 0x1b0);

    let mut nodes = Vec::new();
    if let Some((n, off)) = block_checked(file, base + 0x238, 0x14) {
        nodes.reserve(n);
        for i in 0..n {
            let e = off + i * 0x14;
            let Some(s) = slice_at(file, e, 0x14) else {
                break;
            };
            nodes.push(RawSyntaxNode {
                salt: u16::from_le_bytes([s[0], s[1]]),
                value_type: u16::from_le_bytes([s[4], s[5]]),
                flags: u16::from_le_bytes([s[6], s[7]]),
                next: u32::from_le_bytes([s[8], s[9], s[10], s[11]]),
                source_offset: u32::from_le_bytes([s[12], s[13], s[14], s[15]]),
                value: u32::from_le_bytes([s[16], s[17], s[18], s[19]]),
            });
        }
    }

    let raw_scripts = match block_checked(file, base + 0x1b8, 0x28) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x28;
                let s = slice_at(file, e, 0x28)?;
                Some(RawScript {
                    name: cstr_lossy(&s[0..32]),
                    script_type: u16::from_le_bytes([s[0x20], s[0x21]]),
                    return_type: i16::from_le_bytes([s[0x22], s[0x23]]),
                    root_expr: u32::from_le_bytes([s[0x24], s[0x25], s[0x26], s[0x27]]),
                    params: Vec::new(),
                })
            })
            .collect(),
        None => Vec::new(),
    };

    let raw_globals = match block_checked(file, base + 0x1c0, 0x28) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x28;
                let g = slice_at(file, e, 0x28)?;
                Some(RawGlobal {
                    name: cstr_lossy(&g[0..32]),
                    value_type: u16::from_le_bytes([g[0x20], g[0x21]]),
                    init_expr: u32::from_le_bytes([g[0x24], g[0x25], g[0x26], g[0x27]]),
                })
            })
            .collect(),
        None => Vec::new(),
    };

    let source_files = match block_checked(file, base + 0x1d0, 0x44) {
        Some((n, off)) => (0..n)
            .filter_map(|i| {
                let e = off + i * 0x44;
                let s = slice_at(file, e, 32)?;
                let src = data_checked(file, e + 0x20);
                let flags = u32_checked(file, e + 0x40).unwrap_or(0);
                Some(ExtractedSourceFile {
                    name: cstr_lossy(s),
                    source: cstr_lossy(src),
                    flags,
                })
            })
            .collect(),
        None => Vec::new(),
    };

    Some(build_script_dump(
        "halo2_mcc",
        &cache.map.header.name,
        object_names,
        source_files,
        &raw_globals,
        &raw_scripts,
        &nodes,
        strings,
        &|ty| h2_type_name(ty).to_string(),
        &|ty| (32..=43).contains(&ty),
    ))
}
