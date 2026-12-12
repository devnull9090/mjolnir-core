//! Cross-game HaloScript translator (Wave 3 Track D, G2.3).
//!
//! Performs S-expression / token-aware rewriting from Halo 1, Halo 2, Halo 3,
//! Halo: Reach, Halo 4, and H2A MP `.hsc` sources into CU4 (Campaign Evolved)
//! HaloScript that compiles cleanly with [`crate::Compiler`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::compile::{Compiled, Compiler};
use crate::corpus::{FunctionDef, ScriptCorpus};
use crate::lex::Token;
use crate::parse::{self, Form, Spanned};
use crate::read::ScenarioNames;
use crate::Error;

const MAX_REWRITE_DEPTH: usize = 128;

/// Source Halo engine generation for `.hsc` translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceEngine {
    Halo1,
    Halo2,
    Halo3,
    Reach,
    Halo4,
    H2A,
}

impl SourceEngine {
    /// Parse a canonical or shorthand engine identifier.
    pub fn parse(s: &str) -> Option<Self> {
        let norm = s.trim().to_ascii_lowercase().replace('-', "_");
        match norm.as_str() {
            "h1" | "halo1" | "halo1_classic" | "halo1_mcc" | "ce" => Some(Self::Halo1),
            "h2" | "halo2" | "halo2_classic" | "halo2_mcc" => Some(Self::Halo2),
            "h3" | "halo3" | "halo3_mcc" | "halo3_odst" | "halo3odst" | "halo3odst_mcc" => {
                Some(Self::Halo3)
            }
            "reach" | "haloreach" | "haloreach_mcc" | "halo_reach" => Some(Self::Reach),
            "h4" | "halo4" | "halo4_mcc" => Some(Self::Halo4),
            "h2a" | "halo2a" | "halo2a_mcc" | "groundhog" => Some(Self::H2A),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Halo1 => "halo1",
            Self::Halo2 => "halo2",
            Self::Halo3 => "halo3",
            Self::Reach => "haloreach",
            Self::Halo4 => "halo4",
            Self::H2A => "halo2a",
        }
    }
}

impl FromStr for SourceEngine {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| format!("unknown source engine `{s}`"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TranslationSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationDiagnostic {
    pub severity: TranslationSeverity,
    pub original_call: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub source_engine: SourceEngine,
    pub source_hsc: String,
    pub rewritten_calls: usize,
    pub stripped_calls: usize,
    pub diagnostics: Vec<TranslationDiagnostic>,
}

/// Canonical S-expression node used during translation and clean rendering.
#[derive(Debug, Clone)]
enum Expr {
    Atom(Token),
    List(Vec<Expr>),
}

impl Expr {
    fn from_spanned(s: &Spanned, depth: usize) -> Self {
        if depth > MAX_REWRITE_DEPTH {
            return Expr::Atom(Token::Word("none".to_string()));
        }
        match &s.form {
            Form::Atom(t) => Expr::Atom(t.clone()),
            Form::List(items) => Expr::List(
                items
                    .iter()
                    .map(|item| Self::from_spanned(item, depth + 1))
                    .collect(),
            ),
        }
    }

    fn as_word(&self) -> Option<&str> {
        match self {
            Expr::Atom(Token::Word(w)) => Some(w.as_str()),
            _ => None,
        }
    }

    fn render(&self, indent: usize) -> String {
        match self {
            Expr::Atom(t) => render_token(t),
            Expr::List(items) => {
                if items.is_empty() {
                    return "()".to_string();
                }
                let head = items[0].as_word().unwrap_or("");
                if matches!(head, "script" | "global") {
                    return render_top_level(items);
                }
                let inline: Vec<String> = items.iter().map(|e| e.render(indent + 1)).collect();
                let total_len: usize = inline.iter().map(|s| s.len() + 1).sum();
                if total_len <= 72 && !inline.iter().any(|s| s.contains('\n')) {
                    format!("({})", inline.join(" "))
                } else {
                    let pad = "  ".repeat(indent + 1);
                    let mut out = String::from("(");
                    for (i, part) in inline.iter().enumerate() {
                        if i > 0 {
                            out.push('\n');
                            out.push_str(&pad);
                        }
                        out.push_str(part);
                    }
                    out.push(')');
                    out
                }
            }
        }
    }
}

fn render_top_level(items: &[Expr]) -> String {
    let head = items.first().and_then(Expr::as_word).unwrap_or("");
    if head == "global" {
        let parts: Vec<String> = items.iter().map(|e| e.render(0)).collect();
        return format!("({})", parts.join(" "));
    }
    // `(script <kind> [<ret>] <name_or_params> <body>...)`
    let mut header_end = 3usize.min(items.len());
    if items.get(1).and_then(Expr::as_word).is_some_and(|k| matches!(k, "static" | "stub")) {
        header_end = 4usize.min(items.len());
    }
    let header: Vec<String> = items[..header_end].iter().map(|e| e.render(0)).collect();
    if header_end >= items.len() {
        return format!("({})", header.join(" "));
    }
    let mut out = format!("({}\n", header.join(" "));
    for body_item in &items[header_end..] {
        out.push_str("  ");
        out.push_str(&body_item.render(1));
        out.push('\n');
    }
    out.push(')');
    out
}

fn render_token(t: &Token) -> String {
    match t {
        Token::Open => "(".to_string(),
        Token::Close => ")".to_string(),
        Token::Str(s) => {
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
        Token::Num(n) => {
            if !n.is_finite() {
                "0".to_string()
            } else if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Token::Word(w) => w.clone(),
    }
}

const DEFAULT_VALUE_TYPES: &[&str] = &[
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
    "insertion_point",
    "device_group",
    "ai",
    "ai_command_list",
    "ai_command_script",
    "ai_behavior",
    "ai_line",
    "user_interface_objective",
    "starting_profile",
    "player",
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
    "object_definition",
    "cinematic_definition",
    "cinematic_scene_definition",
    "any_tag",
    "any_tag_not_resolving",
    "game_difficulty",
    "team",
    "mp_team",
    "controller",
    "actor_type",
    "model_state",
    "event",
    "character_physics",
    "skull",
    "firing_point_evaluator",
    "damage_region",
    "actor_combat_status",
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
];

const SPECIAL_FORMS: &[&str] = &[
    "begin",
    "begin_random",
    "if",
    "cond",
    "set",
    "and",
    "or",
    "sleep",
    "sleep_until",
    "wake",
    "inspect",
    "not",
    "+",
    "-",
    "*",
    "/",
    "=",
    "!=",
    "<",
    "<=",
    ">",
    ">=",
    "min",
    "max",
];

struct Translator<'a> {
    engine: SourceEngine,
    corpus: Option<&'a ScriptCorpus>,
    known_types: BTreeSet<String>,
    corpus_by_name: HashMap<&'a str, &'a FunctionDef>,
    user_scripts: BTreeSet<String>,
    user_globals: BTreeSet<String>,
    emulated_bool_globals: BTreeMap<String, bool>,
    rewritten_calls: usize,
    stripped_calls: usize,
    diagnostics: Vec<TranslationDiagnostic>,
}

impl<'a> Translator<'a> {
    fn new(engine: SourceEngine, corpus: Option<&'a ScriptCorpus>) -> Self {
        let mut known_types = BTreeSet::new();
        let mut corpus_by_name = HashMap::new();
        if let Some(c) = corpus {
            for t in &c.value_types {
                known_types.insert(t.clone());
            }
            for f in c.functions.values() {
                corpus_by_name.insert(f.name.as_str(), f);
            }
        } else {
            for &t in DEFAULT_VALUE_TYPES {
                known_types.insert(t.to_string());
            }
        }
        Self {
            engine,
            corpus,
            known_types,
            corpus_by_name,
            user_scripts: BTreeSet::new(),
            user_globals: BTreeSet::new(),
            emulated_bool_globals: BTreeMap::new(),
            rewritten_calls: 0,
            stripped_calls: 0,
            diagnostics: Vec::new(),
        }
    }

    fn has_corpus_fn(&self, name: &str) -> bool {
        if self.corpus.is_none() {
            return true;
        }
        self.corpus_by_name.contains_key(name)
            || self.user_scripts.contains(name)
            || SPECIAL_FORMS.contains(&name)
    }

    fn normalize_value_type(&mut self, ty: &str, context: &str) -> String {
        if self.known_types.contains(ty) {
            return ty.to_string();
        }
        let mapped = match ty {
            "damage_effect" => "damage",
            "structure_bsp" => "zone_set",
            "ai_orders" => "ai",
            "actor_variant" => "actor_type",
            "cutscene_recording" => "string_id",
            "conversation" => "string_id",
            "navpoint" | "hud_message" | "hud_corner" | "network_event" | "button_preset"
            | "joystick_preset" | "player_color" | "player_character_type"
            | "voice_output_setting" | "voice_mask" | "subtitle_setting" => "short",
            "bitmap" | "shader" | "render_model" | "structure_definition"
            | "lightmap_definition" | "bink_definition" | "cinematic_lightprobe"
            | "animation_budget_reference" | "looping_sound_budget_reference"
            | "performance_throttle" => "any_tag",
            _ => "long",
        };
        let final_ty = if self.known_types.contains(mapped) {
            mapped.to_string()
        } else {
            "void".to_string()
        };
        self.diagnostics.push(TranslationDiagnostic {
            severity: TranslationSeverity::Info,
            original_call: ty.to_string(),
            message: format!("normalized type `{ty}` -> `{final_ty}` in {context}"),
        });
        final_ty
    }

    fn collect_declarations(&mut self, exprs: &[Expr]) {
        for expr in exprs {
            let Expr::List(items) = expr else { continue };
            match items.first().and_then(Expr::as_word) {
                Some("global") => {
                    if let Some(name) = items.get(2).and_then(Expr::as_word) {
                        self.user_globals.insert(name.to_string());
                    }
                }
                Some("script") => {
                    let kind = items.get(1).and_then(Expr::as_word).unwrap_or("");
                    let name_idx = if matches!(kind, "static" | "stub")
                        && items.get(2).and_then(Expr::as_word).is_some()
                    {
                        3
                    } else {
                        2
                    };
                    match items.get(name_idx) {
                        Some(Expr::Atom(Token::Word(n))) => {
                            self.user_scripts.insert(n.clone());
                        }
                        Some(Expr::List(sig)) => {
                            if let Some(n) = sig.first().and_then(Expr::as_word) {
                                self.user_scripts.insert(n.to_string());
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn translate_top(&mut self, expr: Expr) -> Expr {
        let Expr::List(mut items) = expr else {
            return expr;
        };
        let head = items.first().and_then(Expr::as_word).unwrap_or("");
        match head {
            "global" if items.len() >= 4 => {
                let raw_ty = items[1].as_word().unwrap_or("long").to_string();
                let norm_ty = self.normalize_value_type(&raw_ty, "global declaration");
                items[1] = Expr::Atom(Token::Word(norm_ty.clone()));
                let locals = BTreeSet::new();
                let init = self.translate_expr(
                    items.swap_remove(3),
                    Some(norm_ty.as_str()),
                    &locals,
                    0,
                );
                items.push(init);
                Expr::List(items)
            }
            "script" if items.len() >= 3 => {
                let kind = items[1].as_word().unwrap_or("static").to_string();
                let mut body_start = 3usize;
                let mut locals = BTreeSet::new();
                if matches!(kind.as_str(), "static" | "stub") && items.len() >= 4 {
                    if let Some(ret_ty) = items[2].as_word().map(str::to_string) {
                        let norm_ret = self.normalize_value_type(&ret_ty, "script return type");
                        items[2] = Expr::Atom(Token::Word(norm_ret));
                        body_start = 4;
                    }
                }
                let sig_idx = body_start - 1;
                if let Some(Expr::List(sig)) = items.get_mut(sig_idx) {
                    for param in sig.iter_mut().skip(1) {
                        if let Expr::List(p) = param {
                            if p.len() >= 2 {
                                if let Some(pty) = p[0].as_word().map(str::to_string) {
                                    let norm_p = self.normalize_value_type(&pty, "script parameter");
                                    p[0] = Expr::Atom(Token::Word(norm_p));
                                }
                                if let Some(pname) = p[1].as_word() {
                                    locals.insert(pname.to_string());
                                }
                            }
                        }
                    }
                }
                let mut out = items[..body_start].to_vec();
                for stmt in items.into_iter().skip(body_start) {
                    out.push(self.translate_expr(stmt, Some("void"), &locals, 0));
                }
                Expr::List(out)
            }
            _ => self.translate_expr(Expr::List(items), Some("void"), &BTreeSet::new(), 0),
        }
    }

    fn translate_expr(
        &mut self,
        expr: Expr,
        expected_type: Option<&str>,
        locals: &BTreeSet<String>,
        depth: usize,
    ) -> Expr {
        if depth > MAX_REWRITE_DEPTH {
            self.diagnostics.push(TranslationDiagnostic {
                severity: TranslationSeverity::Warning,
                original_call: "<nested>".to_string(),
                message: "recursion depth cap reached during translation".to_string(),
            });
            return Expr::Atom(Token::Word("none".to_string()));
        }
        match expr {
            Expr::Atom(tok) => self.coerce_atom(tok, expected_type, locals),
            Expr::List(items) => {
                if items.is_empty() {
                    return Expr::List(items);
                }
                let Some(callee) = items[0].as_word().map(str::to_string) else {
                    return Expr::List(
                        items
                            .into_iter()
                            .map(|e| self.translate_expr(e, None, locals, depth + 1))
                            .collect(),
                    );
                };
                self.translate_call(callee, items, expected_type, locals, depth)
            }
        }
    }

    fn coerce_atom(
        &mut self,
        tok: Token,
        expected_type: Option<&str>,
        locals: &BTreeSet<String>,
    ) -> Expr {
        if let Token::Word(ref w) = tok {
            if w == "rider_ejection" && !locals.contains(w) && !self.user_globals.contains(w) {
                self.emulated_bool_globals.entry(w.clone()).or_insert(true);
            }
        }
        let Some(ty) = expected_type else {
            return Expr::Atom(tok);
        };
        if ty == "boolean" {
            match &tok {
                Token::Num(n) if *n == 1.0 => {
                    return Expr::Atom(Token::Word("true".to_string()));
                }
                Token::Num(n) if *n == 0.0 => {
                    return Expr::Atom(Token::Word("false".to_string()));
                }
                _ => {}
            }
        }
        if let Some(corpus) = self.corpus {
            let is_quoted_ty = corpus.quoted_types.contains(ty);
            match &tok {
                Token::Word(w)
                    if is_quoted_ty
                        && w != "none"
                        && !locals.contains(w)
                        && !self.user_globals.contains(w) =>
                {
                    return Expr::Atom(Token::Str(w.clone()));
                }
                Token::Str(s)
                    if !is_quoted_ty
                        && ty != "string"
                        && !s.is_empty()
                        && !s.chars().any(|c| c.is_whitespace() || matches!(c, '(' | ')' | ';')) =>
                {
                    return Expr::Atom(Token::Word(s.clone()));
                }
                _ => {}
            }
        }
        Expr::Atom(tok)
    }

    fn stub_for_context(&self, expected_type: Option<&str>) -> Expr {
        match expected_type {
            Some("boolean") => Expr::Atom(Token::Word("false".to_string())),
            Some("short" | "long") => Expr::Atom(Token::Num(0.0)),
            Some("real") => Expr::Atom(Token::Num(0.0)),
            Some("string") => Expr::Atom(Token::Str(String::new())),
            Some("object" | "unit" | "vehicle" | "weapon" | "device" | "scenery") => {
                Expr::Atom(Token::Word("none".to_string()))
            }
            _ => Expr::List(vec![Expr::Atom(Token::Word("begin".to_string()))]),
        }
    }

    fn translate_call(
        &mut self,
        callee: String,
        mut items: Vec<Expr>,
        expected_type: Option<&str>,
        locals: &BTreeSet<String>,
        depth: usize,
    ) -> Expr {
        // 1. Handle explicit cross-game rewrites before corpus check
        match callee.as_str() {
            "switch_bsp" => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if let Some(first) = args.first_mut() {
                    if let Expr::Atom(Token::Num(n)) = first {
                        let idx = *n as i64;
                        let zname = match self.engine {
                            SourceEngine::Halo1 | SourceEngine::Halo2 => {
                                if idx <= 0 {
                                    "default".to_string()
                                } else {
                                    format!("bsp_{idx}")
                                }
                            }
                            _ => format!("zone_set_{idx}"),
                        };
                        *first = Expr::Atom(Token::Word(zname));
                    }
                }
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: "switch_bsp".to_string(),
                    message: format!(
                        "{}: rewrote `switch_bsp` -> `switch_zone_set`",
                        self.engine.slug()
                    ),
                });
                return self.finish_call("switch_zone_set", args, locals, depth);
            }
            "structure_bsp_index" => {
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: "structure_bsp_index".to_string(),
                    message: "rewrote `structure_bsp_index` -> `current_zone_set`".to_string(),
                });
                if self.has_corpus_fn("current_zone_set") {
                    return Expr::List(vec![Expr::Atom(Token::Word(
                        "current_zone_set".to_string(),
                    ))]);
                }
                return Expr::Atom(Token::Num(0.0));
            }
            "effect_new_on_ground" => {
                let args: Vec<Expr> = items.drain(1..).collect();
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: "effect_new_on_ground".to_string(),
                    message: "rewrote `effect_new_on_ground` -> `effect_new`".to_string(),
                });
                return self.finish_call("effect_new", args, locals, depth);
            }
            "object_create_variant" => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if !self.has_corpus_fn("object_create_variant") {
                    args.truncate(1);
                    self.rewritten_calls += 1;
                    self.diagnostics.push(TranslationDiagnostic {
                        severity: TranslationSeverity::Warning,
                        original_call: "object_create_variant".to_string(),
                        message: "downgraded `object_create_variant` -> `object_create`".to_string(),
                    });
                    return self.finish_call("object_create", args, locals, depth);
                }
                return self.finish_call("object_create_variant", args, locals, depth);
            }
            "player0" | "player1" | "player2" | "player3"
                if !self.user_scripts.contains(&callee) && !self.has_corpus_fn(&callee) =>
            {
                let idx = callee
                    .strip_prefix("player")
                    .and_then(|n| n.parse::<f64>().ok())
                    .unwrap_or(0.0);
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: callee,
                    message: format!("expanded legacy player helper -> `(list_get (players) {})`", idx as i64),
                });
                return Expr::List(vec![
                    Expr::Atom(Token::Word("list_get".to_string())),
                    Expr::List(vec![Expr::Atom(Token::Word("players".to_string()))]),
                    Expr::Atom(Token::Num(idx)),
                ]);
            }
            "ai_place" => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if args.len() == 1
                    && self
                        .corpus_by_name
                        .get("ai_place")
                        .is_some_and(|f| f.min_args >= 2)
                {
                    args.push(Expr::Atom(Token::Num(1.0)));
                    self.rewritten_calls += 1;
                    self.diagnostics.push(TranslationDiagnostic {
                        severity: TranslationSeverity::Info,
                        original_call: "ai_place".to_string(),
                        message: "added default count `1` to 1-arg `ai_place` for CU4".to_string(),
                    });
                }
                return self.finish_call("ai_place", args, locals, depth);
            }
            "device_group_set" => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if args.len() == 2
                    && self
                        .corpus_by_name
                        .get("device_group_set")
                        .is_some_and(|f| f.min_args >= 3)
                {
                    args.insert(0, Expr::Atom(Token::Word("none".to_string())));
                    self.rewritten_calls += 1;
                    self.diagnostics.push(TranslationDiagnostic {
                        severity: TranslationSeverity::Info,
                        original_call: "device_group_set".to_string(),
                        message: "adapted 2-arg `device_group_set` -> 3-arg `(device_group_set none ...)`".to_string(),
                    });
                }
                return self.finish_call("device_group_set", args, locals, depth);
            }
            "sound_impulse_start" => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if args.len() > 3
                    && self
                        .corpus_by_name
                        .get("sound_impulse_start")
                        .is_some_and(|f| f.max_args == 3)
                {
                    args.truncate(3);
                    self.rewritten_calls += 1;
                    self.diagnostics.push(TranslationDiagnostic {
                        severity: TranslationSeverity::Info,
                        original_call: "sound_impulse_start".to_string(),
                        message: "trimmed 4th gain argument on `sound_impulse_start`".to_string(),
                    });
                }
                return self.finish_call("sound_impulse_start", args, locals, depth);
            }
            "game_is_cooperative" if !self.has_corpus_fn("game_is_cooperative") => {
                self.stripped_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Warning,
                    original_call: callee,
                    message: "stubbed `game_is_cooperative` -> `false`".to_string(),
                });
                return Expr::Atom(Token::Word("false".to_string()));
            }
            "sv_say" if !self.has_corpus_fn("sv_say") => {
                let mut args: Vec<Expr> = items.drain(1..).collect();
                if args.len() > 1 {
                    args.truncate(1);
                }
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: "sv_say".to_string(),
                    message: "rewrote `sv_say` -> `print`".to_string(),
                });
                return self.finish_call("print", args, locals, depth);
            }
            "unit_set_desired_flashlight_state"
                if !self.has_corpus_fn("unit_set_desired_flashlight_state") =>
            {
                let args: Vec<Expr> = items.drain(1..).collect();
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: "unit_set_desired_flashlight_state".to_string(),
                    message: "rewrote `unit_set_desired_flashlight_state` -> `unit_set_integrated_flashlight`".to_string(),
                });
                return self.finish_call("unit_set_integrated_flashlight", args, locals, depth);
            }
            "unit_get_current_flashlight_state"
                if !self.has_corpus_fn("unit_get_current_flashlight_state") =>
            {
                self.stripped_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Warning,
                    original_call: callee,
                    message: "stubbed `unit_get_current_flashlight_state` -> `false`".to_string(),
                });
                return Expr::Atom(Token::Word("false".to_string()));
            }
            "show_hud"
            | "show_hud_help_text"
            | "hud_set_help_text"
            | "hud_set_objective_text"
            | "hud_show_motion_sensor"
            | "hud_show_shield"
            | "hud_show_health"
            | "hud_show_crosshair"
            | "object_set_collideable"
            | "vehicle_test_seat_list"
                if !self.has_corpus_fn(&callee) =>
            {
                let target = match callee.as_str() {
                    "show_hud" => "chud_show",
                    "show_hud_help_text" => "hud_show_training_text",
                    "hud_set_help_text" => "hud_set_training_text",
                    "hud_set_objective_text" => "chud_show_screen_objective",
                    "hud_show_motion_sensor" => "chud_show_motion_sensor",
                    "hud_show_shield" | "hud_show_health" => "chud_show_shield",
                    "hud_show_crosshair" => "chud_show_crosshair",
                    "object_set_collideable" => "object_set_physics",
                    "vehicle_test_seat_list" => "vehicle_test_seat_unit_list",
                    _ => unreachable!(),
                };
                let args: Vec<Expr> = items.drain(1..).collect();
                self.rewritten_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Info,
                    original_call: callee,
                    message: format!("rewrote to CU4 `{target}`"),
                });
                return self.finish_call(target, args, locals, depth);
            }
            "objects_in_volume" if !self.has_corpus_fn("objects_in_volume") => {
                let args: Vec<Expr> = items.drain(1..).collect();
                if args.len() == 2 && self.has_corpus_fn("volume_test_objects") {
                    self.rewritten_calls += 1;
                    self.diagnostics.push(TranslationDiagnostic {
                        severity: TranslationSeverity::Info,
                        original_call: "objects_in_volume".to_string(),
                        message: "rewrote `objects_in_volume` -> `volume_test_objects`".to_string(),
                    });
                    return self.finish_call("volume_test_objects", args, locals, depth);
                }
                self.stripped_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Warning,
                    original_call: "objects_in_volume".to_string(),
                    message: "stripped unsupported `objects_in_volume` call".to_string(),
                });
                return self.stub_for_context(expected_type);
            }
            "unit_set_seat" if !self.has_corpus_fn("unit_set_seat") => {
                self.stripped_calls += 1;
                self.diagnostics.push(TranslationDiagnostic {
                    severity: TranslationSeverity::Warning,
                    original_call: "unit_set_seat".to_string(),
                    message: "stripped unsupported `unit_set_seat` call".to_string(),
                });
                return Expr::List(vec![Expr::Atom(Token::Word("begin".to_string()))]);
            }
            _ => {}
        }

        // 2. Strip known unsupported telemetry / bink / debug calls cleanly
        let is_unsupported_prefix = callee.starts_with("bink_")
            || callee.starts_with("telemetry_")
            || callee.starts_with("data_mine_")
            || callee.starts_with("cinematic_light_")
            || callee.starts_with("error_geometry_")
            || callee.starts_with("profile_")
            || (callee.starts_with("debug_") && !self.has_corpus_fn(&callee));
        if is_unsupported_prefix && !self.user_scripts.contains(&callee) {
            self.stripped_calls += 1;
            self.diagnostics.push(TranslationDiagnostic {
                severity: TranslationSeverity::Warning,
                original_call: callee,
                message: "stripped unsupported platform/telemetry/debug call".to_string(),
            });
            return self.stub_for_context(expected_type);
        }

        // 3. Special form handling (`cond`, `if`, `begin`, `set`, `sleep_until`, etc.)
        if callee == "cond" {
            let mut out = vec![Expr::Atom(Token::Word("cond".to_string()))];
            for clause in items.into_iter().skip(1) {
                if let Expr::List(mut cl) = clause {
                    if !cl.is_empty() {
                        let test = self.translate_expr(cl.remove(0), Some("boolean"), locals, depth + 1);
                        let mut new_cl = vec![test];
                        for b in cl {
                            new_cl.push(self.translate_expr(b, expected_type, locals, depth + 1));
                        }
                        out.push(Expr::List(new_cl));
                    }
                }
            }
            return Expr::List(out);
        }

        // 4. If corpus is supplied and function is unknown, stub cleanly with warning
        if !self.has_corpus_fn(&callee) {
            self.stripped_calls += 1;
            self.diagnostics.push(TranslationDiagnostic {
                severity: TranslationSeverity::Warning,
                original_call: callee.clone(),
                message: format!(
                    "function `{callee}` not present in target corpus; stubbed cleanly"
                ),
            });
            return self.stub_for_context(expected_type);
        }

        let args: Vec<Expr> = items.drain(1..).collect();
        self.finish_call(&callee, args, locals, depth)
    }

    fn finish_call(
        &mut self,
        callee: &str,
        args: Vec<Expr>,
        locals: &BTreeSet<String>,
        depth: usize,
    ) -> Expr {
        let mut out = Vec::with_capacity(args.len() + 1);
        out.push(Expr::Atom(Token::Word(callee.to_string())));

        let param_types: Vec<Option<String>> = if let Some(def) = self.corpus_by_name.get(callee) {
            (0..args.len())
                .map(|i| {
                    def.parameters.get(i).and_then(|p| {
                        p.types
                            .iter()
                            .max_by_key(|(_, cnt)| **cnt)
                            .map(|(t, _)| t.clone())
                    })
                })
                .collect()
        } else {
            (0..args.len())
                .map(|i| default_arg_type(callee, i).map(str::to_string))
                .collect()
        };

        for (i, arg) in args.into_iter().enumerate() {
            let exp = param_types.get(i).and_then(|o| o.as_deref());
            out.push(self.translate_expr(arg, exp, locals, depth + 1));
        }
        Expr::List(out)
    }
}

fn default_arg_type(callee: &str, arg_idx: usize) -> Option<&'static str> {
    match (callee, arg_idx) {
        ("if" | "sleep_until" | "not" | "and" | "or" | "camera_control" | "cinematic_show_letterbox", 0) => {
            Some("boolean")
        }
        ("and" | "or", _) => Some("boolean"),
        _ => None,
    }
}

/// Translate a Halo 1/2/3/Reach/4/H2A `.hsc` script source into normalized CU4 HaloScript.
pub fn translate_hsc(
    engine: SourceEngine,
    src: &str,
    corpus: Option<&ScriptCorpus>,
) -> TranslationResult {
    let (forms, parse_errors) = parse::parse_recovering(src);
    let mut translator = Translator::new(engine, corpus);
    for e in parse_errors {
        translator.diagnostics.push(TranslationDiagnostic {
            severity: TranslationSeverity::Warning,
            original_call: "<parse>".to_string(),
            message: format!("line {}: {}", e.line, e.message),
        });
    }

    let exprs: Vec<Expr> = forms
        .iter()
        .map(|f| Expr::from_spanned(f, 0))
        .collect();
    translator.collect_declarations(&exprs);

    let mut rendered_forms = String::new();
    for (i, expr) in exprs.into_iter().enumerate() {
        let translated = translator.translate_top(expr);
        if i > 0 {
            rendered_forms.push('\n');
        }
        rendered_forms.push_str(&translated.render(0));
        rendered_forms.push('\n');
    }

    let mut rendered = String::new();
    for (name, init) in &translator.emulated_bool_globals {
        rendered.push_str(&format!("(global boolean {name} {init})\n"));
    }
    rendered.push_str(&rendered_forms);

    TranslationResult {
        source_engine: engine,
        source_hsc: rendered,
        rewritten_calls: translator.rewritten_calls,
        stripped_calls: translator.stripped_calls,
        diagnostics: translator.diagnostics,
    }
}

/// Translate `.hsc` source for `engine` and compile the translated source against `corpus`.
pub fn translate_and_compile(
    engine: SourceEngine,
    src: &str,
    corpus: &ScriptCorpus,
    names: Option<&ScenarioNames>,
) -> Result<(TranslationResult, Compiled), Error> {
    let result = translate_hsc(engine, src, Some(corpus));
    let mut compiler = Compiler::from_corpus(corpus);
    if let Some(n) = names {
        compiler = compiler.with_names(n);
    }
    let compiled = compiler.compile(&[("translated.hsc", &result.source_hsc)]);
    Ok((result, compiled))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::FunctionDef;

    fn corpus_with(names: &[&str]) -> ScriptCorpus {
        let mut corpus = ScriptCorpus {
            value_types: vec![
                "void".into(),
                "boolean".into(),
                "short".into(),
                "long".into(),
                "real".into(),
                "string".into(),
                "string_id".into(),
                "object".into(),
                "unit".into(),
                "vehicle".into(),
                "zone_set".into(),
                "object_list".into(),
                "trigger_volume".into(),
                "unit_seat_mapping".into(),
            ],
            ..ScriptCorpus::default()
        };
        for (idx, &nm) in names.iter().enumerate() {
            corpus.functions.insert(
                idx as u16 + 1,
                FunctionDef {
                    name: nm.to_string(),
                    ..FunctionDef::default()
                },
            );
        }
        corpus
    }

    #[test]
    fn rewrites_wave3_halomaps_functions_and_emulates_rider_ejection() {
        let corpus = corpus_with(&[
            "print",
            "switch_zone_set",
            "current_zone_set",
            "unit_set_integrated_flashlight",
            "chud_show",
            "hud_show_training_text",
            "hud_set_training_text",
            "chud_show_screen_objective",
            "object_set_physics",
            "vehicle_test_seat_unit_list",
            "vehicle_test_seat",
            "vehicle_load_magic",
            "vehicle_unload",
            "volume_test_objects",
        ]);
        let src = r#"
(script continuous wave3_test
    (sv_say "hello map")
    (set rider_ejection false)
    (if (and rider_ejection (unit_get_current_flashlight_state (player0)))
        (begin
            (unit_set_desired_flashlight_state (player0) false)
            (switch_bsp 1)
            (show_hud false)
            (show_hud_help_text true)
            (hud_set_help_text help_id)
            (hud_set_objective_text obj_id)
            (object_set_collideable crate_a false)
            (vehicle_test_seat_list hog "w-driver" (players))
            (objects_in_volume vol_a (players))
            (unit_set_seat hog "w-driver")
        )
    )
)
"#;
        let res = translate_hsc(SourceEngine::Halo1, src, Some(&corpus));
        assert!(res.source_hsc.contains("(global boolean rider_ejection true)"));
        assert!(res.source_hsc.contains("(print \"hello map\")"));
        assert!(res.source_hsc.contains("(unit_set_integrated_flashlight"));
        assert!(res.source_hsc.contains("(switch_zone_set bsp_1)"));
        assert!(res.source_hsc.contains("(chud_show false)"));
        assert!(res.source_hsc.contains("(hud_show_training_text true)"));
        assert!(res.source_hsc.contains("(hud_set_training_text"));
        assert!(res.source_hsc.contains("(chud_show_screen_objective"));
        assert!(res.source_hsc.contains("(object_set_physics"));
        assert!(res.source_hsc.contains("(vehicle_test_seat_unit_list"));
        assert!(res.source_hsc.contains("(volume_test_objects"));
    }
}
