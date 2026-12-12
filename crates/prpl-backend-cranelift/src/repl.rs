//! Stateful interactive `prpl repl` session (`Task 15.9`, `R-BLD-7`).
//!
//! Features:
//! - Lexer-aware multiline bracket (`{`/`}`, `(`/`)`, `[`/`]`) and block-comment / triple-string
//!   tracking that ignores brackets inside string literals (`"..."`, `"""..."""`, `` `...` ``) and
//!   comments (`//`, `/* ... */`).
//! - Incremental declaration & evaluated-binding state that persists values as pure literals after
//!   evaluation so prior `print(...)` or initializer side effects are NEVER replayed on subsequent
//!   REPL inputs.

use crate::TierUpJitEngine;
use prpl_check::{check_program, check_soundness_passes};
use prpl_pir::lower_program;
use prpl_syntax::ast::{Item, Pattern, Stmt};
use prpl_syntax::parse;
use prpl_vm::{Value, VmConfig};
use std::collections::BTreeMap;

const REPL_SENTINEL: &str = "__PRPL_REPL_BOUNDARY_7f3a__";

enum MetaResult {
    NotMeta,
    Handled(Option<String>),
}

#[derive(Debug, Clone)]
struct ReplBinding {
    name: Option<String>,
    is_mut: bool,
    source: String,
}

#[derive(Debug, Default)]
struct ScannerState {
    brace_depth: i32,
    paren_depth: i32,
    bracket_depth: i32,
    in_block_comment: bool,
    in_triple_str: bool,
    in_backtick_str: bool,
}

impl ScannerState {
    const fn is_open(&self) -> bool {
        self.brace_depth > 0
            || self.paren_depth > 0
            || self.bracket_depth > 0
            || self.in_block_comment
            || self.in_triple_str
            || self.in_backtick_str
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn step_in_active_mode(&mut self, bytes: &[u8], i: usize, in_dq: &mut bool) -> Option<usize> {
        let b = bytes[i];
        if self.in_block_comment {
            if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                self.in_block_comment = false;
                return Some(i + 2);
            }
            return Some(i + 1);
        }
        if self.in_triple_str {
            if bytes.get(i..i + 3) == Some(b"\"\"\"") {
                self.in_triple_str = false;
                return Some(i + 3);
            }
            return Some(i + 1);
        }
        if self.in_backtick_str {
            if b == b'`' {
                self.in_backtick_str = false;
            }
            return Some(i + 1);
        }
        if *in_dq {
            if b == b'\\' && i + 1 < bytes.len() {
                return Some(i + 2);
            }
            if b == b'"' {
                *in_dq = false;
            }
            return Some(i + 1);
        }
        None
    }

    fn update_delimiter_depth(&mut self, b: u8) {
        match b {
            b'{' => self.brace_depth += 1,
            b'}' => self.brace_depth = (self.brace_depth - 1).max(0),
            b'(' => self.paren_depth += 1,
            b')' => self.paren_depth = (self.paren_depth - 1).max(0),
            b'[' => self.bracket_depth += 1,
            b']' => self.bracket_depth = (self.bracket_depth - 1).max(0),
            _ => {}
        }
    }

    fn feed_line(&mut self, raw: &str) {
        let bytes = raw.as_bytes();
        let mut i = 0;
        let mut in_dq = false;
        while i < bytes.len() {
            if let Some(next_i) = self.step_in_active_mode(bytes, i, &mut in_dq) {
                i = next_i;
                continue;
            }
            let b = bytes[i];
            if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
                break;
            }
            if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
                self.in_block_comment = true;
                i += 2;
            } else if bytes.get(i..i + 3) == Some(b"\"\"\"") {
                self.in_triple_str = true;
                i += 3;
            } else if b == b'"' {
                in_dq = true;
                i += 1;
            } else if b == b'`' {
                self.in_backtick_str = true;
                i += 1;
            } else {
                self.update_delimiter_depth(b);
                i += 1;
            }
        }
    }
}

/// Interactive `prpl repl` session supporting lexer-aware multi-line blocks,
/// non-replaying stateful bindings, and Cranelift CLIF/AOT hot-function tier-up (`R-BLD-7`).
#[derive(Debug, Default)]
pub struct ReplSession {
    decls: Vec<String>,
    bindings: Vec<ReplBinding>,
    pending_block: String,
    scanner: ScannerState,
    engine: TierUpJitEngine,
}

impl ReplSession {
    /// True while the session is awaiting closing brackets, quotes, or block comments.
    pub const fn is_multiline(&self) -> bool {
        !self.pending_block.is_empty() && self.scanner.is_open()
    }

    /// Evaluate one interactive line or REPL meta-command (`:help`, `:stats`, `:clif`, `:reset`, `:quit`).
    pub fn eval_line(&mut self, raw: &str) -> Result<Option<String>, String> {
        let line = raw.trim();
        if self.pending_block.is_empty() && line.is_empty() {
            return Ok(None);
        }
        if self.pending_block.is_empty()
            && let MetaResult::Handled(out) = self.handle_meta(line)
        {
            return Ok(out);
        }

        if !self.pending_block.is_empty() {
            self.pending_block.push('\n');
        }
        self.pending_block.push_str(raw);
        self.scanner.feed_line(raw);
        if self.scanner.is_open() {
            return Ok(None);
        }
        self.scanner.reset();
        let snippet = std::mem::take(&mut self.pending_block);
        self.eval_complete_snippet(snippet.trim())
    }

    fn handle_meta(&mut self, line: &str) -> MetaResult {
        match line {
            ":quit" | ":exit" => MetaResult::Handled(None),
            ":reset" => {
                self.decls.clear();
                self.bindings.clear();
                self.pending_block.clear();
                self.scanner.reset();
                self.engine = TierUpJitEngine::default();
                MetaResult::Handled(Some("REPL state cleared.".to_owned()))
            }
            ":help" => MetaResult::Handled(Some(
                "PRPL REPL commands: :help, :env, :type <expr>, :ast <expr>, :load <file>, :stats, :clif <fn>, :reset, :quit".to_owned(),
            )),
            ":env" => {
                let mut lines = Vec::new();
                for d in &self.decls {
                    if let Some(first) = d.lines().next() {
                        lines.push(first.to_owned());
                    }
                }
                for b in &self.bindings {
                    lines.push(b.source.clone());
                }
                let msg = if lines.is_empty() {
                    "(empty REPL environment)".to_owned()
                } else {
                    lines.join("\n")
                };
                MetaResult::Handled(Some(msg))
            }
            _ if line.starts_with(":ast ") => {
                let expr = line.trim_start_matches(":ast ").trim();
                let p = parse(expr, "<repl>");
                MetaResult::Handled(Some(format!("{:#?}", p.program.items)))
            }
            _ if line.starts_with(":type ") => self.handle_type_meta(line),
            _ if line.starts_with(":load ") => self.handle_load_meta(line),
            ":stats" => {
                let bytes: usize = self.engine.total_native_bytes();
                let history = self.decls.len() + self.bindings.len();
                MetaResult::Handled(Some(format!(
                    "history={history} tiered_fns={:?} native_bytes={bytes}",
                    self.engine.tiered_fn_names()
                )))
            }
            _ if line.starts_with(":clif ") => {
                let target = line.trim_start_matches(":clif ").trim();
                let out = self.engine.clif_ir_for(target).map_or_else(
                    || format!("function '{target}' not tiered up yet"),
                    str::to_owned,
                );
                MetaResult::Handled(Some(out))
            }
            _ => MetaResult::NotMeta,
        }
    }

    fn handle_type_meta(&self, line: &str) -> MetaResult {
        let expr = line.trim_start_matches(":type ").trim();
        let probe = format!("{}let __prpl_t = {expr}\n", self.build_prefix());
        let p = parse(&probe, "<repl>");
        if !p.diags.is_empty() {
            return MetaResult::Handled(Some(p.diags[0].to_string()));
        }
        let checked = check_program(&p.program, "<repl>");
        let pir = lower_program(&p.program, &checked);
        let ty = pir
            .main_stmts
            .iter()
            .rev()
            .find_map(|s| match s {
                prpl_pir::PirStmt::Let { name, ty, .. } if name == "__prpl_t" => {
                    Some(format!("{ty:?}"))
                }
                _ => None,
            })
            .unwrap_or_else(|| "unknown".to_owned());
        MetaResult::Handled(Some(ty))
    }

    fn handle_load_meta(&mut self, line: &str) -> MetaResult {
        let path = line.trim_start_matches(":load ").trim();
        let out = match std::fs::read_to_string(path) {
            Ok(src) => match self.eval_complete_snippet(src.trim()) {
                Ok(Some(s)) => format!("Loaded {path}\n{s}").trim().to_owned(),
                Ok(None) => format!("Loaded {path}"),
                Err(e) => e,
            },
            Err(e) => format!("Cannot read {path}: {e}"),
        };
        MetaResult::Handled(Some(out))
    }

    fn replace_or_push_decl(&mut self, name: Option<&str>, snippet: &str) {
        if let Some(n) = name {
            self.decls.retain(|d| {
                let p = parse(d, "<repl>");
                p.program.items.first().and_then(repl_decl_name).as_deref() != Some(n)
            });
        }
        self.decls.push(snippet.to_owned());
    }

    fn build_prefix(&self) -> String {
        self.build_prefix_excluding(None)
    }

    fn build_prefix_excluding(&self, skip_decl_name: Option<&str>) -> String {
        let mut s = String::new();
        for d in &self.decls {
            if let Some(skip) = skip_decl_name {
                let p = parse(d, "<repl>");
                if p.program.items.first().and_then(repl_decl_name).as_deref() == Some(skip) {
                    continue;
                }
            }
            s.push_str(d);
            s.push('\n');
        }
        for b in &self.bindings {
            s.push_str(&b.source);
            s.push('\n');
        }
        s
    }

    fn eval_complete_snippet(&mut self, snippet: &str) -> Result<Option<String>, String> {
        let parsed_one = parse(snippet, "<repl>");
        let is_pure_decl = parsed_one.diags.is_empty()
            && parsed_one.program.items.len() == 1
            && matches!(
                &parsed_one.program.items[0],
                Item::FnDecl(_) | Item::TypeDecl(_) | Item::EnumDecl(_) | Item::Use { .. }
            );
        let replaced_decl_name = if is_pure_decl {
            repl_decl_name(&parsed_one.program.items[0])
        } else {
            None
        };
        let let_info = if parsed_one.diags.is_empty()
            && parsed_one.program.items.len() == 1
            && let Item::Stmt(Stmt::Let { is_mut, pat, .. }) = &parsed_one.program.items[0]
        {
            Some((*is_mut, pat.clone()))
        } else {
            None
        };
        let is_stmt_no_print = parsed_one.diags.is_empty()
            && parsed_one.program.items.len() == 1
            && matches!(
                &parsed_one.program.items[0],
                Item::Stmt(
                    Stmt::Assign { .. }
                        | Stmt::If { .. }
                        | Stmt::Expr {
                            expr: prpl_syntax::ast::Expr::For { .. },
                            ..
                        }
                )
            );

        let prefix = self.build_prefix_excluding(replaced_decl_name.as_deref());
        let probe = if is_pure_decl {
            format!("{prefix}{snippet}\n")
        } else if let_info.is_some()
            || is_stmt_no_print
            || snippet.starts_with("print(")
            || snippet.starts_with("assert(")
        {
            format!("{prefix}print(\"{REPL_SENTINEL}\")\n{snippet}\n")
        } else {
            format!("{prefix}print(\"{REPL_SENTINEL}\")\nprint({snippet})\n")
        };

        let parsed = parse(&probe, "<repl>");
        if !parsed.diags.is_empty() {
            return Err(parsed.diags[0].to_string());
        }
        let checked = check_program(&parsed.program, "<repl>");
        let mut all_diags = checked.diags.clone();
        all_diags.extend(check_soundness_passes(&parsed.program, "<repl>"));
        if let Some(err) = all_diags
            .iter()
            .find(|d| d.severity == prpl_diag::Severity::Error)
        {
            return Err(err.to_string());
        }
        let pir = lower_program(&parsed.program, &checked);
        let (jit, globals) =
            self.engine
                .run_program_with_globals(&parsed.program, &pir, &VmConfig::default())?;
        if jit.exit_code != 0 {
            return Err(format!("runtime fault (exit {})", jit.exit_code));
        }

        let fresh_stdout = slice_after_sentinel(&jit.stdout);

        if is_pure_decl {
            self.replace_or_push_decl(replaced_decl_name.as_deref(), snippet);
            return Ok(Some(String::new()));
        }
        if let Some((is_mut, pat)) = let_info {
            self.record_let_binding(snippet, is_mut, &pat, &globals);
            return Ok(Some(fresh_stdout));
        }
        if is_stmt_no_print {
            self.refresh_mut_bindings(&globals);
        }
        Ok(Some(fresh_stdout))
    }

    fn record_let_binding(
        &mut self,
        snippet: &str,
        is_mut: bool,
        pat: &Pattern,
        globals: &BTreeMap<String, Value>,
    ) {
        if let Pattern::Ident(name) = pat
            && let Some(val) = globals.get(name)
            && let Some(lit) = value_to_prpl_literal(val)
        {
            let kw = if is_mut { "let mut" } else { "let" };
            let persisted = format!("{kw} {name} = {lit}");
            if let Some(existing) = self
                .bindings
                .iter_mut()
                .find(|b| b.name.as_deref() == Some(name.as_str()))
            {
                existing.is_mut = is_mut;
                existing.source = persisted;
            } else {
                self.bindings.push(ReplBinding {
                    name: Some(name.clone()),
                    is_mut,
                    source: persisted,
                });
            }
            return;
        }
        self.bindings.push(ReplBinding {
            name: None,
            is_mut,
            source: snippet.to_owned(),
        });
    }

    fn refresh_mut_bindings(&mut self, globals: &BTreeMap<String, Value>) {
        for b in &mut self.bindings {
            if b.is_mut
                && let Some(name) = b.name.as_deref()
                && let Some(val) = globals.get(name)
                && let Some(lit) = value_to_prpl_literal(val)
            {
                b.source = format!("let mut {name} = {lit}");
            }
        }
    }
}

fn repl_decl_name(item: &Item) -> Option<String> {
    match item {
        Item::FnDecl(fd) => Some(fd.name.clone()),
        Item::TypeDecl(td) => Some(td.name.clone()),
        Item::EnumDecl(ed) => Some(ed.name.clone()),
        _ => None,
    }
}

fn slice_after_sentinel(stdout: &str) -> String {
    let marker = format!("{REPL_SENTINEL}\n");
    let body = stdout.split_once(&marker).map_or(stdout, |(_, tail)| tail);
    body.trim_end().to_owned()
}

fn value_to_prpl_literal(v: &Value) -> Option<String> {
    match v {
        Value::Int(n) => Some(n.to_string()),
        Value::Float(f) if f.is_finite() => {
            let s = format!("{f}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                Some(s)
            } else {
                Some(format!("{s}.0"))
            }
        }
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        Value::Null => Some("null".to_owned()),
        Value::Text(s) => {
            let mut out = String::with_capacity(s.len() + 2);
            out.push('"');
            for ch in s.chars() {
                match ch {
                    '\\' => out.push_str("\\\\"),
                    '"' => out.push_str("\\\""),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '{' => out.push_str("\\{"),
                    '}' => out.push_str("\\}"),
                    c => out.push(c),
                }
            }
            out.push('"');
            Some(out)
        }
        Value::List(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(value_to_prpl_literal(item)?);
            }
            Some(format!("[{}]", parts.join(", ")))
        }
        Value::Record(fields) => {
            let mut parts = Vec::with_capacity(fields.len());
            for (k, val) in fields {
                parts.push(format!("{k}: {}", value_to_prpl_literal(val)?));
            }
            Some(format!("{{ {} }}", parts.join(", ")))
        }
        _ => None,
    }
}
