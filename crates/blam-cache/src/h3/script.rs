//! Halo 3 scenario scripts (`.hsc` decompiler), trigger volumes, kill/safe
//! trigger volumes, and object names.
//!
//! Binary-proven against `halo3.dll` (MCC Dec 2023 build):
//! - `0x18016f55c` (`scenario_trigger_volume_test_point`) & `0x18016f41c`
//!   (`scenario_trigger_volume_get_matrix`): `scnr + 0x258` (`trigger_volumes`,
//!   stride `0x44`: `sid name +0x00`, `i16 object_name +0x04`, `sid node_name +0x08`,
//!   `vec3 forward +0x0C`, `vec3 up +0x18`, `vec3 position +0x24`, `vec3 extents +0x30`).
//! - `0x1801b8e00`: `scnr + 0x484` (`kill_trigger_volumes`, stride `2` `i16`),
//!   `scnr + 0x490` (`safe_trigger_volumes`, stride `2` `i16`).
//! - `0x1801b9004`: `scnr + 0xA8` (`object_names`, stride `0x24`, `char[32]` name).
//! - `0x180105398`: `scnr + 0x3EC` (`scripts`, stride `0x34`: `char[32] name`,
//!   `u16 type +0x20`, `i16 return_type +0x22`, `u32 root_expr +0x24`,
//!   `parameters block +0x28` stride `0x24`).
//! - `0x1801044fc`: `scnr + 0x3F8` (`globals`, stride `0x28`: `char[32] name`,
//!   `u16 type +0x20`, `u32 init_expr +0x24`).
//! - `0x18010177c` & `0x1801df004`: `scnr + 0x49C` (`syntax_nodes`, stride `0x18`:
//!   `u16 salt +0x00`, `i16 func/const +0x02`, `u16 value_type +0x04`,
//!   `u16 flags +0x06`, `u32 next +0x08`, `u32 source_offset +0x0C`, `u32 value +0x10`)
//!   and `scnr + 0x3D8` (`script_string_data`).
//! - `0x18089ccf0`: Halo 3 HS value type name table (`0..=81`).

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};

use crate::h2::stage::{sanitize, write_json};
use crate::h3::{Cache, Group};
use crate::Error;

const SCRIPT_TYPES: [&str; 6] = ["startup", "dormant", "continuous", "static", "command_script", "stub"];

/// Halo 3 HS value type names (`halo3.dll 0x18089ccf0`, entries `0..=81`).
pub const HS_VALUE_TYPES: [&str; 82] = [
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
    "ai_line",
    "starting_profile",
    "conversation",
    "zone_set",
    "designer_zone",
    "point_reference",
    "style",
    "object_list",
    "folder",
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
    "cinematic_definition",
    "cinematic_scene_definition",
    "bink_definition",
    "any_tag",
    "any_tag_not_resolving",
    "game_difficulty",
    "team",
    "mp_team",
    "controller",
    "button_preset",
    "joystick_preset",
    "player_color",
    "player_character_type",
    "voice_output_setting",
    "voice_mask",
    "subtitle_setting",
    "actor_type",
    "model_state",
    "event",
    "character_physics",
    "object",
    "unit",
    "vehicle",
    "weapon",
    "device",
    "scenery",
    "effect_scenery",
    "object_name",
    "unit_name",
    "vehicle_name",
    "weapon_name",
    "device_name",
    "scenery_name",
    "effect_scenery_name",
    "cinematic_lightprobe",
    "animation_budget_reference",
    "looping_sound_budget_reference",
];

/// Stock Halo 3 campaign `global_scripts.hsc` helper names compiled into many
/// MP scenarios; tagged as `is_global_stub: true` in `scripts.json` so map-owned
/// scripts (`snowbound_main`, `shrine_main`, `sandbox_main`, `waterfall`, etc.)
/// stand out clearly without losing any source.
const GLOBAL_SCRIPT_STUBS: &[&str] = &[
    "player0",
    "player1",
    "player2",
    "player3",
    "player_count",
    "print_difficulty",
    "difficulty_legendary",
    "difficulty_heroic",
    "difficulty_normal",
    "coop_players_2",
    "coop_players_3",
    "coop_players_4",
    "players_not_in_combat",
    "chapter_start",
    "chapter_stop",
    "perspective_start",
    "perspective_stop",
    "perspective_skipped",
    "perspective_skip_start",
    "insertion_start",
    "insertion_end",
    "ai_get_driver",
    "ai_get_gunner",
    "any_players_in_vehicle",
    "shut_door_forever",
    "shut_door_forever_immediate",
    "reset_map_reminder",
    "end_segment",
    "end_mission",
    "beginning_mission_segment",
    "scarab_death",
    "gs_cortana_header",
    "gs_cortana_footer",
    "gs_gravemind_header",
    "gs_gravemind_footer",
    "gs_hud_flicker_out",
];

#[derive(Debug, Clone)]
pub struct TriggerVolume {
    pub name: String,
    pub object_name: i16,
    pub node_name: String,
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub position: [f32; 3],
    pub extents: [f32; 3],
    pub is_kill: bool,
    pub is_safe: bool,
}

#[derive(Debug, Clone)]
pub struct SyntaxNode {
    pub salt: u16,
    pub value_type: u16,
    pub flags: u16,
    pub next: u32,
    pub source_offset: u32,
    pub value: u32,
}

#[derive(Debug, Clone)]
pub struct ScriptParam {
    pub name: String,
    pub value_type: u16,
}

#[derive(Debug, Clone)]
pub struct ScriptEntry {
    pub name: String,
    pub script_type: u16,
    pub return_type: i16,
    pub root_expr: u32,
    pub params: Vec<ScriptParam>,
}

#[derive(Debug, Clone)]
pub struct GlobalEntry {
    pub name: String,
    pub value_type: u16,
    pub init_expr: u32,
}

#[derive(Debug, Clone)]
pub struct ScenarioScripts {
    pub hsc_source: String,
    pub script_count: usize,
    pub map_script_count: usize,
    pub global_count: usize,
    pub syntax_node_count: usize,
    pub opcodes_used: Vec<String>,
    pub trigger_volumes: Vec<TriggerVolume>,
    pub object_names: Vec<String>,
    pub scripts_json: Value,
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

pub fn hs_type_name(ty: u16) -> &'static str {
    HS_VALUE_TYPES.get(ty as usize).copied().unwrap_or("void")
}

/// Quote a string literal in Blam HSC syntax (`crates/blam-hsc/src/decompile.rs`).
/// Backslashes in Blam HSC strings (including tag paths like `objects\foo\bar`)
/// are literal, never escape sequences; `"` and control line breaks are stripped
/// so the output always lexes cleanly under `blam-hsc`.
fn quote_hsc(s: &str) -> String {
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

/// Format an HSC `real` keeping a decimal point so it stays distinct from `short`.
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
    s.chars().any(|c| c.is_whitespace() || matches!(c, '(' | ')' | ';' | '"'))
}

fn clean_vec3(v: [f32; 3]) -> [f32; 3] {
    v.map(|c| if c.is_finite() { c } else { 0.0 })
}

struct Tree<'a> {
    nodes: &'a [SyntaxNode],
    strings: &'a [u8],
}

impl Tree<'_> {
    fn token(&self, off: u32) -> Option<String> {
        self.strings.get(off as usize..).map(cstr)
    }

    fn format(&self, index: u32, depth: usize, opcodes: &mut BTreeSet<String>) -> Option<String> {
        if index == u32::MAX || (index & 0xFFFF) == 0xFFFF {
            return None;
        }
        if depth > 64 {
            return Some("none".to_string());
        }
        let i = (index & 0xFFFF) as usize;
        let n = self.nodes.get(i)?;
        // Reject unallocated / freed slab slots (`0x0000` or `0xBABA`).
        if n.salt == 0 || n.salt == 0xBABA {
            return None;
        }
        if n.flags & 1 != 0 {
            let v = n.value;
            let is_ref = (n.flags & 0x14) != 0; // bit 2 = global ref, bit 4 = parameter ref
            if is_ref {
                if let Some(tok) = self.token(n.source_offset).filter(|t| !t.is_empty()) {
                    return Some(tok);
                }
                return Some("none".to_string());
            }
            return match n.value_type {
                // Compiler-synthesized void/unparsed leaf (e.g. absent `else` branch):
                // omit completely so token 0 of `script_string_data` is never emitted.
                0 | 4 => None,
                5 => Some((if (v & 0xFF) != 0 { "true" } else { "false" }).to_string()),
                6 => Some(format_real(f32::from_bits(v))),
                7 => Some(format!("{}", v as u16 as i16)),
                8 => Some(format!("{}", v as i32)),
                // `string` (`9`) and tag reference types (`33..=49`): always quoted,
                // preserving literal backslashes.
                9 | 33..=49 => {
                    let tok = self
                        .token(n.source_offset)
                        .or_else(|| self.token(v))
                        .unwrap_or_default();
                    Some(quote_hsc(&tok))
                }
                _ => match self.token(n.source_offset) {
                    Some(tok) if !tok.is_empty() => {
                        Some(if needs_quoting_word(&tok) { quote_hsc(&tok) } else { tok })
                    }
                    _ => Some(if v == u32::MAX { "none".to_string() } else { quote_hsc("") }),
                },
            };
        }
        let mut parts: Vec<String> = Vec::new();
        let mut child = n.value;
        let mut steps = 0usize;
        while child != u32::MAX && (child & 0xFFFF) != 0xFFFF && steps < 4096 {
            steps += 1;
            let ci = (child & 0xFFFF) as usize;
            let Some(cn) = self.nodes.get(ci) else { break };
            if cn.salt == 0 || cn.salt == 0xBABA {
                break;
            }
            if parts.is_empty() && (cn.flags & 1) != 0 {
                if let Some(op) = self.token(cn.source_offset).filter(|t| !t.is_empty()) {
                    opcodes.insert(op);
                }
            }
            if let Some(rendered) = self.format(child, depth + 1, opcodes) {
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

/// Decompile a set of Halo 3 globals and scripts from syntax nodes + string data.
pub fn decompile_hsc(
    globals: &[GlobalEntry],
    scripts: &[ScriptEntry],
    nodes: &[SyntaxNode],
    strings: &[u8],
) -> (String, Vec<String>, Vec<Value>, Vec<Value>) {
    let tree = Tree { nodes, strings };
    let mut opcodes = BTreeSet::new();
    let mut hsc = String::new();
    let mut globals_meta = Vec::with_capacity(globals.len());
    for g in globals {
        let mut g_ops = BTreeSet::new();
        let val = tree.format(g.init_expr, 1, &mut g_ops).unwrap_or_else(|| "none".to_string());
        opcodes.extend(g_ops);
        let ty = hs_type_name(g.value_type);
        hsc.push_str(&format!("(global {ty} {} {val})\n", g.name));
        globals_meta.push(json!({"name": g.name, "type": ty, "init": val}));
    }
    if !globals.is_empty() && !scripts.is_empty() {
        hsc.push('\n');
    }
    let mut scripts_meta = Vec::with_capacity(scripts.len());
    for s in scripts {
        let mut s_ops = BTreeSet::new();
        let body = tree.format(s.root_expr, 1, &mut s_ops).unwrap_or_else(|| "(begin)".to_string());
        let st = SCRIPT_TYPES.get(s.script_type as usize).copied().unwrap_or("static");
        let ret = hs_type_name(s.return_type.max(0) as u16);
        let header = if s.params.is_empty() {
            if matches!(st, "static" | "stub") {
                format!("(script {st} {ret} {}", s.name)
            } else {
                format!("(script {st} {}", s.name)
            }
        } else {
            let ps: Vec<String> = s
                .params
                .iter()
                .map(|p| format!("({} {})", hs_type_name(p.value_type), p.name))
                .collect();
            if matches!(st, "static" | "stub") {
                format!("(script {st} {ret} ({} {})", s.name, ps.join(" "))
            } else {
                format!("(script {st} ({} {})", s.name, ps.join(" "))
            }
        };
        hsc.push_str(&format!("{header}\n  {body})\n\n"));
        let is_stub = GLOBAL_SCRIPT_STUBS.contains(&s.name.as_str())
            || s.name.starts_with("gs_")
            || s.name.starts_with("cinematic_");
        let ops_vec: Vec<String> = s_ops.iter().cloned().collect();
        opcodes.extend(s_ops);
        scripts_meta.push(json!({
            "name": s.name,
            "type": st,
            "script_type": st,
            "return_type": ret,
            "param_count": s.params.len(),
            "is_global_stub": is_stub,
            "opcodes": ops_vec,
            "opcodes_used": ops_vec,
            "body_hsc": body,
        }));
    }
    (hsc, opcodes.into_iter().collect(), globals_meta, scripts_meta)
}

/// Extract Halo 3 scenario scripts, globals, trigger volumes, kill/safe trigger
/// volumes, and object names directly from `scnr`.
pub fn extract(cache: &Cache) -> Option<ScenarioScripts> {
    let scnr = cache.first(Group::new(b"scnr"))?;
    let r = scnr.root;

    let object_names: Vec<String> = r
        .block(0xA8, 0x24)
        .iter()
        .map(|e| cstr(e.bytes(0, 32)))
        .collect();

    let kill_indices: BTreeSet<i16> = r.block(0x484, 2).iter().map(|e| e.i16(0)).collect();
    let safe_indices: BTreeSet<i16> = r.block(0x490, 2).iter().map(|e| e.i16(0)).collect();

    let trigger_volumes: Vec<TriggerVolume> = r
        .block(0x258, 0x44)
        .iter()
        .enumerate()
        .map(|(i, e)| TriggerVolume {
            name: e.sid(0x00).to_string(),
            object_name: e.i16(0x04),
            node_name: e.sid(0x08).to_string(),
            forward: clean_vec3(e.vec3(0x0C)),
            up: clean_vec3(e.vec3(0x18)),
            position: clean_vec3(e.vec3(0x24)),
            extents: clean_vec3(e.vec3(0x30)),
            is_kill: kill_indices.contains(&(i as i16)),
            is_safe: safe_indices.contains(&(i as i16)),
        })
        .collect();

    let strings = r.data(0x3D8);
    let nodes: Vec<SyntaxNode> = r
        .block(0x49C, 0x18)
        .iter()
        .map(|n| SyntaxNode {
            salt: n.u16(0x00),
            value_type: n.u16(0x04),
            flags: n.u16(0x06),
            next: n.u32(0x08),
            source_offset: n.u32(0x0C),
            value: n.u32(0x10),
        })
        .collect();

    let globals: Vec<GlobalEntry> = r
        .block(0x3F8, 0x28)
        .iter()
        .map(|g| GlobalEntry {
            name: cstr(g.bytes(0, 32)),
            value_type: g.u16(0x20),
            init_expr: g.u32(0x24),
        })
        .collect();

    let scripts: Vec<ScriptEntry> = r
        .block(0x3EC, 0x34)
        .iter()
        .map(|s| {
            let params = s
                .block(0x28, 0x24)
                .iter()
                .map(|p| ScriptParam {
                    name: cstr(p.bytes(0, 32)),
                    value_type: p.u16(0x20),
                })
                .collect();
            ScriptEntry {
                name: cstr(s.bytes(0, 32)),
                script_type: s.u16(0x20),
                return_type: s.i16(0x22),
                root_expr: s.u32(0x24),
                params,
            }
        })
        .collect();

    let (hsc_source, opcodes_used, globals_meta, scripts_meta) =
        decompile_hsc(&globals, &scripts, &nodes, strings);
    let map_script_count = scripts_meta
        .iter()
        .filter(|s| !s["is_global_stub"].as_bool().unwrap_or(false))
        .count();

    let tv_json: Vec<Value> = trigger_volumes
        .iter()
        .map(|v| {
            json!({
                "name": v.name,
                "object_name": v.object_name,
                "node_name": v.node_name,
                "forward": v.forward,
                "up": v.up,
                "position": v.position,
                "extents": v.extents,
                "is_kill": v.is_kill,
                "is_safe": v.is_safe,
            })
        })
        .collect();

    let scripts_json = json!({
        "engine": "halo3_mcc",
        "map": cache.map.name,
        "script_count": scripts.len(),
        "map_script_count": map_script_count,
        "global_count": globals.len(),
        "syntax_node_count": nodes.len(),
        "opcodes_used": opcodes_used,
        "object_names": object_names,
        "trigger_volumes": tv_json,
        "globals": globals_meta,
        "scripts": scripts_meta,
    });

    Some(ScenarioScripts {
        hsc_source,
        script_count: scripts.len(),
        map_script_count,
        global_count: globals.len(),
        syntax_node_count: nodes.len(),
        opcodes_used,
        trigger_volumes,
        object_names,
        scripts_json,
    })
}

/// Write `scripts/<map>.hsc` and `scripts/scripts.json`, and attach
/// `trigger_volumes` + `object_names` + `h3_scripts` summary to `placement`.
pub fn stage(cache: &Cache, placement: &mut Value, dir: &Path, notes: &mut Vec<String>) -> Result<Option<Value>, Error> {
    let Some(sc) = extract(cache) else { return Ok(None) };
    let tv_val = sc.scripts_json["trigger_volumes"].clone();
    if !sc.trigger_volumes.is_empty() {
        placement["trigger_volumes"] = tv_val;
    }
    if !sc.object_names.is_empty() {
        placement["object_names"] = json!(sc.object_names);
    }
    if sc.script_count == 0 && sc.global_count == 0 && sc.trigger_volumes.is_empty() {
        return Ok(None);
    }
    let scripts_dir = dir.join("scripts");
    std::fs::create_dir_all(&scripts_dir).map_err(|e| Error::Io(scripts_dir.clone(), e))?;
    let stem = sanitize(&cache.map.name);
    let hsc_rel = format!("scripts/{stem}.hsc");
    let json_rel = "scripts/scripts.json".to_string();
    if !sc.hsc_source.is_empty() {
        let p = dir.join(&hsc_rel);
        std::fs::write(&p, &sc.hsc_source).map_err(|e| Error::Io(p, e))?;
        let root_hsc = dir.join("translated.hsc");
        std::fs::write(&root_hsc, &sc.hsc_source).map_err(|e| Error::Io(root_hsc, e))?;
    }
    write_json(&dir.join(&json_rel), &sc.scripts_json)?;
    write_json(&dir.join("scripts.json"), &sc.scripts_json)?;
    let summary = json!({
        "hsc": if sc.hsc_source.is_empty() { Value::Null } else { json!(hsc_rel) },
        "metadata": json_rel,
        "scripts": sc.script_count,
        "map_scripts": sc.map_script_count,
        "globals": sc.global_count,
        "syntax_nodes": sc.syntax_node_count,
        "trigger_volumes": sc.trigger_volumes.len(),
        "kill_trigger_volumes": sc.trigger_volumes.iter().filter(|v| v.is_kill).count(),
        "object_names": sc.object_names.len(),
    });
    placement["h3_scripts"] = summary.clone();
    notes.push(format!(
        "{} script(s) ({} map-owned), {} global(s), {} trigger volume(s) -> {}",
        sc.script_count,
        sc.map_script_count,
        sc.global_count,
        sc.trigger_volumes.len(),
        if sc.hsc_source.is_empty() { &json_rel } else { &hsc_rel }
    ));
    Ok(Some(summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h3_hs_value_types_match_binary_table() {
        assert_eq!(hs_type_name(4), "void");
        assert_eq!(hs_type_name(5), "boolean");
        assert_eq!(hs_type_name(6), "real");
        assert_eq!(hs_type_name(7), "short");
        assert_eq!(hs_type_name(8), "long");
        assert_eq!(hs_type_name(9), "string");
        assert_eq!(hs_type_name(13), "trigger_volume");
        assert_eq!(hs_type_name(14), "cutscene_flag");
        assert_eq!(hs_type_name(18), "device_group");
        assert_eq!(hs_type_name(66), "unit");
        assert_eq!(hs_type_name(69), "device");
    }

    #[test]
    fn decompile_hsc_handles_blam_strings_voids_reals_salts_and_cycles() {
        // String table: "effect_new\0objects\\fx\\boom\0g_flag\0"
        let strings = b"effect_new\0objects\\fx\\boom\0g_flag\0";
        let nodes = vec![
            // 0: call (effect_new "objects\fx\boom" 1.0) with trailing synthesized void leaf
            SyntaxNode { salt: 1, value_type: 4, flags: 0, next: u32::MAX, source_offset: 0, value: 1 },
            // 1: head "effect_new"
            SyntaxNode { salt: 1, value_type: 2, flags: 1, next: 2, source_offset: 0, value: 0 },
            // 2: tag path literal (type 34 = effect) -> literal backslashes preserved in quotes
            SyntaxNode { salt: 1, value_type: 34, flags: 1, next: 3, source_offset: 11, value: 0 },
            // 3: real literal 1.0f32 -> formatted as "1.0", not "1"
            SyntaxNode { salt: 1, value_type: 6, flags: 1, next: 4, source_offset: u32::MAX, value: 1.0f32.to_bits() },
            // 4: synthesized void leaf with source_offset=0 -> omitted (must NOT emit "effect_new")
            SyntaxNode { salt: 1, value_type: 4, flags: 1, next: u32::MAX, source_offset: 0, value: 0 },
            // 5: boolean with value 0x02 (non-zero low byte -> true)
            SyntaxNode { salt: 1, value_type: 5, flags: 1, next: u32::MAX, source_offset: u32::MAX, value: 0x02 },
            // 6: cyclic call pointing to itself (must terminate cleanly without panic)
            SyntaxNode { salt: 1, value_type: 4, flags: 0, next: u32::MAX, source_offset: 0, value: 6 },
            // 7: free slab slot (salt 0xBABA -> rejected -> "(begin)")
            SyntaxNode { salt: 0xBABA, value_type: 4, flags: 0, next: u32::MAX, source_offset: 0, value: 1 },
        ];
        let globals = vec![GlobalEntry { name: "g_flag".into(), value_type: 5, init_expr: 5 }];
        let scripts = vec![
            ScriptEntry {
                name: "play_fx".into(),
                script_type: 3,
                return_type: 4,
                root_expr: 0,
                params: vec![ScriptParam { name: "x".into(), value_type: 7 }],
            },
            ScriptEntry {
                name: "cycle_guard".into(),
                script_type: 0,
                return_type: 4,
                root_expr: 6,
                params: vec![],
            },
            ScriptEntry {
                name: "freed_root".into(),
                script_type: 0,
                return_type: 4,
                root_expr: 7,
                params: vec![],
            },
        ];
        let (hsc, ops, g_meta, s_meta) = decompile_hsc(&globals, &scripts, &nodes, strings);
        assert!(hsc.contains("(global boolean g_flag true)"), "{hsc}");
        assert!(hsc.contains("(script static void (play_fx (short x))"), "{hsc}");
        assert!(hsc.contains("\"objects\\fx\\boom\""), "backslash must stay literal: {hsc}");
        assert!(!hsc.contains("objects\\\\fx"), "backslash must NOT be doubled: {hsc}");
        assert!(hsc.contains("1.0"), "real must carry .0: {hsc}");
        // "effect_new" appears only once (not duplicated by void leaf 4)
        assert_eq!(hsc.matches("effect_new").count(), 1, "{hsc}");
        assert!(hsc.contains("(script startup freed_root\n  (begin))"), "{hsc}");
        assert!(!hsc.contains("<bad-node>") && !hsc.contains("<depth-limit>"), "{hsc}");
        assert_eq!(ops, vec!["effect_new".to_string()]);
        assert_eq!(g_meta.len(), 1);
        assert_eq!(s_meta.len(), 3);
        assert_eq!(s_meta[0]["script_type"], "static");
        assert_eq!(s_meta[0]["opcodes_used"], json!(["effect_new"]));
        assert!(s_meta[0]["body_hsc"].as_str().is_some_and(|b| b.contains("effect_new")));
    }
}
