//! Megalo game variant (`.mglo` / BLF) reading, template creation, and saving.

use blam_megalo::{blf, ctf::Ctf, dump, raw, Variant};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone)]
pub struct MegaloDocument {
    pub path: Option<String>,
    pub name: String,
    pub description: String,
    pub engine_category: u8,
    pub score_to_win: u16,
    pub round_time_minutes: u8,
    pub rounds: u8,
    pub teams_enabled: bool,
    pub respawn_seconds: u8,
    pub triggers_count: usize,
    pub triggers: Vec<String>,
    pub strings: Vec<String>,
    pub raw_summary: String,
    pub valid_roundtrip: bool,
    pub dump: Option<String>,
}

#[derive(Serialize)]
pub struct MegaloTemplateInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}

fn summarize_variant(
    v: &Variant,
    path: Option<String>,
    label: Option<&str>,
) -> Result<MegaloDocument, String> {
    let bytes = v.write().map_err(|e| e.to_string())?;
    let valid_roundtrip = Variant::validate(&bytes).is_ok();
    let dump_text = raw::decode(&bytes)
        .ok()
        .and_then(|tree| dump::dump(&tree, &[]).ok());
    let triggers: Vec<String> = v
        .triggers
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                "#{i} {:?} ({:?}, {} conds, {} acts)",
                t.kind, t.attribute, t.condition_count, t.action_count
            )
        })
        .collect();
    let raw_summary = format!(
        "score_to_win={} rounds={} time={}m teams={} respawn={}s triggers={} vars(g_num={},g_obj={},g_ply={},p_num={},o_num={})",
        v.score_to_win,
        v.rounds,
        v.base.time_limit,
        v.teams,
        v.base.respawn_seconds,
        v.triggers.len(),
        v.vars.global_numbers,
        v.vars.global_objects,
        v.vars.global_players,
        v.vars.player_numbers,
        v.vars.object_numbers,
    );

    let derived_name = label
        .map(str::to_string)
        .or_else(|| {
            path.as_deref()
                .and_then(|p| Path::new(p).file_stem())
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .or_else(|| v.strings.first().cloned())
        .unwrap_or_else(|| "Custom Variant".to_string());

    let description = if v.strings.is_empty() {
        "Megalo CU4 game variant".to_string()
    } else {
        format!("Strings: {}", v.strings.join(", "))
    };

    Ok(MegaloDocument {
        path,
        name: derived_name,
        description,
        engine_category: blf::ENGINE_MEGALO,
        score_to_win: v.score_to_win,
        round_time_minutes: v.base.time_limit,
        rounds: v.rounds,
        teams_enabled: v.teams,
        respawn_seconds: v.base.respawn_seconds,
        triggers_count: v.triggers.len(),
        triggers,
        strings: v.strings.clone(),
        raw_summary,
        valid_roundtrip,
        dump: dump_text,
    })
}

pub fn variant_from_template(template_id: &str) -> Variant {
    match template_id {
        "slayer" => Variant::slayer(25),
        "team_slayer" => Variant::team_slayer(50),
        "ctf" => Variant::ctf(Ctf {
            flag_type: 18,
            blue_flag_type: None,
            score_to_win: 3,
            reset_ticks: 1800,
            assault: None,
            debug: false,
        }),
        "oddball" => Variant::oddball(200, 0, 60, 15),
        "koth" => Variant::koth(100, 60),
        "crazy_king" => Variant::crazy_king(100, 60, 1800),
        "juggernaut" => Variant::juggernaut(15),
        "race" => Variant::race(3),
        "rally" => Variant::rally(0),
        _ => Variant::slayer(25),
    }
}

#[tauri::command]
pub fn megalo_list_templates() -> Vec<MegaloTemplateInfo> {
    vec![
        MegaloTemplateInfo {
            id: "slayer",
            name: "Slayer",
            description: "Free-for-all Slayer to 25 kills",
        },
        MegaloTemplateInfo {
            id: "team_slayer",
            name: "Team Slayer",
            description: "Team Slayer to 50 kills",
        },
        MegaloTemplateInfo {
            id: "ctf",
            name: "Capture the Flag",
            description: "Classic 3-capture CTF",
        },
        MegaloTemplateInfo {
            id: "koth",
            name: "King of the Hill",
            description: "100-second stationary hill",
        },
        MegaloTemplateInfo {
            id: "crazy_king",
            name: "Crazy King",
            description: "Moving hill every 30 seconds",
        },
        MegaloTemplateInfo {
            id: "oddball",
            name: "Oddball",
            description: "200-point skull hold",
        },
        MegaloTemplateInfo {
            id: "juggernaut",
            name: "Juggernaut",
            description: "15-kill Juggernaut",
        },
        MegaloTemplateInfo {
            id: "race",
            name: "Race",
            description: "3-lap checkpoint race",
        },
        MegaloTemplateInfo {
            id: "rally",
            name: "Rally",
            description: "Point-to-point flag rally",
        },
    ]
}

#[tauri::command]
pub fn megalo_open(path: String) -> Result<MegaloDocument, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    if blf::is_blf(&bytes) {
        let gv = blf::game_variant(&bytes).map_err(|e| e.to_string())?;
        if gv.engine == blf::ENGINE_MEGALO {
            let tree = raw::decode_at(gv.payload, 4).map_err(|e| e.to_string())?;
            let dump_text = dump::dump(&tree, &[]).map_err(|e| e.to_string())?;
            let derived_name = Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("BLF Variant")
                .to_string();
            return Ok(MegaloDocument {
                path: Some(path),
                name: derived_name,
                description: format!(
                    "BLF `{}` chunk (engine: {}, v{}.{})",
                    String::from_utf8_lossy(&gv.chunk),
                    blf::engine_name(gv.engine),
                    gv.major,
                    gv.minor
                ),
                engine_category: gv.engine,
                score_to_win: 0,
                round_time_minutes: 0,
                rounds: 1,
                teams_enabled: false,
                respawn_seconds: 5,
                triggers_count: 0,
                triggers: dump_text
                    .lines()
                    .filter(|l| l.contains("trigger"))
                    .take(64)
                    .map(str::to_string)
                    .collect(),
                strings: Vec::new(),
                raw_summary: format!(
                    "BLF container: engine={} payload={} bytes",
                    blf::engine_name(gv.engine),
                    gv.payload.len()
                ),
                valid_roundtrip: true,
                dump: Some(dump_text),
            });
        }
        return Err(format!(
            "BLF variant uses engine '{}', not Megalo",
            blf::engine_name(gv.engine)
        ));
    }

    let v = Variant::read(&bytes).map_err(|e| e.to_string())?;
    summarize_variant(&v, Some(path), None)
}

#[tauri::command]
pub fn megalo_create_template(template_id: String) -> Result<MegaloDocument, String> {
    let v = variant_from_template(&template_id);
    summarize_variant(&v, None, Some(&template_id))
}

#[tauri::command]
pub fn megalo_save(
    dest: String,
    template_id: String,
    source_path: Option<String>,
    name: String,
    _description: String,
    score_to_win: u16,
    round_time_minutes: u8,
    rounds: u8,
    teams_enabled: bool,
) -> Result<MegaloDocument, String> {
    let mut v = if let Some(sp) = source_path.filter(|s| !s.is_empty()) {
        let bytes = std::fs::read(&sp).map_err(|e| format!("{sp}: {e}"))?;
        if blf::is_blf(&bytes) {
            return Err("Saving edited MCC BLF variants directly as .mglo is unsupported; start from a template or .mglo".to_string());
        }
        Variant::read(&bytes).map_err(|e| e.to_string())?
    } else {
        variant_from_template(&template_id)
    };

    v.score_to_win = score_to_win;
    v.base.time_limit = round_time_minutes;
    v.rounds = rounds.clamp(1, 31);
    v.teams = teams_enabled;

    let bytes = v.write().map_err(|e| e.to_string())?;
    Variant::validate(&bytes).map_err(|e| e.to_string())?;
    if let Some(parent) = Path::new(&dest).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&dest, &bytes).map_err(|e| format!("{dest}: {e}"))?;
    let label = if name.trim().is_empty() {
        None
    } else {
        Some(name.as_str())
    };
    summarize_variant(&v, Some(dest), label)
}
