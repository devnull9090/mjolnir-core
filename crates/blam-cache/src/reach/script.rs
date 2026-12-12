//! Halo: Reach MCC scenario `.hsc` script extraction.
//!
//! Verified on live MCC Halo: Reach maps (`m10.map`, `20_sword_slayer.map`):
//! - `scnr + 0x0F0`: `object_names` (stride `8`, `u32 string_id @ +0x00`).
//! - `scnr + 0x41C`: `script_string_data` (`u32 size @ +0x00`, `u32 ptr @ +0x0C`).
//! - `scnr + 0x430`: `scripts` (stride `0x18`: `u32 name_sid @ +0x00`,
//!   `u16 type @ +0x04`, `i16 return_type @ +0x06`, `u32 root_expr @ +0x08`,
//!   `params block @ +0x0C` stride `0x24`).
//! - `scnr + 0x43C`: `globals` (stride `0x28`: `char[32] name`, `u16 type @ +0x20`,
//!   `u32 init_expr @ +0x24`).
//! - `scnr + 0x454`: `source_files` (stride `0x44`: `char[32] name`,
//!   `tag_data source @ +0x20`, `u32 flags @ +0x40`).
//! - `scnr + 0x504`: `hs_syntax_datums` (stride `0x18`: `u16 salt @ +0x00`,
//!   `u16 value_type @ +0x04`, `u16 flags @ +0x06`, `u32 next @ +0x08`,
//!   `u32 source_offset @ +0x0C`, `u32 value @ +0x10`).

pub use crate::h1::script::{
    ExtractedGlobal, ExtractedScriptDump, ExtractedScriptEntry, ExtractedSourceFile,
};

use crate::h1::script::{
    build_script_dump, cstr_lossy, RawGlobal, RawScript, RawSyntaxNode,
};
use crate::h2::cache::Group;
use crate::reach::cache::{i16_at, u16_at, u32_at, CacheFile};
use crate::reach::scenario::extract_object_names;

/// Halo: Reach HS value type names (`0..=85`).
pub const REACH_VALUE_TYPES: [&str; 86] = [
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
    "skull",
    "firing_point_evaluator",
    "damage_region",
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
    "performance_throttle",
];

pub fn reach_type_name(ty: u16) -> &'static str {
    REACH_VALUE_TYPES.get(ty as usize).copied().unwrap_or("void")
}

pub(crate) fn reach_data_ref<'a>(map: &'a CacheFile, field_at: usize) -> &'a [u8] {
    let Some(size) = u32_at(&map.data, field_at).map(|v| v as usize) else {
        return &[];
    };
    if size == 0 {
        return &[];
    }
    let Some(ptr) = field_at.checked_add(0x0C).and_then(|o| u32_at(&map.data, o)) else {
        return &[];
    };
    let Some(at) = map.offset(ptr) else {
        return &[];
    };
    let Some(end) = at.checked_add(size) else {
        return &[];
    };
    map.data.get(at..end).unwrap_or(&[])
}

/// Extract Halo: Reach scenario scripts, globals, syntax nodes, source files, and object names.
pub fn extract(map: &CacheFile) -> Option<ExtractedScriptDump> {
    let scnr_off = map.first(Group::new(b"scnr")).and_then(|t| t.offset)?;
    let object_names = extract_object_names(map);
    let strings = reach_data_ref(map, scnr_off.saturating_add(0x41C));

    let (syn_cnt, syn_at) = map.block(scnr_off.saturating_add(0x504), 0x18);
    let mut nodes = Vec::with_capacity(syn_cnt);
    for i in 0..syn_cnt {
        let e = syn_at + i * 0x18;
        let Some(s) = map.data.get(e..e + 0x18) else {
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

    let (sc_cnt, sc_at) = map.block(scnr_off.saturating_add(0x430), 0x18);
    let mut raw_scripts = Vec::with_capacity(sc_cnt);
    for i in 0..sc_cnt {
        let e = sc_at + i * 0x18;
        let name = u32_at(&map.data, e)
            .map(|sid| map.string(sid).to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("script_{i}"));
        let script_type = u16_at(&map.data, e + 0x04).unwrap_or(3);
        let return_type = i16_at(&map.data, e + 0x06).unwrap_or(4);
        let root_expr = u32_at(&map.data, e + 0x08).unwrap_or(u32::MAX);
        let (p_cnt, p_at) = map.block(e + 0x0C, 0x24);
        let mut params = Vec::with_capacity(p_cnt);
        for pi in 0..p_cnt {
            let pe = p_at + pi * 0x24;
            let Some(pname) = map.data.get(pe..pe + 32).map(cstr_lossy) else {
                break;
            };
            let pty = u16_at(&map.data, pe + 0x20).unwrap_or(4);
            params.push((pty, pname));
        }
        raw_scripts.push(RawScript {
            name,
            script_type,
            return_type,
            root_expr,
            params,
        });
    }

    let (gl_cnt, gl_at) = map.block(scnr_off.saturating_add(0x43C), 0x28);
    let mut raw_globals = Vec::with_capacity(gl_cnt);
    for i in 0..gl_cnt {
        let e = gl_at + i * 0x28;
        let Some(name) = map.data.get(e..e + 32).map(cstr_lossy) else {
            break;
        };
        let value_type = u16_at(&map.data, e + 0x20).unwrap_or(4);
        let init_expr = u32_at(&map.data, e + 0x24).unwrap_or(u32::MAX);
        raw_globals.push(RawGlobal {
            name,
            value_type,
            init_expr,
        });
    }

    let (sf_cnt, sf_at) = map.block(scnr_off.saturating_add(0x454), 0x44);
    let mut source_files = Vec::with_capacity(sf_cnt);
    for i in 0..sf_cnt {
        let e = sf_at + i * 0x44;
        let Some(name) = map.data.get(e..e + 32).map(cstr_lossy) else {
            break;
        };
        let src = reach_data_ref(map, e + 0x20);
        let flags = u32_at(&map.data, e + 0x40).unwrap_or(0);
        source_files.push(ExtractedSourceFile {
            name,
            source: cstr_lossy(src),
            flags,
        });
    }

    Some(build_script_dump(
        "haloreach_mcc",
        &map.name,
        object_names,
        source_files,
        &raw_globals,
        &raw_scripts,
        &nodes,
        strings,
        &|ty| reach_type_name(ty).to_string(),
        &|ty| (33..=49).contains(&ty),
    ))
}
