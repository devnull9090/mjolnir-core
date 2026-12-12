//! Gen 4 (Halo 4 MCC and Halo 2: Anniversary MP `groundhog`) split
//! `hsdt` / `hscn` `.hsc` script extraction.
//!
//! Verified on live MCC Halo 4 (`z11_valhalla.map`) and H2A (`ca_lockout.map`):
//! - `hsdt + 0x00`: `source_files` (stride `0x38`: `char[32] name @ +0x00`,
//!   `tag_data source @ +0x20`, `u32 flags @ +0x34`).
//! - `hsdt + 0x0C`: `scripts` (stride `0x20`: `u32 name_sid @ +0x00`,
//!   `u16 type @ +0x04`, `i16 return_type @ +0x08`, `u32 root_expr @ +0x0C`,
//!   `params block @ +0x14` stride `0x24`).
//! - `hsdt + 0x18`: `globals` (stride `0x0C`: `u32 name_sid @ +0x00`,
//!   `u16 value_type @ +0x04`, `u32 init_expr @ +0x08`).
//! - `hsdt + 0x48`: `hs_syntax_datums` (stride `0x1C`: `u16 salt @ +0x00`,
//!   `u32 next @ +0x04`, `u32 value @ +0x08`, `u32 source_offset @ +0x0C`,
//!   `u16 value_type @ +0x10`, `u16 flags @ +0x14`).
//! - `hsdt + 0x54`: `script_string_data` (`data_ref`).

pub use crate::h1::script::{
    ExtractedGlobal, ExtractedScriptDump, ExtractedScriptEntry, ExtractedSourceFile,
};

use std::collections::BTreeSet;

use crate::detect::Game;
use crate::h1::script::{
    build_script_dump, cstr_lossy, RawGlobal, RawScript, RawSyntaxNode,
};
use crate::h2::Group;
use crate::h4::cache::{i16_at, u16_at, u32_at, CacheFile};
use crate::h4::scenario::extract_object_names;
use crate::reach::script::reach_type_name;

/// Extract Gen 4 (`Halo 4` or `H2A MP`) scripts, globals, source files, syntax
/// node counts, object names, and decompiled S-expressions across all `hsdt` containers.
pub fn extract(map: &CacheFile) -> Option<ExtractedScriptDump> {
    let has_scnr = map.singleton(Group::new(b"scnr")).is_some();
    let has_hsdt = map.tags_of(Group::new(b"hsdt")).next().is_some();
    if !has_scnr && !has_hsdt {
        return None;
    }

    let engine = match map.game {
        Game::Halo2Anniversary => "halo2a_mcc",
        _ => "halo4_mcc",
    };

    let object_names = extract_object_names(map);
    let mut source_files = Vec::new();
    let mut globals = Vec::new();
    let mut scripts = Vec::new();
    let mut opcodes_used = BTreeSet::new();
    let mut hsc_source = String::new();
    let mut syntax_node_count = 0usize;

    for hsdt in map.tags_of(Group::new(b"hsdt")) {
        let Some(ho) = hsdt.offset else { continue };

        let mut local_sources = Vec::new();
        if let Some((sf_cnt, sf_at)) = map.block_checked(ho, 0x38) {
            for i in 0..sf_cnt {
                let e = sf_at + i * 0x38;
                let Some(name) = map.slice(e, 32).map(cstr_lossy) else {
                    break;
                };
                let source = match map.data_ref(e + 0x20) {
                    Some((sz, off)) if sz > 0 => map.slice(off, sz).map(cstr_lossy).unwrap_or_default(),
                    _ => String::new(),
                };
                let flags = u32_at(&map.data, e + 0x34).unwrap_or(0);
                local_sources.push(ExtractedSourceFile {
                    name,
                    source,
                    flags,
                });
            }
        }

        let strings = match map.data_ref(ho + 0x54) {
            Some((sz, off)) if sz > 0 => map.slice(off, sz).unwrap_or(&[]),
            _ => &[],
        };

        let mut nodes = Vec::new();
        if let Some((syn_cnt, syn_at)) = map.block_checked(ho + 0x48, 0x1C) {
            nodes.reserve(syn_cnt);
            for i in 0..syn_cnt {
                let e = syn_at + i * 0x1C;
                let Some(s) = map.slice(e, 0x1C) else {
                    break;
                };
                nodes.push(RawSyntaxNode {
                    salt: u16::from_le_bytes([s[0], s[1]]),
                    next: u32::from_le_bytes([s[4], s[5], s[6], s[7]]),
                    value: u32::from_le_bytes([s[8], s[9], s[10], s[11]]),
                    source_offset: u32::from_le_bytes([s[12], s[13], s[14], s[15]]),
                    value_type: u16::from_le_bytes([s[16], s[17]]),
                    flags: u16::from_le_bytes([s[20], s[21]]),
                });
            }
        }
        syntax_node_count = syntax_node_count.saturating_add(nodes.len());

        let mut raw_scripts = Vec::new();
        if let Some((sc_cnt, sc_at)) = map.block_checked(ho + 0x0C, 0x20) {
            raw_scripts.reserve(sc_cnt);
            for i in 0..sc_cnt {
                let e = sc_at + i * 0x20;
                let name = u32_at(&map.data, e)
                    .and_then(|sid| map.string_id(sid))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("script_{i}"));
                let script_type = u16_at(&map.data, e + 0x04).unwrap_or(3);
                let return_type = i16_at(&map.data, e + 0x08).unwrap_or(4);
                let root_expr = u32_at(&map.data, e + 0x0C).unwrap_or(u32::MAX);
                let mut params = Vec::new();
                if let Some((p_cnt, p_at)) = map.block_checked(e + 0x14, 0x24) {
                    params.reserve(p_cnt);
                    for pi in 0..p_cnt {
                        let pe = p_at + pi * 0x24;
                        let Some(pname) = map.slice(pe, 32).map(cstr_lossy) else {
                            break;
                        };
                        let pty = u16_at(&map.data, pe + 0x20).unwrap_or(4);
                        params.push((pty, pname));
                    }
                }
                raw_scripts.push(RawScript {
                    name,
                    script_type,
                    return_type,
                    root_expr,
                    params,
                });
            }
        }

        let mut raw_globals = Vec::new();
        if let Some((gl_cnt, gl_at)) = map.block_checked(ho + 0x18, 0x0C) {
            raw_globals.reserve(gl_cnt);
            for i in 0..gl_cnt {
                let e = gl_at + i * 0x0C;
                let name = u32_at(&map.data, e)
                    .and_then(|sid| map.string_id(sid))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("global_{i}"));
                let value_type = u16_at(&map.data, e + 0x04).unwrap_or(4);
                let init_expr = u32_at(&map.data, e + 0x08).unwrap_or(u32::MAX);
                raw_globals.push(RawGlobal {
                    name,
                    value_type,
                    init_expr,
                });
            }
        }

        let dump = build_script_dump(
            engine,
            &map.name,
            Vec::new(),
            local_sources,
            &raw_globals,
            &raw_scripts,
            &nodes,
            strings,
            &|ty| reach_type_name(ty).to_string(),
            &|ty| (33..=49).contains(&ty),
        );

        source_files.extend(dump.source_files);
        globals.extend(dump.globals);
        scripts.extend(dump.scripts);
        opcodes_used.extend(dump.opcodes_used);
        if !dump.hsc_source.is_empty() {
            if !hsc_source.is_empty() {
                hsc_source.push('\n');
            }
            hsc_source.push_str(&format!("; hsdt: {}\n", hsdt.name));
            hsc_source.push_str(&dump.hsc_source);
        }
    }

    Some(ExtractedScriptDump {
        engine: engine.to_string(),
        map_name: map.name.clone(),
        syntax_node_count,
        object_names,
        source_files,
        globals,
        scripts,
        opcodes_used: opcodes_used.into_iter().collect(),
        hsc_source,
    })
}
