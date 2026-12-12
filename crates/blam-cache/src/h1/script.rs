//! Halo 1 (Classic PC/CE and MCC v13) scenario `.hsc` script extraction.
//!
//! Verified on live MCC Halo 1 maps (`bloodgulch.map`, `chillout.map`):
//! - `scnr + 0x204`: `object_names` (stride `0x24`, `char[32]` name).
//! - `scnr + 0x47c`: `script_syntax_data` (`u32 size @ +0x00`, `u32 va @ +0x04`;
//!   `0x38`-byte `'d@t@'` `"script node"` header followed by `0x14`-byte nodes).
//! - `scnr + 0x488`: `script_string_data` (`u32 size @ +0x00`, `u32 va @ +0x0C`).
//! - `scnr + 0x49c`: `scripts` (stride `0x5C`: `char[32] name`, `u16 type @ +0x20`,
//!   `i16 return_type @ +0x22`, `u32 root_expr @ +0x24`).
//! - `scnr + 0x4a8`: `globals` (stride `0x5C`: `char[32] name`, `u16 type @ +0x20`,
//!   `u32 init_expr @ +0x28`).
//! - `scnr + 0x4c0`: `source_files` (stride `0x38`: `char[32] name`,
//!   `tag_data source @ +0x20`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::h1::cache::{CacheFile, Struct};

const MAX_DECOMPILE_DEPTH: usize = 128;
const MAX_CHAIN_STEPS: usize = 4096;

const SCRIPT_TYPES: [&str; 6] = [
    "startup",
    "dormant",
    "continuous",
    "static",
    "command_script",
    "stub",
];

/// Halo 1 HS value type names (`0..=45`).
pub const H1_VALUE_TYPES: [&str; 46] = [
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
    "trigger_volume",
    "cutscene_flag",
    "cutscene_camera_point",
    "cutscene_title",
    "cutscene_recording",
    "device_group",
    "ai",
    "ai_command_list",
    "starting_profile",
    "conversation",
    "navpoint",
    "hud_message",
    "object_list",
    "sound",
    "effect",
    "damage",
    "looping_sound",
    "animation_graph",
    "actor_variant",
    "damage_effect",
    "object_definition",
    "game_difficulty",
    "team",
    "ai_default_state",
    "actor_type",
    "hud_corner",
    "object",
    "unit",
    "vehicle",
    "weapon",
    "device",
    "scenery",
    "object_name",
    "unit_name",
    "vehicle_name",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedScriptEntry {
    pub name: String,
    pub script_type: String,
    pub return_type: String,
    pub params: Vec<(String, String)>,
    pub root_expr: u32,
    pub body_hsc: String,
    pub opcodes_used: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedGlobal {
    pub name: String,
    pub value_type: String,
    pub init_expr: u32,
    pub init_hsc: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedSourceFile {
    pub name: String,
    pub source: String,
    pub flags: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedScriptDump {
    pub engine: String,
    pub map_name: String,
    pub syntax_node_count: usize,
    pub object_names: Vec<String>,
    pub source_files: Vec<ExtractedSourceFile>,
    pub globals: Vec<ExtractedGlobal>,
    pub scripts: Vec<ExtractedScriptEntry>,
    pub opcodes_used: Vec<String>,
    pub hsc_source: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RawSyntaxNode {
    pub salt: u16,
    pub value_type: u16,
    pub flags: u16,
    pub next: u32,
    pub source_offset: u32,
    pub value: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct RawGlobal {
    pub name: String,
    pub value_type: u16,
    pub init_expr: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct RawScript {
    pub name: String,
    pub script_type: u16,
    pub return_type: i16,
    pub root_expr: u32,
    pub params: Vec<(u16, String)>,
}

pub(crate) fn cstr_lossy(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

pub(crate) fn quote_hsc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        if !matches!(ch, '"' | '\r' | '\n') {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

fn format_real(v: f32) -> String {
    if !v.is_finite() {
        return "0.0".to_string();
    }
    let s = format!("{v}");
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        format!("{s}.0")
    }
}

fn needs_quoting_word(s: &str) -> bool {
    s.chars()
        .any(|c| c.is_whitespace() || matches!(c, '(' | ')' | ';' | '"'))
}

pub(crate) fn script_type_name(ty: u16) -> &'static str {
    SCRIPT_TYPES.get(ty as usize).copied().unwrap_or("static")
}

pub fn h1_type_name(ty: u16) -> &'static str {
    H1_VALUE_TYPES.get(ty as usize).copied().unwrap_or("void")
}

struct NodeTree<'a> {
    nodes: &'a [RawSyntaxNode],
    strings: &'a [u8],
}

impl NodeTree<'_> {
    fn token(&self, off: u32) -> Option<String> {
        self.strings.get(off as usize..).map(cstr_lossy)
    }

    fn format(
        &self,
        index: u32,
        depth: usize,
        opcodes: &mut BTreeSet<String>,
        is_quoted_type: &dyn Fn(u16) -> bool,
    ) -> Option<String> {
        if index == u32::MAX || (index & 0xFFFF) == 0xFFFF {
            return None;
        }
        if depth > MAX_DECOMPILE_DEPTH {
            return Some("none".to_string());
        }
        let i = (index & 0xFFFF) as usize;
        let n = self.nodes.get(i)?;
        if n.salt == 0 || n.salt == 0xBABA {
            return None;
        }
        if n.flags & 1 != 0 {
            let v = n.value;
            let is_ref = (n.flags & 0x14) != 0;
            if is_ref {
                if let Some(tok) = self.token(n.source_offset).filter(|t| !t.is_empty()) {
                    return Some(tok);
                }
                return Some("none".to_string());
            }
            return match n.value_type {
                0 | 4 => None,
                5 => Some((if (v & 0xFF) != 0 { "true" } else { "false" }).to_string()),
                6 => Some(format_real(f32::from_bits(v))),
                7 => Some(format!("{}", v as u16 as i16)),
                8 => Some(format!("{}", v as i32)),
                ty if ty == 9 || is_quoted_type(ty) => {
                    let tok = self
                        .token(n.source_offset)
                        .or_else(|| self.token(v))
                        .unwrap_or_default();
                    Some(quote_hsc(&tok))
                }
                _ => match self.token(n.source_offset) {
                    Some(tok) if !tok.is_empty() => Some(if needs_quoting_word(&tok) {
                        quote_hsc(&tok)
                    } else {
                        tok
                    }),
                    _ => Some(if v == u32::MAX {
                        "none".to_string()
                    } else {
                        quote_hsc("")
                    }),
                },
            };
        }

        let mut parts: Vec<String> = Vec::new();
        let mut child = n.value;
        let mut steps = 0usize;
        while child != u32::MAX && (child & 0xFFFF) != 0xFFFF && steps < MAX_CHAIN_STEPS {
            steps += 1;
            let ci = (child & 0xFFFF) as usize;
            let Some(cn) = self.nodes.get(ci) else {
                break;
            };
            if cn.salt == 0 || cn.salt == 0xBABA {
                break;
            }
            if parts.is_empty() && (cn.flags & 1) != 0 {
                if let Some(op) = self.token(cn.source_offset).filter(|t| !t.is_empty()) {
                    opcodes.insert(op);
                }
            }
            if let Some(rendered) = self.format(child, depth + 1, opcodes, is_quoted_type) {
                parts.push(rendered);
            }
            child = cn.next;
        }
        if parts.is_empty() {
            return None;
        }
        let mut out = String::from("(");
        let pad = "  ".repeat(depth + 1);
        for (k, part) in parts.iter().enumerate() {
            if k > 0 {
                out.push('\n');
                out.push_str(&pad);
            }
            out.push_str(part);
        }
        out.push(')');
        Some(out)
    }
}

pub(crate) fn build_script_dump(
    engine: &str,
    map_name: &str,
    object_names: Vec<String>,
    source_files: Vec<ExtractedSourceFile>,
    raw_globals: &[RawGlobal],
    raw_scripts: &[RawScript],
    nodes: &[RawSyntaxNode],
    strings: &[u8],
    type_name: &dyn Fn(u16) -> String,
    is_quoted_type: &dyn Fn(u16) -> bool,
) -> ExtractedScriptDump {
    let tree = NodeTree { nodes, strings };
    let mut all_ops = BTreeSet::new();
    let mut hsc_source = String::new();
    let mut globals = Vec::with_capacity(raw_globals.len());

    for g in raw_globals {
        let mut g_ops = BTreeSet::new();
        let init_hsc = tree
            .format(g.init_expr, 1, &mut g_ops, is_quoted_type)
            .unwrap_or_else(|| "none".to_string());
        all_ops.extend(g_ops);
        let ty = type_name(g.value_type);
        hsc_source.push_str(&format!("(global {ty} {} {init_hsc})\n", g.name));
        globals.push(ExtractedGlobal {
            name: g.name.clone(),
            value_type: ty,
            init_expr: g.init_expr,
            init_hsc,
        });
    }
    if !globals.is_empty() && !raw_scripts.is_empty() {
        hsc_source.push('\n');
    }

    let mut scripts = Vec::with_capacity(raw_scripts.len());
    for s in raw_scripts {
        let mut s_ops = BTreeSet::new();
        let body_hsc = tree
            .format(s.root_expr, 1, &mut s_ops, is_quoted_type)
            .unwrap_or_else(|| "(begin)".to_string());
        let st = script_type_name(s.script_type).to_string();
        let ret = type_name(s.return_type.max(0) as u16);
        let params: Vec<(String, String)> = s
            .params
            .iter()
            .map(|(ty, pname)| (type_name(*ty), pname.clone()))
            .collect();
        let header = if params.is_empty() {
            if matches!(st.as_str(), "static" | "stub") {
                format!("(script {st} {ret} {}", s.name)
            } else {
                format!("(script {st} {}", s.name)
            }
        } else {
            let ps: Vec<String> = params
                .iter()
                .map(|(t, n)| format!("({t} {n})"))
                .collect();
            if matches!(st.as_str(), "static" | "stub") {
                format!("(script {st} {ret} ({} {})", s.name, ps.join(" "))
            } else {
                format!("(script {st} ({} {})", s.name, ps.join(" "))
            }
        };
        hsc_source.push_str(&format!("{header}\n  {body_hsc})\n\n"));
        let ops_vec: Vec<String> = s_ops.iter().cloned().collect();
        all_ops.extend(s_ops);
        scripts.push(ExtractedScriptEntry {
            name: s.name.clone(),
            script_type: st,
            return_type: ret,
            params,
            root_expr: s.root_expr,
            body_hsc,
            opcodes_used: ops_vec,
        });
    }

    ExtractedScriptDump {
        engine: engine.to_string(),
        map_name: map_name.to_string(),
        syntax_node_count: nodes.len(),
        object_names,
        source_files,
        globals,
        scripts,
        opcodes_used: all_ops.into_iter().collect(),
        hsc_source,
    }
}

fn read_h1_tag_data<'a>(scnr: &Struct<'a>, off: usize, va_field_off: usize) -> &'a [u8] {
    let size = scnr.u32(off) as usize;
    if size == 0 {
        return &[];
    }
    let va = scnr.u32(off + va_field_off);
    let Some(fo) = scnr.resolve_va(va) else {
        return &[];
    };
    let Some(end) = fo.checked_add(size) else {
        return &[];
    };
    scnr.data.get(fo..end).unwrap_or(&[])
}

/// Extract Halo 1 scenario scripts, globals, syntax nodes, source files, and object names.
pub fn extract(map: &CacheFile) -> Option<ExtractedScriptDump> {
    let (_, scnr) = map.scenario().ok()?;

    let object_names: Vec<String> = scnr
        .block(0x204, 0x24)
        .iter()
        .map(|e| e.cstr(0, 32))
        .collect();

    // `scnr + 0x47c`: script_syntax_data (`size @ +0x00`, `va @ +0x04`); starts with `0x38`-byte `'d@t@'` header.
    let syn_bytes = read_h1_tag_data(&scnr, 0x47c, 4);
    let mut nodes = Vec::new();
    if syn_bytes.len() >= 0x38 {
        let count_bytes = (syn_bytes.len() - 0x38) / 20;
        let hdr_count = u16::from_le_bytes([syn_bytes[0x2e], syn_bytes[0x2f]]) as usize;
        let n_nodes = hdr_count.min(count_bytes).max(count_bytes.min(65535));
        nodes.reserve(n_nodes);
        for i in 0..n_nodes {
            let o = 0x38 + i * 20;
            if o + 20 > syn_bytes.len() {
                break;
            }
            let s = &syn_bytes[o..o + 20];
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

    // `scnr + 0x488`: script_string_data (`size @ +0x00`, `va @ +0x0C`).
    let strings = read_h1_tag_data(&scnr, 0x488, 0x0C);

    // `scnr + 0x49c`: scripts (stride `0x5C`).
    let raw_scripts: Vec<RawScript> = scnr
        .block(0x49c, 0x5C)
        .iter()
        .map(|s| RawScript {
            name: s.cstr(0, 32),
            script_type: s.u16(0x20),
            return_type: s.i16(0x22),
            root_expr: s.u32(0x24),
            params: Vec::new(),
        })
        .collect();

    // `scnr + 0x4a8`: globals (stride `0x5C`, `init_expr @ +0x28`).
    let raw_globals: Vec<RawGlobal> = scnr
        .block(0x4a8, 0x5C)
        .iter()
        .map(|g| RawGlobal {
            name: g.cstr(0, 32),
            value_type: g.u16(0x20),
            init_expr: g.u32(0x28),
        })
        .collect();

    // `scnr + 0x4c0`: source_files (stride `0x38`).
    let source_files: Vec<ExtractedSourceFile> = scnr
        .block(0x4c0, 0x38)
        .iter()
        .map(|sf| {
            let src_bytes = read_h1_tag_data(&sf, 0x20, 0x0C);
            ExtractedSourceFile {
                name: sf.cstr(0, 32),
                source: cstr_lossy(src_bytes),
                flags: 0,
            }
        })
        .collect();

    let engine = if map.header.is_mcc {
        "halo1_mcc"
    } else {
        "halo1_classic"
    };

    Some(build_script_dump(
        engine,
        &map.header.name,
        object_names,
        source_files,
        &raw_globals,
        &raw_scripts,
        &nodes,
        strings,
        &|ty| h1_type_name(ty).to_string(),
        &|ty| (24..=31).contains(&ty),
    ))
}
