//! Executable clean-room HaloScript (HSC) S-expression parser and cooperative
//! VM (`HsVm`) matching CU4's special forms (`docs/engine_haloscript.md`).

use std::collections::{HashMap, VecDeque};

use crate::haloscript::{parse_shell_determinism_prefix, HsScriptType};

/// Runtime typed value in the clean-room HaloScript VM.
#[derive(Debug, Clone, PartialEq)]
pub enum HsValue {
    Void,
    Bool(bool),
    Short(i16),
    Long(i32),
    Real(f32),
    String(String),
    Handle(u32),
}

impl HsValue {
    pub fn as_bool(&self) -> bool {
        match self {
            Self::Void => false,
            Self::Bool(b) => *b,
            Self::Short(v) => *v != 0,
            Self::Long(v) => *v != 0,
            Self::Real(v) => *v != 0.0,
            Self::String(s) => !s.is_empty() && !s.eq_ignore_ascii_case("false"),
            Self::Handle(h) => *h != 0xffff_ffff && *h != 0,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Real(v) => Some(*v),
            Self::Long(v) => Some(*v as f32),
            Self::Short(v) => Some(*v as f32),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Long(v) => Some(*v),
            Self::Short(v) => Some(*v as i32),
            Self::Real(v) => Some(*v as i32),
            Self::Bool(b) => Some(i32::from(*b)),
            Self::Handle(h) => Some(*h as i32),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_handle(&self) -> Option<u32> {
        match self {
            Self::Handle(h) => Some(*h),
            Self::Long(v) => Some(*v as u32),
            _ => None,
        }
    }
}

/// Parsed HaloScript S-expression AST node.
#[derive(Debug, Clone, PartialEq)]
pub enum HsExpr {
    Literal(HsValue),
    Symbol(String),
    List(Vec<HsExpr>),
}

/// Parse error produced by [`parse_hs_command`] / [`parse_hs_program`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsParseError {
    pub message: String,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    LParen(usize),
    RParen(usize),
    StringLit(String, usize),
    Atom(String, usize),
}

fn tokenize_hs(src: &str) -> Result<Vec<Token>, HsParseError> {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments: `;* ... *;` block comments or `; ... \n` line comments
        if b == b';' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b';' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err(HsParseError {
                        message: "unterminated block comment".into(),
                        offset: i,
                    });
                }
            } else {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            continue;
        }
        if b == b'(' {
            tokens.push(Token::LParen(i));
            i += 1;
            continue;
        }
        if b == b')' {
            tokens.push(Token::RParen(i));
            i += 1;
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            let mut chars = src[i..].char_indices();
            while let Some((rel, ch)) = chars.next() {
                if ch == '\\' {
                    if let Some((_, esc)) = chars.next() {
                        match esc {
                            'n' => s.push('\n'),
                            'r' => s.push('\r'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            other => s.push(other),
                        }
                    } else {
                        return Err(HsParseError {
                            message: "unterminated escape in string literal".into(),
                            offset: start,
                        });
                    }
                } else if ch == '"' {
                    i += rel + 1;
                    closed = true;
                    break;
                } else {
                    s.push(ch);
                }
            }
            if !closed {
                return Err(HsParseError {
                    message: "unterminated string literal".into(),
                    offset: start,
                });
            }
            tokens.push(Token::StringLit(s, start));
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'('
            && bytes[i] != b')'
            && bytes[i] != b';'
            && bytes[i] != b'"'
        {
            i += 1;
        }
        let atom = src[start..i].to_string();
        tokens.push(Token::Atom(atom, start));
    }
    Ok(tokens)
}

fn parse_atom(atom: &str) -> HsExpr {
    if atom.eq_ignore_ascii_case("true") {
        return HsExpr::Literal(HsValue::Bool(true));
    }
    if atom.eq_ignore_ascii_case("false") {
        return HsExpr::Literal(HsValue::Bool(false));
    }
    if atom.eq_ignore_ascii_case("none") {
        return HsExpr::Literal(HsValue::Handle(0xffff_ffff));
    }
    if let Some(hex) = atom.strip_prefix("0x").or_else(|| atom.strip_prefix("0X")) {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            return HsExpr::Literal(HsValue::Handle(v));
        }
    }
    if let Ok(v) = atom.parse::<i32>() {
        return HsExpr::Literal(HsValue::Long(v));
    }
    if let Ok(v) = atom.parse::<f32>() {
        if v.is_finite() {
            return HsExpr::Literal(HsValue::Real(v));
        }
    }
    HsExpr::Symbol(atom.to_string())
}

fn parse_one(tokens: &[Token], pos: &mut usize, depth: usize) -> Result<HsExpr, HsParseError> {
    if depth > 64 {
        return Err(HsParseError {
            message: "max HaloScript nesting depth exceeded".into(),
            offset: 0,
        });
    }
    if *pos >= tokens.len() {
        return Err(HsParseError {
            message: "unexpected end of input".into(),
            offset: 0,
        });
    }
    match &tokens[*pos] {
        Token::LParen(off) => {
            let open_off = *off;
            *pos += 1;
            let mut items = Vec::new();
            while *pos < tokens.len() {
                if matches!(tokens[*pos], Token::RParen(_)) {
                    *pos += 1;
                    return Ok(HsExpr::List(items));
                }
                items.push(parse_one(tokens, pos, depth + 1)?);
            }
            Err(HsParseError {
                message: "unclosed '('".into(),
                offset: open_off,
            })
        }
        Token::RParen(off) => Err(HsParseError {
            message: "unexpected ')'".into(),
            offset: *off,
        }),
        Token::StringLit(s, _) => {
            *pos += 1;
            Ok(HsExpr::Literal(HsValue::String(s.clone())))
        }
        Token::Atom(a, _) => {
            *pos += 1;
            Ok(parse_atom(a))
        }
    }
}

/// Parses a sequence of top-level HaloScript S-expressions.
pub fn parse_hs_program(src: &str) -> Result<Vec<HsExpr>, HsParseError> {
    let tokens = tokenize_hs(src)?;
    let mut pos = 0;
    let mut exprs = Vec::new();
    while pos < tokens.len() {
        exprs.push(parse_one(&tokens, &mut pos, 0)?);
    }
    Ok(exprs)
}

/// Parses a single HaloScript console command (wrapping bare `cmd arg1 arg2`
/// into `(cmd arg1 arg2)` exactly like CU4's `hs_compile_and_evaluate`).
pub fn parse_hs_command(command: &str) -> Result<HsExpr, HsParseError> {
    let (_, body) = parse_shell_determinism_prefix(command);
    let tokens = tokenize_hs(body)?;
    if tokens.is_empty() {
        return Err(HsParseError {
            message: "empty command".into(),
            offset: 0,
        });
    }
    if matches!(tokens[0], Token::LParen(_)) {
        let mut pos = 0;
        let mut exprs = Vec::new();
        while pos < tokens.len() {
            exprs.push(parse_one(&tokens, &mut pos, 0)?);
        }
        if exprs.len() == 1 {
            Ok(exprs.remove(0))
        } else {
            let mut begin = Vec::with_capacity(exprs.len() + 1);
            begin.push(HsExpr::Symbol("begin".into()));
            begin.extend(exprs);
            Ok(HsExpr::List(begin))
        }
    } else {
        let mut wrapped = Vec::with_capacity(tokens.len() + 2);
        wrapped.push(Token::LParen(0));
        wrapped.extend(tokens);
        wrapped.push(Token::RParen(body.len()));
        let mut pos = 0;
        let expr = parse_one(&wrapped, &mut pos, 0)?;
        if pos != wrapped.len() {
            return Err(HsParseError {
                message: "unexpected trailing tokens in command".into(),
                offset: pos,
            });
        }
        Ok(expr)
    }
}

/// Outcome of evaluating one statement on a cooperative HaloScript thread.
#[derive(Debug, Clone, PartialEq)]
pub enum HsStepOutcome {
    Value(HsValue),
    SleepTicks(u32),
    SleepUntil {
        condition: HsExpr,
        poll_period_ticks: u32,
        timeout_tick: Option<u32>,
    },
    Error(String),
}

/// Host callback bridge allowing [`HsVm`] to invoke live engine functions.
pub trait HsExternHost {
    fn call_extern(&mut self, name: &str, args: &[HsValue]) -> Option<HsValue>;
}

/// No-op host for pure HaloScript unit tests.
#[derive(Debug, Default)]
pub struct NullHsHost;

impl HsExternHost for NullHsHost {
    fn call_extern(&mut self, _name: &str, _args: &[HsValue]) -> Option<HsValue> {
        None
    }
}

/// Registered named HaloScript definition (`startup`, `dormant`, `continuous`, `static`).
#[derive(Debug, Clone)]
pub struct HsScriptDef {
    pub name: String,
    pub script_type: HsScriptType,
    pub body: Vec<HsExpr>,
}

/// Live cooperative execution state of a HaloScript thread inside [`HsVm`].
#[derive(Debug, Clone)]
pub enum HsVmThreadState {
    Running,
    SleepingUntilTick(u32),
    WaitingForCondition {
        condition: HsExpr,
        next_poll_tick: u32,
        poll_period_ticks: u32,
        timeout_tick: Option<u32>,
    },
    Dormant,
    Finished,
}

/// Cooperative HaloScript VM thread executing a sequence of AST statements.
#[derive(Debug, Clone)]
pub struct HsVmThread {
    pub script_name: String,
    pub script_type: HsScriptType,
    /// Continuation queue of statements remaining to run (preserves statements
    /// following a `sleep` / `sleep_until` inside `begin`, `if`, or `cond`).
    pub pending: VecDeque<HsExpr>,
    pub state: HsVmThreadState,
    pub last_value: HsValue,
}

/// Executable clean-room HaloScript VM with globals, named scripts, cooperative
/// `sleep` / `sleep_until` / `wake` threads, and host extern dispatch.
#[derive(Debug, Default)]
pub struct HsVm {
    pub globals: HashMap<String, HsValue>,
    pub scripts: HashMap<String, HsScriptDef>,
    pub threads: Vec<HsVmThread>,
    pub output_log: Vec<String>,
}

impl HsVm {
    pub fn define_global(&mut self, name: impl Into<String>, value: HsValue) {
        self.globals.insert(name.into().to_ascii_lowercase(), value);
    }

    pub fn get_global(&self, name: &str) -> Option<&HsValue> {
        self.globals.get(&name.to_ascii_lowercase())
    }

    pub fn set_global(&mut self, name: &str, value: HsValue) -> bool {
        let key = name.to_ascii_lowercase();
        if let Some(slot) = self.globals.get_mut(&key) {
            *slot = value;
            true
        } else {
            self.globals.insert(key, value);
            true
        }
    }

    /// Registers a named script and spawns a matching thread for `Startup`,
    /// `Continuous`, or `Dormant` scripts.
    pub fn register_script(
        &mut self,
        name: impl Into<String>,
        script_type: HsScriptType,
        body: Vec<HsExpr>,
    ) {
        let name_str = name.into();
        let key = name_str.to_ascii_lowercase();
        self.scripts.insert(
            key.clone(),
            HsScriptDef {
                name: name_str,
                script_type,
                body: body.clone(),
            },
        );
        // Replace any previously registered thread for the same script name
        self.threads.retain(|t| t.script_name != key);
        let init_state = match script_type {
            HsScriptType::Startup | HsScriptType::Continuous => Some(HsVmThreadState::Running),
            HsScriptType::Dormant => Some(HsVmThreadState::Dormant),
            _ => None,
        };
        if let Some(state) = init_state {
            self.threads.push(HsVmThread {
                script_name: key,
                script_type,
                pending: body.into_iter().collect(),
                state,
                last_value: HsValue::Void,
            });
        }
    }

    /// Wakes a dormant or sleeping thread by script name (`wake` special form).
    pub fn wake_script(&mut self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        for t in &mut self.threads {
            if t.script_name == key
                && matches!(
                    t.state,
                    HsVmThreadState::Dormant
                        | HsVmThreadState::SleepingUntilTick(_)
                        | HsVmThreadState::WaitingForCondition { .. }
                )
            {
                t.state = HsVmThreadState::Running;
                return true;
            }
        }
        false
    }

    /// Compiles and immediately evaluates a HaloScript command string.
    pub fn eval_command(
        &mut self,
        command: &str,
        current_tick: u32,
        host: &mut impl HsExternHost,
    ) -> HsStepOutcome {
        match parse_hs_command(command) {
            Ok(expr) => self.eval_expr(&expr, current_tick, host, 0),
            Err(e) => HsStepOutcome::Error(e.message),
        }
    }

    /// Evaluates one AST expression (recursion-depth guarded).
    pub fn eval_expr(
        &mut self,
        expr: &HsExpr,
        current_tick: u32,
        host: &mut impl HsExternHost,
        depth: usize,
    ) -> HsStepOutcome {
        if depth > 64 {
            return HsStepOutcome::Error("max HaloScript recursion depth exceeded".into());
        }
        match expr {
            HsExpr::Literal(v) => HsStepOutcome::Value(v.clone()),
            HsExpr::Symbol(sym) => {
                if let Some(v) = self.get_global(sym) {
                    HsStepOutcome::Value(v.clone())
                } else {
                    HsStepOutcome::Value(HsValue::String(sym.clone()))
                }
            }
            HsExpr::List(items) => {
                if items.is_empty() {
                    return HsStepOutcome::Value(HsValue::Void);
                }
                let HsExpr::Symbol(head) = &items[0] else {
                    return HsStepOutcome::Error("expected callable symbol at list head".into());
                };
                let args = &items[1..];
                let op = head.to_ascii_lowercase();
                match op.as_str() {
                    "begin" => {
                        let mut last = HsValue::Void;
                        for sub in args {
                            match self.eval_expr(sub, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => last = v,
                                other => return other,
                            }
                        }
                        HsStepOutcome::Value(last)
                    }
                    "if" => {
                        if args.len() < 2 || args.len() > 3 {
                            return HsStepOutcome::Error("if expects 2 or 3 arguments".into());
                        }
                        let cond = match self.eval_expr(&args[0], current_tick, host, depth + 1) {
                            HsStepOutcome::Value(v) => v.as_bool(),
                            other => return other,
                        };
                        if cond {
                            self.eval_expr(&args[1], current_tick, host, depth + 1)
                        } else if args.len() == 3 {
                            self.eval_expr(&args[2], current_tick, host, depth + 1)
                        } else {
                            HsStepOutcome::Value(HsValue::Void)
                        }
                    }
                    "cond" => {
                        for clause in args {
                            let HsExpr::List(pair) = clause else {
                                return HsStepOutcome::Error("cond clause must be a list".into());
                            };
                            if pair.is_empty() {
                                continue;
                            }
                            let cond_ok =
                                match self.eval_expr(&pair[0], current_tick, host, depth + 1) {
                                    HsStepOutcome::Value(v) => v.as_bool(),
                                    other => return other,
                                };
                            if cond_ok {
                                let mut last = HsValue::Bool(true);
                                for body_expr in &pair[1..] {
                                    match self.eval_expr(body_expr, current_tick, host, depth + 1) {
                                        HsStepOutcome::Value(v) => last = v,
                                        other => return other,
                                    }
                                }
                                return HsStepOutcome::Value(last);
                            }
                        }
                        HsStepOutcome::Value(HsValue::Void)
                    }
                    "set" => {
                        if args.len() != 2 {
                            return HsStepOutcome::Error("set expects 2 arguments".into());
                        }
                        let HsExpr::Symbol(var_name) = &args[0] else {
                            return HsStepOutcome::Error("set target must be a symbol".into());
                        };
                        let val = match self.eval_expr(&args[1], current_tick, host, depth + 1) {
                            HsStepOutcome::Value(v) => v,
                            other => return other,
                        };
                        self.set_global(var_name, val.clone());
                        HsStepOutcome::Value(val)
                    }
                    "and" => {
                        for a in args {
                            match self.eval_expr(a, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => {
                                    if !v.as_bool() {
                                        return HsStepOutcome::Value(HsValue::Bool(false));
                                    }
                                }
                                other => return other,
                            }
                        }
                        HsStepOutcome::Value(HsValue::Bool(true))
                    }
                    "or" => {
                        for a in args {
                            match self.eval_expr(a, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => {
                                    if v.as_bool() {
                                        return HsStepOutcome::Value(HsValue::Bool(true));
                                    }
                                }
                                other => return other,
                            }
                        }
                        HsStepOutcome::Value(HsValue::Bool(false))
                    }
                    "not" => {
                        if args.len() != 1 {
                            return HsStepOutcome::Error("not expects 1 argument".into());
                        }
                        match self.eval_expr(&args[0], current_tick, host, depth + 1) {
                            HsStepOutcome::Value(v) => HsStepOutcome::Value(HsValue::Bool(!v.as_bool())),
                            other => other,
                        }
                    }
                    "sleep" => {
                        let ticks = if let Some(a0) = args.first() {
                            match self.eval_expr(a0, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => v.as_i32().unwrap_or(1).max(0) as u32,
                                other => return other,
                            }
                        } else {
                            1
                        };
                        HsStepOutcome::SleepTicks(ticks)
                    }
                    "sleep_until" => {
                        if args.is_empty() || args.len() > 3 {
                            return HsStepOutcome::Error(
                                "sleep_until expects 1..=3 arguments".into(),
                            );
                        }
                        let period = if let Some(a1) = args.get(1) {
                            match self.eval_expr(a1, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => v.as_i32().unwrap_or(1).max(1) as u32,
                                other => return other,
                            }
                        } else {
                            1
                        };
                        let timeout_tick = if let Some(a2) = args.get(2) {
                            match self.eval_expr(a2, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => {
                                    let t = v.as_i32().unwrap_or(-1);
                                    if t >= 0 {
                                        Some(current_tick.saturating_add(t as u32))
                                    } else {
                                        None
                                    }
                                }
                                other => return other,
                            }
                        } else {
                            None
                        };
                        HsStepOutcome::SleepUntil {
                            condition: args[0].clone(),
                            poll_period_ticks: period,
                            timeout_tick,
                        }
                    }
                    "wake" => {
                        if let Some(HsExpr::Symbol(target)) = args.first() {
                            HsStepOutcome::Value(HsValue::Bool(self.wake_script(target)))
                        } else {
                            HsStepOutcome::Error("wake expects a script symbol".into())
                        }
                    }
                    "print" | "inspect" => {
                        let mut parts = Vec::with_capacity(args.len());
                        for a in args {
                            match self.eval_expr(a, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => parts.push(format!("{v:?}")),
                                other => return other,
                            }
                        }
                        let msg = parts.join(" ");
                        self.output_log.push(msg);
                        HsStepOutcome::Value(HsValue::Void)
                    }
                    "+" | "-" | "*" | "/" | "=" | "!=" | "<" | "<=" | ">" | ">=" | "min"
                    | "max" | "abs" => {
                        let mut evaled = Vec::with_capacity(args.len());
                        for a in args {
                            match self.eval_expr(a, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => evaled.push(v),
                                other => return other,
                            }
                        }
                        self.eval_builtin_math(&op, &evaled)
                    }
                    _ => {
                        // Evaluate arguments, then dispatch to static script or extern host
                        let mut evaled = Vec::with_capacity(args.len());
                        for a in args {
                            match self.eval_expr(a, current_tick, host, depth + 1) {
                                HsStepOutcome::Value(v) => evaled.push(v),
                                other => return other,
                            }
                        }
                        if let Some(script_body) = self
                            .scripts
                            .get(&op)
                            .filter(|s| s.script_type == HsScriptType::Static)
                            .map(|s| s.body.clone())
                        {
                            let mut last = HsValue::Void;
                            for stmt in &script_body {
                                match self.eval_expr(stmt, current_tick, host, depth + 1) {
                                    HsStepOutcome::Value(v) => last = v,
                                    other => return other,
                                }
                            }
                            return HsStepOutcome::Value(last);
                        }
                        match host.call_extern(&op, &evaled) {
                            Some(val) => HsStepOutcome::Value(val),
                            None => HsStepOutcome::Error(format!("unknown function '{op}'")),
                        }
                    }
                }
            }
        }
    }

    fn values_equal(a: &HsValue, b: &HsValue) -> bool {
        match (a, b) {
            (HsValue::Void, HsValue::Void) => true,
            (HsValue::Bool(x), HsValue::Bool(y)) => x == y,
            (HsValue::Short(x), HsValue::Short(y)) => x == y,
            (HsValue::Long(x), HsValue::Long(y)) => x == y,
            (HsValue::Short(x), HsValue::Long(y)) => i32::from(*x) == *y,
            (HsValue::Long(x), HsValue::Short(y)) => *x == i32::from(*y),
            (HsValue::Real(x), HsValue::Real(y)) => x == y,
            (HsValue::Real(x), HsValue::Long(y)) => f64::from(*x) == f64::from(*y),
            (HsValue::Long(x), HsValue::Real(y)) => f64::from(*x) == f64::from(*y),
            (HsValue::Real(x), HsValue::Short(y)) => f64::from(*x) == f64::from(*y),
            (HsValue::Short(x), HsValue::Real(y)) => f64::from(*x) == f64::from(*y),
            (HsValue::String(x), HsValue::String(y)) => x == y,
            (HsValue::Handle(x), HsValue::Handle(y)) => x == y,
            _ => false,
        }
    }

    fn eval_builtin_math(&self, op: &str, args: &[HsValue]) -> HsStepOutcome {
        let nums: Option<Vec<f32>> = args.iter().map(HsValue::as_f32).collect();
        match op {
            "=" => {
                if args.len() != 2 {
                    return HsStepOutcome::Error("= expects 2 arguments".into());
                }
                HsStepOutcome::Value(HsValue::Bool(Self::values_equal(&args[0], &args[1])))
            }
            "!=" => {
                if args.len() != 2 {
                    return HsStepOutcome::Error("!= expects 2 arguments".into());
                }
                HsStepOutcome::Value(HsValue::Bool(!Self::values_equal(&args[0], &args[1])))
            }
            "+" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("+ expects numeric arguments".into());
                };
                HsStepOutcome::Value(HsValue::Real(ns.into_iter().sum()))
            }
            "-" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("- expects numeric arguments".into());
                };
                if ns.is_empty() {
                    return HsStepOutcome::Error("- expects at least 1 argument".into());
                }
                if ns.len() == 1 {
                    HsStepOutcome::Value(HsValue::Real(-ns[0]))
                } else {
                    let first = ns[0];
                    let rest: f32 = ns[1..].iter().sum();
                    HsStepOutcome::Value(HsValue::Real(first - rest))
                }
            }
            "*" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("* expects numeric arguments".into());
                };
                HsStepOutcome::Value(HsValue::Real(ns.into_iter().product()))
            }
            "/" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("/ expects numeric arguments".into());
                };
                if ns.len() != 2 || ns[1] == 0.0 {
                    return HsStepOutcome::Error("/ expects 2 numbers with non-zero divisor".into());
                }
                HsStepOutcome::Value(HsValue::Real(ns[0] / ns[1]))
            }
            "<" | "<=" | ">" | ">=" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("comparison expects numeric arguments".into());
                };
                if ns.len() != 2 {
                    return HsStepOutcome::Error("comparison expects 2 arguments".into());
                }
                let res = match op {
                    "<" => ns[0] < ns[1],
                    "<=" => ns[0] <= ns[1],
                    ">" => ns[0] > ns[1],
                    _ => ns[0] >= ns[1],
                };
                HsStepOutcome::Value(HsValue::Bool(res))
            }
            "min" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("min expects numeric arguments".into());
                };
                let v = ns.into_iter().reduce(f32::min).unwrap_or(0.0);
                HsStepOutcome::Value(HsValue::Real(v))
            }
            "max" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("max expects numeric arguments".into());
                };
                let v = ns.into_iter().reduce(f32::max).unwrap_or(0.0);
                HsStepOutcome::Value(HsValue::Real(v))
            }
            "abs" => {
                let Some(ns) = nums else {
                    return HsStepOutcome::Error("abs expects 1 numeric argument".into());
                };
                if ns.len() != 1 {
                    return HsStepOutcome::Error("abs expects 1 numeric argument".into());
                }
                HsStepOutcome::Value(HsValue::Real(ns[0].abs()))
            }
            _ => HsStepOutcome::Error(format!("unsupported math op '{op}'")),
        }
    }

    /// Advances all active cooperative threads for `current_tick`.
    pub fn step_threads(&mut self, current_tick: u32, host: &mut impl HsExternHost) {
        let count = self.threads.len();
        for idx in 0..count {
            let state_snapshot = self.threads[idx].state.clone();
            match state_snapshot {
                HsVmThreadState::Dormant | HsVmThreadState::Finished => continue,
                HsVmThreadState::SleepingUntilTick(wake) => {
                    if current_tick < wake {
                        continue;
                    }
                    self.threads[idx].state = HsVmThreadState::Running;
                }
                HsVmThreadState::WaitingForCondition {
                    condition,
                    next_poll_tick,
                    poll_period_ticks,
                    timeout_tick,
                } => {
                    if let Some(t) = timeout_tick {
                        if current_tick >= t {
                            self.threads[idx].state = HsVmThreadState::Running;
                        }
                    }
                    if matches!(
                        self.threads[idx].state,
                        HsVmThreadState::WaitingForCondition { .. }
                    ) {
                        if current_tick < next_poll_tick {
                            continue;
                        }
                        let cond_met = matches!(
                            self.eval_expr(&condition, current_tick, host, 0),
                            HsStepOutcome::Value(v) if v.as_bool()
                        );
                        if cond_met {
                            self.threads[idx].state = HsVmThreadState::Running;
                        } else {
                            self.threads[idx].state = HsVmThreadState::WaitingForCondition {
                                condition,
                                next_poll_tick: current_tick.saturating_add(poll_period_ticks),
                                poll_period_ticks,
                                timeout_tick,
                            };
                            continue;
                        }
                    }
                }
                HsVmThreadState::Running => {}
            }

            // Execute statements from continuation queue until thread yields or finishes
            let script_name = self.threads[idx].script_name.clone();
            let mut steps = 0usize;
            while let Some(stmt) = self.threads[idx].pending.pop_front() {
                if steps >= 64 {
                    self.threads[idx].pending.push_front(stmt);
                    break;
                }
                steps += 1;

                // Desugar control-flow containers (`begin`/`if`/`cond`) onto the continuation
                // queue so `sleep` / `sleep_until` inside nested blocks preserves trailing work!
                if let HsExpr::List(ref items) = stmt {
                    if let Some(HsExpr::Symbol(head)) = items.first() {
                        let op = head.to_ascii_lowercase();
                        if op == "begin" {
                            for sub in items[1..].iter().rev() {
                                self.threads[idx].pending.push_front(sub.clone());
                            }
                            continue;
                        }
                        if op == "if" && (2..=3).contains(&(items.len() - 1)) {
                            match self.eval_expr(&items[1], current_tick, host, 0) {
                                HsStepOutcome::Value(v) => {
                                    if v.as_bool() {
                                        self.threads[idx].pending.push_front(items[2].clone());
                                    } else if items.len() == 4 {
                                        self.threads[idx].pending.push_front(items[3].clone());
                                    }
                                    continue;
                                }
                                HsStepOutcome::Error(err) => {
                                    self.output_log.push(format!("hs error: {err}"));
                                    self.threads[idx].state = HsVmThreadState::Finished;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        if op == "cond" {
                            let mut errored = false;
                            for clause in &items[1..] {
                                if let HsExpr::List(pair) = clause {
                                    if pair.is_empty() {
                                        continue;
                                    }
                                    match self.eval_expr(&pair[0], current_tick, host, 0) {
                                        HsStepOutcome::Value(v) if v.as_bool() => {
                                            for sub in pair[1..].iter().rev() {
                                                self.threads[idx].pending.push_front(sub.clone());
                                            }
                                            break;
                                        }
                                        HsStepOutcome::Value(_) => {}
                                        HsStepOutcome::Error(err) => {
                                            self.output_log.push(format!("hs error: {err}"));
                                            self.threads[idx].state = HsVmThreadState::Finished;
                                            errored = true;
                                            break;
                                        }
                                        _ => break,
                                    }
                                }
                            }
                            if errored {
                                break;
                            }
                            continue;
                        }
                    }
                }

                match self.eval_expr(&stmt, current_tick, host, 0) {
                    HsStepOutcome::Value(v) => {
                        self.threads[idx].last_value = v;
                    }
                    HsStepOutcome::SleepTicks(ticks) => {
                        self.threads[idx].state =
                            HsVmThreadState::SleepingUntilTick(current_tick.saturating_add(ticks));
                        break;
                    }
                    HsStepOutcome::SleepUntil {
                        condition,
                        poll_period_ticks,
                        timeout_tick,
                    } => {
                        self.threads[idx].state = HsVmThreadState::WaitingForCondition {
                            condition,
                            next_poll_tick: current_tick.saturating_add(poll_period_ticks),
                            poll_period_ticks,
                            timeout_tick,
                        };
                        break;
                    }
                    HsStepOutcome::Error(err) => {
                        self.output_log.push(format!("hs error: {err}"));
                        self.threads[idx].state = HsVmThreadState::Finished;
                        break;
                    }
                }
            }
            if matches!(self.threads[idx].state, HsVmThreadState::Running)
                && self.threads[idx].pending.is_empty()
            {
                if self.threads[idx].script_type == HsScriptType::Continuous {
                    if let Some(body) = self.scripts.get(&script_name).map(|s| s.body.clone()) {
                        self.threads[idx].pending = body.into_iter().collect();
                    }
                } else {
                    self.threads[idx].state = HsVmThreadState::Finished;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_and_vm_run_nested_expressions_and_cooperative_threads() {
        let mut vm = HsVm::default();
        let mut host = NullHsHost;
        vm.define_global("door_ready", HsValue::Bool(false));
        vm.define_global("counter", HsValue::Long(0));

        let prog = parse_hs_program(
            r#"
            ; startup script waits for door_ready then computes result
            (sleep_until door_ready 1)
            (set counter (+ counter (* 3 4)))
            (if (> counter 10) (set counter (- counter 2)) (set counter 0))
            (wake follower)
            "#,
        )
        .unwrap();
        vm.register_script("main", HsScriptType::Startup, prog);

        let follower = parse_hs_program("(set counter (+ counter 5))").unwrap();
        vm.register_script("follower", HsScriptType::Dormant, follower);

        // Tick 1: main hits sleep_until and blocks; follower stays dormant
        vm.step_threads(1, &mut host);
        assert_eq!(vm.get_global("counter"), Some(&HsValue::Long(0)));

        // Tick 2: still false
        vm.step_threads(2, &mut host);
        assert_eq!(vm.get_global("counter"), Some(&HsValue::Long(0)));

        // Flip door_ready -> tick 3 wakes main (counter = 10) and wakes follower (counter = 15)
        vm.set_global("door_ready", HsValue::Bool(true));
        vm.step_threads(3, &mut host);
        assert_eq!(vm.get_global("counter"), Some(&HsValue::Real(15.0)));

        // Direct cond evaluation
        let res = vm.eval_command(
            "(cond ((< counter 5) 1) ((= counter 15) 42) (true 99))",
            4,
            &mut host,
        );
        assert_eq!(res, HsStepOutcome::Value(HsValue::Long(42)));
    }
}
